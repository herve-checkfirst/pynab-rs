//! Help pages, in the frame of the other pages: the help, the
//! animations of the weather and of the air quality, and the history of the
//! Nabaztag.

use std::sync::Arc;

use askama::Template;
use axum::Extension;
use axum::extract::State;
use axum::response::Response;

use crate::app::{App, AppError, Page, html};
use crate::auth::Session;

#[derive(Template)]
#[template(path = "help.html")]
struct Help {
    page: Page,
}

#[derive(Template)]
#[template(path = "history.html")]
struct History {
    page: Page,
}

#[derive(Template)]
#[template(path = "nabweatherd/animations-help.html")]
struct WeatherHelp {
    page: Page,
}

#[derive(Template)]
#[template(path = "nabairqualityd/animations-help.html")]
struct AirHelp {
    page: Page,
}

pub async fn help(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let page = app.page(&locale, &session, "/help/");
    html(&Help { page }, &locale)
}

pub async fn history(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let page = app.page(&locale, &session, "/history/");
    html(&History { page }, &locale)
}

pub async fn weather(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let page = app.page(&locale, &session, "/help/weather");
    html(&WeatherHelp { page }, &locale)
}

pub async fn air_quality(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let page = app.page(&locale, &session, "/help/airquality");
    html(&AirHelp { page }, &locale)
}

#[cfg(test)]
mod tests {
    use crate::app::tests::{TestApp, body_text};

    /// The help pages are in the frame of the others (navigation bar),
    /// load nothing from another site, and speak of nabz.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn help_in_the_frame() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        for uri in ["/help/", "/help/weather", "/help/airquality"] {
            let page = body_text(test.get(uri).await?).await?;
            assert!(page.contains("href=\"/services/\""), "{uri}: no navigation");
            assert!(page.contains("/logout"), "{uri}");
            assert!(
                !page.contains("src=\"http"),
                "{uri}: a script from another site"
            );
        }
        let help = body_text(test.get("/help/").await?).await?;
        assert!(help.contains("Commandes vocales"), "{help}");
        assert!(help.contains("pynab-rs"));
        assert!(!help.contains("twitter.com") && !help.contains("pynab_cli"));
        Ok(())
    }

    /// The History page, in French and in English: in the menu of every
    /// page, with no script or picture of its own; each note [n] leads to
    /// a source or a note of the page, each source opens apart.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn history_in_french_and_in_english() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        for (locale, title, entry) in [
            (
                "fr_FR",
                "<h1>Petite histoire du Nabaztag</h1>",
                ">L&#39;histoire du Nabaztag</a>",
            ),
            (
                "en_US",
                "<h1>A Short History of the Nabaztag</h1>",
                ">History</a>",
            ),
        ] {
            crate::db::set_locale(&*test.app.db.client().await?, locale).await?;
            let response = test.get("/history/").await?;
            assert_eq!(response.status(), axum::http::StatusCode::OK, "{locale}");
            let page = body_text(response).await?;
            assert!(page.contains(title), "{locale}: {page}");
            assert!(
                page.contains(&format!(
                    "<a href=\"/history/\" aria-current=\"page\"{entry}"
                )),
                "{locale}: {page}"
            );
            let help = body_text(test.get("/help/").await?).await?;
            assert!(
                help.contains(&format!("<a href=\"/history/\"{entry}")),
                "{locale}"
            );
            // The theme before the first paint, and nabz.js: no script of its own.
            assert_eq!(page.matches("<script").count(), 2, "{locale}");
            assert!(!page.contains("<img"), "{locale}");

            let notes: Vec<&str> = page
                .split("href=\"#")
                .skip(1)
                .filter_map(|rest| rest.split('"').next())
                .collect();
            assert!(notes.len() > 50, "{locale}: {} notes", notes.len());
            for note in &notes {
                assert!(
                    page.contains(&format!("id=\"{note}\"")),
                    "{locale}: no target for #{note}"
                );
            }
            for target in (1..=9)
                .map(|n| format!("source-{n}"))
                .chain(["a", "b", "c"].map(|letter| format!("note-{letter}")))
            {
                assert!(
                    notes.contains(&target.as_str()),
                    "{locale}: {target} never cited"
                );
            }
            let outside = page.matches("href=\"https://").count();
            assert!(outside >= 9, "{locale}");
            assert_eq!(
                page.matches("target=\"_blank\" rel=\"noopener noreferrer\"")
                    .count(),
                outside,
                "{locale}: {page}"
            );
        }
        Ok(())
    }
}
