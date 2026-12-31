//! The count of the rabbits (1.20; nabz: `src/census.rs`): the answer of
//! the owner, asked once (table `nabz_census`, migration 0028; NULL until
//! answered, and nabz sends nothing before a yes). The question is a box at
//! the top of the Rabbit page while it is not answered; the section « Count
//! the rabbits » of the System page shows the answer, and its switch
//! answers again. nabz reads the answer before each send: no reload.

use std::collections::HashMap;
use std::sync::Arc;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::http::StatusCode;
use axum::response::Response;
use tokio_postgres::Client;

use crate::app::{App, AppError, html, json_error};
use crate::auth::Session;
use crate::db;
use crate::i18n::Lang;

/// Where the answer is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// The box of the Rabbit page: once answered, it says what was noted.
    Home,
    /// The section of the System page.
    System,
}

#[derive(Template)]
#[template(path = "census.html")]
struct Card {
    lang: Lang,
    csrf_token: String,
    place: Place,
    /// None: not answered yet.
    answer: Option<bool>,
}

/// The answer of the owner: None, not answered yet.
async fn answer(db: &Client) -> anyhow::Result<Option<bool>> {
    db::singleton(db, "nabz_census").await?;
    let row = db
        .query_one("SELECT answer FROM nabz_census WHERE id = 1", &[])
        .await?;
    Ok(row.try_get(0)?)
}

/// The question is still to ask (the box of the Rabbit page). Unreadable (a
/// database not migrated yet): not asked, the page shows the rest.
pub async fn to_ask(db: &Client) -> bool {
    match answer(db).await {
        Ok(answer) => answer.is_none(),
        Err(error) => {
            tracing::warn!("nabz_census not read: {error:#}");
            false
        }
    }
}

/// Forgets the answer (the rabbit handed over to someone else): its next
/// owner is asked again, and nabz sends nothing until then.
pub async fn forget(app: &App) -> anyhow::Result<()> {
    app.db
        .client()
        .await?
        .execute("UPDATE nabz_census SET answer = NULL WHERE id = 1", &[])
        .await?;
    Ok(())
}

async fn render(
    app: &App,
    session: &Session,
    place: Place,
    answer: Option<bool>,
) -> Result<Response, AppError> {
    let card = app.card(session).await?;
    let page = Card {
        lang: card.lang,
        csrf_token: card.csrf_token,
        place,
        answer,
    };
    html(&page, &card.locale)
}

/// GET `/system-info/census`: the section of the System page.
pub async fn card(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    let answer = answer(&*app.db.client().await?).await?;
    render(&app, &session, Place::System, answer).await
}

