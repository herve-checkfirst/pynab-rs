//! Login and logout (new: Django's interface had no password).

use std::sync::Arc;

use askama::Template;
use axum::extract::{Form, Query, State};
use axum::http::header::{LOCATION, SET_COOKIE};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use crate::app::{App, AppError, Statics, hostname, html};
use crate::auth::{expired_session_cookie, session_cookie};
use crate::i18n::{DEFAULT_LOCALE, Lang};

#[derive(Template)]
#[template(path = "login.html")]
struct Login {
    lang: Lang,
    statics: Statics,
    /// Name of the rabbit on the network (not its version: the page is
    /// public).
    hostname: String,
    password_set: bool,
    failed: bool,
    /// Back from a change of the password (System page).
    changed: bool,
}

/// The page, in the language of the rabbit if the database answers.
async fn render(app: &App, failed: bool, changed: bool) -> Result<Response, AppError> {
    let locale = match app.locale().await {
        Ok(locale) => locale,
        Err(_) => DEFAULT_LOCALE.to_owned(),
    };
    let login = Login {
        lang: Lang::of_locale(&locale),
        statics: Statics::of(&app.settings.static_dir),
        hostname: hostname(),
        password_set: app.auth.password_hash().is_some(),
        failed,
        changed,
    };
    html(&login, &locale)
}

/// A redirection (303) that sets the cookie of the session: a new one
/// (login), or an expired one (`expired_session_cookie`, after a change
/// of the password).
pub fn see_other(location: &'static str, cookie: &str) -> Response {
    (
        StatusCode::SEE_OTHER,
        [
            (LOCATION, location.to_owned()),
            (SET_COOKIE, cookie.to_owned()),
        ],
    )
        .into_response()
}

#[derive(Deserialize)]
pub struct LoginQuery {
    /// Back from a change of the password (`?changed=true`).
    #[serde(default)]
    changed: bool,
}

pub async fn page(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
    Query(query): Query<LoginQuery>,
) -> Result<Response, AppError> {
    let now = jiff::Timestamp::now().as_second();
    // Open (no password): nothing to log in to.
    if app.auth.is_open() || app.auth.session(&headers, now).is_some() {
        return Ok((StatusCode::SEE_OTHER, [(LOCATION, "/")]).into_response());
    }
    render(&app, false, query.changed).await
}

#[derive(Deserialize)]
pub struct LoginForm {
    #[serde(default)]
    password: String,
}

pub async fn login(
    State(app): State<Arc<App>>,
    Form(form): Form<LoginForm>,
) -> Result<Response, AppError> {
    if !app.auth.check_password(form.password).await {
        tracing::warn!("failed login");
        return render(&app, true, false).await;
    }
    let cookie = app.auth.new_session(jiff::Timestamp::now().as_second())?;
    Ok(see_other("/", &session_cookie(&cookie)))
}

pub async fn logout() -> Response {
    see_other("/login", &expired_session_cookie())
}
