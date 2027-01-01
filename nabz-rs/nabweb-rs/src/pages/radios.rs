//! The Radio card (new in 1.10.1, nabz #5): the radios of the rabbit, a
//! list of their own (table nabradio_station, migration 0012_radios),
//! played from the card, Telegram (/radio), the voice command « radio »
//! (the first of the list) or an NFC tag. A radio tag keeps the address of
//! its radio under its UID in nabradio_config.json_data_base, as before
//! (pages/tags.rs): removing a radio empties its address from its tags, in
//! the same statement; renaming one (1.15) keeps them. An address is added
//! only if it answers with a sound ([`playable`], 1.15). The favourites
//! (1.16, migration 0020) come first in the list, hence first for the
//! voice, /radio and the tags. [`add`] is the one way into the list: the
//! card, the page Find a radio (pages/radio_directory.rs), the family.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::http::StatusCode;
use axum::response::Response;
use nabtags::{MAX_URL, valid_url};
use nabweb_settings::address::{is_house_host, is_rabbit_host};
pub use nabweb_settings::radios::MAX_NAME;
use nabweb_settings::radios::valid_name;
use serde_json::{Value, json};
use tokio_postgres::Client;

use crate::app::{
    App, AppError, Sound, form_id, html, json_error, page_lang, play_now, refused_asleep,
};
use crate::auth::Session;
use crate::fetch::{FetchError, Fetcher};
use crate::i18n::{Lang, interpolate};
use crate::pages::tags::TAGS_OBJECT;

/// Most radios (a list to choose from, on a phone too).
pub const MAX_RADIOS: usize = 30;
/// A radio not started within this delay is dropped (as for a radio tag).
const PLAY_EXPIRATION: Duration = Duration::from_secs(60);

/// A radio of the list.
pub struct Radio {
    pub id: i32,
    pub name: String,
    pub url: String,
    /// Marked with the star of the card: first in the list.
    pub favorite: bool,
}

impl Radio {
    /// The fields of the form to rename it (JSON, nabz.js: data-fill).
    fn fill(&self) -> String {
        json!({"id": self.id, "name": self.name}).to_string()
    }
}

/// The radios: the favourites first, then in the order they were added
/// (the order of nabz too: src/actions.rs, radios).
pub async fn radios(db: &Client) -> Result<Vec<Radio>, AppError> {
    let rows = db
        .query(
            "SELECT id, name, url, favorite FROM nabradio_station ORDER BY favorite DESC, id",
            &[],
        )
        .await?;
    let mut radios = Vec::with_capacity(rows.len());
    for row in rows {
        radios.push(Radio {
            id: row.try_get(0)?,
            name: row.try_get(1)?,
            url: row.try_get(2)?,
            favorite: row.try_get(3)?,
        });
    }
    Ok(radios)
}

/// What was typed in a refused form, given back to its fields: an
/// address pasted on a phone is not lost; a radio being renamed stays so
/// (`id`).
#[derive(Debug, Default, PartialEq, Eq)]
struct Typed {
    id: String,
    name: String,
    url: String,
}

impl Typed {
    fn renaming(&self) -> bool {
        !self.id.is_empty()
    }
}

/// A field of the form, said wrong (`aria-invalid`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Name,
    Url,
}

#[derive(Template)]
#[template(path = "nabradio/settings.html")]
struct Card {
    lang: Lang,
    csrf_token: String,
    /// The refusal, and the field it is about.
    error: Option<(String, Option<Field>)>,
    typed: Typed,
    radios: Vec<Radio>,
    full: bool,
    max_name: usize,
    max_url: usize,
}

impl Card {
    fn message(&self) -> Option<&str> {
        self.error.as_ref().map(|(message, _)| message.as_str())
    }

    fn invalid(&self, field: Field) -> bool {
        self.error
            .as_ref()
            .is_some_and(|(_, wrong)| *wrong == Some(field))
    }
}

async fn render(
    app: &App,
    session: &Session,
    error: Option<(String, Option<Field>)>,
    typed: Typed,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let card = app.card(session).await?;
    let radios = radios(&db).await?;
    html(
        &Card {
            full: radios.len() >= MAX_RADIOS,
            lang: card.lang,
            csrf_token: card.csrf_token,
            error,
            typed,
            radios,
            max_name: MAX_NAME,
            max_url: MAX_URL,
        },
        &card.locale,
    )
}

pub async fn settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    render(&app, &session, None, Typed::default()).await
}

/// Whether a stream of this type of content (`Content-Type`) may be a
/// radio the rabbit plays: audio (but a playlist), Ogg, or bytes without
/// a type; and a stream that does not say its type (the rabbit judges it
/// by its content). Not a web page, a playlist (.m3u, .pls, HLS), an
/// image, a video…
fn playable(content_type: Option<&str>) -> bool {
    let Some(content_type) = content_type else {
        return true;
    };
    let essence = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let playlist = essence.contains("mpegurl")
        || essence.contains("scpls")
        || matches!(essence.as_str(), "audio/x-ms-wax" | "application/pls+xml");
    !playlist
        && (essence.starts_with("audio/")
            || matches!(
                essence.as_str(),
                "application/ogg" | "application/octet-stream"
            ))
}

/// Where a radio added comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Typed by the owner in the card: the local network allowed if its
    /// address says the house (`is_house_host`: an IP address of the local
    /// network, a name such as `nas.local`; the rule nabd-rs applies when
    /// it plays the radio), its name refused if taken.
    Typed,
    /// From elsewhere (the page Find a radio, a rabbit of the family):
    /// tried by the Internet only, at each name resolved and each
    /// redirection; an address already in the list said so
    /// ([`Refusal::Listed`]), a name taken numbered (« FIP 2 »).
    Elsewhere,
}

/// Whether the rabbit can play the radio at `url` (a valid address):
/// the type of content it answers ([`playable`]), the headers only.
async fn check_stream(url: &str, origin: Origin) -> Result<(), Refusal> {
    let url = reqwest::Url::parse(url).map_err(|_| Refusal::Url)?;
    let typed = origin == Origin::Typed;
    let house = is_house_host(url.host_str().unwrap_or_default());
    let fetcher = Fetcher::radio(typed && house);
    // The radios of the tests are served on 127.0.0.1.
    #[cfg(test)]
    let fetcher = fetcher.with_loopback();
    match fetcher.content_type(&url).await {
        Ok(content_type) if playable(content_type.as_deref()) => Ok(()),
        Ok(content_type) => {
            tracing::info!(?content_type, "radio refused: not a sound");
            Err(Refusal::NotASound)
        }
        // Typed under a name of the Internet that leads to the house (not
        // the rabbit itself, refused whatever is typed): its IP address or
        // its local name would be accepted.
        Err(FetchError::Private(host)) if typed && !house && !is_rabbit_host(&host) => {
            tracing::info!(%host, "radio refused: a name of the Internet leading home");
            Err(Refusal::LeadsHome)
        }
        Err(error) => {
            tracing::info!(%error, "radio refused: unreachable");
            Err(Refusal::Unreachable)
        }
    }
}

