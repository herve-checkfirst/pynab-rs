//! NFC tags page (pynab: `NabWebRfidView`, `NabWebRfidReadView`,
//! `NabWebRfidWriteView`, nabweb/views.py): reading a tag through
//! nabd's interactive mode, then writing it. The answers keep Django's
//! form, read by the page's script: always 200, `status` ok, timeout or
//! error.
//!
//! New in nabweb-rs: a tag that cannot be written (locked, read-only,
//! unknown chip) can be remembered by the rabbit instead (pynab #419): its
//! application, picture and data go to the file of the crate nabtags, that
//! nabd-rs reads at each detection.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

use crate::app::{App, AppError, Page, html, json_error, nabd_failure, page_lang};
use crate::auth::Session;
use crate::files::write_whole;
use crate::i18n::Lang;
use crate::nabd::NabdError;
use crate::pages::system::gestalt;
use crate::services::rfid_applications;

const READ_WAIT: Duration = Duration::from_secs(30);
const WRITE_WAIT: Duration = Duration::from_secs(30);
const NO_TAG: &str = "No RFID tag was detected.";

/// The pictures of the tags (ztamps, their thumbnails in
/// `static/nabweb/ztamps/<number>.jpg`), in the groups of the list of the
/// page; 255: unknown (no picture).
const PICTURES: [&[(u8, &str)]; 5] = [
    &[
        (30, "NFC Tag Blue"),
        (31, "NFC Tag Violet"),
        (32, "NFC Tag Red"),
        (33, "NFC Tag Orange"),
    ],
    &[(UNKNOWN_PICTURE, "Unknown")],
    &[
        (1, "Violet Rabbit"),
        (2, "Blue note"),
        (3, "Red heart"),
        (4, "Orange apple"),
        (5, "Orange teacup"),
        (6, "Violet rocket"),
        (7, "Green cabbage"),
        (8, "Blue dog"),
        (9, "Red flower"),
        (10, "Green snail"),
        (11, "Yellow smile"),
        (12, "Yellow gift"),
        (13, "Green bike"),
        (14, "Violet key"),
        (15, "Blue can"),
    ],
    &[
        (16, "Dark moderate green"),
        (17, "Grayish blue"),
        (18, "Vivid orange"),
        (19, "Bright yellow"),
        (20, "Dark cyan"),
        (21, "Vivid pink"),
        (22, "Pure yellow"),
        (23, "Darker vivid orange"),
    ],
    &[
        (24, "Nanoztag kiwi"),
        (25, "Nanoztag azur"),
        (26, "Nanoztag black"),
    ],
];
const UNKNOWN_PICTURE: u8 = 255;

/// The options of the list of pictures: each group, a line (None) between
/// two.
fn picture_options() -> Vec<Option<(u8, &'static str)>> {
    let mut options = Vec::new();
    for group in PICTURES {
        if !options.is_empty() {
            options.push(None);
        }
        options.extend(group.iter().copied().map(Some));
    }
    options
}

/// The picture `number` and its name, if it is one of the list (never
/// the unknown one).
fn picture(number: u8) -> Option<(u8, &'static str)> {
    PICTURES
        .iter()
        .flat_map(|group| group.iter())
        .find(|(known, _)| *known == number && number != UNKNOWN_PICTURE)
        .copied()
}

