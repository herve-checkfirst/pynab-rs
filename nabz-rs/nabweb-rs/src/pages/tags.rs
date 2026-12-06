//! Applications whose tags keep their data on the rabbit, indexed by the
//! UID of the tag (`json_data_base`, a JSON object `{uid: value}`), the tag
//! itself holding `DATA_IN_LOCAL_DB`: IFTTT (event name, with a settings
//! card for the key), radio (stream URL) and webhook (URL to call)
//! (pynab: views.py and rfid_data.py of nabiftttd, nabradio, nabwebhook).

use std::collections::HashMap;
use std::sync::Arc;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::{Map, Value, json};
use tokio_postgres::Client;

use crate::app::{App, AppError, html, json_error};
use crate::auth::Session;
use crate::db;
use crate::i18n::Lang;

pub const IN_LOCAL_DB: &str = "DATA_IN_LOCAL_DB";

/// An application with a `json_data_base` (and a text column defaulting to
/// "", unused by the tags).
struct LocalTags {
    service: &'static str,
    column: &'static str,
}

const IFTTT: LocalTags = LocalTags {
    service: "nabiftttd",
    column: "ifttt_key",
};
const RADIO: LocalTags = LocalTags {
    service: "nabradio",
    column: "streaming_url",
};
const WEBHOOK: LocalTags = LocalTags {
    service: "nabwebhook",
    column: "webhook_url",
};

async fn ensure(db: &Client, tags: &LocalTags) -> Result<(), AppError> {
    let insert = format!(
        "INSERT INTO {}_config (id, {}, json_data_base) VALUES (1, '', '') ON CONFLICT (id) DO NOTHING",
        tags.service, tags.column
    );
    db::singleton(db, &insert).await?;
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

/// Saves the value of a tag. Concurrent writes of two tags lose one: the
/// object is read and written back whole, as with Django.
async fn set_value(app: &App, tags: &LocalTags, uid: &str, value: &str) -> Result<(), AppError> {
    let db = app.db.client().await?;
    let mut values = values(&db, tags).await?;
    values.insert(uid.to_owned(), Value::String(value.to_owned()));
    let update = format!(
        "UPDATE {}_config SET json_data_base = $1 WHERE id = 1",
        tags.service
    );
    db.execute(&update, &[&Value::Object(values).to_string()])
        .await?;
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
            ifttt_key: key.unwrap_or_else(|| "None".to_owned()),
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

/// POST `ifttt_uid`, `event_name` (spaces become `_`; absent: the UID).
pub async fn ifttt_rfid_serialize(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    // Django failed (500) without the UID.
    let Some(uid) = form.get("ifttt_uid") else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "ifttt_uid: missing"));
    };
    let event = form
        .get("event_name")
        .map_or_else(|| uid.clone(), |event| event.replace(' ', "_"));
    set_value(&app, &IFTTT, uid, &event).await?;
    Ok(axum::Json(json!({ "data": IN_LOCAL_DB })).into_response())
}

#[derive(Template)]
#[template(path = "nabradio/rfid-data.html")]
struct RadioRfidData {
    lang: Lang,
    streaming_url: String,
    radio_uid: String,
}

pub async fn radio_rfid_data(
    State(app): State<Arc<App>>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let uid = query.get("uid");
    let form = RadioRfidData {
        lang: Lang::of_locale(&locale),
        streaming_url: value_of(&*app.db.client().await?, &RADIO, uid).await?,
        radio_uid: uid_text(uid),
    };
    html(&form, &locale)
}

/// POST `radio_uid` (absent: ""), `streaming_url` (absent: the UID).
pub async fn radio_rfid_serialize(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    save_url(&app, &RADIO, &form, "radio_uid", "streaming_url").await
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

pub async fn webhook_rfid_serialize(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    save_url(&app, &WEBHOOK, &form, "webhook_uid", "webhook_url").await
}

async fn save_url(
    app: &App,
    tags: &LocalTags,
    form: &HashMap<String, String>,
    uid_field: &str,
    url_field: &str,
) -> Result<Response, AppError> {
    let uid = form.get(uid_field).cloned().unwrap_or_default();
    let url = form.get(url_field).cloned().unwrap_or_else(|| uid.clone());
    set_value(app, tags, &uid, &url).await?;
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
            form.contains(
                "name=\"radio_uid\" type=\"hidden\" class=\"form-control\" value=\"None\""
            ),
            "{form}"
        );
        let fields = [
            ("radio_uid", "d0:02"),
            ("streaming_url", "http://radio.example/fip.mp3"),
        ];
        let answer = test.post_form("/nabradio/rfid-data", &fields).await?;
        assert_eq!(
            body_json(answer).await?,
            json!({"data": "DATA_IN_LOCAL_DB"})
        );
        test.post_form("/nabradio/rfid-data", &[("radio_uid", "d0:03")])
            .await?;
        let form = body_text(test.get("/nabradio/rfid-data?uid=d0:02").await?).await?;
        assert!(
            form.contains("value=\"http://radio.example/fip.mp3\""),
            "{form}"
        );
        let db = test.app.db.client().await?;
        let row = db
            .query_one("SELECT json_data_base FROM nabradio_config", &[])
            .await?;
        let saved: Value = serde_json::from_str(&row.try_get::<_, String>(0)?)?;
        assert_eq!(
            saved,
            json!({"d0:02": "http://radio.example/fip.mp3", "d0:03": "d0:03"})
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
            form.contains("name=\"webhook_url\" type=\"text\" class=\"form-control\" value=\"\""),
            "{form}"
        );
        Ok(())
    }
}
