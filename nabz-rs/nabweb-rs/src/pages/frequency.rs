//! The twin cards of the surprises (pynab: nabsurprised/views.py) and of the
//! tai chi (pynab: nabtaichid/views.py): a frequency, and a button "now" (PUT) that
//! makes nabz play at once. Surprise tags hold a language and a theme
//! (pynab: nabsurprised/rfid_data.py); tai chi tags hold nothing.

use std::collections::HashMap;
use std::sync::Arc;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use serde_json::json;
use tokio_postgres::Client;

use crate::app::{App, AppError, html, json_error, json_ok, refused_asleep};
use crate::auth::Session;
use crate::db;
use crate::i18n::Lang;
use crate::pages::eightball::{TAG_LANGUAGES, tag_data, tag_language, tag_language_byte};

/// A service with a frequency (table `<service>_config`).
struct Kind {
    service: &'static str,
    frequency: &'static str,
    next: &'static str,
}

const SURPRISE: Kind = Kind {
    service: "nabsurprised",
    frequency: "surprise_frequency",
    next: "next_surprise",
};
const TAICHI: Kind = Kind {
    service: "nabtaichid",
    frequency: "taichi_frequency",
    next: "next_taichi",
};

async fn load(db: &Client, kind: &Kind) -> Result<i32, AppError> {
    db::singleton(db, &format!("{}_config", kind.service)).await?;
    let select = format!(
        "SELECT {} FROM {}_config WHERE id = 1",
        kind.frequency, kind.service
    );
    Ok(db.query_one(&select, &[]).await?.try_get(0)?)
}

/// POST: the frequency of the form (Django failed without it, or if it
/// was not a number).
async fn save(
    app: &App,
    kind: &Kind,
    form: &HashMap<String, String>,
) -> Result<Result<i32, Response>, AppError> {
    let field = kind.frequency;
    let Some(frequency) = form
        .get(field)
        .and_then(|value| value.trim().parse::<i32>().ok())
    else {
        let message = format!("{field}: a number");
        return Ok(Err(json_error(StatusCode::BAD_REQUEST, &message)));
    };
    let db = app.db.client().await?;
    load(&db, kind).await?;
    let update = format!(
        "UPDATE {}_config SET {field} = $1 WHERE id = 1",
        kind.service
    );
    db.execute(&update, &[&frequency]).await?;
    app.privileged.reload(kind.service).await;
    Ok(Ok(frequency))
}

/// PUT: due now (refused while the rabbit sleeps).
async fn now(app: &App, kind: &Kind) -> Result<Response, AppError> {
    if let Some(refused) = refused_asleep(app).await {
        return Ok(refused);
    }
    let db = app.db.client().await?;
    load(&db, kind).await?;
    let update = format!(
        "UPDATE {}_config SET {} = now() WHERE id = 1",
        kind.service, kind.next
    );
    db.execute(&update, &[]).await?;
    app.privileged.reload(kind.service).await;
    Ok(json_ok(json!({})))
}

#[derive(Template)]
#[template(path = "nabsurprised/settings.html")]
struct SurpriseSettings {
    lang: Lang,
    csrf_token: String,
    config: SurpriseConfig,
}

struct SurpriseConfig {
    surprise_frequency: i32,
}

async fn render_surprise(
    app: &App,
    session: &Session,
    surprise_frequency: i32,
) -> Result<Response, AppError> {
    let card = app.card(session).await?;
    let settings = SurpriseSettings {
        lang: card.lang,
        csrf_token: card.csrf_token,
        config: SurpriseConfig { surprise_frequency },
    };
    html(&settings, &card.locale)
}

pub async fn surprise_settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    let frequency = load(&*app.db.client().await?, &SURPRISE).await?;
    render_surprise(&app, &session, frequency).await
}

pub async fn surprise_save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    match save(&app, &SURPRISE, &form).await? {
        Ok(frequency) => render_surprise(&app, &session, frequency).await,
        Err(refused) => Ok(refused),
    }
}

pub async fn surprise_now(State(app): State<Arc<App>>) -> Result<Response, AppError> {
    now(&app, &SURPRISE).await
}

/// Themes of the surprise tags, by code.
const THEMES: [&str; 5] = ["surprise", "carrot", "birthday", "autopromo", "02-14"];