/// A remembered tag of the application nabshutdown, as the page shows it
/// (to find the right tag in the drawer).
#[derive(Debug, PartialEq, Eq)]
struct ShutdownTag {
    uid: String,
    /// The name given on the page (empty: none).
    name: String,
    /// Its picture and its name (None: unknown).
    picture: Option<(u8, &'static str)>,
    /// "Shut down" or "Reboot" (translated by the page).
    action: &'static str,
}

/// The remembered tags that shut the rabbit down or reboot it, by uid.
fn shutdown_tags(remembered: &nabtags::Remembered, names: &nabtags::Names) -> Vec<ShutdownTag> {
    remembered
        .tags
        .iter()
        .filter(|(_, tag)| tag.app == "nabshutdown")
        .map(|(uid, tag)| ShutdownTag {
            uid: uid.clone(),
            name: names.of(uid).unwrap_or_default().to_owned(),
            picture: picture(tag.picture),
            action: match nabtags::shutdown_mode(Some(&tag.data)) {
                "reboot" => "Reboot",
                _ => "Shut down",
            },
        })
        .collect()
}

#[derive(Template)]
#[template(path = "rfid.html")]
struct Rfid {
    page: Page,
    /// nabd did not answer.
    rfid_error: Option<String>,
    rfid_available: bool,
    rfid_services: Vec<(&'static str, &'static str)>,
    /// The list of pictures: a picture, or None for a line between groups.
    picture_options: Vec<Option<(u8, &'static str)>>,
    max_name: usize,
    shutdown_tags: Vec<ShutdownTag>,
    /// What the family offers, to put on a tag (1.16).
    offers: Vec<crate::pages::offers::Pending>,
    /// The other rabbits of the family (key, name): whom to share a tag
    /// with (none: no button).
    family: Vec<(String, String)>,
}

pub async fn page(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let lang = Lang::of_locale(&locale);
    let gestalt = gestalt(&app, lang).await;
    // Unreadable (no database yet): no offer, no button to share.
    let (offers, family) = match app.db.client().await {
        Ok(db) => (
            crate::pages::offers::pending(
                &db,
                lang,
                &crate::dates::rabbit_zone(&app.settings.timezone_file),
            )
            .await
            .unwrap_or_default(),
            crate::pages::offers::family(&db, lang).await,
        ),
        Err(_) => Default::default(),
    };
    let rfid_error = (gestalt["status"] == "error")
        .then(|| gestalt["message"].as_str().unwrap_or_default().to_owned());
    let rfid = Rfid {
        page: app.page(&locale, &session, "/rfid/"),
        rfid_available: rfid_error.is_none() && gestalt["result"]["hardware"]["rfid"] == true,
        rfid_error,
        rfid_services: rfid_applications(),
        picture_options: picture_options(),
        max_name: nabtags::MAX_NAME,
        // Unreadable: none shown (the page says how to make one).
        shutdown_tags: match remembered(&app).await {
            Some(tags) => shutdown_tags(&tags, &names(&app).await.unwrap_or_default()),
            None => Vec::new(),
        },
        offers,
        family,
    };
    html(&rfid, &locale)
}

/// POST: the next tag put on the rabbit's nose (with the name kept for it,
/// if remembered), and what of it may be shared with the family
/// (`shareable`, pages/offers.rs; null: nothing).
pub async fn read(State(app): State<Arc<App>>) -> Response {
    let body = match app.nabd.read_tag(READ_WAIT).await {
        Ok(Some(event)) => {
            let shareable = crate::pages::offers::shareable(&app, &event).await;
            json!({"status": "ok", "event": with_name(&app, event).await, "shareable": shareable})
        }
        Ok(None) => json!({"status": "timeout", "message": NO_TAG}),
        Err(error) => nabd_failure(page_lang(&app).await, &error),
    };
    axum::Json(body).into_response()
}

/// The event of a tag, with the name the page gave it if it has one: the
/// name stays in nabweb-rs (nabd-rs never has it).
async fn with_name(app: &App, mut event: Value) -> Value {
    let name = match event["uid"].as_str() {
        Some(uid) => names(app)
            .await
            .and_then(|names| names.of(uid).map(str::to_owned)),
        None => None,
    };
    if let (Some(name), Some(object)) = (name, event.as_object_mut()) {
        object.insert("name".into(), json!(name));
    }
    event
}

/// A form of the page without its fields: 400, said in the language of
/// the rabbit.
async fn missing_arguments(app: &App) -> Response {
    json_error(
        StatusCode::BAD_REQUEST,
        page_lang(app).await.t("Missing arguments."),
    )
}

/// POST `tech`, `uid`, `picture`, `app`, `data`: writes the tag.
pub async fn write(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let field = |name: &str| form.get(name).cloned();
    let (Some(tech), Some(uid), Some(picture), Some(application)) =
        (field("tech"), field("uid"), field("picture"), field("app"))
    else {
        return missing_arguments(&app).await;
    };
    let data = field("data").unwrap_or_default();
    let Ok(number) = picture.trim().parse::<i64>() else {
        return json_error(StatusCode::BAD_REQUEST, "picture: a number");
    };
    let packet = json!({
        "type": "rfid_write", "tech": tech, "uid": uid, "picture": number, "app": application, "data": data,
    });
    let rfid =
        json!({"tech": tech, "uid": uid, "picture": picture, "app": application, "data": data});
    let body = match app.nabd.request(packet, WRITE_WAIT, true).await {
        Ok(answer) => {
            let mut body = json!({"status": answer["status"].clone(), "rfid": rfid});
            if let (Some(object), Some(message)) = (body.as_object_mut(), answer.get("message")) {
                object.insert("message".into(), message.clone());
            }
            body
        }
        Err(NabdError::Timeout(_)) => json!({"status": "timeout", "message": NO_TAG}),
        Err(error) => nabd_failure(page_lang(&app).await, &error),
    };
    axum::Json::<Value>(body).into_response()
}

/// Says nabtags::MAX_TAGS (a test checks it).
const TAGS_FULL: &str = "At most 200 remembered tags.";
const TOO_LARGE: &str = "The remembered tags would be too large for the rabbit: forget some first.";
const UNREADABLE: &str =
    "The remembered tags could not be read on the rabbit: nothing was changed.";
const NOT_WRITTEN: &str = "The remembered tags could not be written on the rabbit.";
const NAME_NOT_WRITTEN: &str = "The tag is remembered, but its name could not be saved.";

/// The names given on the page; absent or invalid: none (they only help to
/// find a tag: the page works without them; an invalid file is set aside
/// before the next change writes the file again); unreadable: None
/// (nothing must overwrite it). Never logged: they are the user's.
async fn names(app: &App) -> Option<nabtags::Names> {
    let path = app.settings.data_dir.join(nabtags::NAMES_FILE);
    match tokio::fs::read_to_string(&path).await {
        Ok(text) => Some(nabtags::Names::parse(&text).unwrap_or_else(|| {
            tracing::warn!(path = %path.display(), "names of the tags: invalid file");
            nabtags::Names::default()
        })),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(Default::default()),
        Err(error) => {
            tracing::warn!(%error, "names of the tags unreadable");
            None
        }
    }
}

/// The file, read whole; absent: no tag remembered; unreadable or invalid:
/// None (nothing must overwrite it).
async fn remembered(app: &App) -> Option<nabtags::Remembered> {
    let path = app.settings.data_dir.join(nabtags::FILE);
    match tokio::fs::read_to_string(&path).await {
        Ok(text) => {
            let parsed = nabtags::Remembered::parse(&text);
            if parsed.is_none() {
                tracing::warn!(path = %path.display(), "remembered tags: invalid file");
            }
            parsed
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(Default::default()),
        Err(error) => {
            tracing::warn!(%error, "remembered tags unreadable");
            None
        }
    }
}

/// An invalid file of the names, kept as `tag-names.json.invalide` (in
/// place of an older one) rather than overwritten: the names may still be
/// read by hand.
async fn set_aside_if_invalid(path: &std::path::Path) {
    let Ok(text) = tokio::fs::read_to_string(path).await else {
        return;
    };
    if nabtags::Names::parse(&text).is_some() {
        return;
    }
    let aside = path.with_extension("json.invalide");
    if let Err(error) = tokio::fs::rename(path, &aside).await {
        tracing::warn!(%error, "invalid names of the tags not set aside");
    }
}

/// Changes the file of the tags, then the file of the names, under the
/// lock; a name whose tag is not remembered any more goes with it. The file
/// of the names unreadable: the tags are changed all the same, the names
/// file is left as it is (said if a name was to change). Err: why not
/// (msgid).
pub(crate) async fn change_remembered(
    app: &App,
    change: impl FnOnce(&mut nabtags::Remembered, &mut nabtags::Names) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    let _changing = app.remembered_tags.lock().await;
    let mut tags = remembered(app).await.ok_or(UNREADABLE)?;
    let readable = names(app).await;
    let names_before = readable.clone().unwrap_or_default();
    let mut names = names_before.clone();
    change(&mut tags, &mut names)?;
    // Never a file that nabd-rs would refuse whole.
    let text = tags.to_file().ok_or(TOO_LARGE)?;
    if let Err(error) = write_whole(app.settings.data_dir.join(nabtags::FILE), text).await {
        tracing::warn!(%error, "remembered tags not written");
        return Err(NOT_WRITTEN);
    }
    names.names.retain(|uid, _| tags.tags.contains_key(uid));
    if names == names_before {
        return Ok(());
    }
    if readable.is_none() {
        return Err(NAME_NOT_WRITTEN);
    }
    let path = app.settings.data_dir.join(nabtags::NAMES_FILE);
    set_aside_if_invalid(&path).await;
    let written = match names.to_file() {
        Some(text) => write_whole(path, text)
            .await
            .map_err(|error| error.to_string()),
        None => Err("not serialized".to_owned()),
    };
    written.map_err(|error| {
        tracing::warn!(%error, "names of the tags not written");
        NAME_NOT_WRITTEN
    })
}

/// What became of a change of the remembered tags, as the page reads it
/// (`status`, `message`).
async fn changed_response(app: &App, changed: Result<(), &'static str>) -> Response {
    let body = match changed {
        Ok(()) => json!({"status": "ok"}),
        Err(msgid) => json!({"status": "error", "message": page_lang(app).await.t(msgid)}),
    };
    axum::Json(body).into_response()
}

/// Whether the tag `uid` may be remembered now (the file readable, room
/// for it), asked before what it will play is added (pages/offers.rs): a
/// refusal then adds nothing. Err: why not (msgid).
pub(crate) async fn can_remember(app: &App, uid: &str) -> Result<(), &'static str> {
    let tags = remembered(app).await.ok_or(UNREADABLE)?;
    if !tags.tags.contains_key(uid) && tags.tags.len() >= nabtags::MAX_TAGS {
        return Err(TAGS_FULL);
    }
    Ok(())
}

/// Remembers the tag `uid` as `tag`, with `name` if given (MAX_TAGS at
/// most): the form of the page, and a tag of the family (pages/offers.rs).
pub(crate) async fn remember_tag(
    app: &App,
    uid: String,
    tag: nabtags::Tag,
    name: Option<String>,
) -> Result<(), &'static str> {
    change_remembered(app, move |tags, names| {
        if !tags.tags.contains_key(&uid) && tags.tags.len() >= nabtags::MAX_TAGS {
            return Err(TAGS_FULL);
        }
        if let Some(name) = &name {
            names.set(&uid, name);
        }
        tags.tags.insert(uid, tag);
        Ok(())
    })
    .await
}

/// POST `uid`, `picture`, `app` (a name, or 255: none), `data`, `name`
/// (optional: absent, the name kept; empty, the name removed): the rabbit
/// remembers the tag (pynab #419).
pub async fn remember(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let field = |name: &str| form.get(name).map(String::as_str);
    let (Some(uid), Some(picture), Some(application)) =
        (field("uid"), field("picture"), field("app"))
    else {
        return missing_arguments(&app).await;
    };
    if !nabtags::valid_uid(uid) {
        return json_error(StatusCode::BAD_REQUEST, "uid: missing or invalid");
    }
    let Ok(picture) = picture.trim().parse::<u8>() else {
        return json_error(StatusCode::BAD_REQUEST, "picture: 0 to 255");
    };
    let application = if application == "255" {
        nabtags::NO_APP
    } else {
        application
    };
    if !nabtags::known_app(application) {
        return json_error(StatusCode::BAD_REQUEST, "app: unknown");
    }
    let data = field("data").unwrap_or_default();
    if !nabtags::valid_data(data) {
        return json_error(StatusCode::BAD_REQUEST, "data: too long or not printable");
    }
    let name = match field("name").map(nabtags::tidy_name) {
        None => None,
        Some(Some(name)) => Some(name.to_owned()),
        Some(None) => {
            return json_error(StatusCode::BAD_REQUEST, "name: too long or not printable");
        }
    };
    let tag = nabtags::Tag {
        app: application.to_owned(),
        picture,
        data: data.to_owned(),
    };
    let changed = remember_tag(&app, uid.to_owned(), tag, name).await;
    changed_response(&app, changed).await
}

/// POST `uid`: the rabbit forgets the tag (nothing to do if it was not
/// remembered).
pub async fn forget(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let Some(uid) = form
        .get("uid")
        .filter(|uid| nabtags::valid_uid(uid))
        .cloned()
    else {
        return json_error(StatusCode::BAD_REQUEST, "uid: missing or invalid");
    };
    let changed = change_remembered(&app, move |tags, _| {
        tags.tags.remove(&uid);
        Ok(())
    })
    .await;
    changed_response(&app, changed).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_json, body_text};
    use crate::nabd::tests::{fake_nabd, scripted_nabd};
    use axum::body::Body;