/// The first of `name`, « `name` 2 », « `name` 3 »… that no radio of the
/// list has (`taken`), cut so as to stay within MAX_NAME characters.
fn free_name(name: &str, taken: &[String]) -> String {
    let free = |candidate: &String| !taken.contains(candidate);
    if free(&name.to_owned()) {
        return name.to_owned();
    }
    // MAX_RADIOS + 1 numbers: one of them is free.
    (2..=MAX_RADIOS + 2)
        .map(|number| {
            let suffix = format!(" {number}");
            let kept: String = name
                .chars()
                .take(MAX_NAME - suffix.chars().count())
                .collect();
            format!("{}{suffix}", kept.trim_end())
        })
        .find(free)
        .unwrap_or_else(|| name.to_owned())
}

/// Adds the radio `name` at `url` to the list, the one way to do so: the
/// name and the address checked, the list not full, the address not
/// already in it, the stream tried (the local network allowed only for a
/// radio [`Origin::Typed`] whose address says the house), then written, the
/// count in the same statement.
/// The radio added, with the name it was given (numbered for a radio from
/// [`Origin::Elsewhere`] whose name is taken); or why it was not.
pub async fn add(
    db: &Client,
    name: &str,
    url: &str,
    origin: Origin,
) -> Result<Result<Radio, Refusal>, AppError> {
    if !valid_name(name) {
        return Ok(Err(Refusal::Name));
    }
    if !valid_url(url) {
        return Ok(Err(Refusal::Url));
    }
    // Said at once, before the try of the address (up to RADIO_TIMEOUT);
    // the insertion below still refuses a race.
    let name = match room_for(db, name, url, origin).await? {
        Ok(name) => name,
        Err(refusal) => return Ok(Err(refusal)),
    };
    if let Err(refusal) = check_stream(url, origin).await {
        return Ok(Err(refusal));
    }
    // The count and the insertion in one statement. Two radios added at
    // the same instant may still both pass MAX_RADIOS (each sees the count
    // without the other): one radio more, harmless.
    let added = db
        .query_opt(
            &format!(
                "INSERT INTO nabradio_station (name, url) SELECT $1, $2 \
                 WHERE (SELECT count(*) FROM nabradio_station) < {MAX_RADIOS} \
                 ON CONFLICT DO NOTHING RETURNING id"
            ),
            &[&name, &url],
        )
        .await?;
    match added {
        Some(row) => Ok(Ok(Radio {
            id: row.try_get(0)?,
            name,
            url: url.to_owned(),
            favorite: false,
        })),
        None => Ok(Err(room_for(db, &name, url, origin)
            .await?
            .err()
            .unwrap_or(Refusal::Taken))),
    }
}

/// Whether the list has room for this radio: not full, its address not in
/// it, and its name either free or (from elsewhere) numbered: the name it
/// will have.
async fn room_for(
    db: &Client,
    name: &str,
    url: &str,
    origin: Origin,
) -> Result<Result<String, Refusal>, AppError> {
    let list = radios(db).await?;
    let names: Vec<String> = list.iter().map(|radio| radio.name.clone()).collect();
    let listed = list.iter().any(|radio| radio.url == url);
    Ok(match origin {
        Origin::Elsewhere if listed => Err(Refusal::Listed),
        Origin::Typed if listed || names.iter().any(|taken| taken == name) => Err(Refusal::Taken),
        _ if list.len() >= MAX_RADIOS => Err(Refusal::Full),
        Origin::Typed => Ok(name.to_owned()),
        Origin::Elsewhere => Ok(free_name(name, &names)),
    })
}

/// Why the card refused an action, or [`add`] a radio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Name,
    Url,
    /// The address answers, but not with a sound ([`playable`]).
    NotASound,
    /// The address does not answer (or the rabbit itself).
    Unreachable,
    /// Typed under a name of the Internet that leads to the house
    /// (`is_house_host`, 1.19): its IP address or local name would do.
    LeadsHome,
    Full,
    Taken,
    /// From elsewhere: its address is already in the list.
    Listed,
    /// Renamed after being removed.
    Gone,
    InvalidValue,
    UnknownAction,
}

impl Refusal {
    /// The field it is about, if one (`renaming`: the name only is sent).
    fn field(self, renaming: bool) -> Option<Field> {
        match self {
            Refusal::Name => Some(Field::Name),
            Refusal::Taken if renaming => Some(Field::Name),
            Refusal::Url | Refusal::NotASound | Refusal::Unreachable | Refusal::LeadsHome => {
                Some(Field::Url)
            }
            _ => None,
        }
    }

    /// The refusal in words.
    pub fn message(self, lang: Lang) -> String {
        let counted = |msgid: &str, count: usize| {
            interpolate(lang.t(msgid), &[("count", count.to_string().as_str())])
        };
        match self {
            Refusal::Name => counted(
                "A radio name has 1 to %(count)s characters, on one line, without invisible characters.",
                MAX_NAME,
            ),
            Refusal::Url => counted(
                "A radio address starts with https:// (or http://), has no spaces and %(count)s characters at most.",
                MAX_URL,
            ),
            Refusal::NotASound => lang
                .t("This address does not give a sound the rabbit can play (perhaps a web page or a playlist): paste the address of the live radio, which often ends with .mp3 or .aac.")
                .to_owned(),
            Refusal::Unreachable => lang
                .t("The rabbit cannot reach this address: check it, or try again later.")
                .to_owned(),
            Refusal::LeadsHome => lang
                .t("This Internet name points to a device in the house, and the rabbit refuses it out of caution. If the radio does come from a device at home, type its address on the home network: its IP address, or its local name, for example http://nas.local:8000/radio.mp3.")
                .to_owned(),
            Refusal::Full => counted("%(count)s radios at most.", MAX_RADIOS),
            Refusal::Taken => lang
                .t("This name or address is already in the list.")
                .to_owned(),
            Refusal::Listed => lang.t("This radio is already in your radios.").to_owned(),
            Refusal::Gone => lang
                .t("This radio is no longer in the list: reload the page.")
                .to_owned(),
            Refusal::InvalidValue => lang.t("Invalid value").to_owned(),
            Refusal::UnknownAction => lang.t("Unknown action").to_owned(),
        }
    }

