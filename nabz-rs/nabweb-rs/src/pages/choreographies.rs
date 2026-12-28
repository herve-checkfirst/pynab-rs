//! Choreographies page (new in nabweb-rs): a timeline of the LEDs and ears
//! edited in the browser, played in the page and on the rabbit; the
//! choreographies saved on the rabbit (the library), where the services use
//! them, and the NFC tags that play them. The model, its encoding and the
//! files shared with nabz are in the crate nabchor (see its documentation);
//! the page never builds the bytes itself.
//!
//! Every change of the library or of the usages takes `App::choreographies`:
//! the checks (a name taken, 100 saved at most) and the writes go together.
//! Files are written next to their place, synced, then renamed: a power cut
//! on the SD card leaves the old file or the new one, never half of one.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, Path as UrlPath, Query, State};
use axum::http::StatusCode;
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use nabchor::chor::{EAR_POSITION_MAX, MAX_DURATION_MS, MAX_STEPS, TEMPO_MAX_MS, TEMPO_MIN_MS};
use nabchor::{
    Choreography, LIBRARY, LOOPED, MAX_SAVED, MAX_TAGS, Saved, USAGES, Usage, Usages, resource,
    valid_name, valid_title, valid_uid,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;

use crate::app::{
    App, AppError, JsonBody, Page, REFUSED, html, json_error, json_ok, nabd_error_response,
    page_lang, page_locale,
};
use crate::auth::Session;
use crate::files::write_whole;
use crate::i18n::Lang;
use crate::nabd::NabdError;

/// `request_id` of the choreography played from the page: `stop` cancels it.
const PREVIEW_ID: &str = "choreography-preview";
/// Longest wait for nabd's answer; a longer choreography is still playing
/// when the wait ends (its answer is then lost, the play goes on).
const PREVIEW_WAIT: Duration = Duration::from_secs(2);
/// Validity of the command: the rabbit is idle (checked first), so nabd
/// starts it at once; a command still queued after that is dropped.
const PREVIEW_EXPIRATION: Duration = Duration::from_secs(30);
/// A cancel that works gets no answer (the canceled command answers).
const STOP_WAIT: Duration = Duration::from_secs(1);
/// Largest JSON body of these routes: a model of 500 steps is below 150 KiB.
pub const BODY_LIMIT: usize = 256 * 1024;

const NAME_RULE: &str =
    "Name: 1 to 40 lowercase letters, digits, - or _, starting with a letter or a digit.";
const TITLE_RULE: &str = "Title: 1 to 60 characters.";
const NOT_FOUND: &str = "No such choreography.";
const TAKEN: &str = "A choreography already has this name.";
const FULL: &str = "At most 100 choreographies: delete one first.";
const TAGS_FULL: &str = "At most 200 choreography tags.";
const NOT_WRITTEN: &str = "The choreography could not be written on the rabbit.";
const NOT_READ: &str = "The choreographies could not be read on the rabbit.";
const USAGES_UNREADABLE: &str = "The choices of the choreographies cannot be read: nothing was changed. Restart the rabbit (System page), then try again.";

/// Label of a usage in the page (a msgid).
fn usage_label(usage: Usage) -> &'static str {
    match usage {
        Usage::Message => "Messages read aloud",
        Usage::Birthday => "Birthdays",
        Usage::Chime => "Chime of the hour",
        Usage::Wakeup => "Waking up",
        Usage::Sleep => "Going to sleep",
        Usage::Surprise => "Moods (surprises)",
        Usage::Taichi => "Tai chi (without sound)",
    }
}

#[derive(Template)]
#[template(path = "choreographies.html")]
struct ChoreographiesPage {
    page: Page,
    /// Bounds of the model, for the script, as JSON.
    limits: String,
    /// (key, label) of the usages, in the order of nabchor.
    usages: Vec<(&'static str, &'static str)>,
}

/// The bounds of the model, for the script of the page.
fn limits() -> String {
    json!({
        "max_steps": MAX_STEPS,
        "tempo_min_ms": TEMPO_MIN_MS,
        "tempo_max_ms": TEMPO_MAX_MS,
        "max_duration_ms": MAX_DURATION_MS,
        "ear_position_max": EAR_POSITION_MAX,
    })
    .to_string()
}

pub async fn page(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let page = ChoreographiesPage {
        page: app.page(&locale, &session, "/choreographies/"),
        limits: limits(),
        usages: Usage::ALL
            .into_iter()
            .map(|usage| (usage.key(), usage_label(usage)))
            .collect(),
    };
    html(&page, &locale)
}

/// POST (JSON, the model): plays the choreography on the rabbit, which must
/// be idle. Answers once it started (or ended, if short).
pub async fn preview(
    State(app): State<Arc<App>>,
    JsonBody(choreography): JsonBody<Choreography>,
) -> Response {
    let lang = page_lang(&app).await;
    let data_uri = match choreography.data_uri() {
        Ok(data_uri) => data_uri,
        Err(error) => return json_error(StatusCode::BAD_REQUEST, lang.t(error.msgid())),
    };
    let expiration = jiff::Timestamp::now() + PREVIEW_EXPIRATION;
    let packet = json!({
        "type": "command",
        "request_id": PREVIEW_ID,
        "sequence": [{"choreography": data_uri}],
        "expiration": expiration.to_string(),
    });
    let played = json!({"duration_ms": choreography.duration_ms()});
    match app.nabd.request(packet, PREVIEW_WAIT, true).await {
        Ok(answer) if answer["status"] == "ok" => json_ok(played),
        Ok(answer) => {
            tracing::warn!(%answer, "choreography refused by nabd");
            axum::Json(json!({"status": "error", "class": answer["class"],
                "message": lang.t(REFUSED)}))
            .into_response()
        }
        // Still playing.
        Err(NabdError::Timeout(_)) => json_ok(played),
        Err(error) => nabd_error_response(lang, &error),
    }
}

/// POST: stops the choreography played from the page, if it still plays.
pub async fn stop(State(app): State<Arc<App>>) -> Response {
    let packet = json!({"type": "cancel", "request_id": PREVIEW_ID});
    match app.nabd.request(packet, STOP_WAIT, false).await {
        // Canceled (no answer), or nothing to cancel (NotPlaying).
        Ok(_) | Err(NabdError::Timeout(_)) => json_ok(json!({})),
        Err(error) => nabd_error_response(page_lang(&app).await, &error),
    }
}

// ---- Files.

pub(crate) fn library(app: &App) -> PathBuf {
    app.settings.data_dir.join(LIBRARY)
}

fn json_file(folder: &Path, name: &str) -> PathBuf {
    folder.join(format!("{name}.json"))
}

