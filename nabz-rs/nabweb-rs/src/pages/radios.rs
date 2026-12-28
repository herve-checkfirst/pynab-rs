//! The Radio card (new in 1.10.1, nabz #5): the radios of the rabbit, a
//! list of their own (table nabradio_station, migration 0012_radios),
//! played from the card, Telegram (/radio), the voice command « radio »
//! (the first of the list) or an NFC tag. A radio tag keeps the address of
//! its radio under its UID in nabradio_config.json_data_base, as before
//! (pages/tags.rs): removing a radio empties its address from its tags, in
//! the same statement; renaming one (1.15) keeps them. An address is added
//! only if it answers with a sound ([`playable`], 1.15).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Value, json};
use tokio_postgres::Client;

use crate::app::{App, AppError, html, json_error, page_lang, play_now, refused_asleep};
use crate::auth::Session;
use crate::fetch::Fetcher;
use crate::i18n::{Lang, interpolate};
use crate::pages::podcasts::{MAX_URL, valid_url};
use crate::pages::tags::TAGS_OBJECT;

/// Most radios (a list to choose from, on a phone too).
pub const MAX_RADIOS: usize = 30;
/// Longest name of a radio (column `name`).
pub const MAX_NAME: usize = 60;
/// nabd answers a message only when it ends, which a radio never does:
/// after this wait, the radio is considered started.
const PLAY_WAIT: Duration = Duration::from_secs(2);
/// A radio not started within this delay is dropped (as for a radio tag).
const PLAY_EXPIRATION: Duration = Duration::from_secs(60);

/// A radio of the list.
pub struct Radio {
    pub id: i32,
    pub name: String,
    pub url: String,
}

impl Radio {
    /// The fields of the form to rename it (JSON, nabz.js: data-fill).
    fn fill(&self) -> String {
        json!({"id": self.id, "name": self.name}).to_string()
    }
}

/// The radios, in the order they were added.
pub async fn radios(db: &Client) -> Result<Vec<Radio>, AppError> {
    let rows = db
        .query(
            "SELECT id, name, url FROM nabradio_station ORDER BY id",
            &[],
        )
        .await?;
    let mut radios = Vec::with_capacity(rows.len());
    for row in rows {
        radios.push(Radio {
            id: row.try_get(0)?,
            name: row.try_get(1)?,
            url: row.try_get(2)?,
        });
    }
    Ok(radios)
}

/// A radio's name: 1 to MAX_NAME characters, without control characters
/// nor the invisible ones that would change how the name shows (zero
/// widths, direction marks and overrides).
fn valid_name(name: &str) -> bool {
    let invisible = |c: char| {
        matches!(c,
            '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FEFF}')
    };
    (1..=MAX_NAME).contains(&name.chars().count())
        && !name.chars().any(|c| c.is_control() || invisible(c))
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

/// Whether the rabbit can play the radio at `url` (a valid address):
/// the type of content it answers ([`playable`]), the headers only.
async fn check_stream(url: &str) -> Result<(), Refusal> {
    let url = reqwest::Url::parse(url).map_err(|_| Refusal::Url)?;
    // The radios of the tests are served on 127.0.0.1.
    #[cfg(test)]
    let fetcher = Fetcher::radio().with_loopback();
    #[cfg(not(test))]
    let fetcher = Fetcher::radio();
    match fetcher.content_type(&url).await {
        Ok(content_type) if playable(content_type.as_deref()) => Ok(()),
        Ok(content_type) => {
            tracing::info!(?content_type, "radio refused: not a sound");
            Err(Refusal::NotASound)
        }
        Err(error) => {
            tracing::info!(%error, "radio refused: unreachable");
            Err(Refusal::Unreachable)
        }
    }
}

/// Why the card refused an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    Name,
    Url,
    /// The address answers, but not with a sound ([`playable`]).
    NotASound,
    /// The address does not answer (or the rabbit itself).
    Unreachable,
    Full,
    Taken,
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
            Refusal::Url | Refusal::NotASound | Refusal::Unreachable => Some(Field::Url),
            _ => None,
        }
    }

    fn message(self, lang: Lang) -> String {
        let counted = |msgid: &str, count: usize| {
            interpolate(lang.t(msgid), &[("count", count.to_string().as_str())])
        };
        match self {
            Refusal::Name => counted(
                "A radio name has 1 to %(count)s characters, on one line.",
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
            Refusal::Full => counted("%(count)s radios at most.", MAX_RADIOS),
            Refusal::Taken => lang
                .t("This name or address is already in the list.")
                .to_owned(),
            Refusal::Gone => lang
                .t("This radio is no longer in the list: reload the page.")
                .to_owned(),
            Refusal::InvalidValue => lang.t("Invalid value").to_owned(),
            Refusal::UnknownAction => lang.t("Unknown action").to_owned(),
        }
    }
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
            let (name, url) = (field("name"), field("url"));
            if !valid_name(name) {
                return Ok(Err(Refusal::Name));
            }
            if !valid_url(url) {
                return Ok(Err(Refusal::Url));
            }
            // Said at once, before the try of the address (up to
            // RADIO_TIMEOUT); the insertion below still refuses a race.
            let db = app.db.client().await?;
            if let Err(refusal) = room_for(&db, name, url).await? {
                return Ok(Err(refusal));
            }
            if let Err(refusal) = check_stream(url).await {
                return Ok(Err(refusal));
            }
            // The count and the insertion in one statement. Two forms sent
            // at the same instant may still both pass MAX_RADIOS (each sees
            // the count without the other): one radio more, harmless.
            let added = db
                .execute(
                    &format!(
                        "INSERT INTO nabradio_station (name, url) SELECT $1, $2 \
                         WHERE (SELECT count(*) FROM nabradio_station) < {MAX_RADIOS} \
                         ON CONFLICT DO NOTHING"
                    ),
                    &[&name, &url],
                )
                .await?;
            if added == 0 {
                return Ok(Err(room_for(&db, name, url)
                    .await?
                    .err()
                    .unwrap_or(Refusal::Taken)));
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

/// Whether the list has room for this radio: not full, its name and its
/// address not already in it.
async fn room_for(db: &Client, name: &str, url: &str) -> Result<Result<(), Refusal>, AppError> {
    let row = db
        .query_one(
            "SELECT count(*), count(*) FILTER (WHERE name = $1 OR url = $2) \
             FROM nabradio_station",
            &[&name, &url],
        )
        .await?;
    let (count, taken): (i64, i64) = (row.try_get(0)?, row.try_get(1)?);
    Ok(if taken > 0 {
        Err(Refusal::Taken)
    } else if usize::try_from(count).is_ok_and(|count| count >= MAX_RADIOS) {
        Err(Refusal::Full)
    } else {
        Ok(())
    })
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
    let Some(id) = form.get("id").and_then(|id| id.trim().parse::<i32>().ok()) else {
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
    if let Some(refused) = refused_asleep(&app).await {
        return Ok(refused);
    }
    let expiration = (jiff::Timestamp::now() + PLAY_EXPIRATION).to_string();
    Ok(play_now(&app, radio_packet(&url, &expiration), PLAY_WAIT, json!({})).await)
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
            Refusal::Full,
            Refusal::Gone,
        ] {
            assert_ne!(
                refusal.message(french),
                refusal.message(english),
                "{refusal:?}"
            );
        }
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

    /// The id of the radio of this name.
    async fn id_of(db: &tokio_postgres::Client, name: &str) -> anyhow::Result<i32> {
        Ok(db
            .query_one("SELECT id FROM nabradio_station WHERE name = $1", &[&name])
            .await?
            .try_get(0)?)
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