    /// The refusal in words, for a radio from elsewhere (the directory, the
    /// family): its address was not typed, so it cannot be checked.
    pub fn message_from_elsewhere(self, lang: Lang) -> String {
        match self {
            Refusal::Unreachable => lang
                .t("This radio does not answer right now: it may have stopped. Try another one.")
                .to_owned(),
            Refusal::NotASound => lang
                .t("This radio does not give a sound the rabbit can play. Try another one.")
                .to_owned(),
            Refusal::Full => interpolate(
                lang.t("Your radios are full (%(count)s): remove one in the Radio row of the Services page to add another."),
                &[("count", MAX_RADIOS.to_string().as_str())],
            ),
            other => other.message(lang),
        }
    }
}

/// What a failure of a radio ends with ([`curl_failure`]), unless its
/// address may be wrong.
const TRY_LATER: &str = "Try again later, or look for this radio with Find a radio.";
/// What a failure of a radio whose address may be wrong ends with
/// (`nabclient::curl::CurlFailure::address_suspect`).
const CHECK_ADDRESS: &str = "Check its address, or look for this radio with Find a radio.";

/// Why the rabbit could not play a radio, in words, from the exit code of
/// curl that nabd gives (`nabclient::curl::FIELD` in its answer: the
/// journal of nabd keeps the code), then what to do. The words of why are
/// those of `/radio` too (`nabclient::curl::radio_reason`), translated in
/// nabclient, not in the `.po`; what to do, here.
pub fn curl_failure(lang: Lang, code: i64) -> String {
    let reason = nabclient::curl::radio_reason(code, lang == Lang::French);
    let then = if nabclient::curl::CurlFailure::address_suspect(code) {
        CHECK_ADDRESS
    } else {
        TRY_LATER
    };
    format!("{reason} {}", lang.t(then))
}

/// Applies the action of the form.
async fn apply_action(
    app: &App,
    form: &HashMap<String, String>,
) -> Result<Result<(), Refusal>, AppError> {
    let field = |name: &str| form.get(name).map_or("", |value| value.trim());
    match field("action") {
        // Renamed: its tags keep it (they hold its address).
        "save" if !field("id").is_empty() => {
            let Ok(id) = field("id").parse::<i32>() else {
                return Ok(Err(Refusal::InvalidValue));
            };
            let name = field("name");
            if !valid_name(name) {
                return Ok(Err(Refusal::Name));
            }
            let db = app.db.client().await?;
            match db
                .execute(
                    "UPDATE nabradio_station SET name = $1 WHERE id = $2",
                    &[&name, &id],
                )
                .await
            {
                Ok(0) => return Ok(Err(Refusal::Gone)),
                Ok(_) => {}
                Err(error)
                    if error.code() == Some(&tokio_postgres::error::SqlState::UNIQUE_VIOLATION) =>
                {
                    return Ok(Err(Refusal::Taken));
                }
                Err(error) => return Err(error.into()),
            }
        }
        "save" => {
            let db = app.db.client().await?;
            if let Err(refusal) = add(&db, field("name"), field("url"), Origin::Typed).await? {
                return Ok(Err(refusal));
            }
        }
        // The star of a radio: first in the list, for the voice and /radio.
        action @ ("favorite" | "unfavorite") => {
            let Ok(id) = field("id").parse::<i32>() else {
                return Ok(Err(Refusal::InvalidValue));
            };
            let favorite = action == "favorite";
            let changed = app
                .db
                .client()
                .await?
                .execute(
                    "UPDATE nabradio_station SET favorite = $1 WHERE id = $2",
                    &[&favorite, &id],
                )
                .await?;
            if changed == 0 {
                return Ok(Err(Refusal::Gone));
            }
        }
        "remove" => {
            let Ok(id) = field("id").parse::<i32>() else {
                return Ok(Err(Refusal::InvalidValue));
            };
            // The radio and the addresses of its tags in one statement (the
            // radio tag form locks the radio it writes: pages/tags.rs,
            // radio_rfid_serialize); an id already gone removes nothing.
            app.db
                .client()
                .await?
                .execute(
                    &format!(
                        "WITH gone AS (DELETE FROM nabradio_station WHERE id = $1 RETURNING url), \
                         cleaned AS (UPDATE nabradio_config SET json_data_base = (\
                           SELECT COALESCE(jsonb_object_agg(tag.key, tag.value), '{{}}'::jsonb) \
                           FROM jsonb_each({TAGS_OBJECT}) tag \
                           WHERE NOT (jsonb_typeof(tag.value) = 'string' \
                             AND btrim(tag.value #>> '{{}}', E' \\t\\n\\r') = gone.url))::text \
                         FROM gone WHERE nabradio_config.id = 1) \
                         SELECT count(*) FROM gone"
                    ),
                    &[&id],
                )
                .await?;
        }
        _ => return Ok(Err(Refusal::UnknownAction)),
    }
    Ok(Ok(()))
}

pub async fn save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let lang = page_lang(&app).await;
    match apply_action(&app, &form).await? {
        Ok(()) => render(&app, &session, None, Typed::default()).await,
        Err(refusal) => {
            // What was typed stays, in an addition or a renaming.
            let field = |name: &str| form.get(name).cloned().unwrap_or_default();
            let typed = if form.get("action").map(String::as_str) == Some("save") {
                Typed {
                    id: field("id").trim().to_owned(),
                    name: field("name"),
                    url: field("url"),
                }
            } else {
                Typed::default()
            };
            let error = (refusal.message(lang), refusal.field(typed.renaming()));
            render(&app, &session, Some(error), typed).await
        }
    }
}

/// The packet of a radio, as nabz sends it for a radio tag
/// (nabz-rs/src/actions.rs, radio): the jingle of nabradio, then the stream.
fn radio_packet(url: &str, expiration: &str) -> Value {
    json!({
        "type": "message",
        "signature": {"audio": ["nabradio/*.mp3"]},
        "body": [{"audio": [url]}],
        "expiration": expiration,
    })
}

/// POST `/nabradio/play` (field `id`): the rabbit plays this radio of the
/// list; refused while it sleeps, as the quick actions.
pub async fn play(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let Some(id) = form_id(&form) else {
        return Ok(json_error(
            StatusCode::BAD_REQUEST,
            "id: a radio of the card",
        ));
    };
    let url: Option<String> = match app
        .db
        .client()
        .await?
        .query_opt("SELECT url FROM nabradio_station WHERE id = $1", &[&id])
        .await?
    {
        Some(row) => Some(row.try_get(0)?),
        None => None,
    };
    let Some(url) = url else {
        let message = page_lang(&app)
            .await
            .t("This radio is no longer in the list: reload the page.");
        return Ok(json_error(StatusCode::NOT_FOUND, message));
    };
    Ok(play_url(&app, &url, None).await)
}