fn chor_file(folder: &Path, name: &str) -> PathBuf {
    folder.join(format!("{name}.chor"))
}

fn looped_file(folder: &Path, name: &str) -> PathBuf {
    folder.join(LOOPED).join(format!("{name}.chor"))
}

/// The saved choreography `name`, if it is one the page wrote.
async fn read_saved(folder: &Path, name: &str) -> Option<Saved> {
    let text = tokio::fs::read_to_string(json_file(folder, name))
        .await
        .ok()?;
    Saved::parse(&text)
}

/// The saved choreographies, by title (then name), read in one go off the
/// runtime; models that are not valid are left out, and do not count.
pub(crate) async fn saved(folder: PathBuf) -> std::io::Result<Vec<(String, Saved)>> {
    tokio::task::spawn_blocking(move || {
        let mut saved = Vec::new();
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(saved),
            Err(error) => return Err(error),
        };
        for entry in entries {
            let file_name = entry?.file_name();
            let Some(name) = file_name
                .to_str()
                .and_then(|name| name.strip_suffix(".json"))
            else {
                continue;
            };
            if valid_name(name)
                && let Ok(text) = std::fs::read_to_string(json_file(&folder, name))
                && let Some(model) = Saved::parse(&text)
            {
                saved.push((name.to_owned(), model));
            }
        }
        saved.sort_by(|(a, x), (b, y)| {
            (x.title.to_lowercase(), a).cmp(&(y.title.to_lowercase(), b))
        });
        Ok(saved)
    })
    .await
    .map_err(std::io::Error::other)?
}

/// usages.json: absent, nothing chosen; unreadable, an error (and nothing
/// is written over it: the choices would be lost).
async fn read_usages(app: &App) -> Result<Usages, ()> {
    let path = app.settings.data_dir.join(USAGES);
    match tokio::fs::read_to_string(&path).await {
        Ok(text) => serde_json::from_str(&text).map_err(|error| {
            tracing::error!(%error, path = %path.display(), "usages.json unreadable");
        }),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Usages::default()),
        Err(error) => {
            tracing::error!(%error, path = %path.display(), "usages.json unreadable");
            Err(())
        }
    }
}

/// Why usages.json was not changed.
enum Unchanged {
    /// Unreadable: left as it is.
    Unreadable,
    /// The change refused itself (a limit).
    Refused(&'static str),
    Io(std::io::Error),
}

/// Changes usages.json; the caller holds `App::choreographies`.
async fn change_usages(
    app: &App,
    change: impl FnOnce(&mut Usages) -> Result<(), &'static str>,
) -> Result<(), Unchanged> {
    let mut usages = read_usages(app).await.map_err(|()| Unchanged::Unreadable)?;
    change(&mut usages).map_err(Unchanged::Refused)?;
    let path = app.settings.data_dir.join(USAGES);
    if let Some(folder) = path.parent() {
        tokio::fs::create_dir_all(folder)
            .await
            .map_err(Unchanged::Io)?;
    }
    let text = serde_json::to_vec_pretty(&usages).map_err(|error| Unchanged::Io(error.into()))?;
    write_whole(path, text).await.map_err(Unchanged::Io)
}

fn unchanged_response(lang: Lang, unchanged: Unchanged) -> Response {
    match unchanged {
        Unchanged::Unreadable => {
            json_error(StatusCode::INTERNAL_SERVER_ERROR, lang.t(USAGES_UNREADABLE))
        }
        Unchanged::Refused(msgid) => json_error(StatusCode::CONFLICT, lang.t(msgid)),
        Unchanged::Io(error) => {
            tracing::error!(%error, "usages.json not written");
            json_error(StatusCode::INTERNAL_SERVER_ERROR, lang.t(NOT_WRITTEN))
        }
    }
}

/// After a rename or a delete: the usages follow; logged if they cannot.
async fn follow(app: &App, name: &str, to: Option<&str>) {
    let changed = change_usages(app, |usages| {
        usages.follow(name, to);
        Ok(())
    })
    .await;
    if let Err(Unchanged::Io(error)) = &changed {
        tracing::error!(%error, name, "usages.json not updated");
    } else if changed.is_err() {
        tracing::error!(name, "usages.json unreadable: not updated");
    }
}

// ---- The library.

/// GET: the saved choreographies, `{choreographies: [{name, title,
/// duration_ms, resource}], max}`, by title.
pub async fn list(State(app): State<Arc<App>>) -> Response {
    match saved(library(&app)).await {
        Ok(saved) => {
            let list: Vec<Value> = saved
                .into_iter()
                .map(|(name, model)| {
                    json!({
                        "name": name,
                        "title": model.title,
                        "duration_ms": model.choreography.duration_ms(),
                        "resource": resource(&name, false),
                    })
                })
                .collect();
            json_ok(json!({"choreographies": list, "max": MAX_SAVED}))
        }
        Err(error) => {
            tracing::error!(%error, "choreographies not listed");
            json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                page_lang(&app).await.t(NOT_READ),
            )
        }
    }
}

/// GET `<name>`: the model and its title, to open it in the page.
pub async fn open(State(app): State<Arc<App>>, UrlPath(name): UrlPath<String>) -> Response {
    let lang = page_lang(&app).await;
    if !valid_name(&name) {
        return json_error(StatusCode::BAD_REQUEST, lang.t(NAME_RULE));
    }
    match read_saved(&library(&app), &name).await {
        Some(saved) => {
            json_ok(json!({"name": name, "title": saved.title, "choreography": saved.choreography}))
        }
        None => json_error(StatusCode::NOT_FOUND, lang.t(NOT_FOUND)),
    }
}

