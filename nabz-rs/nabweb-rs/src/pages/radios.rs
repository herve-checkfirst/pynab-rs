//! The Radio card (new in 1.10.1, nabz #5): the radios of the rabbit, a
//! list of their own (table nabradio_station, migration 0012_radios),
//! played from the card, Telegram (/radio), the voice command « radio »
//! (the first of the list) or an NFC tag. A radio tag keeps the address of
//! its radio under its UID in nabradio_config.json_data_base, as before
//! (pages/tags.rs): removing a radio empties its address from its tags, in
//! the same statement.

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

use crate::app::{App, AppError, html, json_error, json_ok, page_lang, refused_asleep};
use crate::auth::Session;
use crate::i18n::{Lang, interpolate};
use crate::nabd::NabdError;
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

#[derive(Template)]
#[template(path = "nabradio/settings.html")]
struct Card {
    lang: Lang,
    csrf_token: String,
    error: Option<String>,
    radios: Vec<Radio>,
    full: bool,
    max_name: usize,
    max_url: usize,
}

async fn render(app: &App, session: &Session, error: Option<String>) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let card = app.card(session).await?;
    let radios = radios(&db).await?;
    html(
        &Card {
            full: radios.len() >= MAX_RADIOS,
            lang: card.lang,
            csrf_token: card.csrf_token,
            error,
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
    render(&app, &session, None).await
}

/// Why the card refused an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    Name,
    Url,
    Full,
    Taken,
    InvalidValue,
    UnknownAction,
}

impl Refusal {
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
            Refusal::Full => counted("%(count)s radios at most.", MAX_RADIOS),
            Refusal::Taken => lang
                .t("This name or address is already in the list.")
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
        "add" => {
            let (name, url) = (field("name"), field("url"));
            if !valid_name(name) {
                return Ok(Err(Refusal::Name));
            }
            if !valid_url(url) {
                return Ok(Err(Refusal::Url));
            }
            // The count and the insertion in one statement. Two forms sent
            // at the same instant may still both pass MAX_RADIOS (each sees
            // the count without the other): one radio more, harmless.
            let db = app.db.client().await?;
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
                let count: i64 = db
                    .query_one("SELECT count(*) FROM nabradio_station", &[])
                    .await?
                    .try_get(0)?;
                let full = usize::try_from(count).is_ok_and(|count| count >= MAX_RADIOS);
                return Ok(Err(if full { Refusal::Full } else { Refusal::Taken }));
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
    let error = match apply_action(&app, &form).await? {
        Ok(()) => None,
        Err(refusal) => Some(refusal.message(lang)),
    };
    render(&app, &session, error).await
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
    let answer = match app
        .nabd
        .request(radio_packet(&url, &expiration), PLAY_WAIT, false)
        .await
    {
        Ok(answer) => answer,
        // No answer within PLAY_WAIT: the radio is playing.
        Err(NabdError::Timeout(_)) => json!({"status": "ok"}),
        Err(error) => {
            let message = crate::app::NabdRefusal::logged(&error).msgid;
            return Ok(json_error(
                StatusCode::BAD_GATEWAY,
                page_lang(&app).await.t(message),
            ));
        }
    };
    if answer["status"] != "ok" {
        tracing::warn!(%answer, "radio refused by nabd");
        let message = page_lang(&app).await.t(crate::app::REFUSED);
        return Ok(json_error(StatusCode::BAD_GATEWAY, message));
    }
    Ok(json_ok(json!({})))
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
        for refusal in [Refusal::Name, Refusal::Url, Refusal::Full] {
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
        let add = |name: &str, url: &str| {
            format!(
                "action=add&name={}&url={}",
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
            test.send(post(
                "/nabradio/settings",
                &add("FIP", "https://a.example/fip.mp3"),
            )?)
            .await?,
        )
        .await?;
        assert!(
            card.contains("FIP")
                && card.contains("https://a.example/fip.mp3")
                && card.contains("Écouter<span class=\"visually-hidden\"> FIP</span>")
                && card.contains("data-post=\"/nabz/stop\""),
            "{card}"
        );
        let refused = [
            add("FIP", "https://a.example/autre.mp3"),
            add("Autre", "https://a.example/fip.mp3"),
            add("Autre", "file:///etc/passwd"),
            add("", "https://a.example/x"),
            "action=remove&id=x".to_owned(),
            "action=inconnue".to_owned(),
        ];
        for body in &refused {
            let card = body_text(test.send(post("/nabradio/settings", body)?).await?).await?;
            assert!(
                card.contains("alert bad\" role=\"alert\" data-card-message>"),
                "{body}: {card}"
            );
        }
        test.send(post(
            "/nabradio/settings",
            &add("Rock", "https://b.example/rock"),
        )?)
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
        assert_eq!(
            packet["body"],
            json!([{"audio": ["https://a.example/fip.mp3"]}])
        );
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
            json!({
                "d0:01": "https://a.example/fip.mp3",
                "d0:02": "https://b.example/rock",
                "d0:03": "https://a.example/fip.mp3",
            })
        );
        // A tag of an address that is not in the list keeps it, untouched,
        // as a value that is not text.
        db.execute(
            "UPDATE nabradio_config SET json_data_base = \
             '{\"d0:01\": \"https://a.example/fip.mp3\", \"d0:02\": \"https://b.example/rock\", \
               \"d0:03\": \"https://a.example/fip.mp3\", \"d0:09\": \"https://c.example/old\", \
               \"d0:07\": 12}' \
             WHERE id = 1",
            &[],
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
            json!({"d0:02": "https://b.example/rock", "d0:09": "https://c.example/old", "d0:07": 12})
        );
        assert_eq!(id("Rock").await?, rock);
        // A tag written after (the form read before the removal): merged,
        // the tags of FIP stay removed.
        test.send(post("/nabradio/rfid-data", &tag("d0:05", rock))?)
            .await?;
        assert_eq!(
            saved().await?,
            json!({
                "d0:02": "https://b.example/rock",
                "d0:05": "https://b.example/rock",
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
                &add(
                    &format!("Radio {number}"),
                    &format!("https://a.example/{number}"),
                ),
            )?)
            .await?;
        }
        let count: i64 = db
            .query_one("SELECT count(*) FROM nabradio_station", &[])
            .await?
            .try_get(0)?;
        assert_eq!(usize::try_from(count)?, MAX_RADIOS);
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