#[derive(Template)]
#[template(path = "nabsurprised/rfid-data.html")]
struct SurpriseRfidData {
    lang: Lang,
    tag_lang: &'static str,
    kind: &'static str,
}

/// Language and theme of a tag (two bytes; otherwise the defaults).
fn surprise_tag(data: &[u8]) -> (&'static str, &'static str) {
    match data {
        [language, theme, ..] => (
            tag_language(Some(*language)),
            THEMES
                .get(usize::from(*theme))
                .copied()
                .unwrap_or("surprise"),
        ),
        _ => ("default", "surprise"),
    }
}

pub async fn surprise_rfid_data(
    State(app): State<Arc<App>>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let data = query.get("data").map_or(&[][..], |data| data.as_bytes());
    let (tag_lang, kind) = surprise_tag(data);
    let form = SurpriseRfidData {
        lang: Lang::of_locale(&locale),
        tag_lang,
        kind,
    };
    html(&form, &locale)
}

pub async fn surprise_rfid_serialize(Form(form): Form<HashMap<String, String>>) -> Response {
    let chosen = |field, allowed: &[&str]| crate::pages::tags::chosen(&form, field, allowed);
    let (language, theme) = match (chosen("lang", &TAG_LANGUAGES), chosen("type", &THEMES)) {
        (Ok(language), Ok(theme)) => (language, theme),
        (Err(refused), _) | (_, Err(refused)) => return refused.into_response(),
    };
    let theme = THEMES
        .iter()
        .position(|known| *known == theme)
        .and_then(|index| u8::try_from(index).ok())
        .unwrap_or(0);
    axum::Json(json!({ "data": tag_data(&[tag_language_byte(language), theme]) })).into_response()
}

#[derive(Template)]
#[template(path = "nabtaichid/settings.html")]
struct TaichiSettings {
    lang: Lang,
    csrf_token: String,
    config: TaichiConfig,
}

struct TaichiConfig {
    taichi_frequency: i32,
}

async fn render_taichi(
    app: &App,
    session: &Session,
    taichi_frequency: i32,
) -> Result<Response, AppError> {
    let card = app.card(session).await?;
    let settings = TaichiSettings {
        lang: card.lang,
        csrf_token: card.csrf_token,
        config: TaichiConfig { taichi_frequency },
    };
    html(&settings, &card.locale)
}

pub async fn taichi_settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    let frequency = load(&*app.db.client().await?, &TAICHI).await?;
    render_taichi(&app, &session, frequency).await
}

pub async fn taichi_save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    match save(&app, &TAICHI, &form).await? {
        Ok(frequency) => render_taichi(&app, &session, frequency).await,
        Err(refused) => Ok(refused),
    }
}

pub async fn taichi_now(State(app): State<Arc<App>>) -> Result<Response, AppError> {
    now(&app, &TAICHI).await
}

#[derive(Template)]
#[template(path = "nabtaichid/rfid-data.html")]
struct TaichiRfidData;

/// Tai chi tags hold nothing: a constant form.
pub async fn taichi_rfid_data() -> Result<Response, AppError> {
    Ok(Html(TaichiRfidData.render()?).into_response())
}

