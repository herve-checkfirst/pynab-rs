//! Applications whose tags keep their data on the rabbit, indexed by the
//! UID of the tag (`json_data_base`, a JSON object `{uid: value}`), the tag
//! itself holding `DATA_IN_LOCAL_DB`: IFTTT (event name, with a settings
//! card for the key), radio (stream URL of a radio of the Radio card,
//! pages/radios.rs) and webhook (URL to call)
//! (pynab: views.py and rfid_data.py of nabiftttd, nabradio, nabwebhook).

use std::collections::HashMap;
use std::sync::Arc;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use nabtags::valid_url;
use serde_json::{Map, Value, json};
use tokio_postgres::Client;

use crate::app::{App, AppError, html, json_error, page_lang};
use crate::auth::Session;
use crate::db;
use crate::i18n::Lang;

pub const IN_LOCAL_DB: &str = "DATA_IN_LOCAL_DB";

/// The value of `field` in the form of a tag, one of `allowed`; else the
/// refusal. A form sent before its rows were loaded (NFC tags page) has
/// none: no default would be written on the tag.
pub fn chosen<'a>(
    form: &'a HashMap<String, String>,
    field: &str,
    allowed: &[&str],
) -> Result<&'a str, NotChosen> {
    match form.get(field) {
        Some(value) if allowed.contains(&value.as_str()) => Ok(value),
        _ => Err(NotChosen(format!("{field}: one of {}", allowed.join(", ")))),
    }
}

/// A field of a tag missing or unknown: answered 400, with what it takes.
#[derive(Debug)]
pub struct NotChosen(String);

impl IntoResponse for NotChosen {
    fn into_response(self) -> Response {
        json_error(StatusCode::BAD_REQUEST, &self.0)
    }
}

/// An application with a `json_data_base`: its service, prefix of its
/// table `<service>_config`.
struct LocalTags {
    service: &'static str,
}

const IFTTT: LocalTags = LocalTags {
    service: "nabiftttd",
};
const RADIO: LocalTags = LocalTags {
    service: "nabradio",
};
const WEBHOOK: LocalTags = LocalTags {
    service: "nabwebhook",
};

async fn ensure(db: &Client, tags: &LocalTags) -> Result<(), AppError> {
    db::singleton(db, &format!("{}_config", tags.service)).await?;
    Ok(())
}

/// The values by UID (empty if the column is empty or not an object).
async fn values(db: &Client, tags: &LocalTags) -> Result<Map<String, Value>, AppError> {
    ensure(db, tags).await?;
    let select = format!(
        "SELECT json_data_base FROM {}_config WHERE id = 1",
        tags.service
    );
    let text: Option<String> = db.query_one(&select, &[]).await?.try_get(0)?;
    Ok(
        match serde_json::from_str(text.as_deref().unwrap_or_default()) {
            Ok(Value::Object(values)) => values,
            _ => Map::new(),
        },
    )
}

/// The value of a tag, as the form shows it.
async fn value_of(db: &Client, tags: &LocalTags, uid: Option<&String>) -> Result<String, AppError> {
    let values = values(db, tags).await?;
    Ok(match uid.and_then(|uid| values.get(uid)) {
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
        None => String::new(),
    })
}

/// `json_data_base` as a JSON object in SQL: `{}` when it is empty, or not
/// an object (blanks trimmed as by the migration 0012 of the radios).
pub const TAGS_OBJECT: &str = r"(CASE WHEN btrim(json_data_base, E' \t\n\r') LIKE '{%' THEN json_data_base::jsonb ELSE '{}'::jsonb END)";

/// Saves the value of a tag (IFTTT, webhook), merged in the object by the
/// database itself: two tags written together lose nothing (Django read
/// the object and wrote it back whole). The radio tag has its own statement
/// (`radio_rfid_serialize`).
async fn set_value(app: &App, tags: &LocalTags, uid: &str, value: &str) -> Result<(), AppError> {
    let db = app.db.client().await?;
    ensure(&db, tags).await?;
    let update = format!(
        "UPDATE {}_config SET json_data_base = \
         ({TAGS_OBJECT} || jsonb_build_object($1::text, $2::text))::text WHERE id = 1",
        tags.service
    );
    db.execute(&update, &[&uid, &value]).await?;
    Ok(())
}

/// Django's `{{ uid }}` of an absent `?uid=`: "None".
fn uid_text(uid: Option<&String>) -> String {
    uid.cloned().unwrap_or_else(|| "None".to_owned())
}

#[derive(Template)]
#[template(path = "nabiftttd/settings.html")]
struct IftttSettings {
    lang: Lang,
    csrf_token: String,
    config: IftttConfig,
}

struct IftttConfig {
    ifttt_key: String,
}

