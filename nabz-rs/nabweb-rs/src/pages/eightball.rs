//! Card of the magic 8 ball (pynab: nab8balld/views.py): on or off; its
//! tags hold a language (pynab: nab8balld/rfid_data.py).

use std::collections::HashMap;
use std::sync::Arc;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;
use tokio_postgres::Client;

use crate::app::{App, AppError, html, json_error};
use crate::auth::Session;
use crate::db;
use crate::i18n::Lang;

/// Languages of the tags, by code (byte): 0 is the rabbit's language.
pub const TAG_LANGUAGES: [&str; 9] = [
    "default", "fr_FR", "de_DE", "en_US", "en_GB", "it_IT", "es_ES", "ja_JP", "pt_BR",
];

/// Language of a tag from its byte (unknown: the rabbit's).
pub fn tag_language(byte: Option<u8>) -> &'static str {
    byte.and_then(|byte| TAG_LANGUAGES.get(usize::from(byte)))
        .copied()
        .unwrap_or("default")
}

/// Byte of a tag language (unknown: 0, the rabbit's).
pub fn tag_language_byte(code: &str) -> u8 {
    TAG_LANGUAGES
        .iter()
        .position(|known| *known == code)
        .and_then(|index| u8::try_from(index).ok())
        .unwrap_or(0)
}

/// Text of tag data: the bytes as characters, as Django sends them.
pub fn tag_data(bytes: &[u8]) -> String {
    bytes.iter().map(|&byte| char::from(byte)).collect()
}

#[derive(Template)]
#[template(path = "nab8balld/settings.html")]
struct Settings {
    lang: Lang,
    csrf_token: String,
    config: Config,
}

struct Config {
    enabled: bool,
}

async fn load(db: &Client) -> Result<Config, AppError> {
    db::singleton(
        db,
        "INSERT INTO nab8balld_config (id, enabled) VALUES (1, true) ON CONFLICT (id) DO NOTHING",
    )
    .await?;
    let row = db
        .query_one("SELECT enabled FROM nab8balld_config WHERE id = 1", &[])
        .await?;
    Ok(Config {
        enabled: row.try_get(0)?,
    })
}

async fn render(app: &App, session: &Session, config: Config) -> Result<Response, AppError> {
    let card = app.card(session).await?;
    let settings = Settings {
        lang: card.lang,
        csrf_token: card.csrf_token,
        config,
    };
    html(&settings, &card.locale)
}

pub async fn settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    let config = load(&*app.db.client().await?).await?;
    render(&app, &session, config).await
}

pub async fn save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    // Django failed (500) without the field.
    let Some(enabled) = form.get("enabled") else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "enabled: missing"));
    };
    let enabled = enabled == "true";
    let db = app.db.client().await?;
    load(&db).await?;
    db.execute(
        "UPDATE nab8balld_config SET enabled = $1 WHERE id = 1",
        &[&enabled],
    )
    .await?;
    app.privileged.reload("nab8balld").await;
    render(&app, &session, Config { enabled }).await
}

#[derive(Template)]
#[template(path = "nab8balld/rfid-data.html")]
struct RfidData {
    lang: Lang,
    tag_lang: &'static str,
}

pub async fn rfid_data(
    State(app): State<Arc<App>>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let data = query.get("data").map_or(&[][..], |data| data.as_bytes());
    let form = RfidData {
        lang: Lang::of_locale(&locale),
        tag_lang: tag_language(data.first().copied()),
    };
    html(&form, &locale)
}

pub async fn rfid_serialize(Form(form): Form<HashMap<String, String>>) -> Response {
    match crate::pages::tags::chosen(&form, "lang", &TAG_LANGUAGES) {
        Ok(code) => {
            axum::Json(json!({ "data": tag_data(&[tag_language_byte(code)]) })).into_response()
        }
        Err(refused) => refused.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_json, body_text};

    /// Every language a tag may hold is offered by its form, and the one
    /// of the tag read is selected: a tag in Japanese stays so once
    /// written again.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn huit_ball_langue_du_tag_conservee() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        for (byte, code) in TAG_LANGUAGES.iter().enumerate() {
            let form = body_text(
                test.get(&format!("/nab8balld/rfid-data?data=%{byte:02X}"))
                    .await?,
            )
            .await?;
            let selected = format!("<option value=\"{code}\" selected>");
            assert!(form.contains(&selected), "{code}: {form}");
            assert_eq!(form.matches(" selected>").count(), 1, "{code}: {form}");
        }
        Ok(())
    }

    #[test]
    fn tag_languages() {
        assert_eq!(tag_language(Some(4)), "en_GB");
        assert_eq!(tag_language(Some(9)), "default");
        assert_eq!(tag_language(None), "default");
        assert_eq!(tag_language_byte("pt_BR"), 8);
        assert_eq!(tag_language_byte("xx"), 0);
        assert_eq!(tag_data(&[1, 4]), "\u{1}\u{4}");
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn card() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        let card = body_text(test.get("/nab8balld/settings").await?).await?;
        assert!(card.contains("data-bool data-autosave checked>"), "{card}");
        let card = body_text(
            test.post_form("/nab8balld/settings", &[("enabled", "false")])
                .await?,
        )
        .await?;
        assert!(card.contains("data-bool data-autosave>"), "{card}");
        let response = test.post_form("/nab8balld/settings", &[]).await?;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let tag = body_text(test.get("/nab8balld/rfid-data?data=%02").await?).await?;
        assert!(tag.contains("<option value=\"de_DE\" selected>"), "{tag}");
        let data = test
            .post_form("/nab8balld/rfid-data", &[("lang", "es_ES")])
            .await?;
        assert_eq!(body_json(data).await?, json!({"data": "\u{6}"}));
        Ok(())
    }
}