pub async fn taichi_rfid_serialize() -> axum::Json<serde_json::Value> {
    axum::Json(json!({ "data": "" }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_json, body_text};

    /// Asleep, the rabbit would drop the action after a minute: refused
    /// with what to do, before the database. Another state (playing), or a
    /// state that cannot be read (nabd absent): the action goes on (here,
    /// to the database that is missing).
    #[tokio::test]
    async fn now_refused_while_asleep() -> anyhow::Result<()> {
        for state in ["asleep", "playing", "absent"] {
            let (address, _packets) = if state == "absent" {
                // Nothing listens there: NotRunning.
                ("127.0.0.1:9".to_owned(), None)
            } else {
                let (address, packets) = crate::nabd::tests::fake_nabd(state, None).await?;
                (address, Some(packets))
            };
            let test = TestApp::new(|settings| settings.nabd = address)?;
            for uri in [
                "/nabtaichid/settings",
                "/nabsurprised/settings",
                "/nabairqualityd/settings",
                "/nabbirthdayd/settings",
            ] {
                let request = test.request("PUT", uri)?.body(axum::body::Body::empty())?;
                let response = test.send(request).await?;
                if state == "asleep" {
                    assert_eq!(response.status(), StatusCode::CONFLICT, "{uri}");
                    let answer = body_json(response).await?;
                    assert_eq!(answer["status"], "error", "{uri}");
                    assert_eq!(
                        answer["message"],
                        Lang::of_locale(crate::i18n::DEFAULT_LOCALE).t(crate::app::ASLEEP),
                        "{uri}"
                    );
                } else {
                    assert_ne!(response.status(), StatusCode::CONFLICT, "{uri}");
                }
            }
            let request = test
                .request("PUT", "/nabweatherd/settings")?
                .header("content-type", "application/x-www-form-urlencoded")
                .body(axum::body::Body::from("type=today"))?;
            let status = test.send(request).await?.status();
            assert_eq!(
                status == StatusCode::CONFLICT,
                state == "asleep",
                "weather {state}"
            );
        }
        Ok(())
    }

    /// Asleep, with the database: refused, and the next time of the
    /// service is left as it was (nothing written, nothing reloaded).
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn now_refused_while_asleep_writes_nothing() -> anyhow::Result<()> {
        let (address, _packets) = crate::nabd::tests::fake_nabd("asleep", None).await?;
        let test = TestApp::with_database(|settings| settings.nabd = address).await?;
        let db = test.app.db.client().await?;
        for (uri, select) in [
            (
                "/nabtaichid/settings",
                "SELECT next_taichi::text FROM nabtaichid_config",
            ),
            (
                "/nabsurprised/settings",
                "SELECT next_surprise::text FROM nabsurprised_config",
            ),
        ] {
            // A new database has no row yet: none before, none after.
            let read = || async {
                db.query_opt(select, &[])
                    .await?
                    .map(|row| row.try_get::<_, Option<String>>(0))
                    .transpose()
                    .map_err(anyhow::Error::from)
            };
            let before = read().await?;
            let request = test.request("PUT", uri)?.body(axum::body::Body::empty())?;
            assert_eq!(
                test.send(request).await?.status(),
                StatusCode::CONFLICT,
                "{uri}"
            );
            let after = read().await?;
            assert_eq!(after, before, "{uri}");
        }
        Ok(())
    }

    #[test]
    fn surprise_tags() {
        assert_eq!(surprise_tag(&[1, 4]), ("fr_FR", "02-14"));
        assert_eq!(surprise_tag(&[1]), ("default", "surprise"));
        assert_eq!(surprise_tag(&[20, 20]), ("default", "surprise"));
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn cards() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        let card = body_text(test.get("/nabsurprised/settings").await?).await?;
        assert!(card.contains("<option value=\"30\" selected>"), "{card}");
        let card = body_text(
            test.post_form("/nabsurprised/settings", &[("surprise_frequency", "125")])
                .await?,
        )
        .await?;
        assert!(card.contains("<option value=\"125\" selected>"));
        let refused = test
            .post_form("/nabtaichid/settings", &[("taichi_frequency", "often")])
            .await?;
        assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
        let request = test
            .request("PUT", "/nabtaichid/settings")?
            .body(axum::body::Body::empty())?;
        assert_eq!(
            body_json(test.send(request).await?).await?,
            json!({"status": "ok"})
        );
        let db = test.app.db.client().await?;
        let row = db
            .query_one(
                "SELECT taichi_frequency, next_taichi IS NOT NULL FROM nabtaichid_config",
                &[],
            )
            .await?;
        assert_eq!(
            (row.try_get::<_, i32>(0)?, row.try_get::<_, bool>(1)?),
            (30, true)
        );

        let tag = body_text(test.get("/nabsurprised/rfid-data?data=%03%01").await?).await?;
        assert!(tag.contains("<option value=\"en_US\" selected>"), "{tag}");
        assert!(tag.contains("<option value=\"carrot\" selected>"), "{tag}");
        let data = test
            .post_form(
                "/nabsurprised/rfid-data",
                &[("lang", "ja_JP"), ("type", "birthday")],
            )
            .await?;
        assert_eq!(body_json(data).await?, json!({"data": "\u{7}\u{2}"}));
        let tag = body_text(test.get("/nabtaichid/rfid-data").await?).await?;
        assert_eq!(
            tag.trim(),
            "<input type=\"hidden\" name=\"appdata\" value=\"\">"
        );
        Ok(())
    }
}