/// The rabbit plays the radio at `url` now, after the jingle of nabradio;
/// refused while it sleeps, as the quick actions. A radio not in the list
/// (`tried`: where it comes from) is tried first, and refused in words if
/// it does not answer with a sound.
pub(crate) async fn play_url(app: &App, url: &str, tried: Option<Origin>) -> Response {
    if let Some(refused) = refused_asleep(app).await {
        return refused;
    }
    if let Some(origin) = tried
        && let Err(refusal) = check_stream(url, origin).await
    {
        let message = refusal.message_from_elsewhere(page_lang(app).await);
        return json_error(StatusCode::CONFLICT, &message);
    }
    let expiration = (jiff::Timestamp::now() + PLAY_EXPIRATION).to_string();
    play_now(
        app,
        radio_packet(url, &expiration),
        nabclient::curl::RADIO_WAIT,
        json!({}),
        Sound::Radio,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert!(valid_name("FIP"));
        assert!(valid_name(&"é".repeat(MAX_NAME)));
        assert!(!valid_name(""));
        assert!(!valid_name(&"a".repeat(MAX_NAME + 1)));
        assert!(!valid_name("FIP\nRock"));
        // Zero width, direction override, byte order mark.
        for invisible in ["FI\u{200B}P", "\u{202E}PIF", "\u{FEFF}FIP", "FIP\u{2066}"] {
            assert!(!valid_name(invisible), "{invisible:?}");
        }
        assert!(valid_name("France Inter — direct"));
    }

    /// Audio and Ogg streams, and those that do not say: playable; a web
    /// page, a playlist, an image: not.
    #[test]
    fn playable_types() {
        for playable_type in [
            None,
            Some("audio/mpeg"),
            Some("Audio/AACP"),
            Some("audio/ogg; codecs=vorbis"),
            Some("application/ogg"),
            Some("application/octet-stream"),
            Some(" audio/flac "),
        ] {
            assert!(playable(playable_type), "{playable_type:?}");
        }
        for other in [
            "text/html; charset=utf-8",
            "audio/x-mpegurl",
            "audio/mpegurl",
            "application/vnd.apple.mpegurl",
            "audio/x-scpls",
            "application/pls+xml",
            "audio/x-ms-wax",
            "image/jpeg",
            "video/mp4",
            "application/json",
            "",
            "audio",
        ] {
            assert!(!playable(Some(other)), "{other}");
        }
    }

    #[test]
    fn packet_as_a_radio_tag() {
        assert_eq!(
            radio_packet("https://a.example/fip.mp3", "2026-12-20T03:00:00Z"),
            json!({
                "type": "message",
                "signature": {"audio": ["nabradio/*.mp3"]},
                "body": [{"audio": ["https://a.example/fip.mp3"]}],
                "expiration": "2026-12-20T03:00:00Z",
            })
        );
    }

    /// A name taken gets the first number free, within MAX_NAME characters.
    #[test]
    fn names_numbered() {
        let taken = |names: &[&str]| {
            names
                .iter()
                .map(|name| (*name).to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(free_name("FIP", &taken(&[])), "FIP");
        assert_eq!(free_name("FIP", &taken(&["Jazz"])), "FIP");
        assert_eq!(free_name("FIP", &taken(&["FIP"])), "FIP 2");
        assert_eq!(
            free_name("FIP", &taken(&["FIP", "FIP 2", "FIP 3"])),
            "FIP 4"
        );
        // Case counts, as for the column (UNIQUE).
        assert_eq!(free_name("fip", &taken(&["FIP"])), "fip");
        let long = "é".repeat(MAX_NAME);
        let numbered = free_name(&long, &taken(&[long.as_str()]));
        assert_eq!(numbered.chars().count(), MAX_NAME);
        assert!(
            numbered.ends_with(" 2") && valid_name(&numbered),
            "{numbered}"
        );
        // A blank before the cut is not kept twice.
        let spaced = format!("{} b", "a".repeat(MAX_NAME - 3));
        assert_eq!(
            free_name(&spaced, &taken(&[spaced.as_str()])),
            format!("{} 2", "a".repeat(MAX_NAME - 3))
        );
        // Every number taken but one: that one.
        let mut many = vec!["R".to_owned()];
        many.extend((2..=MAX_RADIOS).map(|number| format!("R {number}")));
        assert_eq!(free_name("R", &many), format!("R {}", MAX_RADIOS + 1));
    }

    #[test]
    fn refusals_translated() {
        let english = Lang::of_locale("en_US");
        assert_eq!(
            Refusal::Full.message(english),
            format!("{MAX_RADIOS} radios at most.")
        );
        let french = Lang::of_locale("fr_FR");
        for refusal in [
            Refusal::Name,
            Refusal::Url,
            Refusal::NotASound,
            Refusal::Unreachable,
            Refusal::LeadsHome,
            Refusal::Full,
            Refusal::Listed,
            Refusal::Gone,
        ] {
            assert_ne!(
                refusal.message(french),
                refusal.message(english),
                "{refusal:?}"
            );
            assert_ne!(
                refusal.message_from_elsewhere(french),
                refusal.message_from_elsewhere(english),
                "{refusal:?}"
            );
        }
        // From elsewhere, nothing to check by hand: try another one.
        for refusal in [Refusal::NotASound, Refusal::Unreachable, Refusal::Full] {
            assert_ne!(
                refusal.message_from_elsewhere(english),
                refusal.message(english),
                "{refusal:?}"
            );
        }
        assert_eq!(
            Refusal::Full.message_from_elsewhere(english),
            format!(
                "Your radios are full ({MAX_RADIOS}): remove one in the Radio row of the Services page to add another."
            )
        );
    }

    /// The card adds, refuses, plays and removes radios; removing one
    /// removes it from its tags; the tag form chooses one of the list.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn radios_of_the_card() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_json, body_text};
        use axum::body::Body;
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_carte_radios").await?;
        crate::migrate::migrate(&mut db).await?;
        let (nabd, mut packets) =
            crate::nabd::tests::fake_nabd("idle", Some(json!({"status": "ok"}))).await?;
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_carte_radios");
            settings.nabd = nabd;
        })?;
        let post = |uri: &str, body: &str| -> anyhow::Result<axum::extract::Request> {
            Ok(test
                .request("POST", uri)?
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(body.to_owned()))?)
        };
        // The radios: audio, but a web page, a playlist, a missing one.
        let routes = axum::Router::new()
            .route(
                "/page",
                axum::routing::get(|| async { axum::response::Html("<p>FIP</p>") }),
            )
            .route(
                "/liste.m3u",
                axum::routing::get(|| async {
                    ([("content-type", "audio/x-mpegurl")], "#EXTM3U\n")
                }),
            )
            .route(
                "/absent",
                axum::routing::get(|| async { StatusCode::NOT_FOUND }),
            )
            .fallback(|| async {
                (
                    [("content-type", "audio/mpeg; charset=x")],
                    vec![0xFFu8, 0xFB],
                )
            });
        let server = crate::http::tests::serve(routes).await?;
        let at = |path: &str| format!("http://{server}{path}");
        let (fip_url, rock_url) = (at("/fip.mp3"), at("/rock"));
        let add = |name: &str, url: &str| {
            format!(
                "action=save&id=&name={}&url={}",
                name.replace(' ', "+"),
                url.replace(':', "%3A").replace('/', "%2F")
            )
        };
        let card = body_text(test.get("/nabradio/settings").await?).await?;
        assert!(card.contains("Aucune radio"), "{card}");
        // The tag form without radios: says where to add one.
        let form = body_text(test.get("/nabradio/rfid-data?uid=d0:01").await?).await?;
        assert!(
            form.contains("Aucune radio") && form.contains("href='/services/#nabradio'"),
            "{form}"
        );
        let card = body_text(
            test.send(post("/nabradio/settings", &add("FIP", &fip_url))?)
                .await?,
        )
        .await?;
        assert!(
            card.contains("FIP")
                && card.contains(&fip_url)
                && card.contains("Écouter<span class=\"visually-hidden\"> FIP</span>")
                && card.contains("data-post=\"/nabz/stop\""),
            "{card}"
        );
        let refused = [
            (add("FIP", &at("/autre.mp3")), "déjà dans la liste"),
            (add("Autre", &fip_url), "déjà dans la liste"),
            (add("Autre", "file:///etc/passwd"), "commence par https://"),
            (add("", &at("/x")), "Donnez un nom"),
            (
                add("Page", &at("/page")),
                "page web ou une liste de lecture",
            ),
            (
                add("Liste", &at("/liste.m3u")),
                "page web ou une liste de lecture",
            ),
            (add("Absente", &at("/absent")), "arrive pas à joindre"),
            ("action=remove&id=x".to_owned(), "Valeur invalide"),
            ("action=inconnue".to_owned(), "Action inconnue"),
        ];
        for (body, why) in &refused {
            let card = body_text(test.send(post("/nabradio/settings", body)?).await?).await?;
            assert!(
                card.contains("alert bad\" role=\"alert\" id=\"radioError\" data-card-message>")
                    && card.contains(why),
                "{body}: {card}"
            );
        }
        // A refusal keeps what was typed, the wrong field marked.
        let page = at("/page");
        let card = body_text(
            test.send(post("/nabradio/settings", &add("Page", &page))?)
                .await?,
        )
        .await?;
        assert!(
            card.contains("name=\"name\" value=\"Page\"")
                && card.contains(&format!("name=\"url\" value=\"{page}\""))
                && card
                    .contains("aria-describedby=\"radioError radioUrlHint\" aria-invalid=\"true\""),
            "{card}"
        );
        // A name taken is said before the address is tried: here, one that
        // never answers.
        let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let silent_url = format!("http://{}/", silent.local_addr()?);
        let start = std::time::Instant::now();
        let card = body_text(
            test.send(post("/nabradio/settings", &add("FIP", &silent_url))?)
                .await?,
        )
        .await?;
        assert!(card.contains("déjà dans la liste"), "{card}");
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );
        // A SHOUTcast radio (not HTTP/1.x, as the rabbit plays it): added.
        let icy = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let icy_url = format!("http://{}/", icy.local_addr()?);
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            if let Ok((mut socket, _)) = icy.accept().await {
                let mut request = [0; 1024];
                let _ = socket.read(&mut request).await;
                let _ = socket
                    .write_all(b"ICY 200 OK\r\ncontent-type: audio/mpeg\r\n\r\n")
                    .await;
            }
        });
        let card = body_text(
            test.send(post("/nabradio/settings", &add("Shout", &icy_url))?)
                .await?,
        )
        .await?;
        assert!(card.contains("<strong>Shout</strong>"), "{card}");
        test.send(post(
            "/nabradio/settings",
            &format!("action=remove&id={}", id_of(&db, "Shout").await?),
        )?)
        .await?;
        test.send(post("/nabradio/settings", &add("Rock", &rock_url))?)
            .await?;
        let id = |name: &'static str| {
            let db = &db;
            async move {
                db.query_one("SELECT id FROM nabradio_station WHERE name = $1", &[&name])
                    .await?
                    .try_get::<_, i32>(0)
                    .map_err(anyhow::Error::from)
            }
        };
        let (fip, rock) = (id("FIP").await?, id("Rock").await?);
        // Play: the packet of a radio tag.
        let played = test
            .send(post("/nabradio/play", &format!("id={fip}"))?)
            .await?;
        assert_eq!(played.status(), StatusCode::OK);
        let packet = packets
            .recv()
            .await
            .ok_or_else(|| anyhow::anyhow!("the radio packet"))?;
        assert_eq!(packet["type"], "message");
        assert_eq!(packet["body"], json!([{"audio": [fip_url]}]));
        assert_eq!(packet["signature"], json!({"audio": ["nabradio/*.mp3"]}));
        assert!(packet["expiration"].is_string());
        for (body, status) in [
            ("id=999".to_owned(), StatusCode::NOT_FOUND),
            ("id=x".to_owned(), StatusCode::BAD_REQUEST),
        ] {
            let answer = test.send(post("/nabradio/play", &body)?).await?;
            assert_eq!(answer.status(), status, "{body}");
        }
        // The tag form: the radios, the tag's own chosen; the tag keeps
        // the address of the radio chosen.
        let tag = |uid: &str, radio: i32| format!("radio_uid={uid}&nabradio_station={radio}");
        for (uid, radio) in [("d0:01", fip), ("d0:02", rock), ("d0:03", fip)] {
            let written = test
                .send(post("/nabradio/rfid-data", &tag(uid, radio))?)
                .await?;
            assert_eq!(
                body_json(written).await?,
                json!({"data": "DATA_IN_LOCAL_DB"})
            );
        }
        // A radio removed meanwhile: said in words, nothing written.
        let unknown = test
            .send(post("/nabradio/rfid-data", &tag("d0:04", 999))?)
            .await?;
        assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
        assert!(body_text(unknown).await?.contains("plus dans la liste"));
        let form = body_text(test.get("/nabradio/rfid-data?uid=d0:02").await?).await?;
        assert!(
            form.contains(&format!("<option value=\"{rock}\" selected>Rock</option>"))
                && form.contains(&format!("<option value=\"{fip}\">FIP</option>")),
            "{form}"
        );
        let saved = || {
            let db = &db;
            async move {
                let text: String = db
                    .query_one(
                        "SELECT json_data_base FROM nabradio_config WHERE id = 1",
                        &[],
                    )
                    .await?
                    .try_get(0)?;
                anyhow::Ok(serde_json::from_str::<Value>(&text)?)
            }
        };
        assert_eq!(
            saved().await?,
            json!({"d0:01": fip_url, "d0:02": rock_url, "d0:03": fip_url})
        );
        // Renamed: its tags keep it; a name taken, or empty, and a radio
        // gone are refused.
        let rename = |id: i32, name: &str| format!("action=save&id={id}&name={name}&url=");
        let card = body_text(
            test.send(post("/nabradio/settings", &rename(fip, "FIP+Rock"))?)
                .await?,
        )
        .await?;
        assert!(card.contains("<strong>FIP Rock</strong>"), "{card}");
        assert_eq!(
            saved().await?,
            json!({"d0:01": fip_url, "d0:02": rock_url, "d0:03": fip_url})
        );
        // A name taken: still renaming this radio, the name typed kept.
        let card = body_text(
            test.send(post("/nabradio/settings", &rename(fip, "Rock"))?)
                .await?,
        )
        .await?;
        assert!(
            card.contains(&format!("name=\"id\" value=\"{fip}\""))
                && card.contains("name=\"name\" value=\"Rock\"")
                && card.contains("data-editing>")
                && card.contains("data-adding hidden>"),
            "{card}"
        );
        for (body, why) in [
            (rename(fip, "Rock"), "déjà dans la liste"),
            (rename(fip, ""), "Donnez un nom"),
            (rename(999, "Autre"), "plus dans la liste"),
            ("action=save&id=x&name=Autre".to_owned(), "Valeur invalide"),
        ] {
            let card = body_text(test.send(post("/nabradio/settings", &body)?).await?).await?;
            assert!(card.contains(why), "{body}: {card}");
        }
        assert_eq!(id("FIP Rock").await?, fip);
        // A tag of an address that is not in the list keeps it, untouched,
        // as a value that is not text.
        let tags = json!({
            "d0:01": fip_url, "d0:02": rock_url, "d0:03": fip_url,
            "d0:09": "https://c.example/old", "d0:07": 12,
        })
        .to_string();
        db.execute(
            "UPDATE nabradio_config SET json_data_base = $1 WHERE id = 1",
            &[&tags],
        )
        .await?;
        let form = body_text(test.get("/nabradio/rfid-data?uid=d0:09").await?).await?;
        assert!(
            form.contains("<option value=\"\" selected>") && form.contains("https://c.example/old"),
            "{form}"
        );
        let kept = test
            .send(post(
                "/nabradio/rfid-data",
                "radio_uid=d0:09&nabradio_station=",
            )?)
            .await?;
        assert_eq!(body_json(kept).await?, json!({"data": "DATA_IN_LOCAL_DB"}));
        let number = test
            .send(post(
                "/nabradio/rfid-data",
                "radio_uid=d0:07&nabradio_station=",
            )?)
            .await?;
        assert_eq!(
            body_json(number).await?,
            json!({"data": "DATA_IN_LOCAL_DB"})
        );
        assert_eq!(saved().await?["d0:07"], json!(12));
        // Removing FIP removes its two tags, and only them.
        test.send(post(
            "/nabradio/settings",
            &format!("action=remove&id={fip}"),
        )?)
        .await?;
        assert_eq!(
            saved().await?,
            json!({"d0:02": rock_url, "d0:09": "https://c.example/old", "d0:07": 12})
        );
        assert_eq!(id("Rock").await?, rock);
        // A tag written after (the form read before the removal): merged,
        // the tags of FIP stay removed.
        test.send(post("/nabradio/rfid-data", &tag("d0:05", rock))?)
            .await?;
        assert_eq!(
            saved().await?,
            json!({
                "d0:02": rock_url,
                "d0:05": rock_url,
                "d0:09": "https://c.example/old",
                "d0:07": 12,
            })
        );
        // Removing a radio already gone: nothing.
        let card = body_text(
            test.send(post(
                "/nabradio/settings",
                &format!("action=remove&id={fip}"),
            )?)
            .await?,
        )
        .await?;
        assert!(!card.contains("data-card-message>"), "{card}");
        // MAX_RADIOS at most.
        for number in 0..=MAX_RADIOS {
            test.send(post(
                "/nabradio/settings",
                &add(&format!("Radio {number}"), &at(&format!("/{number}"))),
            )?)
            .await?;
        }
        let count: i64 = db
            .query_one("SELECT count(*) FROM nabradio_station", &[])
            .await?
            .try_get(0)?;
        assert_eq!(usize::try_from(count)?, MAX_RADIOS);
        // Full: the form shows only to rename, and stays shown for a
        // renaming refused.
        let card = body_text(test.get("/nabradio/settings").await?).await?;
        assert!(card.contains("data-fills hidden>"), "{card}");
        let card = body_text(
            test.send(post("/nabradio/settings", &rename(rock, "Radio+0"))?)
                .await?,
        )
        .await?;
        assert!(
            card.contains("déjà dans la liste") && card.contains("data-fills>"),
            "{card}"
        );
        Ok(())
    }

    /// The star: the favourites first in the card (and for the voice:
    /// nabz-rs/src/actions.rs), as many as wanted; a radio gone is said.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn favourites_of_the_card() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_text};
        use axum::body::Body;
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_radios_favorites").await?;
        crate::migrate::migrate(&mut db).await?;
        db.batch_execute(
            "INSERT INTO nabradio_station (name, url) VALUES \
             ('Jazz', 'https://jazz.example.org/live.mp3'), \
             ('FIP', 'https://fip.example.org/fip.mp3'), \
             ('Rock', 'https://rock.example.org/live.mp3')",
        )
        .await?;
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_radios_favorites");
        })?;
        let post = |body: String| -> anyhow::Result<axum::extract::Request> {
            Ok(test
                .request("POST", "/nabradio/settings")?
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(body))?)
        };
        let (fip, rock) = (id_of(&db, "FIP").await?, id_of(&db, "Rock").await?);
        let order = |card: &str| {
            ["Jazz", "FIP", "Rock"]
                .map(|name| card.find(&format!("{name}</strong>")).unwrap_or(usize::MAX))
        };
        let card = body_text(test.get("/nabradio/settings").await?).await?;
        let [jazz_at, fip_at, rock_at] = order(&card);
        assert!(jazz_at < fip_at && fip_at < rock_at, "{card}");
        assert!(!card.contains("aria-pressed=\"true\""), "{card}");
        for id in [rock, fip] {
            test.send(post(format!("action=favorite&id={id}"))?).await?;
        }
        let card = body_text(test.get("/nabradio/settings").await?).await?;
        let [jazz_at, fip_at, rock_at] = order(&card);
        assert!(fip_at < rock_at && rock_at < jazz_at, "{card}");
        // The button says its state (★, pressed), and keeps its id when
        // the radio moves: the focus follows it.
        assert!(
            card.contains(&format!(
                "id=\"favorite-{fip}\" data-action=\"unfavorite\" data-id=\"{fip}\" \
                 aria-pressed=\"true\"><span aria-hidden=\"true\">★</span> Favorite"
            )) && card.contains("<span aria-hidden=\"true\">★ </span>FIP</strong>"),
            "{card}"
        );
        test.send(post(format!("action=unfavorite&id={fip}"))?)
            .await?;
        let card = body_text(test.get("/nabradio/settings").await?).await?;
        assert!(
            card.contains(&format!(
                "id=\"favorite-{fip}\" data-action=\"favorite\" data-id=\"{fip}\" \
                 aria-pressed=\"false\"><span aria-hidden=\"true\">☆</span> Favorite"
            )),
            "{card}"
        );
        let [jazz_at, fip_at, rock_at] = order(&card);
        assert!(rock_at < jazz_at && jazz_at < fip_at, "{card}");
        for (body, why) in [
            ("action=favorite&id=999".to_owned(), "plus dans la liste"),
            ("action=favorite&id=x".to_owned(), "Valeur invalide"),
        ] {
            let card = body_text(test.send(post(body.clone())?).await?).await?;
            assert!(card.contains(why), "{body}: {card}");
        }
        Ok(())
    }

    /// A radio from elsewhere (the directory, the family: [`Origin::Elsewhere`])
    /// is never tried on the local network, written as such, by a name or
    /// reached by a redirection. Typed by the owner ([`Origin::Typed`]), an
    /// address that says the house (written as such, a name of the house)
    /// is accepted, so the test tells both apart (the house is
    /// `fetch::TEST_HOME`); a name of the Internet that leads home, or its
    /// redirection, is refused (DNS rebinding, 1.19), saying to type its IP
    /// address or local name ([`Refusal::LeadsHome`]). Its
    /// name taken is numbered, its address listed said.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn radio_from_elsewhere_never_home() -> anyhow::Result<()> {
        let mut db = crate::migrate::tests::scratch_database("nabz_radios_ailleurs").await?;
        crate::migrate::migrate(&mut db).await?;
        let sound = || async { ([("content-type", "audio/mpeg")], vec![0xFFu8, 0xFB]) };
        let house = crate::http::tests::serve_at(
            crate::fetch::TEST_HOME,
            axum::Router::new().fallback(sound),
        )
        .await?;
        let port_of = |address: &str| address.rsplit(':').next().unwrap_or_default().to_owned();
        let port = port_of(&house);
        let to_house = format!("http://radio.maison.test:{port}/redirigee.mp3");
        let routes = axum::Router::new()
            .route(
                "/maison",
                axum::routing::get(move || async move {
                    axum::response::Redirect::temporary(&to_house)
                }),
            )
            .fallback(sound);
        let server = crate::http::tests::serve(routes).await?;
        let internet_port = port_of(&server);
        let internet = |path: &str| format!("http://radio.internet.test:{internet_port}{path}");
        let of_the_house = [
            format!("http://{house}/fip.mp3"),
            format!("http://radio.lan:{port}/nom.mp3"),
        ];
        let rebound = [
            format!("http://radio.maison.test:{port}/nom.mp3"),
            internet("/maison"),
        ];
        for home in of_the_house.iter().chain(&rebound) {
            let refused = add_from(&db, "Maison", home, Origin::Elsewhere)
                .await?
                .err();
            assert_eq!(refused, Some(Refusal::Unreachable), "{home}");
        }
        for (number, home) in of_the_house.iter().enumerate() {
            let typed = add_from(&db, &format!("Maison {number}"), home, Origin::Typed).await?;
            assert!(typed.is_ok(), "{home}: {:?}", typed.err());
        }
        // Typed: said so, the IP address or the local name to type instead.
        for home in &rebound {
            let typed = add_from(&db, "Maison", home, Origin::Typed).await?;
            assert_eq!(typed.err(), Some(Refusal::LeadsHome), "{home}");
        }
        // Not a name of the Internet leading home: the usual refusal.
        let nowhere = format!("http://radio.lan:{internet_port}/rien.mp3");
        let typed = add_from(&db, "Nulle part", &nowhere, Origin::Typed).await?;
        assert_eq!(typed.err(), Some(Refusal::Unreachable));
        let Ok(fip) = from_elsewhere(&db, "FIP", &internet("/fip.mp3")).await? else {
            anyhow::bail!("FIP refused");
        };
        let Ok(other) = from_elsewhere(&db, "FIP", &internet("/autre.mp3")).await? else {
            anyhow::bail!("the other FIP refused");
        };
        assert_eq!((fip.name.as_str(), other.name.as_str()), ("FIP", "FIP 2"));
        let again = from_elsewhere(&db, "Encore", &internet("/fip.mp3")).await?;
        assert_eq!(again.err(), Some(Refusal::Listed));
        let count: i64 = db
            .query_one("SELECT count(*) FROM nabradio_station", &[])
            .await?
            .try_get(0)?;
        assert_eq!(count, 4);
        Ok(())
    }

    /// [`add`] from elsewhere, its failure (database) as the tests take it.
    async fn from_elsewhere(
        db: &tokio_postgres::Client,
        name: &str,
        url: &str,
    ) -> anyhow::Result<Result<Radio, Refusal>> {
        add_from(db, name, url, Origin::Elsewhere).await
    }

    /// [`add`] from `origin`, its failure (database) as the tests take it.
    async fn add_from(
        db: &tokio_postgres::Client,
        name: &str,
        url: &str,
        origin: Origin,
    ) -> anyhow::Result<Result<Radio, Refusal>> {
        add(db, name, url, origin)
            .await
            .map_err(|error| anyhow::anyhow!("{error:?}"))
    }

    /// The id of the radio of this name.
    async fn id_of(db: &tokio_postgres::Client, name: &str) -> anyhow::Result<i32> {
        Ok(db
            .query_one("SELECT id FROM nabradio_station WHERE name = $1", &[&name])
            .await?
            .try_get(0)?)
    }

    /// The exit codes of curl in words, for a novice, each with what to do;
    /// an unknown one as a server out of reach.
    #[test]
    fn curl_failures_in_words() {
        let (english, french) = (Lang::of_locale("en_US"), Lang::of_locale("fr_FR"));
        assert_eq!(
            curl_failure(french, 56),
            "Le serveur de cette radio a coupé la connexion. Réessayez plus tard, ou cherchez \
             cette radio avec Trouver une radio."
        );
        assert_eq!(
            curl_failure(english, 22),
            "The server of this radio no longer broadcasts it at this address: it may have \
             changed. Check its address, or look for this radio with Find a radio."
        );
        assert_eq!(
            curl_failure(french, 6),
            "Le lapin ne trouve pas le serveur de cette radio : son adresse est peut-être \
             fausse, ou le lapin n'est pas relié à Internet. Vérifiez son adresse, ou cherchez \
             cette radio avec Trouver une radio."
        );
        let unknown = curl_failure(english, 0);
        assert!(crate::i18n::has_french(TRY_LATER));
        assert!(crate::i18n::has_french(CHECK_ADDRESS));
        assert!(crate::i18n::has_french(crate::app::WAITS));
        assert!(crate::i18n::has_french(crate::app::RADIO_WAITS));
        for code in [0, 6, 7, 22, 28, 35, 52, 56, 60] {
            let then = if [6, 22].contains(&code) {
                CHECK_ADDRESS
            } else {
                TRY_LATER
            };
            assert!(
                curl_failure(french, code).ends_with(french.t(then)),
                "{code}"
            );
            assert_eq!(code == 0, curl_failure(english, code) == unknown, "{code}");
        }
        assert_eq!(curl_failure(english, 35), curl_failure(english, 60));
        for code in [3, 99, -1] {
            assert_eq!(curl_failure(english, code), unknown);
        }
    }

    /// A radio whose server cuts the connection at once (nabd answers
    /// SoundError with the code of curl): said in words, not « refused ».
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn radio_cut_said_in_words() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_json};
        use axum::body::Body;
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_radio_coupee").await?;
        crate::migrate::migrate(&mut db).await?;
        db.batch_execute(
            "INSERT INTO nabradio_station (name, url) VALUES ('FIP', 'https://a.example/fip.mp3')",
        )
        .await?;
        let id = id_of(&db, "FIP").await?;
        let cut = json!({"type": "response", "status": "error", "class": "SoundError", "curl": 56});
        let (nabd, _packets) = crate::nabd::tests::fake_nabd("idle", Some(cut)).await?;
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_radio_coupee");
            settings.nabd = nabd;
        })?;
        let answer = test
            .send(
                test.request("POST", "/nabradio/play")?
                    .header("content-type", "application/x-www-form-urlencoded")
                    .body(Body::from(format!("id={id}")))?,
            )
            .await?;
        assert_eq!(answer.status(), StatusCode::BAD_GATEWAY);
        let message = body_json(answer).await?["message"].clone();
        let said = [Lang::of_locale("en_US"), Lang::of_locale("fr_FR")]
            .map(|lang| json!(curl_failure(lang, 56)));
        assert!(said.contains(&message), "{message}");
        Ok(())
    }

    /// A radio stopped before the end of the wait (another radio, a press on
    /// its head, the sleep: nabd answers `canceled`) did start: not refused.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn radio_remplacee_pas_refusee() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_json};
        use axum::body::Body;
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_radio_remplacee").await?;
        crate::migrate::migrate(&mut db).await?;
        db.batch_execute(
            "INSERT INTO nabradio_station (name, url) VALUES ('FIP', 'https://a.example/fip.mp3')",
        )
        .await?;
        let id = id_of(&db, "FIP").await?;
        let canceled = json!({"type": "response", "status": "canceled"});
        let (nabd, _packets) = crate::nabd::tests::fake_nabd("idle", Some(canceled)).await?;
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_radio_remplacee");
            settings.nabd = nabd;
        })?;
        let answer = test
            .send(
                test.request("POST", "/nabradio/play")?
                    .header("content-type", "application/x-www-form-urlencoded")
                    .body(Body::from(format!("id={id}")))?,
            )
            .await?;
        assert_eq!(answer.status(), StatusCode::OK);
        assert_eq!(body_json(answer).await?["status"], "ok");
        Ok(())
    }

    /// While the rabbit plays, the radio waits for its turn: sent, the page
    /// told at once, in words (`done`), without waiting for nabd.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn radio_waits_for_its_turn() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_json};
        use axum::body::Body;
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_radio_attend").await?;
        crate::migrate::migrate(&mut db).await?;
        db.batch_execute(
            "INSERT INTO nabradio_station (name, url) VALUES ('FIP', 'https://a.example/fip.mp3')",
        )
        .await?;
        let id = id_of(&db, "FIP").await?;
        let (nabd, mut packets) = crate::nabd::tests::fake_nabd("playing", None).await?;
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_radio_attend");
            settings.nabd = nabd;
        })?;
        let started = std::time::Instant::now();
        let answer = test
            .send(
                test.request("POST", "/nabradio/play")?
                    .header("content-type", "application/x-www-form-urlencoded")
                    .body(Body::from(format!("id={id}")))?,
            )
            .await?;
        assert!(started.elapsed() < nabclient::curl::RADIO_WAIT);
        assert_eq!(answer.status(), StatusCode::OK);
        let answer = body_json(answer).await?;
        let said = [Lang::of_locale("en_US"), Lang::of_locale("fr_FR")]
            .map(|lang| json!(lang.t(crate::app::RADIO_WAITS)));
        assert!(said.contains(&answer["done"]), "{answer}");
        let radio = async {
            while let Some(packet) = packets.recv().await {
                if packet["type"] == "message" {
                    return Some(packet);
                }
            }
            None
        };
        let radio = tokio::time::timeout(std::time::Duration::from_secs(5), radio).await?;
        assert!(radio.is_some(), "the radio not sent");
        Ok(())
    }

    /// While the rabbit sleeps, the radio is refused (409), nothing sent.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn radio_refused_asleep() -> anyhow::Result<()> {
        use crate::app::tests::TestApp;
        use axum::body::Body;
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_radio_dodo").await?;
        crate::migrate::migrate(&mut db).await?;
        db.batch_execute(
            "INSERT INTO nabradio_station (name, url) VALUES ('FIP', 'https://a.example/fip.mp3')",
        )
        .await?;
        let id: i32 = db
            .query_one("SELECT id FROM nabradio_station", &[])
            .await?
            .try_get(0)?;
        let (nabd, mut packets) =
            crate::nabd::tests::fake_nabd("asleep", Some(json!({"status": "ok"}))).await?;
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_radio_dodo");
            settings.nabd = nabd;
        })?;
        let answer = test
            .send(
                test.request("POST", "/nabradio/play")?
                    .header("content-type", "application/x-www-form-urlencoded")
                    .body(Body::from(format!("id={id}")))?,
            )
            .await?;
        assert_eq!(answer.status(), StatusCode::CONFLICT);
        // Only the gestalt of refused_asleep.
        while let Ok(packet) = packets.try_recv() {
            assert_eq!(packet["type"], "gestalt", "{packet}");
        }
        Ok(())
    }
}
