//! Help pages, in the frame of the other pages: the help, and the
//! animations of the weather and of the air quality.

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
}