/// POST `/system-info/census`, `answer=true|false`: the switch of the System
/// page, or a button of the box of the Rabbit page (`place=home`), which
/// then says what was noted.
pub async fn save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let answer = match form.get("answer").map(String::as_str) {
        Some("true") => true,
        Some("false") => false,
        _ => return Ok(json_error(StatusCode::BAD_REQUEST, "answer: true or false")),
    };
    let place = match form.get("place").map(String::as_str) {
        Some("home") => Place::Home,
        _ => Place::System,
    };
    let db = app.db.client().await?;
    db::singleton(&db, "nabz_census").await?;
    db.execute(
        "UPDATE nabz_census SET answer = $1 WHERE id = 1",
        &[&answer],
    )
    .await?;
    tracing::info!(answer, "count of the rabbits answered");
    render(&app, &session, place, Some(answer)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_text};

    async fn stored(test: &TestApp) -> anyhow::Result<Option<bool>> {
        let db = test.app.db.client().await?;
        Ok(db
            .query_one("SELECT answer FROM nabz_census WHERE id = 1", &[])
            .await?
            .try_get(0)?)
    }

    /// Not answered (a new database): the box of the Rabbit page asks, its
    /// two buttons alike, nothing checked; the System page says « not
    /// answered yet ». A yes from the box: noted, said, the box gone for
    /// good, the switch on; then no from the switch.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn asked_once() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        crate::db::set_locale(&*test.app.db.client().await?, "fr_FR").await?;
        let home = body_text(test.get("/").await?).await?;
        assert!(home.contains("Compter ce lapin ?"), "{home}");
        assert!(
            home.contains(
                "<button type=\"submit\" class=\"btn\" name=\"answer\" value=\"true\">Oui, compter ce lapin</button>"
            ),
            "{home}"
        );
        assert!(
            home.contains(
                "<button type=\"submit\" class=\"btn\" name=\"answer\" value=\"false\">Non merci</button>"
            ),
            "{home}"
        );
        assert!(home.contains("adresse IP de votre box"), "{home}");
        assert!(home.contains("docs/envois.md"), "{home}");
        let section = body_text(test.get("/system-info/census").await?).await?;
        assert!(
            section.contains("Pas encore répondu : le lapin n&#39;est pas compté."),
            "{section}"
        );
        assert!(!section.contains(" checked"), "{section}");
        assert_eq!(stored(&test).await?, None);

        let noted = test
            .post_form(
                "/system-info/census",
                &[("answer", "true"), ("place", "home")],
            )
            .await?;
        assert_eq!(noted.status(), StatusCode::OK);
        let noted = body_text(noted).await?;
        assert!(
            noted.contains("C&#39;est noté : ce lapin sera compté, une fois par jour."),
            "{noted}"
        );
        assert!(noted.contains("data-card-message"), "{noted}");
        assert_eq!(stored(&test).await?, Some(true));
        let home = body_text(test.get("/").await?).await?;
        assert!(!home.contains("Compter ce lapin ?"), "{home}");
        let section = body_text(test.get("/system-info/census").await?).await?;
        assert!(section.contains(" checked"), "{section}");
        assert!(!section.contains("Pas encore répondu"), "{section}");

        // The switch turned off: no, without a message of its own (the
        // toast « Saved. »).
        let off = body_text(
            test.post_form("/system-info/census", &[("answer", "false")])
                .await?,
        )
        .await?;
        assert!(
            !off.contains(" checked") && !off.contains("data-card-message"),
            "{off}"
        );
        assert_eq!(stored(&test).await?, Some(false));
        let noted = body_text(
            test.post_form(
                "/system-info/census",
                &[("answer", "false"), ("place", "home")],
            )
            .await?,
        )
        .await?;
        assert!(
            noted.contains("C&#39;est noté : ce lapin ne sera pas compté."),
            "{noted}"
        );
        Ok(())
    }

    /// Anything but true or false is refused, and changes nothing.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn answer_refused() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        for form in [&[("answer", "yes")][..], &[("answer", "")], &[]] {
            let refused = test.post_form("/system-info/census", form).await?;
            assert_eq!(refused.status(), StatusCode::BAD_REQUEST, "{form:?}");
        }
        assert_eq!(stored(&test).await?, None);
        // Without the CSRF token: refused, nothing noted.
        let (cookie, _) = test.login()?;
        let forged = axum::extract::Request::post("/system-info/census")
            .header("host", "lapin.local")
            .header("cookie", cookie)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(axum::body::Body::from("answer=true&place=home"))?;
        assert_eq!(test.send(forged).await?.status(), StatusCode::FORBIDDEN);
        assert_eq!(stored(&test).await?, None);
        Ok(())
    }

    /// The question of the Rabbit page: a heading of level 2 (under the h1
    /// of the page); the answer said is focused by nabz.js, so not a status
    /// as well (said twice). The note « not answered yet » describes the
    /// switch.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn the_question_as_read() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        let home = body_text(test.get("/").await?).await?;
        assert!(
            home.contains("<h2 class=\"label\" id=\"census-title\">"),
            "{home}"
        );
        let section = body_text(test.get("/system-info/census").await?).await?;
        assert!(
            section.contains("<p class=\"note\" id=\"census-unanswered\">"),
            "{section}"
        );
        assert!(
            section.contains("aria-describedby=\"census-unanswered\""),
            "{section}"
        );
        let noted = body_text(
            test.post_form(
                "/system-info/census",
                &[("answer", "true"), ("place", "home")],
            )
            .await?,
        )
        .await?;
        assert!(!noted.contains("role=\"status\""), "{noted}");
        let section = body_text(test.get("/system-info/census").await?).await?;
        assert!(!section.contains("census-unanswered"), "{section}");
        Ok(())
    }

    /// No table (a database not migrated yet): the Rabbit page shows the
    /// rest, without the question.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn no_table_no_question() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        let db = test.app.db.client().await?;
        db.batch_execute("ALTER TABLE nabz_census RENAME TO nabz_census_away")
            .await?;
        let home = test.get("/").await;
        // Put back before anything is checked: the other tests need it.
        db.batch_execute("ALTER TABLE nabz_census_away RENAME TO nabz_census")
            .await?;
        let home = home?;
        assert_eq!(home.status(), StatusCode::OK);
        let home = body_text(home).await?;
        assert!(!home.contains("census-question"), "{home}");
        assert!(home.contains("rabbit-status"), "{home}");
        Ok(())
    }
}