/// GET `<name>/chor`: the `.chor` file, to download.
pub async fn download(State(app): State<Arc<App>>, UrlPath(name): UrlPath<String>) -> Response {
    let lang = page_lang(&app).await;
    if !valid_name(&name) {
        return json_error(StatusCode::BAD_REQUEST, lang.t(NAME_RULE));
    }
    match tokio::fs::read(chor_file(&library(&app), &name)).await {
        Ok(bytes) => (
            [
                (CONTENT_TYPE, "application/octet-stream".to_owned()),
                (
                    CONTENT_DISPOSITION,
                    format!("attachment; filename=\"{name}.chor\""),
                ),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => json_error(StatusCode::NOT_FOUND, lang.t(NOT_FOUND)),
    }
}

/// PUT `<name>` (JSON `{title, choreography}`): saves, or replaces, a
/// choreography: the `.chor`, its looped version, then the `.json`, which
/// lists it. Both encodings are made first: a model refused writes nothing.
pub async fn save(
    State(app): State<Arc<App>>,
    UrlPath(name): UrlPath<String>,
    JsonBody(saved): JsonBody<Saved>,
) -> Response {
    let lang = page_lang(&app).await;
    if !valid_name(&name) {
        return json_error(StatusCode::BAD_REQUEST, lang.t(NAME_RULE));
    }
    let saved = Saved {
        title: saved.title.trim().to_owned(),
        choreography: saved.choreography,
    };
    if !valid_title(&saved.title) {
        return json_error(StatusCode::BAD_REQUEST, lang.t(TITLE_RULE));
    }
    let encoded = saved
        .choreography
        .encode()
        .and_then(|bytes| Ok((bytes, saved.choreography.encode_looped()?)));
    let (bytes, looped) = match encoded {
        Ok(encoded) => encoded,
        Err(error) => return json_error(StatusCode::BAD_REQUEST, lang.t(error.msgid())),
    };
    let folder = library(&app);
    let _changing = app.choreographies.lock().await;
    let written = async {
        let present = self::saved(folder.clone()).await?;
        if !present.iter().any(|(saved, _)| *saved == name) && present.len() >= MAX_SAVED {
            return Ok(false);
        }
        write_saved(&folder, &name, &saved, bytes, looped).await?;
        Ok::<bool, std::io::Error>(true)
    };
    match written.await {
        Ok(true) => json_ok(json!({"name": name, "resource": resource(&name, false)})),
        Ok(false) => json_error(StatusCode::CONFLICT, lang.t(FULL)),
        Err(error) => {
            tracing::error!(%error, folder = %folder.display(), "choreography not saved");
            json_error(StatusCode::INTERNAL_SERVER_ERROR, lang.t(NOT_WRITTEN))
        }
    }
}

/// Writes the `.chor` of `saved`, its looped version, then the `.json`,
/// which lists it, as `name`; the caller holds `App::choreographies`.
async fn write_saved(
    folder: &Path,
    name: &str,
    saved: &Saved,
    bytes: Vec<u8>,
    looped: Vec<u8>,
) -> std::io::Result<()> {
    tokio::fs::create_dir_all(folder.join(LOOPED)).await?;
    write_whole(chor_file(folder, name), bytes).await?;
    write_whole(looped_file(folder, name), looped).await?;
    let model = serde_json::to_vec_pretty(saved).map_err(std::io::Error::other)?;
    write_whole(json_file(folder, name), model).await
}

/// The saved choreography the tag `uid` plays, if it plays one: (name,
/// title), to share it with the family (pages/offers.rs).
pub(crate) async fn of_tag(app: &App, uid: &str) -> Option<(String, String)> {
    let usages = read_usages(app).await.ok()?;
    let name = usages.of_tag(uid)?.to_owned();
    let saved = read_saved(&library(app), &name).await?;
    Some((name, saved.title))
}

/// Keeps a choreography sent by the family (pages/offers.rs): the one
/// saved with the same title and steps if there is one, else saved under
/// a name made of its title (`nabchor::name_of`, `-2`… when taken; the
/// title kept as it is); with `uid`, that tag plays it. Err: why not
/// (msgid).
pub(crate) async fn keep_offered(
    app: &App,
    offered: Saved,
    uid: Option<&str>,
) -> Result<(), &'static str> {
    let (bytes, looped) = offered
        .choreography
        .encode()
        .and_then(|bytes| Ok((bytes, offered.choreography.encode_looped()?)))
        .map_err(|error| error.msgid())?;
    let folder = library(app);
    let _changing = app.choreographies.lock().await;
    let present = saved(folder.clone()).await.map_err(|error| {
        tracing::error!(%error, "choreographies not listed");
        NOT_READ
    })?;
    let name = match present.iter().find(|(_, saved)| *saved == offered) {
        Some((name, _)) => name.clone(),
        None => {
            if present.len() >= MAX_SAVED {
                return Err(FULL);
            }
            // A name of the library, or of a file it does not list (a
            // model no longer valid): never written over.
            let base = nabchor::name_of(&offered.title);
            let mut free = None;
            for name in std::iter::once(base.clone())
                .chain((2..=MAX_SAVED + 1).map(|number| format!("{base}-{number}")))
            {
                if !present.iter().any(|(taken, _)| *taken == name)
                    && !tokio::fs::try_exists(json_file(&folder, &name))
                        .await
                        .unwrap_or(true)
                {
                    free = Some(name);
                    break;
                }
            }
            let free = free.ok_or(FULL)?;
            write_saved(&folder, &free, &offered, bytes, looped)
                .await
                .map_err(|error| {
                    tracing::error!(%error, "choreography of the family not saved");
                    NOT_WRITTEN
                })?;
            free
        }
    };
    let Some(uid) = uid else {
        return Ok(());
    };
    let uid = uid.to_owned();
    change_usages(app, |usages| {
        if !usages.tags.contains_key(&uid) && usages.tags.len() >= MAX_TAGS {
            return Err(TAGS_FULL);
        }
        usages.tags.insert(uid, name);
        Ok(())
    })
    .await
    .map_err(|unchanged| match unchanged {
        Unchanged::Unreadable => USAGES_UNREADABLE,
        Unchanged::Refused(msgid) => msgid,
        Unchanged::Io(error) => {
            tracing::error!(%error, "usages.json not written");
            NOT_WRITTEN
        }
    })
}

/// DELETE `<name>`: the `.json` first (no longer listed), then the `.chor`
/// and its looped version; the usages get their usual choreography back
/// and the tags no longer play anything.
pub async fn delete(State(app): State<Arc<App>>, UrlPath(name): UrlPath<String>) -> Response {
    let lang = page_lang(&app).await;
    if !valid_name(&name) {
        return json_error(StatusCode::BAD_REQUEST, lang.t(NAME_RULE));
    }
    let folder = library(&app);
    let _changing = app.choreographies.lock().await;
    match tokio::fs::remove_file(json_file(&folder, &name)).await {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return json_error(StatusCode::NOT_FOUND, lang.t(NOT_FOUND));
        }
        Err(error) => {
            tracing::error!(%error, name, "choreography not deleted");
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, lang.t(NOT_WRITTEN));
        }
    }
    for path in [chor_file(&folder, &name), looped_file(&folder, &name)] {
        if let Err(error) = tokio::fs::remove_file(&path).await
            && error.kind() != ErrorKind::NotFound
        {
            tracing::warn!(%error, path = %path.display(), "choreography file left");
        }
    }
    follow(&app, &name, None).await;
    json_ok(json!({}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rename {
    to: String,
}

/// Renames the files of `name` to `to`, putting back what moved if one
/// fails. A choreography saved by an older nabweb-rs has no looped file yet.
async fn rename_files(folder: &Path, name: &str, to: &str) -> std::io::Result<()> {
    let moves = [
        (chor_file(folder, name), chor_file(folder, to), true),
        (looped_file(folder, name), looped_file(folder, to), false),
        (json_file(folder, name), json_file(folder, to), true),
    ];
    let mut moved: Vec<(&PathBuf, &PathBuf)> = Vec::new();
    for (from, into, required) in &moves {
        match tokio::fs::rename(from, into).await {
            Ok(()) => moved.push((from, into)),
            Err(error) if error.kind() == ErrorKind::NotFound && !required => {}
            Err(error) => {
                for (from, into) in moved.into_iter().rev() {
                    if let Err(error) = tokio::fs::rename(into, from).await {
                        tracing::error!(%error, path = %into.display(), "rename not undone");
                    }
                }
                return Err(error);
            }
        }
    }
    Ok(())
}

/// POST `<name>/rename` (JSON `{to}`): renames a choreography, never over
/// another one; its usages and tags follow.
pub async fn rename(
    State(app): State<Arc<App>>,
    UrlPath(name): UrlPath<String>,
    JsonBody(Rename { to }): JsonBody<Rename>,
) -> Response {
    let lang = page_lang(&app).await;
    if !valid_name(&name) || !valid_name(&to) {
        return json_error(StatusCode::BAD_REQUEST, lang.t(NAME_RULE));
    }
    let folder = library(&app);
    let _changing = app.choreographies.lock().await;
    if read_saved(&folder, &name).await.is_none() {
        return json_error(StatusCode::NOT_FOUND, lang.t(NOT_FOUND));
    }
    let renamed = json!({"name": to, "resource": resource(&to, false)});
    if to == name {
        return json_ok(renamed);
    }
    let taken = tokio::fs::try_exists(json_file(&folder, &to))
        .await
        .unwrap_or(true)
        || tokio::fs::try_exists(chor_file(&folder, &to))
            .await
            .unwrap_or(true);
    if taken {
        return json_error(StatusCode::CONFLICT, lang.t(TAKEN));
    }
    if let Err(error) = rename_files(&folder, &name, &to).await {
        tracing::error!(%error, name, to, "choreography not renamed");
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, lang.t(NOT_WRITTEN));
    }
    follow(&app, &name, Some(&to)).await;
    json_ok(renamed)
}

// ---- Where the services use them.

/// GET: the choreography chosen for each usage, `{usages: {usage: name}}`.
pub async fn usages(State(app): State<Arc<App>>) -> Response {
    match read_usages(&app).await {
        Ok(usages) => {
            let chosen: serde_json::Map<String, Value> = Usage::ALL
                .into_iter()
                .filter_map(|usage| Some((usage.key().to_owned(), json!(usages.chosen(usage)?))))
                .collect();
            json_ok(json!({ "usages": chosen }))
        }
        Err(()) => json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            page_lang(&app).await.t(USAGES_UNREADABLE),
        ),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    usage: String,
    /// None: the usual choreography of the service.
    name: Option<String>,
}

/// PUT (JSON `{usage, name}`): the choreography of a usage, or the usual one.
pub async fn choose(State(app): State<Arc<App>>, JsonBody(choice): JsonBody<Choice>) -> Response {
    let lang = page_lang(&app).await;
    let Some(usage) = Usage::from_key(&choice.usage) else {
        return json_error(StatusCode::BAD_REQUEST, "usage: unknown");
    };
    let folder = library(&app);
    let _changing = app.choreographies.lock().await;
    if let Some(name) = &choice.name {
        if !valid_name(name) {
            return json_error(StatusCode::BAD_REQUEST, lang.t(NAME_RULE));
        }
        let Some(saved) = read_saved(&folder, name).await else {
            return json_error(StatusCode::NOT_FOUND, lang.t(NOT_FOUND));
        };
        // Saved by an older nabweb-rs: no looped file yet.
        let looped = looped_file(&folder, name);
        if usage.looped() && !tokio::fs::try_exists(&looped).await.unwrap_or(false) {
            let written = match saved.choreography.encode_looped() {
                Ok(bytes) => {
                    async {
                        tokio::fs::create_dir_all(folder.join(LOOPED)).await?;
                        write_whole(looped, bytes).await
                    }
                    .await
                }
                Err(error) => Err(std::io::Error::other(error)),
            };
            if let Err(error) = written {
                tracing::error!(%error, name, "looped choreography not written");
                return json_error(StatusCode::INTERNAL_SERVER_ERROR, lang.t(NOT_WRITTEN));
            }
        }
    }
    let changed = change_usages(&app, |usages| {
        match choice.name {
            Some(name) => usages.usages.insert(usage.key().to_owned(), name),
            None => usages.usages.remove(usage.key()),
        };
        Ok(())
    })
    .await;
    match changed {
        Ok(()) => json_ok(json!({})),
        Err(unchanged) => unchanged_response(lang, unchanged),
    }
}

// ---- NFC tags of the application nabchor.

#[derive(Template)]
#[template(path = "nabchor/rfid-data.html")]
struct RfidData {
    lang: Lang,
    uid: String,
    /// (name, title, chosen for this tag), by title.
    saved: Vec<(String, String, bool)>,
}

/// GET `/nabchor/rfid-data?uid=`: the choreography of a tag, in the NFC
/// page. Unlike the cards of pynab, it does not need the database: the
/// language falls back to French.
pub async fn rfid_data(
    State(app): State<Arc<App>>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let locale = page_locale(&app).await;
    let uid = query
        .get("uid")
        .filter(|uid| valid_uid(uid))
        .cloned()
        .unwrap_or_default();
    let usages = read_usages(&app).await.unwrap_or_default();
    let chosen = usages.of_tag(&uid);
    let saved = saved(library(&app)).await.unwrap_or_default();
    let form = RfidData {
        lang: Lang::of_locale(&locale),
        saved: saved
            .into_iter()
            .map(|(name, model)| {
                let selected = chosen == Some(name.as_str());
                (name, model.title, selected)
            })
            .collect(),
        uid,
    };
    html(&form, &locale)
}

/// POST `nabchor_uid`, `nabchor_name`: the tag plays this choreography
/// (kept in usages.json, by uid); the tag itself holds DATA_IN_LOCAL_DB.
pub async fn rfid_serialize(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let lang = page_lang(&app).await;
    let uid = form.get("nabchor_uid").cloned().unwrap_or_default();
    let name = form.get("nabchor_name").cloned().unwrap_or_default();
    if !valid_uid(&uid) {
        return json_error(StatusCode::BAD_REQUEST, "nabchor_uid: missing or invalid");
    }
    if !valid_name(&name) {
        return json_error(StatusCode::BAD_REQUEST, lang.t(NOT_FOUND));
    }
    let _changing = app.choreographies.lock().await;
    if read_saved(&library(&app), &name).await.is_none() {
        return json_error(StatusCode::BAD_REQUEST, lang.t(NOT_FOUND));
    }
    let changed = change_usages(&app, |usages| {
        if !usages.tags.contains_key(&uid) && usages.tags.len() >= MAX_TAGS {
            return Err(TAGS_FULL);
        }
        usages.tags.insert(uid, name);
        Ok(())
    })
    .await;
    match changed {
        Ok(()) => axum::Json(json!({ "data": crate::pages::tags::IN_LOCAL_DB })).into_response(),
        Err(unchanged) => unchanged_response(lang, unchanged),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_json, body_text};
    use crate::nabd::tests::fake_nabd;
    use axum::body::Body;
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;

    fn json_request(
        test: &TestApp,
        method: &str,
        uri: &str,
        body: Value,
    ) -> anyhow::Result<axum::extract::Request> {
        Ok(test
            .request(method, uri)?
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))?)
    }

    async fn get(test: &TestApp, uri: &str) -> anyhow::Result<Value> {
        body_json(
            test.send(test.request("GET", uri)?.body(Body::empty())?)
                .await?,
        )
        .await
    }

    fn red_nose() -> Value {
        json!({"tempo_ms": 100, "steps": [{"ticks": 5, "leds": {"nose": "#ff0000"}}]})
    }

    fn saved_model(title: &str) -> Value {
        json!({"title": title, "choreography": red_nose()})
    }

    /// The buttons under the timeline and the question before replacing,
    /// in both languages (the template alone: no database).
    #[test]
    fn editor_buttons_are_translated() -> anyhow::Result<()> {
        for (lang, texts) in [
            (
                Lang::English,
                [
                    "Start again",
                    "At random",
                    "Erase everything?",
                    "Replace the choreography being composed?",
                ],
            ),
            (
                Lang::French,
                [
                    "Tout recommencer",
                    "Au hasard",
                    "Tout effacer ?",
                    "Remplacer la chorégraphie en cours ?",
                ],
            ),
        ] {
            let page = ChoreographiesPage {
                page: Page {
                    lang,
                    path: "/choreographies/",
                    csrf_token: String::new(),
                    hostname: "nabaztag".into(),
                    statics: crate::app::Statics::of(Path::new("")),
                    installing: false,
                    password_set: false,
                },
                limits: limits(),
                usages: Vec::new(),
            }
            .render()?;
            let [start_again, random, erase, replace] = texts;
            for expected in [
                format!(r#"id="chor-clear">{start_again}</button>"#),
                format!(r#"id="chor-random">{random}</button>"#),
                format!(r#"data-text-erase-confirm="{erase}""#),
                format!(r#"data-text-replace-confirm="{replace}""#),
                format!("var limits = {};", limits()),
            ] {
                assert!(page.contains(&expected), "{lang:?}: {expected}");
            }
            // The questions go to the dialog of the page: no second button.
            assert!(!page.contains("chor-clear-confirm"), "{lang:?}");
        }
        Ok(())
    }

    /// Every shape the generator of the page (randomChoreography) can give:
    /// 8 to 16 steps, a tempo of 50 to 120 ms, the fewest and the most ticks
    /// of its formula, the last step twice as long, ears at the ends of
    /// their range. All last 5 to 15 s and pass the check of the server.
    #[test]
    fn random_choreographies_pass_the_check() -> anyhow::Result<()> {
        let lit = json!({"nose": "#ec1313", "left": "off", "center": "#13ecec",
                         "right": "off", "bottom": "#ec1313"});
        let ears = json!({"left": {"position": EAR_POSITION_MAX, "backward": true},
                          "right": {"position": 0, "backward": false}});
        for count in 8..=16_u32 {
            for tempo_ms in (50..=120_u32).step_by(10) {
                // As in the page: ticks between ceil(5000 / unit) and floor(15000 / unit).
                let unit = (count + 1) * tempo_ms;
                for ticks in [5000_u32.div_ceil(unit), 15000 / unit] {
                    let total = unit * ticks;
                    assert!(
                        (5000..=15000).contains(&total),
                        "{count} × {tempo_ms} ms: {total} ms"
                    );
                    let mut steps: Vec<Value> = (0..count)
                        .map(|_| json!({"ticks": ticks, "leds": lit, "ears": {}}))
                        .collect();
                    steps[0]["ears"] = ears.clone();
                    steps[count as usize - 1]["ticks"] = json!(2 * ticks);
                    let choreography: Choreography =
                        serde_json::from_value(json!({"tempo_ms": tempo_ms, "steps": steps}))?;
                    choreography.check()?;
                }
            }
        }
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn page_shows_the_bounds_and_the_usages() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        let response = test.get("/choreographies/").await?;
        assert_eq!(response.status(), StatusCode::OK);
        let page = body_text(response).await?;
        assert!(page.contains("\"max_steps\":500"), "{page}");
        assert!(page.contains("id=\"chor-grid\""), "{page}");
        assert!(page.contains("Faites danser"), "French page: {page}");
        for led in ["nose", "left", "center", "right", "bottom"] {
            assert_eq!(page.matches(&format!(r#"data-led="{led}""#)).count(), 1);
        }
        for ear in ["left", "right"] {
            assert_eq!(page.matches(&format!(r#"data-ear="{ear}""#)).count(), 1);
        }
        // The images are versioned like the CSS and the JS (nabz_static).
        assert_eq!(
            page.matches("/static/nabweb/nabz/ears.webp?v=").count(),
            2,
            "{page}"
        );
        assert_eq!(
            page.matches("/static/nabweb/nabz/rabbit.webp?v=").count(),
            1,
            "{page}"
        );
        for usage in Usage::ALL {
            assert!(
                page.contains(&format!("data-usage=\"{}\"", usage.key())),
                "{page}"
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn preview_sends_the_encoded_choreography() -> anyhow::Result<()> {
        let ok = json!({"type": "response", "status": "ok"});
        let (address, mut packets) = fake_nabd("idle", Some(ok)).await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        let answer = body_json(
            test.send(json_request(
                &test,
                "POST",
                "/choreographies/preview",
                red_nose(),
            )?)
            .await?,
        )
        .await?;
        assert_eq!(answer, json!({"status": "ok", "duration_ms": 500}));
        let packet = packets
            .recv()
            .await
            .ok_or_else(|| anyhow::anyhow!("no packet for nabd"))?;
        assert_eq!(packet["type"], "command");
        assert_eq!(packet["request_id"], PREVIEW_ID);
        assert!(packet["expiration"].is_string());
        let uri = packet["sequence"][0]["choreography"]
            .as_str()
            .unwrap_or_default();
        let encoded = uri
            .strip_prefix("data:application/x-nabaztag-mtl-choreography;base64,")
            .ok_or_else(|| anyhow::anyhow!("not an MTL data URI"))?;
        assert_eq!(
            STANDARD.decode(encoded)?,
            [0, 1, 10, 0, 7, 4, 255, 0, 0, 0, 0, 5, 0]
        );
        Ok(())
    }

    #[tokio::test]
    async fn preview_refusals() -> anyhow::Result<()> {
        // An invalid model never reaches nabd.
        let (address, mut packets) = fake_nabd("idle", None).await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        let slow = json!({"tempo_ms": 105, "steps": [{"ticks": 1}]});
        let response = test
            .send(json_request(
                &test,
                "POST",
                "/choreographies/preview",
                slow,
            )?)
            .await?;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            body_json(response).await?["message"],
            "Un temps dure de 10 à 2550 ms, par pas de 10 ms."
        );
        let unknown = json!({"tempo_ms": 100, "steps": [{"ticks": 1, "leds": {"tail": "off"}}]});
        let response = test
            .send(json_request(
                &test,
                "POST",
                "/choreographies/preview",
                unknown,
            )?)
            .await?;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(packets.try_recv().is_err(), "nothing sent to nabd");

        let (asleep, _) = fake_nabd("asleep", None).await?;
        let test = TestApp::new(|settings| settings.nabd = asleep)?;
        let model = json!({"tempo_ms": 100, "steps": [{"ticks": 1}]});
        let answer = body_json(
            test.send(json_request(
                &test,
                "POST",
                "/choreographies/preview",
                model,
            )?)
            .await?,
        )
        .await?;
        assert_eq!(
            answer,
            json!({"status": "error", "class": "StateError", "state": "asleep",
                   "message": "Le lapin dort : réveillez-le, puis réessayez."})
        );
        // Without nabd: translated, as the Micro page.
        let no_nabd = TestApp::new(|_| {})?;
        let answer = body_json(
            no_nabd
                .send(json_request(
                    &no_nabd,
                    "POST",
                    "/choreographies/preview",
                    red_nose(),
                )?)
                .await?,
        )
        .await?;
        assert_eq!(answer["class"], "NabdError");
        assert_eq!(answer["status"], "error");
        Ok(())
    }

    #[tokio::test]
    async fn stop_cancels_the_preview() -> anyhow::Result<()> {
        // A cancel that works gets no answer: the page still hears "ok".
        let (address, mut packets) = fake_nabd("playing", None).await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        let answer = body_json(
            test.send(json_request(
                &test,
                "POST",
                "/choreographies/stop",
                json!({}),
            )?)
            .await?,
        )
        .await?;
        assert_eq!(answer, json!({"status": "ok"}));
        assert_eq!(
            packets.recv().await,
            Some(json!({"type": "cancel", "request_id": PREVIEW_ID}))
        );
        // Nothing to cancel: nabd's error still means stopped.
        let not_playing = json!({"type": "response", "status": "error", "class": "NotPlaying"});
        let (address, _) = fake_nabd("idle", Some(not_playing)).await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        let answer = body_json(
            test.send(json_request(
                &test,
                "POST",
                "/choreographies/stop",
                json!({}),
            )?)
            .await?,
        )
        .await?;
        assert_eq!(answer, json!({"status": "ok"}));
        // Without nabd: an error.
        let no_nabd = TestApp::new(|_| {})?;
        let answer = body_json(
            no_nabd
                .send(json_request(
                    &no_nabd,
                    "POST",
                    "/choreographies/stop",
                    json!({}),
                )?)
                .await?,
        )
        .await?;
        assert_eq!(answer["status"], "error");
        Ok(())
    }

    #[tokio::test]
    async fn save_list_open_rename_delete() -> anyhow::Result<()> {
        let test = TestApp::new(|_| {})?;
        let folder = test.directory.path().join(LIBRARY);
        // Empty library, folder not made yet.
        let answer = get(&test, "/choreographies/library").await?;
        assert_eq!(
            answer,
            json!({"status": "ok", "choreographies": [], "max": MAX_SAVED})
        );

        let answer = body_json(
            test.send(json_request(
                &test,
                "PUT",
                "/choreographies/library/nez",
                saved_model("  Nez rouge "),
            )?)
            .await?,
        )
        .await?;
        assert_eq!(
            answer,
            json!({"status": "ok", "name": "nez", "resource": "nabchor/nez.chor"})
        );
        assert_eq!(
            std::fs::read(folder.join("nez.chor"))?,
            [0, 1, 10, 0, 7, 4, 255, 0, 0, 0, 0, 5, 0]
        );
        // Saved with its looped version, and no temporary file left.
        assert_eq!(
            std::fs::read(folder.join("boucle/nez.chor"))?.get(13..15),
            Some(&[0, 18][..])
        );
        let mut entries: Vec<_> = std::fs::read_dir(&folder)?
            .flatten()
            .map(|entry| entry.file_name())
            .collect();
        entries.sort();
        assert_eq!(entries, ["boucle", "nez.chor", "nez.json"]);

        // By title.
        test.send(json_request(
            &test,
            "PUT",
            "/choreographies/library/zz",
            saved_model("Arc-en-ciel"),
        )?)
        .await?;
        let answer = get(&test, "/choreographies/library").await?;
        assert_eq!(answer["choreographies"][0]["name"], "zz");
        assert_eq!(
            answer["choreographies"][1],
            json!({"name": "nez", "title": "Nez rouge", "duration_ms": 500, "resource": "nabchor/nez.chor"})
        );
        let answer = get(&test, "/choreographies/library/nez").await?;
        assert_eq!(answer["title"], "Nez rouge");
        // Read back with its empty "ears", which the page expects.
        assert_eq!(
            answer["choreography"],
            json!({"tempo_ms": 100, "steps": [{"ticks": 5, "leds": {"nose": "#ff0000"}, "ears": {}}]})
        );
        let response = test
            .send(
                test.request("GET", "/choreographies/library/nez/chor")?
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(
            response.headers()[CONTENT_DISPOSITION],
            "attachment; filename=\"nez.chor\""
        );

        // Rename: never over another one; to itself, nothing moves.
        let taken = test
            .send(json_request(
                &test,
                "POST",
                "/choreographies/library/nez/rename",
                json!({"to": "zz"}),
            )?)
            .await?;
        assert_eq!(taken.status(), StatusCode::CONFLICT);
        let same = body_json(
            test.send(json_request(
                &test,
                "POST",
                "/choreographies/library/nez/rename",
                json!({"to": "nez"}),
            )?)
            .await?,
        )
        .await?;
        assert_eq!(same["name"], "nez");
        let answer = body_json(
            test.send(json_request(
                &test,
                "POST",
                "/choreographies/library/nez/rename",
                json!({"to": "rouge"}),
            )?)
            .await?,
        )
        .await?;
        assert_eq!(answer["resource"], "nabchor/rouge.chor");
        assert!(folder.join("rouge.chor").is_file() && folder.join("boucle/rouge.chor").is_file());
        assert!(!folder.join("nez.chor").exists());

        let answer = body_json(
            test.send(
                test.request("DELETE", "/choreographies/library/rouge")?
                    .body(Body::empty())?,
            )
            .await?,
        )
        .await?;
        assert_eq!(answer, json!({"status": "ok"}));
        assert!(!folder.join("rouge.chor").exists() && !folder.join("rouge.json").exists());
        assert!(!folder.join("boucle/rouge.chor").exists());
        let gone = test
            .send(
                test.request("DELETE", "/choreographies/library/rouge")?
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(gone.status(), StatusCode::NOT_FOUND);
        Ok(())
    }

    #[tokio::test]
    async fn library_refusals() -> anyhow::Result<()> {
        let test = TestApp::new(|_| {})?;
        let folder = test.directory.path().join(LIBRARY);
        let test = &test;
        let send = |method: &'static str, uri: &'static str, body: Value| {
            let request = json_request(test, method, uri, body);
            async move { anyhow::Ok(test.send(request?).await?) }
        };
        // A name that would mean something to nabd, or leave the folder.
        let response = send("PUT", "/choreographies/library/a;b", saved_model("Nez")).await?;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            body_json(response).await?["message"],
            "Nom : de 1 à 40 lettres minuscules, chiffres, - ou _, commençant par une lettre ou un chiffre."
        );
        let response = send("PUT", "/choreographies/library/..", saved_model("Nez")).await?;
        assert_ne!(response.status(), StatusCode::OK);
        let response = send("PUT", "/choreographies/library/nez", saved_model("")).await?;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let response = send(
            "PUT",
            "/choreographies/library/nez",
            saved_model("a\u{202E}b"),
        )
        .await?;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let slow =
            json!({"title": "Lent", "choreography": {"tempo_ms": 105, "steps": [{"ticks": 1}]}});
        let response = send("PUT", "/choreographies/library/lent", slow).await?;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(!folder.exists(), "nothing written");

        // Full: a new one is refused, an existing one may be replaced; a file
        // that is not a valid model is not listed and does not count.
        std::fs::create_dir_all(&folder)?;
        let model = serde_json::to_string(&saved_model("Nez"))?;
        for number in 0..MAX_SAVED {
            std::fs::write(folder.join(format!("c{number}.json")), &model)?;
        }
        let response = send("PUT", "/choreographies/library/encore", saved_model("Nez")).await?;
        assert_eq!(response.status(), StatusCode::CONFLICT);
        let response = send("PUT", "/choreographies/library/c7", saved_model("Nez")).await?;
        assert_eq!(response.status(), StatusCode::OK);
        std::fs::write(folder.join("c0.json"), "{}")?;
        std::fs::write(folder.join(".cache.json"), &model)?;
        let answer = get(test, "/choreographies/library").await?;
        assert_eq!(
            answer["choreographies"].as_array().map_or(0, Vec::len),
            MAX_SAVED - 1
        );
        let response = send("PUT", "/choreographies/library/encore", saved_model("Nez")).await?;
        assert_eq!(response.status(), StatusCode::OK);

        // A body above the limit of these routes.
        let steps: Vec<Value> = (0..20_000)
            .map(|_| json!({"ticks": 1, "leds": {"nose": "#ff0000"}}))
            .collect();
        let huge = json!({"title": "Gros", "choreography": {"tempo_ms": 10, "steps": steps}});
        let response = send("PUT", "/choreographies/library/gros", huge).await?;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let message = body_json(response).await?["message"].to_string();
        assert!(message.contains("length limit"), "{message}");
        Ok(())
    }

    #[tokio::test]
    async fn concurrent_saves() -> anyhow::Result<()> {
        let test = TestApp::new(|_| {})?;
        let folder = test.directory.path().join(LIBRARY);
        // Two saves of the same name at once: both answer, one model is kept whole.
        let first = json_request(
            &test,
            "PUT",
            "/choreographies/library/fete",
            saved_model("Un"),
        )?;
        let second = json_request(
            &test,
            "PUT",
            "/choreographies/library/fete",
            saved_model("Deux"),
        )?;
        let (first, second) = tokio::join!(test.send(first), test.send(second));
        assert_eq!(first?.status(), StatusCode::OK);
        assert_eq!(second?.status(), StatusCode::OK);
        let saved = Saved::parse(&std::fs::read_to_string(folder.join("fete.json"))?);
        assert!(saved.is_some_and(|saved| saved.title == "Un" || saved.title == "Deux"));

        // At 99 (98 here and fete), two new names at once: 100 at most.
        let model = serde_json::to_string(&saved_model("Nez"))?;
        for number in 0..MAX_SAVED - 2 {
            std::fs::write(folder.join(format!("c{number}.json")), &model)?;
        }
        let a = json_request(&test, "PUT", "/choreographies/library/a", saved_model("A"))?;
        let b = json_request(&test, "PUT", "/choreographies/library/b", saved_model("B"))?;
        let (a, b) = tokio::join!(test.send(a), test.send(b));
        let statuses = [a?.status(), b?.status()];
        assert!(statuses.contains(&StatusCode::OK) && statuses.contains(&StatusCode::CONFLICT));
        Ok(())
    }

    #[tokio::test]
    async fn usages_follow_the_library() -> anyhow::Result<()> {
        let test = TestApp::new(|_| {})?;
        let root = test.directory.path().to_owned();
        let folder = root.join(LIBRARY);
        test.send(json_request(
            &test,
            "PUT",
            "/choreographies/library/fete",
            saved_model("Fête"),
        )?)
        .await?;

        // A usage, a tag, then a choreography that does not exist.
        let chosen = json!({"usage": "message", "name": "fete"});
        let answer = body_json(
            test.send(json_request(
                &test,
                "PUT",
                "/choreographies/usages",
                chosen,
            )?)
            .await?,
        )
        .await?;
        assert_eq!(answer, json!({"status": "ok"}));
        let request = test
            .request("POST", "/nabchor/rfid-data")?
            .header("content-type", "application/x-www-form-urlencoded")
            .body(Body::from("nabchor_uid=d0%3A02&nabchor_name=fete"))?;
        assert_eq!(
            body_json(test.send(request).await?).await?,
            json!({"data": "DATA_IN_LOCAL_DB"})
        );
        let missing = json!({"usage": "chime", "name": "partie"});
        let response = test
            .send(json_request(
                &test,
                "PUT",
                "/choreographies/usages",
                missing,
            )?)
            .await?;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let unknown = json!({"usage": "radio", "name": "fete"});
        let response = test
            .send(json_request(
                &test,
                "PUT",
                "/choreographies/usages",
                unknown,
            )?)
            .await?;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            get(&test, "/choreographies/usages").await?["usages"],
            json!({"message": "fete"})
        );

        // The tag form shows it chosen.
        let form = body_text(
            test.send(
                test.request("GET", "/nabchor/rfid-data?uid=d0:02")?
                    .body(Body::empty())?,
            )
            .await?,
        )
        .await?;
        assert!(form.contains("<option value=\"fete\" selected>F"), "{form}");
        assert!(form.contains("value=\"d0:02\""), "{form}");

        // Renamed: the usage and the tag follow, the looped version too.
        test.send(json_request(
            &test,
            "POST",
            "/choreographies/library/fete/rename",
            json!({"to": "noel"}),
        )?)
        .await?;
        assert!(folder.join("boucle/noel.chor").is_file());
        let usages: Usages = serde_json::from_str(&std::fs::read_to_string(root.join(USAGES))?)?;
        assert_eq!(usages.chosen(Usage::Message), Some("noel"));
        assert_eq!(usages.of_tag("d0:02"), Some("noel"));

        // Back to the usual one, then deleted: nothing left.
        let usual = json!({"usage": "message", "name": null});
        test.send(json_request(&test, "PUT", "/choreographies/usages", usual)?)
            .await?;
        assert_eq!(
            get(&test, "/choreographies/usages").await?["usages"],
            json!({})
        );
        test.send(
            test.request("DELETE", "/choreographies/library/noel")?
                .body(Body::empty())?,
        )
        .await?;
        assert!(!folder.join("boucle/noel.chor").exists());
        let usages: Usages = serde_json::from_str(&std::fs::read_to_string(root.join(USAGES))?)?;
        assert_eq!(usages, Usages::default());
        Ok(())
    }

    #[tokio::test]
    async fn old_save_without_loop() -> anyhow::Result<()> {
        // Saved by an older nabweb-rs: .chor and .json only.
        let test = TestApp::new(|_| {})?;
        let folder = test.directory.path().join(LIBRARY);
        std::fs::create_dir_all(&folder)?;
        std::fs::write(
            folder.join("vieux.chor"),
            [0, 1, 10, 0, 7, 4, 255, 0, 0, 0, 0, 5, 0],
        )?;
        std::fs::write(
            folder.join("vieux.json"),
            serde_json::to_string(&saved_model("Vieux"))?,
        )?;
        let answer = body_json(
            test.send(json_request(
                &test,
                "POST",
                "/choreographies/library/vieux/rename",
                json!({"to": "ancien"}),
            )?)
            .await?,
        )
        .await?;
        assert_eq!(answer["name"], "ancien");
        assert!(!folder.join("boucle/ancien.chor").exists());
        // Chosen for a usage with a sound: its looped version is written then.
        let chosen = json!({"usage": "chime", "name": "ancien"});
        test.send(json_request(
            &test,
            "PUT",
            "/choreographies/usages",
            chosen,
        )?)
        .await?;
        assert!(folder.join("boucle/ancien.chor").is_file());
        Ok(())
    }

    #[tokio::test]
    async fn unreadable_usages_are_not_overwritten() -> anyhow::Result<()> {
        let test = TestApp::new(|_| {})?;
        let root = test.directory.path().to_owned();
        test.send(json_request(
            &test,
            "PUT",
            "/choreographies/library/fete",
            saved_model("Fête"),
        )?)
        .await?;
        let path = root.join(USAGES);
        std::fs::create_dir_all(path.parent().unwrap_or(&root))?;
        let broken = r#"{"usages": {"message": null}, "tags": {"d0:02": "fete"}}"#;
        std::fs::write(&path, broken)?;
        let chosen = json!({"usage": "chime", "name": "fete"});
        let response = test
            .send(json_request(
                &test,
                "PUT",
                "/choreographies/usages",
                chosen,
            )?)
            .await?;
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let response = test
            .send(
                test.request("DELETE", "/choreographies/library/fete")?
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(std::fs::read_to_string(&path)?, broken, "left as it was");
        let response = test
            .send(
                test.request("GET", "/choreographies/usages")?
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        Ok(())
    }

    #[tokio::test]
    async fn tags_refused() -> anyhow::Result<()> {
        let test = TestApp::new(|_| {})?;
        let root = test.directory.path().to_owned();
        test.send(json_request(
            &test,
            "PUT",
            "/choreographies/library/fete",
            saved_model("Fête"),
        )?)
        .await?;
        let post = |body: &'static str| {
            test.request("POST", "/nabchor/rfid-data")
                .and_then(|request| {
                    Ok(request
                        .header("content-type", "application/x-www-form-urlencoded")
                        .body(Body::from(body))?)
                })
        };
        for body in [
            "nabchor_uid=&nabchor_name=fete",
            "nabchor_uid=%3Cb%3E&nabchor_name=fete",
            "nabchor_uid=d0%3A02&nabchor_name=partie",
        ] {
            let response = test.send(post(body)?).await?;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{body}");
        }
        // A special uid in the form: escaped, and not kept.
        let form = body_text(
            test.send(
                test.request("GET", "/nabchor/rfid-data?uid=%3Cb%3E")?
                    .body(Body::empty())?,
            )
            .await?,
        )
        .await?;
        assert!(!form.contains("<b>"), "{form}");
        // 200 tags at most.
        let mut usages = Usages::default();
        for number in 0..MAX_TAGS {
            usages
                .tags
                .insert(format!("{number:02x}"), "fete".to_owned());
        }
        let path = root.join(USAGES);
        std::fs::create_dir_all(path.parent().unwrap_or(&root))?;
        std::fs::write(&path, serde_json::to_string(&usages)?)?;
        let response = test
            .send(post("nabchor_uid=d0%3A02&nabchor_name=fete")?)
            .await?;
        assert_eq!(response.status(), StatusCode::CONFLICT);
        let response = test.send(post("nabchor_uid=00&nabchor_name=fete")?).await?;
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "an existing tag may change"
        );
        Ok(())
    }
}