async fn render_ifttt(app: &App, session: &Session) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    ensure(&db, &IFTTT).await?;
    let key: Option<String> = db
        .query_one("SELECT ifttt_key FROM nabiftttd_config WHERE id = 1", &[])
        .await?
        .try_get(0)?;
    let card = app.card(session).await?;
    let settings = IftttSettings {
        lang: card.lang,
        csrf_token: card.csrf_token,
        config: IftttConfig {
            ifttt_key: key.unwrap_or_default(),
        },
    };
    html(&settings, &card.locale)
}

pub async fn ifttt_settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    render_ifttt(&app, &session).await
}

/// POST: the key. Nothing to reload: nabz reads it at each tag.
pub async fn ifttt_save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    ensure(&db, &IFTTT).await?;
    if let Some(key) = form.get("ifttt_key") {
        db.execute(
            "UPDATE nabiftttd_config SET ifttt_key = $1 WHERE id = 1",
            &[key],
        )
        .await?;
    }
    render_ifttt(&app, &session).await
}

#[derive(Template)]
#[template(path = "nabiftttd/rfid-data.html")]
struct IftttRfidData {
    lang: Lang,
    event_name: String,
    ifttt_uid: String,
}

pub async fn ifttt_rfid_data(
    State(app): State<Arc<App>>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let uid = query.get("uid");
    let form = IftttRfidData {
        lang: Lang::of_locale(&locale),
        event_name: value_of(&*app.db.client().await?, &IFTTT, uid).await?,
        ifttt_uid: uid_text(uid),
    };
    html(&form, &locale)
}

/// POST `ifttt_uid`, `event_name` (spaces become `_`), both required: a
/// form sent before its rows were loaded is refused, as by [`chosen`]
/// (Django failed without the UID, and took the UID for a missing event).
pub async fn ifttt_rfid_serialize(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let uid = form.get("ifttt_uid").filter(|uid| !uid.is_empty());
    let event = form
        .get("event_name")
        .map(|event| event.trim().replace(' ', "_"))
        .filter(|event| !event.is_empty());
    let (Some(uid), Some(event)) = (uid, event) else {
        return Ok(json_error(
            StatusCode::BAD_REQUEST,
            "ifttt_uid and event_name: missing",
        ));
    };
    set_value(&app, &IFTTT, uid, &event).await?;
    Ok(axum::Json(json!({ "data": IN_LOCAL_DB })).into_response())
}

#[derive(Template)]
#[template(path = "nabradio/rfid-data.html")]
struct RadioRfidData {
    lang: Lang,
    /// (id, name, chosen for this tag): the radios of the Radio card.
    radios: Vec<(i32, String, bool)>,
    /// The address of the tag when it is not one of the list.
    current: Option<String>,
    radio_uid: String,
}

/// GET `/nabradio/rfid-data?uid=`: the radio of a tag, one of the Radio
/// card (pages/radios.rs), found by its address.
pub async fn radio_rfid_data(
    State(app): State<Arc<App>>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let uid = query.get("uid");
    let db = app.db.client().await?;
    let url = value_of(&db, &RADIO, uid).await?;
    let url = url.trim();
    let radios: Vec<(i32, String, bool)> = crate::pages::radios::radios(&db)
        .await?
        .into_iter()
        .map(|radio| {
            let chosen = radio.url == url;
            (radio.id, radio.name, chosen)
        })
        .collect();
    let known = url.is_empty() || radios.iter().any(|(_, _, chosen)| *chosen);
    let form = RadioRfidData {
        lang: Lang::of_locale(&locale),
        radios,
        current: (!known).then(|| url.to_owned()),
        radio_uid: uid_text(uid),
    };
    html(&form, &locale)
}

/// POST `radio_uid`, `nabradio_station` (the id of a radio of the card;
/// empty: the tag keeps the address it has, not in the list, untouched):
/// the address of the radio saved under the UID; a radio removed meanwhile
/// is said in words; a missing or wrong field gives 400.
pub async fn radio_rfid_serialize(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let refused = || {
        json_error(
            StatusCode::BAD_REQUEST,
            "radio_uid and nabradio_station (a radio of the card): missing or wrong",
        )
    };
    // Checked before the database is asked.
    let uid = form.get("radio_uid").filter(|uid| !uid.is_empty());
    let station = form.get("nabradio_station").map(|id| id.trim());
    let (Some(uid), Some(station)) = (uid, station) else {
        return Ok(refused());
    };
    let station = match station {
        "" => None,
        id => match id.parse::<i32>() {
            Ok(id) => Some(id),
            Err(_) => return Ok(refused()),
        },
    };
    let done = || axum::Json(json!({ "data": IN_LOCAL_DB })).into_response();
    let db = app.db.client().await?;
    let Some(id) = station else {
        // The tag keeps the address it has, if it has one: nothing written.
        return Ok(if value_of(&db, &RADIO, Some(uid)).await?.is_empty() {
            refused()
        } else {
            done()
        });
    };
    if !set_radio_tag(&db, uid, id).await? {
        let message = page_lang(&app)
            .await
            .t("This radio is no longer in the list: reload the page.");
        return Ok(json_error(StatusCode::NOT_FOUND, message));
    }
    Ok(done())
}