    #[tokio::test]
    async fn read_and_write() -> anyhow::Result<()> {
        let (address, _packets) = scripted_nabd("idle", |packet| match packet["type"].as_str() {
            Some("mode") => vec![json!({"type": "response", "request_id": "mode", "status": "ok"})],
            Some("command") => vec![json!({"type": "rfid_event", "event": "detected", "uid": "d0:02", "support": "empty"})],
            Some("rfid_write") => vec![json!({"type": "response", "request_id": "rfid_write", "status": "error", "message": "MalformedPacket"})],
            _ => Vec::new(),
        })
        .await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        let read = test.request("POST", "/rfid/read")?.body(Body::empty())?;
        let answer = body_json(test.send(read).await?).await?;
        assert_eq!(answer["status"], "ok");
        assert_eq!(answer["event"]["uid"], "d0:02");

        let form = |body: &'static str| -> anyhow::Result<axum::extract::Request> {
            Ok(test
                .request("POST", "/rfid/write")?
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(body))?)
        };
        let answer = body_json(
            test.send(form(
                "tech=st25tb&uid=d0%3A02&picture=007&app=nabclockd&data=%01",
            )?)
            .await?,
        )
        .await?;
        assert_eq!(
            answer,
            json!({"status": "error", "message": "MalformedPacket",
                   "rfid": {"tech": "st25tb", "uid": "d0:02", "picture": "007", "app": "nabclockd", "data": "\u{1}"}})
        );
        let missing = test.send(form("tech=st25tb&uid=1")?).await?;
        assert_eq!(missing.status(), StatusCode::BAD_REQUEST);
        // No database: the default language of the rabbit, French.
        assert_eq!(body_json(missing).await?["message"], "Arguments manquants.");
        let not_number = test.send(form("tech=a&uid=1&picture=x&app=255")?).await?;
        assert_eq!(body_json(not_number).await?["message"], "picture: a number");

        let (asleep, _packets) = fake_nabd("asleep", None).await?;
        let busy = TestApp::new(|settings| settings.nabd = asleep)?;
        let read = busy.request("POST", "/rfid/read")?.body(Body::empty())?;
        assert_eq!(
            body_json(busy.send(read).await?).await?,
            json!({
                "status": "error", "class": "StateError", "state": "asleep",
                "message": "Le lapin dort : réveillez-le, puis réessayez.",
            })
        );
        Ok(())
    }

    /// The page, without library: the reader detected, the applications to
    /// choose (each with the address of its rows), the card to shut the
    /// rabbit down, in French; no reader: said, the button disabled.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn page_of_the_tags() -> anyhow::Result<()> {
        let gestalt = |rfid: bool| json!({"type": "response", "status": "ok", "state": "idle", "hardware": {"rfid": rfid}});
        let (address, _packets) = fake_nabd("idle", Some(gestalt(true))).await?;
        let test = TestApp::with_database(|settings| settings.nabd = address).await?;
        let page = body_text(test.get("/rfid/").await?).await?;
        assert!(page.contains("<title>Tags NFC · nabz</title>"), "{page}");
        assert!(page.contains("<button type=\"button\" class=\"btn primary\" data-tag-read data-label-again=\"Lire un autre tag\">Lire un tag</button>"), "{page}");
        assert!(
            page.contains("<option value=\"nabradio\" data-url=\"/nabradio/rfid-data\">"),
            "{page}"
        );
        assert!(
            page.contains("<option value=\"nabshutdown\" data-url=\"/nabshutdown/rfid-data\">"),
            "{page}"
        );
        assert!(
            page.contains("<option value=\"255\" data-url=\"\">"),
            "{page}"
        );
        assert!(page.contains("Éteindre le lapin avec un tag"), "{page}");
        // The application of the list, not a webhook to type.
        assert!(
            page.contains("l'application <b>Éteindre le lapin</b>"),
            "{page}"
        );
        assert!(!page.contains("/nabz/shutdown"), "{page}");
        for old in [
            "jquery",
            "bootstrap",
            "popper",
            "nabz-outils",
            "data-dismiss",
        ] {
            assert!(!page.to_lowercase().contains(old), "{old}: {page}");
        }
        // The theme before the first paint, and nabz.js: no script of its own.
        assert_eq!(page.matches("<script").count(), 2, "{page}");

        let (address, _packets) = fake_nabd("idle", Some(gestalt(false))).await?;
        let test = TestApp::with_database(|settings| settings.nabd = address).await?;
        let page = body_text(test.get("/rfid/").await?).await?;
        assert!(
            page.contains("data-label-again=\"Lire un autre tag\" disabled>"),
            "{page}"
        );
        assert!(!page.contains("data-help=\"read\""), "{page}");
        Ok(())
    }

    fn remembered(tags: &[(&str, &str, u8, &str)]) -> nabtags::Remembered {
        nabtags::Remembered {
            tags: tags
                .iter()
                .map(|(uid, app, picture, data)| {
                    let tag = nabtags::Tag {
                        app: (*app).to_owned(),
                        picture: *picture,
                        data: (*data).to_owned(),
                    };
                    ((*uid).to_owned(), tag)
                })
                .collect(),
        }
    }

    /// Only the tags of nabshutdown, their action (a damaged mode: shut
    /// down), their picture if it is one of the list.
    #[test]
    fn tags_that_shut_down() {
        let mut names = nabtags::Names::default();
        names.set("d0:02", "tiroir");
        // A name without its tag: not shown.
        names.set("f0:01", "perdu");
        assert_eq!(shutdown_tags(&nabtags::Remembered::default(), &names), []);
        let tags = remembered(&[
            ("d0:02", "nabshutdown", 3, "reboot"),
            ("d0:03", "nabshutdown", 255, ""),
            ("d0:04", "nabshutdown", 200, "Reboot"),
            ("e0:01", "nabradio", 3, ""),
        ]);
        assert_eq!(
            shutdown_tags(&tags, &names),
            [
                ShutdownTag {
                    uid: "d0:02".to_owned(),
                    name: "tiroir".to_owned(),
                    picture: Some((3, "Red heart")),
                    action: "Reboot",
                },
                ShutdownTag {
                    uid: "d0:03".to_owned(),
                    name: String::new(),
                    picture: None,
                    action: "Shut down",
                },
                ShutdownTag {
                    uid: "d0:04".to_owned(),
                    name: String::new(),
                    picture: None,
                    action: "Shut down",
                },
            ]
        );
    }

    /// The list of the page holds every picture once, the unknown one
    /// included, each with its thumbnail.
    #[test]
    fn pictures_of_the_list() {
        let options = picture_options();
        let numbers: Vec<u8> = options.iter().flatten().map(|(n, _)| *n).collect();
        let mut unique = numbers.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), numbers.len());
        assert_eq!(numbers.len(), 31);
        assert_eq!(options.iter().filter(|option| option.is_none()).count(), 4);
        assert_eq!(picture(UNKNOWN_PICTURE), None);
        assert_eq!(picture(0), None);
        assert_eq!(picture(26), Some((26, "Nanoztag black")));
        let thumbnails =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("static/nabweb/ztamps");
        for number in numbers {
            assert!(
                thumbnails.join(format!("{number}.jpg")).is_file(),
                "{number}"
            );
        }
    }

    /// The section to shut the rabbit down: how to make a tag without one;
    /// with one or two, each with its picture (if known), its action and
    /// its uid, in French.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn page_shows_the_tags_that_shut_down() -> anyhow::Result<()> {
        let gestalt = json!({"type": "response", "status": "ok", "state": "idle", "hardware": {"rfid": true}});
        let (address, _packets) = fake_nabd("idle", Some(gestalt)).await?;
        let test = TestApp::with_database(|settings| settings.nabd = address).await?;
        let file = test.directory.path().join(nabtags::FILE);
        std::fs::create_dir_all(file.parent().ok_or_else(|| anyhow::anyhow!("folder"))?)?;
        let section = |page: &str| -> String {
            page.split("id=\"shutdown-tag\"")
                .nth(1)
                .unwrap_or_default()
                .to_owned()
        };
        let how_to = "configurez un tag avec l'application <b>Éteindre le lapin</b>";
        // None: how to make one.
        let none = section(&body_text(test.get("/rfid/").await?).await?);
        assert!(none.contains(how_to), "{none}");
        assert!(!none.contains("data-shutdown-tags"), "{none}");
        let write = |tags: &[(&str, &str, u8, &str)]| -> anyhow::Result<()> {
            let text = remembered(tags)
                .to_file()
                .ok_or_else(|| anyhow::anyhow!("file"))?;
            Ok(std::fs::write(&file, text)?)
        };
        // One, to shut down, with a picture.
        write(&[
            ("d0:02", "nabshutdown", 3, ""),
            ("e0:01", "nabradio", 4, ""),
        ])?;
        let one = section(&body_text(test.get("/rfid/").await?).await?);
        assert!(!one.contains(how_to), "{one}");
        assert!(
            one.contains("Tags retenus qui éteignent ou redémarrent le lapin :"),
            "{one}"
        );
        assert!(one.contains("src=\"/static/nabweb/ztamps/3.jpg\""), "{one}");
        assert!(one.contains("<strong>Éteindre</strong>"), "{one}");
        assert!(one.contains("Cœur rouge"), "{one}");
        assert!(one.contains("Identifiant d0:02"), "{one}");
        assert!(!one.contains("e0:01") && !one.contains("4.jpg"), "{one}");
        // Two: one more that reboots, without a picture.
        write(&[
            ("d0:02", "nabshutdown", 3, ""),
            ("d0:05", "nabshutdown", 255, "reboot"),
        ])?;
        let two = section(&body_text(test.get("/rfid/").await?).await?);
        assert!(!two.contains("data-tag-name"), "no name: {two}");
        assert_eq!(two.matches("<li>").count(), 2, "{two}");
        assert!(two.contains("<strong>Redémarrer</strong>"), "{two}");
        assert!(two.contains("Identifiant d0:05"), "{two}");
        assert_eq!(two.matches("ztamps/").count(), 1, "{two}");
        assert!(!two.contains("255.jpg"), "{two}");
        // A name, first, escaped.
        write(&[("d0:02", "nabshutdown", 3, "")])?;
        let mut names = nabtags::Names::default();
        names.set("d0:02", "<b>Zoé</b> & le tiroir");
        std::fs::write(
            test.directory.path().join(nabtags::NAMES_FILE),
            names.to_file().ok_or_else(|| anyhow::anyhow!("file"))?,
        )?;
        let page = body_text(test.get("/rfid/").await?).await?;
        assert!(page.contains("maxlength=\"60\""), "{page}");
        let one = section(&page);
        assert!(
            one.contains(
                "<strong data-tag-name><bdi>&#60;b&#62;Zoé&#60;/b&#62; &#38; le tiroir</bdi></strong>"
            ),
            "{one}"
        );
        assert!(!one.contains("<b>Zoé"), "{one}");
        let (name, uid) = (one.find("data-tag-name"), one.find("Identifiant d0:02"));
        assert!(name < uid && name.is_some(), "{one}");
        Ok(())
    }

    /// A tag read comes with its name (from the file of nabweb-rs, never
    /// from nabd-rs); without the file, or with an invalid one, without.
    #[tokio::test]
    async fn read_gives_the_name() -> anyhow::Result<()> {
        let (address, _packets) = scripted_nabd("idle", |packet| match packet["type"].as_str() {
            Some("mode") => vec![json!({"type": "response", "request_id": "mode", "status": "ok"})],
            Some("command") => vec![json!({"type": "rfid_event", "event": "detected", "uid": "d0:02", "support": "locked", "remembered": true})],
            _ => Vec::new(),
        })
        .await?;
        let test = TestApp::new(|settings| settings.nabd = address)?;
        let read = || -> anyhow::Result<axum::extract::Request> {
            Ok(test.request("POST", "/rfid/read")?.body(Body::empty())?)
        };
        let answer = body_json(test.send(read()?).await?).await?;
        assert_eq!(answer["event"].get("name"), None, "no file: no name");
        let file = test.directory.path().join(nabtags::NAMES_FILE);
        std::fs::create_dir_all(file.parent().ok_or_else(|| anyhow::anyhow!("folder"))?)?;
        std::fs::write(&file, r#"{"names": {"d0:02": "<carte> & \"bleue\""}}"#)?;
        let answer = body_json(test.send(read()?).await?).await?;
        assert_eq!(answer["event"]["name"], "<carte> & \"bleue\"");
        assert_eq!(answer["event"]["uid"], "d0:02");
        std::fs::write(&file, "{")?;
        let answer = body_json(test.send(read()?).await?).await?;
        assert_eq!(answer["status"], "ok");
        assert_eq!(answer["event"].get("name"), None, "invalid file: no name");
        Ok(())
    }

    /// pynab #419: the rabbit remembers a tag it cannot write, then forgets
    /// it; the file is what nabd-rs reads (crate nabtags).
    #[tokio::test]
    async fn remembered_tags() -> anyhow::Result<()> {
        let test = TestApp::new(|_| {})?;
        let file = test.directory.path().join(nabtags::FILE);
        std::fs::create_dir_all(file.parent().ok_or_else(|| anyhow::anyhow!("folder"))?)?;
        let post = |uri: &str, body: &str| -> anyhow::Result<axum::extract::Request> {
            Ok(test
                .request("POST", uri)?
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(body.to_owned()))?)
        };
        let remember = |body: &str| post("/rfid/remember", body);
        let answer = test
            .send(remember(
                "uid=d0%3A02&picture=7&app=nabshutdown&data=reboot&name=+porte-cl%C3%A9s+bleu%2C+tiroir+de+l%27entr%C3%A9e+",
            )?)
            .await?;
        assert_eq!(body_json(answer).await?, json!({"status": "ok"}));
        let answer = test
            .send(remember("uid=e0%3A04&picture=3&app=255&data=")?)
            .await?;
        assert_eq!(body_json(answer).await?, json!({"status": "ok"}));
        let read = || -> anyhow::Result<nabtags::Remembered> {
            nabtags::Remembered::parse(&std::fs::read_to_string(&file)?)
                .ok_or_else(|| anyhow::anyhow!("invalid file"))
        };
        let names_file = test.directory.path().join(nabtags::NAMES_FILE);
        let read_names = || -> anyhow::Result<nabtags::Names> {
            nabtags::Names::parse(&std::fs::read_to_string(&names_file)?)
                .ok_or_else(|| anyhow::anyhow!("invalid file"))
        };
        let tags = read()?;
        assert_eq!(
            tags.of("d0:02"),
            Some(&nabtags::Tag {
                app: "nabshutdown".to_owned(),
                picture: 7,
                data: "reboot".to_owned(),
            })
        );
        assert_eq!(tags.of("e0:04").map(|tag| tag.app.as_str()), Some("none"));
        // The name in its own file, trimmed; no name: none kept.
        assert_eq!(
            read_names()?.names,
            [(
                "d0:02".to_owned(),
                "porte-clés bleu, tiroir de l'entrée".to_owned()
            )]
            .into()
        );
        // The file of the tags keeps the format of 1.5: no name in it.
        assert!(!std::fs::read_to_string(&file)?.contains("porte"));
        // A name too long is refused, one of MAX_NAME characters kept.
        let long = "%C3%A9".repeat(nabtags::MAX_NAME + 1);
        let response = test
            .send(remember(&format!(
                "uid=e0%3A06&picture=3&app=255&name={long}"
            ))?)
            .await?;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let longest = "%C3%A9".repeat(nabtags::MAX_NAME);
        let answer = test
            .send(remember(&format!(
                "uid=e0%3A06&picture=3&app=255&name={longest}"
            ))?)
            .await?;
        assert_eq!(body_json(answer).await?, json!({"status": "ok"}));
        assert_eq!(
            read_names()?.of("e0:06").map(|name| name.chars().count()),
            Some(nabtags::MAX_NAME)
        );
        // Remembered again without the field: the name stays; empty: it goes.
        let answer = test
            .send(remember("uid=e0%3A06&picture=4&app=255")?)
            .await?;
        assert_eq!(body_json(answer).await?, json!({"status": "ok"}));
        assert!(read_names()?.of("e0:06").is_some());
        assert_eq!(read()?.of("e0:06").map(|tag| tag.picture), Some(4));
        let answer = test
            .send(remember("uid=e0%3A06&picture=3&app=255&name=+")?)
            .await?;
        assert_eq!(body_json(answer).await?, json!({"status": "ok"}));
        assert_eq!(read_names()?.of("e0:06"), None);
        for refused in [
            "picture=7&app=nabradio",
            "uid=D0%3A02&picture=7&app=nabradio",
            "uid=d0%3A02&picture=256&app=nabradio",
            "uid=d0%3A02&picture=7&app=..%2Fx",
            "uid=d0%3A02&picture=7&app=nabinconnu",
            "uid=d0%3A02&picture=7&app=nabradio&data=a%0Ab",
            "uid=d0%3A02&picture=7&app=nabradio&name=a%0Ab",
            "uid=d0%3A02&picture=7&app=nabradio&name=a%E2%80%AEb",
        ] {
            let response = test.send(remember(refused)?).await?;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{refused}");
        }
        let answer = test.send(post("/rfid/forget", "uid=d0%3A02")?).await?;
        assert_eq!(body_json(answer).await?, json!({"status": "ok"}));
        assert_eq!(read()?.of("d0:02"), None);
        assert!(read()?.of("e0:04").is_some());
        // Forgotten: its name too.
        assert_eq!(read_names()?, nabtags::Names::default());
        // A file that nabd-rs would refuse whole is never written.
        let big = nabtags::Remembered {
            tags: (0..100)
                .map(|n| {
                    let tag = nabtags::Tag {
                        app: "nabairqualityd".to_owned(),
                        picture: 255,
                        data: "\"".repeat(nabtags::MAX_DATA),
                    };
                    (format!("{n:064x}"), tag)
                })
                .collect(),
        };
        std::fs::write(&file, serde_json::to_string(&big)?)?;
        let answer = body_json(
            test.send(remember("uid=e0%3A05&picture=3&app=255&data=")?)
                .await?,
        )
        .await?;
        assert_eq!(answer["status"], "error");
        assert!(
            answer["message"]
                .as_str()
                .is_some_and(|m| m.contains("trop")),
            "{answer}"
        );
        assert!(TAGS_FULL.contains(&nabtags::MAX_TAGS.to_string()));
        // An invalid file is not overwritten.
        std::fs::write(&file, "{")?;
        let answer = body_json(test.send(post("/rfid/forget", "uid=e0%3A04")?).await?).await?;
        assert_eq!(answer["status"], "error");
        assert_eq!(std::fs::read_to_string(&file)?, "{");
        Ok(())
    }

    /// The file of the names invalid: the page still answers, the tag is
    /// remembered, the invalid file set aside (in place of an older one) and
    /// the file written again; unwritable: the tag is remembered all the
    /// same, the page says the name was not kept.
    #[tokio::test]
    async fn names_file_damaged() -> anyhow::Result<()> {
        let test = TestApp::new(|_| {})?;
        let file = test.directory.path().join(nabtags::FILE);
        let names_file = test.directory.path().join(nabtags::NAMES_FILE);
        std::fs::create_dir_all(file.parent().ok_or_else(|| anyhow::anyhow!("folder"))?)?;
        let aside = names_file.with_extension("json.invalide");
        std::fs::write(&aside, "ancien")?;
        std::fs::write(&names_file, "{")?;
        let remember = |body: &str| -> anyhow::Result<axum::extract::Request> {
            Ok(test
                .request("POST", "/rfid/remember")?
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(body.to_owned()))?)
        };
        let answer = test
            .send(remember(
                "uid=d0%3A02&picture=3&app=nabshutdown&name=tiroir",
            )?)
            .await?;
        assert_eq!(body_json(answer).await?, json!({"status": "ok"}));
        let names = nabtags::Names::parse(&std::fs::read_to_string(&names_file)?);
        assert_eq!(
            names.as_ref().and_then(|names| names.of("d0:02")),
            Some("tiroir")
        );
        assert_eq!(std::fs::read_to_string(&aside)?, "{");
        // A change that leaves the names as they are does not touch the file.
        std::fs::write(&names_file, "[")?;
        let answer = test
            .send(remember("uid=d0%3A04&picture=4&app=nabshutdown")?)
            .await?;
        assert_eq!(body_json(answer).await?, json!({"status": "ok"}));
        assert_eq!(std::fs::read_to_string(&names_file)?, "[");
        // A folder in its place: unreadable and unwritable.
        std::fs::remove_file(&names_file)?;
        std::fs::create_dir(&names_file)?;
        let answer = body_json(
            test.send(remember(
                "uid=d0%3A03&picture=3&app=nabshutdown&name=entr%C3%A9e",
            )?)
            .await?,
        )
        .await?;
        assert_eq!(answer["status"], "error");
        assert_eq!(
            answer["message"],
            "Le tag est retenu, mais son nom n'a pas pu être enregistré."
        );
        let tags = nabtags::Remembered::parse(&std::fs::read_to_string(&file)?);
        assert!(tags.is_some_and(|tags| tags.of("d0:03").is_some()));
        assert!(names_file.is_dir(), "left as it is");
        Ok(())
    }

    /// The file of the names unreadable (not invalid): never overwritten
    /// nor set aside; the tag is remembered, the page says the name was not
    /// saved. Without root only (root reads a file of mode 000).
    #[tokio::test]
    async fn names_file_unreadable_is_left_alone() -> anyhow::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let test = TestApp::new(|_| {})?;
        let file = test.directory.path().join(nabtags::FILE);
        let names_file = test.directory.path().join(nabtags::NAMES_FILE);
        std::fs::create_dir_all(file.parent().ok_or_else(|| anyhow::anyhow!("folder"))?)?;
        std::fs::write(&names_file, r#"{"names": {"d0:02": "tiroir"}}"#)?;
        std::fs::set_permissions(&names_file, std::fs::Permissions::from_mode(0o000))?;
        if std::fs::read(&names_file).is_ok() {
            return Ok(()); // root
        }
        let answer = body_json(
            test.send(
                test.request("POST", "/rfid/remember")?
                    .header("content-type", "application/x-www-form-urlencoded")
                    .body(Body::from(
                        "uid=d0%3A03&picture=3&app=nabshutdown&name=cave",
                    ))?,
            )
            .await?,
        )
        .await?;
        assert_eq!(answer["status"], "error", "{answer}");
        let tags = nabtags::Remembered::parse(&std::fs::read_to_string(&file)?);
        assert!(tags.is_some_and(|tags| tags.of("d0:03").is_some()));
        std::fs::set_permissions(&names_file, std::fs::Permissions::from_mode(0o644))?;
        assert_eq!(
            std::fs::read_to_string(&names_file)?,
            r#"{"names": {"d0:02": "tiroir"}}"#
        );
        assert!(!names_file.with_extension("json.invalide").exists());
        Ok(())
    }
}
