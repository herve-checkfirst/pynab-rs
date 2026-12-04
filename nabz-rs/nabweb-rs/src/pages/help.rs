//! Help pages (`TemplateView` of `nabweb/urls.py`): the help, and the
//! animations of the weather and of the air quality.

use std::sync::Arc;

use askama::Template;
use axum::extract::State;
use axum::response::Response;

use crate::app::{App, AppError, html};
use crate::i18n::Lang;

#[derive(Template)]
#[template(path = "help.html")]
struct Help {
    lang: Lang,
    path: &'static str,
}

#[derive(Template)]
#[template(path = "nabweatherd/animations-help.html")]
struct WeatherHelp {
    lang: Lang,
    path: &'static str,
}

#[derive(Template)]
#[template(path = "nabairqualityd/animations-help.html")]
struct AirHelp {
    lang: Lang,
    path: &'static str,
}

pub async fn help(State(app): State<Arc<App>>) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    html(
        &Help {
            lang: Lang::of_locale(&locale),
            path: "/help/",
        },
        &locale,
    )
}

pub async fn weather(State(app): State<Arc<App>>) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    html(
        &WeatherHelp {
            lang: Lang::of_locale(&locale),
            path: "/help/weather",
        },
        &locale,
    )
}

pub async fn air_quality(State(app): State<Arc<App>>) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    html(
        &AirHelp {
            lang: Lang::of_locale(&locale),
            path: "/help/airquality",
        },
        &locale,
    )
}