/// The radio of the list the tag `uid` plays, if it plays one (found by
/// its address).
pub(crate) async fn radio_of_tag(db: &Client, uid: &str) -> Result<Option<i32>, AppError> {
    let uid = uid.to_owned();
    let url = value_of(db, &RADIO, Some(&uid)).await?;
    Ok(db
        .query_opt(
            "SELECT id FROM nabradio_station WHERE url = $1",
            &[&url.trim()],
        )
        .await?
        .map(|row| row.try_get(0))
        .transpose()?)
}

/// The tag `uid` plays the radio `id` of the list (its address kept under
/// the UID); false if the radio is no longer in the list. The address of
/// the radio and the tag in one statement, the radio locked (FOR SHARE): a
/// radio removed meanwhile is never written on a tag, and a removal that
/// comes after waits, then removes this tag too.
pub(crate) async fn set_radio_tag(db: &Client, uid: &str, id: i32) -> Result<bool, AppError> {
    ensure(db, &RADIO).await?;
    let written = db
        .execute(
            &format!(
                "UPDATE nabradio_config SET json_data_base = \
                 ({TAGS_OBJECT} || jsonb_build_object($1::text, station.url))::text \
                 FROM (SELECT url FROM nabradio_station WHERE id = $2 FOR SHARE) station \
                 WHERE nabradio_config.id = 1"
            ),
            &[&uid, &id],
        )
        .await?;
    Ok(written > 0)
}

#[derive(Template)]
#[template(path = "nabwebhook/rfid-data.html")]
struct WebhookRfidData {
    lang: Lang,
    webhook_url: String,
    webhook_uid: String,
}

pub async fn webhook_rfid_data(
    State(app): State<Arc<App>>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let uid = query.get("uid");
    let form = WebhookRfidData {
        lang: Lang::of_locale(&locale),
        webhook_url: value_of(&*app.db.client().await?, &WEBHOOK, uid).await?,
        webhook_uid: uid_text(uid),
    };
    html(&form, &locale)
}

/// POST `webhook_uid`, `webhook_url` (http or https): see [`save_url`].
pub async fn webhook_rfid_serialize(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    save_url(&app, &WEBHOOK, &form, "webhook_uid", "webhook_url").await
}

/// The address of a tag, saved under its UID; both required, the address
/// on the web ([`valid_url`]), else 400 (Django saved an empty UID, and
/// the UID for a missing address).
async fn save_url(
    app: &App,
    tags: &LocalTags,
    form: &HashMap<String, String>,
    uid_field: &str,
    url_field: &str,
) -> Result<Response, AppError> {
    let uid = form.get(uid_field).filter(|uid| !uid.is_empty());
    let url = form.get(url_field).filter(|url| valid_url(url));
    let (Some(uid), Some(url)) = (uid, url) else {
        return Ok(json_error(
            StatusCode::BAD_REQUEST,
            &format!("{uid_field} and {url_field} (http or https): missing or wrong"),
        ));
    };
    set_value(app, tags, uid, url).await?;
    Ok(axum::Json(json!({ "data": IN_LOCAL_DB })).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_json, body_text};

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn local_tags() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        let form = body_text(test.get("/nabradio/rfid-data").await?).await?;
        assert!(
            form.contains("name=\"radio_uid\" type=\"hidden\" value=\"None\""),
            "{form}"
        );
        let db = test.app.db.client().await?;
        let mut ids = Vec::new();
        for (name, url) in [
            ("FIP", "http://radio.example/fip.mp3"),
            ("Flux", "https://radio.example/flux"),
        ] {
            let row = db
                .query_one(
                    "INSERT INTO nabradio_station (name, url) VALUES ($1, $2) RETURNING id",
                    &[&name, &url],
                )
                .await?;
            ids.push(row.try_get::<_, i32>(0)?.to_string());
        }
        let fields = [
            ("radio_uid", "d0:02"),
            ("nabradio_station", ids[0].as_str()),
        ];
        let answer = test.post_form("/nabradio/rfid-data", &fields).await?;
        assert_eq!(
            body_json(answer).await?,
            json!({"data": "DATA_IN_LOCAL_DB"})
        );
        let fields = [
            ("radio_uid", "d0:03"),
            ("nabradio_station", ids[1].as_str()),
        ];
        test.post_form("/nabradio/rfid-data", &fields).await?;
        let form = body_text(test.get("/nabradio/rfid-data?uid=d0:02").await?).await?;
        assert!(
            form.contains(&format!(
                "<option value=\"{}\" selected>FIP</option>",
                ids[0]
            )),
            "{form}"
        );
        let row = db
            .query_one("SELECT json_data_base FROM nabradio_config", &[])
            .await?;
        let saved: Value = serde_json::from_str(&row.try_get::<_, String>(0)?)?;
        assert_eq!(
            saved,
            json!({"d0:02": "http://radio.example/fip.mp3", "d0:03": "https://radio.example/flux"})
        );

        let fields = [("ifttt_uid", "d0:04"), ("event_name", "my keys")];
        test.post_form("/nabiftttd/rfid-data", &fields).await?;
        let form = body_text(test.get("/nabiftttd/rfid-data?uid=d0:04").await?).await?;
        assert!(form.contains("value=\"my_keys\""), "{form}");
        let missing = test
            .post_form("/nabiftttd/rfid-data", &[("event_name", "x")])
            .await?;
        assert_eq!(missing.status(), StatusCode::BAD_REQUEST);
        let card = body_text(
            test.post_form("/nabiftttd/settings", &[("ifttt_key", "abc")])
                .await?,
        )
        .await?;
        assert!(card.contains("value=\"abc\""), "{card}");
        let form = body_text(test.get("/nabwebhook/rfid-data?uid=unknown").await?).await?;
        assert!(
            form.contains("name=\"webhook_url\" type=\"url\" class=\"data grow\" value=\"\""),
            "{form}"
        );
        Ok(())
    }

    /// The tags of the radio, the webhook and IFTTT: the UID, the address
    /// (http or https) or the event missing, refused before anything is
    /// written (no database here).
    #[tokio::test]
    async fn radio_webhook_sans_champs_refuses() -> anyhow::Result<()> {
        let test = TestApp::new(|_| {})?;
        for (url, fields) in [
            ("/nabradio/rfid-data", &[("radio_uid", "d0:02")][..]),
            ("/nabradio/rfid-data", &[("nabradio_station", "1")][..]),
            (
                "/nabradio/rfid-data",
                &[("radio_uid", ""), ("nabradio_station", "1")][..],
            ),
            (
                "/nabradio/rfid-data",
                &[("radio_uid", "d0:02"), ("nabradio_station", "fip")][..],
            ),
            (
                "/nabradio/rfid-data",
                &[
                    ("radio_uid", "d0:02"),
                    ("streaming_url", "https://radio.example/flux"),
                ][..],
            ),
            ("/nabwebhook/rfid-data", &[("webhook_uid", "d0:02")][..]),
            (
                "/nabwebhook/rfid-data",
                &[
                    ("webhook_uid", "d0:02"),
                    ("webhook_url", "ftp://serveur.example/"),
                ][..],
            ),
            ("/nabiftttd/rfid-data", &[("ifttt_uid", "d0:02")][..]),
            (
                "/nabiftttd/rfid-data",
                &[("ifttt_uid", "d0:02"), ("event_name", " ")][..],
            ),
            ("/nabiftttd/rfid-data", &[("event_name", "cles")][..]),
        ] {
            let refused = test.post_form(url, fields).await?;
            assert_eq!(
                refused.status(),
                StatusCode::BAD_REQUEST,
                "{url} {fields:?}"
            );
        }
        Ok(())
    }

    /// The tags of the clock, the weather, the magic 8 ball and the
    /// surprise: a form without its fields (sent before its rows were
    /// loaded) or with an unknown value is refused, no default written.
    #[tokio::test]
    async fn tags_sans_leurs_champs() -> anyhow::Result<()> {
        let test = TestApp::new(|_| {})?;
        for (url, fields, data) in [
            ("/nabclockd/rfid-data", &[("type", "wakeup")][..], "\u{1}"),
            (
                "/nabweatherd/rfid-data",
                &[("type", "tomorrow")][..],
                "\u{2}",
            ),
            ("/nab8balld/rfid-data", &[("lang", "fr_FR")][..], "\u{1}"),
            (
                "/nabsurprised/rfid-data",
                &[("lang", "default"), ("type", "carrot")][..],
                "\u{0}\u{1}",
            ),
        ] {
            let written = test.post_form(url, fields).await?;
            assert_eq!(body_json(written).await?, json!({ "data": data }), "{url}");
            let empty = test.post_form(url, &[]).await?;
            assert_eq!(empty.status(), StatusCode::BAD_REQUEST, "{url}");
            let unknown: Vec<(&str, &str)> = fields.iter().map(|(name, _)| (*name, "x")).collect();
            let unknown = test.post_form(url, &unknown).await?;
            assert_eq!(unknown.status(), StatusCode::BAD_REQUEST, "{url}");
        }
        Ok(())
    }
}
