//! Card of Mastodon (pynab: nabmastodond/views.py, pairing.py), on the home
//! page: connection of the rabbit's account (OAuth), then "wedding" with
//! another rabbit by direct messages. nabz listens to the messages.
//!
//! The calls of the library Mastodon.py 1.5.1 are made here: `POST
//! /api/v1/apps`, the authorization URL, `POST /oauth/token`, `GET
//! /api/v1/accounts/verify_credentials`, `POST /api/v1/statuses`.
//!
//! Corrections: Django's error answers raised an error themselves (500
//! HTML), they are now the JSON meant; the OAuth callback, reached from the
//! instance (the session cookie, SameSite=Strict, is not sent then), works
//! without login but checks the `state` it gave.

use std::collections::HashMap;
use std::sync::Arc;

use askama::Template;
use axum::Extension;
use axum::body::Bytes;
use axum::extract::{Form, Query, State};
use axum::http::StatusCode;
use axum::http::header::LOCATION;
use axum::response::{IntoResponse, Response};
use jiff::Timestamp;
use serde_json::{Value, json};
use tokio_postgres::Client;

use crate::app::{App, AppError, html, json_error};
use crate::auth::Session;
use crate::db;
use crate::http::json_limited;
use crate::i18n::{Html, Lang};

const SCOPES: &str = "read write follow push";
const CALLBACK: &str = "/nabmastodond/oauthcb";
/// The address of pynab that ends every message: part of the protocol, it
/// must never change (`docs/protocole-mastodon.md`); also in nabz, which
/// reads the messages.
const PAIRING_URL: &str = "https://github.com/nabaztag2018/pynab";

/// Messages of the pairing protocol (`docs/protocole-mastodon.md`).
fn protocol_message(kind: &str) -> String {
    let text = match kind {
        "proposal" => "Would you accept to be my spouse? (NabPairing Proposal",
        "acceptation" => "Oh yes, I do accept to be your spouse (NabPairing Acceptation",
        "rejection" => "Sorry, I cannot be your spouse right now (NabPairing Rejection",
        _ => "I think we should split. Can we skip the lawyers? (NabPairing Divorce",
    };
    format!("{text} - {PAIRING_URL})")
}

/// `https://instance/@name` of `name@instance` or `@name@instance`.
fn profile_url(handle: &str) -> Option<String> {
    let parts: Vec<&str> = handle.split('@').collect();
    match parts.as_slice() {
        [name, instance] | ["", name, instance] => Some(format!("https://{instance}/@{name}")),
        _ => None,
    }
}

/// The settings of the card.
struct Config {
    instance: String,
    client_id: Option<String>,
    client_secret: Option<String>,
    redirect_uri: Option<String>,
    access_token: Option<String>,
    username: Option<String>,
    display_name: Option<String>,
    avatar: Option<String>,
    spouse_handle: Option<String>,
    spouse_pairing_state: Option<String>,
}

async fn load(db: &Client) -> Result<Config, AppError> {
    db::singleton(db, "nabmastodond_config").await?;
    let row = db
        .query_one(
            "SELECT instance, client_id, client_secret, redirect_uri, access_token, username, \
             display_name, avatar, spouse_handle, spouse_pairing_state FROM nabmastodond_config WHERE id = 1",
            &[],
        )
        .await?;
    Ok(Config {
        instance: row.try_get(0)?,
        client_id: row.try_get(1)?,
        client_secret: row.try_get(2)?,
        redirect_uri: row.try_get(3)?,
        access_token: row.try_get(4)?,
        username: row.try_get(5)?,
        display_name: row.try_get(6)?,
        avatar: row.try_get(7)?,
        spouse_handle: row.try_get(8)?,
        spouse_pairing_state: row.try_get(9)?,
    })
}

/// Forgets the account and the spouse (`reset_access_token`).
async fn reset_access_token(db: &Client) -> Result<(), AppError> {
    db.execute(
        "UPDATE nabmastodond_config SET access_token = NULL, username = NULL, display_name = NULL, \
         avatar = NULL, spouse_handle = NULL, spouse_pairing_state = NULL, spouse_pairing_date = NULL, \
         spouse_left_ear_position = NULL, spouse_right_ear_position = NULL, \
         last_processed_status_id = NULL, last_processed_status_date = NULL WHERE id = 1",
        &[],
    )
    .await?;
    Ok(())
}

/// What the template shows.
struct View {
    connected: bool,
    has_username: bool,
    has_display_name: bool,
    instance: String,
    username: String,
    display_name: String,
    avatar: String,
    /// none, proposed, waiting_approval, married (or another, unknown).
    state: String,
    spouse_handle: String,
}

#[derive(Template)]
#[template(path = "nabmastodond/settings.html")]
struct Settings {
    lang: Lang,
    csrf_token: String,
    config: View,
    /// The questions of the confirmation dialogs, as text.
    cancel_question: String,
    proposed_text: Html,
    received_text: Html,
    divorce_question: String,
    married_text: Html,
    /// Married in the Warren, or a code of the Warren under way (1.17): a
    /// rabbit has one spouse, so no proposal here (nabz does not answer
    /// those received); why, and where to change it.
    married_in_warren: Option<String>,
    /// The state of the wedding is the answer of the action just done (a
    /// proposal sent, a proposal accepted): marked as the message of the
    /// card only then (nabz.js, `data-card-message`), not after a reload.
    answered: bool,
}

/// The text of a message of ours, its tags removed (a link around the
/// handle): for a dialog, which shows text.
fn without_tags(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            c if !in_tag => text.push(c),
            _ => {}
        }
    }
    text
}

/// Why this rabbit cannot marry on Mastodon (1.17: a rabbit has one
/// spouse), told: married in the Warren (`SQL_WARREN_WEDDING`, as nabz
/// reads it), or a code of the Warren under way that may marry it (one it
/// gave to marry, or one it typed, whatever it makes). None: free.
async fn married_in_warren(db: &Client, lang: Lang) -> Result<Option<String>, AppError> {
    let row = db
        .query_one(
            &format!(
                "SELECT (SELECT w.name FROM ({}) AS w (name, at)), \
                 EXISTS (SELECT 1 FROM nabwarrend_config WHERE id = 1 \
                 AND pairing_expires > now() AND (pairing_role = 'accept' \
                 OR (pairing_role = 'propose' AND pairing_intent = 'marry')))",
                nabpresence::warren::SQL_WARREN_WEDDING
            ),
            &[],
        )
        .await?;
    let spouse: Option<String> = row.try_get(0)?;
    let pairing: bool = row.try_get(1)?;
    Ok(match spouse {
        Some(spouse) => Some(crate::i18n::interpolate(
            lang.t("Already married in the Warren (with %(name)s): a rabbit has one spouse only. To marry on Mastodon, divorce first in the Warren row."),
            &[("name", crate::pages::warren::shown(lang, &spouse))],
        )),
        None if pairing => Some(
            lang.t("A code of the Warren is under way: a rabbit has one spouse only. To marry on Mastodon, wait for its end or cancel it in the Warren row.")
                .to_owned(),
        ),
        None => None,
    })
}

async fn render(app: &App, session: &Session, answered: bool) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let config = load(&db).await?;
    let card = app.card(session).await?;
    let lang = card.lang;
    // NULL columns are empty (Django showed "None", an image at "None" for the avatar).
    let or_empty = |value: &Option<String>| value.clone().unwrap_or_default();
    let handle = or_empty(&config.spouse_handle);
    // Django failed (500) on a handle it could not read.
    let url = profile_url(&handle).unwrap_or_else(|| "#".to_owned());
    let spouse = [
        ("spouse_handle", handle.as_str()),
        ("profile_url", url.as_str()),
    ];
    let link = r#"<a href="%(profile_url)s" target="_blank">%(spouse_handle)s</a>"#;
    let message = |text: &str| lang.blocktrans(&text.replace("{link}", link), spouse);
    let question = |text: &str| {
        without_tags(&crate::i18n::interpolate(
            lang.t(&text.replace("{link}", link)),
            &spouse,
        ))
    };
    // Shown only to a rabbit single on Mastodon: a wedding or a proposal
    // there is shown as it is.
    let married_in_warren = if config.spouse_pairing_state.is_none() {
        married_in_warren(&db, lang).await?
    } else {
        None
    };
    let settings = Settings {
        married_in_warren,
        csrf_token: card.csrf_token,
        cancel_question: question("Really cancel proposal to {link}?"),
        proposed_text: message(
            "You sent a proposal to your friend {link}. They have yet to accept it.",
        ),
        received_text: message("You received a proposal from {link}. Do you want to accept it?"),
        divorce_question: question("Really divorce from {link}?"),
        married_text: message(
            "This Nabaztag is married to {link}. Married Nabaztags have a special ear-based relationship.",
        ),
        config: View {
            connected: config
                .access_token
                .as_deref()
                .is_some_and(|token| !token.is_empty()),
            has_username: config
                .username
                .as_deref()
                .is_some_and(|name| !name.is_empty()),
            has_display_name: config
                .display_name
                .as_deref()
                .is_some_and(|name| !name.is_empty()),
            username: or_empty(&config.username),
            display_name: or_empty(&config.display_name),
            avatar: or_empty(&config.avatar),
            state: config
                .spouse_pairing_state
                .clone()
                .unwrap_or_else(|| "none".to_owned()),
            spouse_handle: handle,
            instance: config.instance,
        },
        answered,
        lang,
    };
    html(&settings, &card.locale)
}

pub async fn settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    render(&app, &session, false).await
}

/// Base URL of an instance.
fn base(app: &App, instance: &str) -> String {
    format!("{}://{instance}", app.settings.mastodon_scheme)
}

/// A JSON answer of the instance, or the error as text.
async fn answer(request: reqwest::RequestBuilder) -> Result<(u16, Value), String> {
    let response = request
        .send()
        .await
        .map_err(|error| error.without_url().to_string())?;
    let status = response.status().as_u16();
    let body: Value = json_limited(response)
        .await
        .map_err(|error| format!("HTTP {status}: {error}"))?;
    if !(200..300).contains(&status) {
        let error = body["error"].as_str().unwrap_or("error");
        return Err(format!("HTTP {status}: {error}"));
    }
    Ok((status, body))
}

/// The `state` of the OAuth flow: signed, so the callback knows it started
/// here.
fn oauth_state(app: &App, client_id: &str) -> String {
    app.auth.sign("mastodon-oauth", client_id)
}

/// POST `instance`, `location` (the page): registers the application on the
/// instance if needed, and answers the URL of its authorization page.
pub async fn connect(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let (Some(location), Some(instance)) = (form.get("location"), form.get("instance")) else {
        return Ok(json_error(
            StatusCode::BAD_REQUEST,
            "location, instance: missing",
        ));
    };
    let Some((scheme, rest)) = location.split_once("://") else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "location: a URL"));
    };
    let netloc = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let redirect_uri = format!("{scheme}://{netloc}{CALLBACK}");
    let db = app.db.client().await?;
    let mut config = load(&db).await?;
    if config.instance != *instance || config.redirect_uri.as_deref() != Some(redirect_uri.as_str())
    {
        config.client_id = None;
        config.client_secret = None;
        config.redirect_uri = None;
        config.instance = instance.clone();
    }
    let client_id = match (config.client_id, config.client_secret) {
        (Some(client_id), Some(_)) => client_id,
        _ => {
            let request = app
                .http
                .post(format!("{}/api/v1/apps", base(&app, instance)))
                .form(&[
                    ("client_name", "nabmastodond"),
                    ("scopes", SCOPES),
                    ("redirect_uris", &redirect_uri),
                ]);
            let created = answer(request).await.and_then(|(_, body)| {
                let field = |name: &str| body[name].as_str().map(str::to_owned);
                field("client_id")
                    .zip(field("client_secret"))
                    .ok_or_else(|| "unexpected answer".to_owned())
            });
            let (client_id, client_secret) = match created {
                Ok(created) => created,
                Err(message) => {
                    let body =
                        json!({"status": "error", "code": "MastodonError", "message": message});
                    return Ok(
                        (StatusCode::INTERNAL_SERVER_ERROR, axum::Json(body)).into_response()
                    );
                }
            };
            db.execute(
                "UPDATE nabmastodond_config SET instance = $1, client_id = $2, client_secret = $3, \
                 redirect_uri = $4 WHERE id = 1",
                &[instance, &client_id, &client_secret, &redirect_uri],
            )
            .await?;
            reset_access_token(&db).await?;
            client_id
        }
    };
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", &client_id)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("scope", SCOPES)
        .append_pair("force_login", "False")
        .append_pair("state", &oauth_state(&app, &client_id))
        .finish();
    let request_url = format!("{}/oauth/authorize?{query}", base(&app, instance));
    Ok(axum::Json(json!({"status": "ok", "request_url": request_url})).into_response())
}

/// DELETE: disconnects the account.
pub async fn disconnect(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    load(&db).await?;
    reset_access_token(&db).await?;
    app.privileged.reload("nabmastodond").await;
    render(&app, &session, false).await
}

/// GET `?code=…&state=…`, from the instance: the token of the account.
/// Always back to the line of Mastodon on the Services page (the anchor
/// opens it), which shows the result.
pub async fn oauth_callback(
    State(app): State<Arc<App>>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let back = (StatusCode::FOUND, [(LOCATION, "/services/#nabmastodond")]).into_response();
    let Some(code) = query.get("code") else {
        return Ok(back);
    };
    let db = app.db.client().await?;
    let config = load(&db).await?;
    let (Some(client_id), Some(client_secret)) = (&config.client_id, &config.client_secret) else {
        return Ok(back);
    };
    let state = query.get("state").map_or("", String::as_str);
    if !app.auth.verify("mastodon-oauth", client_id, state) {
        tracing::warn!("Mastodon callback with a wrong state: ignored");
        return Ok(back);
    }
    let request = app
        .http
        .post(format!("{}/oauth/token", base(&app, &config.instance)))
        .form(&[
            ("code", code.as_str()),
            (
                "redirect_uri",
                config.redirect_uri.as_deref().unwrap_or_default(),
            ),
            ("grant_type", "authorization_code"),
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("scope", SCOPES),
        ]);
    match answer(request).await {
        Ok((_, body)) if body["access_token"].is_string() => {
            db.execute(
                "UPDATE nabmastodond_config SET access_token = $1, last_processed_status_date = now() WHERE id = 1",
                &[&body["access_token"].as_str()],
            )
            .await?;
            app.privileged.reload("nabmastodond").await;
        }
        Ok(_) => tracing::warn!("Mastodon login: no token"),
        Err(error) => tracing::warn!("Mastodon login: {error}"),
    }
    Ok(back)
}

/// GET: updates the account shown (name, avatar) from the instance.
pub async fn login(State(app): State<Arc<App>>) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let config = load(&db).await?;
    let Some(token) = config
        .access_token
        .as_deref()
        .filter(|token| !token.is_empty())
    else {
        let body = json!({"status": "error", "result": "not_found"});
        return Ok((StatusCode::NOT_FOUND, axum::Json(body)).into_response());
    };
    let url = format!(
        "{}/api/v1/accounts/verify_credentials",
        base(&app, &config.instance)
    );
    let account = match answer(app.http.get(url).bearer_auth(token)).await {
        Ok((_, account)) => account,
        Err(message) if message.starts_with("HTTP 401") => {
            reset_access_token(&db).await?;
            app.privileged.reload("nabmastodond").await;
            let body = json!({"status": "error", "result": "unauthorized", "message": message});
            return Ok((StatusCode::UNAUTHORIZED, axum::Json(body)).into_response());
        }
        Err(message) => {
            let body = json!({"status": "error", "message": message});
            return Ok((StatusCode::INTERNAL_SERVER_ERROR, axum::Json(body)).into_response());
        }
    };
    let field = |name: &str| account[name].as_str().map(str::to_owned);
    let fresh = (field("username"), field("display_name"), field("avatar"));
    if fresh == (config.username, config.display_name, config.avatar) {
        return Ok(axum::Json(json!({"status": "ok", "result": "not_modified"})).into_response());
    }
    db.execute(
        "UPDATE nabmastodond_config SET username = $1, display_name = $2, avatar = $3 WHERE id = 1",
        &[&fresh.0, &fresh.1, &fresh.2],
    )
    .await?;
    Ok(axum::Json(json!({"status": "ok", "result": "updated"})).into_response())
}

/// Sends a message of the protocol to `target`, in direct message; returns
/// its date.
async fn send_dm(
    app: &App,
    config: &Config,
    target: &str,
    kind: &str,
) -> Result<Timestamp, String> {
    let url = format!("{}/api/v1/statuses", base(app, &config.instance));
    let status = format!("@{target} {}", protocol_message(kind));
    let request = app
        .http
        .post(url)
        .bearer_auth(config.access_token.as_deref().unwrap_or_default())
        .form(&[("status", status.as_str()), ("visibility", "direct")]);
    let (_, body) = answer(request).await?;
    Ok(body["created_at"]
        .as_str()
        .and_then(|date| date.parse().ok())
        .unwrap_or_else(Timestamp::now))
}

/// The `spouse` of a JSON body.
fn spouse_of(body: &[u8]) -> Option<String> {
    serde_json::from_slice::<Value>(body).ok()?["spouse"]
        .as_str()
        .map(str::to_owned)
}

fn mastodon_error(message: &str) -> Response {
    json_error(StatusCode::BAD_GATEWAY, message)
}

/// PUT `{"spouse": "name[@instance]"}`: proposes.
pub async fn propose(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    body: Bytes,
) -> Result<Response, AppError> {
    let Some(spouse) = spouse_of(&body) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "spouse: missing"));
    };
    let db = app.db.client().await?;
    let config = load(&db).await?;
    // The form is hidden then; a second tab or a request by hand is refused.
    if let Some(why) = married_in_warren(&db, Lang::of_locale(&app.locale().await?)).await? {
        return Ok(json_error(StatusCode::CONFLICT, &why));
    }
    if config.spouse_pairing_state.is_none() {
        // "@name@instance" is accepted by the form: Django then wrote "@@…".
        let spouse = spouse.trim_start_matches('@');
        let spouse = if spouse.contains('@') {
            spouse.to_owned()
        } else {
            format!("{spouse}@{}", config.instance)
        };
        let date = match send_dm(&app, &config, &spouse, "proposal").await {
            Ok(date) => date,
            Err(message) => return Ok(mastodon_error(&message)),
        };
        db.execute(
            "UPDATE nabmastodond_config SET spouse_pairing_date = $1, spouse_pairing_state = 'proposed', \
             spouse_handle = $2 WHERE id = 1",
            &[&date, &spouse],
        )
        .await?;
        app.privileged.reload("nabmastodond").await;
    }
    render(&app, &session, true).await
}

/// POST `accept=true|false`, `spouse`: answers a proposal.
pub async fn answer_proposal(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let (Some(accept), Some(spouse)) = (form.get("accept"), form.get("spouse")) else {
        return Ok(json_error(
            StatusCode::BAD_REQUEST,
            "accept, spouse: missing",
        ));
    };
    let db = app.db.client().await?;
    let config = load(&db).await?;
    if config.spouse_pairing_state.as_deref() == Some("waiting_approval")
        && config.spouse_handle.as_ref() == Some(spouse)
    {
        if accept == "true" {
            if let Some(why) = married_in_warren(&db, Lang::of_locale(&app.locale().await?)).await?
            {
                return Ok(json_error(StatusCode::CONFLICT, &why));
            }
            let date = match send_dm(&app, &config, spouse, "acceptation").await {
                Ok(date) => date,
                Err(message) => return Ok(mastodon_error(&message)),
            };
            // The date of the wedding, for its anniversaries
            // (`mastodon_wed_at`, milliseconds; nabz writes it too when the
            // other rabbit accepts).
            db.execute(
                "WITH wed AS (UPDATE nabwarrend_config SET mastodon_wed_at = $2 WHERE id = 1) \
                 UPDATE nabmastodond_config SET spouse_pairing_date = $1, \
                 spouse_pairing_state = 'married' WHERE id = 1",
                &[&date, &date.as_millisecond()],
            )
            .await?;
        } else {
            if let Err(message) = send_dm(&app, &config, spouse, "rejection").await {
                return Ok(mastodon_error(&message));
            }
            forget_spouse(&db).await?;
        }
        app.privileged.reload("nabmastodond").await;
    }
    // Accepted: the wedding shown is the answer; refused, the card goes back to its first state,
    // with nothing to say (the form sets data-no-saved-toast).
    render(&app, &session, true).await
}

async fn forget_spouse(db: &Client) -> Result<(), AppError> {
    db.execute(
        "UPDATE nabmastodond_config SET spouse_pairing_date = NULL, spouse_pairing_state = NULL, \
         spouse_handle = NULL WHERE id = 1",
        &[],
    )
    .await?;
    Ok(())
}

/// DELETE `{"spouse": …}`: cancels a proposal, or divorces.
pub async fn divorce(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    body: Bytes,
) -> Result<Response, AppError> {
    let Some(spouse) = spouse_of(&body) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "spouse: missing"));
    };
    let db = app.db.client().await?;
    let config = load(&db).await?;
    let state = config.spouse_pairing_state.as_deref();
    if matches!(state, Some("married" | "proposed"))
        && config.spouse_handle.as_ref() == Some(&spouse)
    {
        if let Err(message) = send_dm(&app, &config, &spouse, "divorce").await {
            return Ok(mastodon_error(&message));
        }
        forget_spouse(&db).await?;
        app.privileged.reload("nabmastodond").await;
    }
    render(&app, &session, false).await
}

#[cfg(test)]
mod tests {
    #[test]
    fn questions_without_tags() {
        assert_eq!(
            super::without_tags(r#"Divorce from <a href="https://x/@a">a@x</a>?"#),
            "Divorce from a@x?"
        );
        assert_eq!(super::without_tags("a < b"), "a ");
        assert_eq!(super::without_tags("no tag"), "no tag");
    }

    /// The card of a rabbit connected, its wedding in `state`.
    fn settings(state: &str, answered: bool) -> super::Settings {
        super::Settings {
            lang: crate::i18n::Lang::of_locale("en_US"),
            csrf_token: "token".to_owned(),
            config: super::View {
                connected: true,
                has_username: true,
                has_display_name: false,
                instance: "mastodon.example".to_owned(),
                username: "lapin".to_owned(),
                display_name: String::new(),
                avatar: String::new(),
                state: state.to_owned(),
                spouse_handle: "ami@mastodon.example".to_owned(),
            },
            cancel_question: "Cancel?".to_owned(),
            proposed_text: crate::i18n::Html("Proposed.".to_owned()),
            received_text: crate::i18n::Html("Received.".to_owned()),
            divorce_question: "Divorce?".to_owned(),
            married_text: crate::i18n::Html("Married.".to_owned()),
            married_in_warren: None,
            answered,
        }
    }

    /// The state of the wedding is the message of the card only as the
    /// answer of the action just done; a proposal received never is (no
    /// action of this page made it), and its Accept / Reject form says no
    /// "Saved.".
    #[test]
    fn wedding_marked_only_as_an_answer() -> anyhow::Result<()> {
        use askama::Template;
        let card = |state: &str, answered: bool| settings(state, answered).render();
        for state in ["proposed", "married"] {
            assert!(card(state, true)?.contains("data-card-message"), "{state}");
            assert!(
                !card(state, false)?.contains("data-card-message"),
                "{state}"
            );
        }
        let received = card("waiting_approval", true)?;
        assert!(!received.contains("data-card-message"), "{received}");
        assert!(received.contains("data-no-saved-toast"), "{received}");
        Ok(())
    }

    /// Married in the Warren: no proposal here.
    #[test]
    fn one_spouse_only() -> anyhow::Result<()> {
        use askama::Template;
        let mut card = settings("none", false);
        assert!(card.render()?.contains("propose-form"));
        card.married_in_warren = Some("Married in the Warren.".to_owned());
        let html = card.render()?;
        assert!(!html.contains("propose-form") && html.contains("Married in the Warren."));
        for msgid in [
            "Already married in the Warren (with %(name)s): a rabbit has one spouse only. To marry on Mastodon, divorce first in the Warren row.",
            "A code of the Warren is under way: a rabbit has one spouse only. To marry on Mastodon, wait for its end or cancel it in the Warren row.",
        ] {
            assert!(crate::i18n::has_french(msgid), "{msgid}");
        }
        Ok(())
    }

    use super::*;
    use crate::app::tests::{TestApp, body_json, body_text};
    use crate::http::tests::serve;
    use axum::body::Body;
    use axum::routing::{get, post};
    use std::sync::Mutex;

    #[test]
    fn profiles_and_messages() {
        assert_eq!(
            profile_url("lapin@mastodon.social").as_deref(),
            Some("https://mastodon.social/@lapin")
        );
        assert_eq!(
            profile_url("@lapin@mastodon.social").as_deref(),
            Some("https://mastodon.social/@lapin")
        );
        assert_eq!(profile_url("lapin"), None);
        assert_eq!(
            protocol_message("divorce"),
            "I think we should split. Can we skip the lawyers? \
             (NabPairing Divorce - https://github.com/nabaztag2018/pynab)"
        );
    }

    /// A fake instance; the statuses posted are kept in `posted`.
    async fn fake_instance(posted: Arc<Mutex<Vec<String>>>) -> anyhow::Result<String> {
        let routes = axum::Router::new()
            .route(
                "/api/v1/apps",
                post(|| async { axum::Json(json!({"client_id": "cid", "client_secret": "secret"})) }),
            )
            .route("/oauth/token", post(|| async { axum::Json(json!({"access_token": "tok", "scope": SCOPES})) }))
            .route(
                "/api/v1/accounts/verify_credentials",
                get(|| async { axum::Json(json!({"username": "lapin", "display_name": "Lapin", "avatar": "https://x/a.png"})) }),
            )
            .route(
                "/api/v1/statuses",
                post(move |Form(form): Form<HashMap<String, String>>| async move {
                    if let Ok(mut posted) = posted.lock() {
                        posted.push(form.get("status").cloned().unwrap_or_default());
                    }
                    axum::Json(json!({"created_at": "2026-03-05T10:00:00.000Z"}))
                }),
            );
        serve(routes).await
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn connect_and_marry() -> anyhow::Result<()> {
        let posted = Arc::new(Mutex::new(Vec::new()));
        let instance = fake_instance(Arc::clone(&posted)).await?;
        let test =
            TestApp::with_database(|settings| settings.mastodon_scheme = "http".into()).await?;
        let db = test.app.db.client().await?;
        crate::db::set_locale(&db, "en_US").await?;

        let fields = [
            ("instance", instance.as_str()),
            ("location", "http://lapin.local/"),
        ];
        let answer = body_json(test.post_form("/nabmastodond/connect", &fields).await?).await?;
        assert_eq!(answer["status"], "ok");
        let url = answer["request_url"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        assert!(url.contains("client_id=cid&response_type=code&redirect_uri=http%3A%2F%2Flapin.local%2Fnabmastodond%2Foauthcb"), "{url}");
        let state = url
            .rsplit_once("state=")
            .map(|(_, state)| state.to_owned())
            .unwrap_or_default();

        // The callback, without session: a wrong state is ignored.
        let callback = |state: &str| {
            Request::get(format!("/nabmastodond/oauthcb?code=c0de&state={state}"))
                .body(Body::empty())
        };
        use axum::extract::Request;
        let back = test.send(callback("forged")?).await?;
        assert_eq!(back.status(), StatusCode::FOUND);
        assert_eq!(
            back.headers()[axum::http::header::LOCATION],
            "/services/#nabmastodond"
        );
        let token: Option<String> = db
            .query_one("SELECT access_token FROM nabmastodond_config", &[])
            .await?
            .try_get(0)?;
        assert_eq!(token, None);
        test.send(callback(&state)?).await?;
        let token: Option<String> = db
            .query_one("SELECT access_token FROM nabmastodond_config", &[])
            .await?
            .try_get(0)?;
        assert_eq!(token.as_deref(), Some("tok"));

        assert_eq!(
            body_json(test.get("/nabmastodond/login").await?).await?,
            json!({"status": "ok", "result": "updated"})
        );
        assert_eq!(
            body_json(test.get("/nabmastodond/login").await?).await?["result"],
            "not_modified"
        );

        let propose = test
            .request("PUT", "/nabmastodond/wedding")?
            .body(Body::from(r#"{"spouse": "@pom@ailleurs.social"}"#))?;
        let card = body_text(test.send(propose).await?).await?;
        assert!(
            card.contains(
                "You sent a proposal to your friend <a href=\"https://ailleurs.social/@pom\""
            ),
            "{card}"
        );
        db.execute(
            "UPDATE nabmastodond_config SET spouse_pairing_state = 'waiting_approval'",
            &[],
        )
        .await?;
        let accept = [("accept", "true"), ("spouse", "pom@ailleurs.social")];
        let card = body_text(test.post_form("/nabmastodond/wedding", &accept).await?).await?;
        assert!(card.contains("This Nabaztag is married to"), "{card}");
        // The date of the wedding kept for its anniversaries: that of the
        // message of acceptation.
        let wed_at: Option<i64> = db
            .query_one("SELECT mastodon_wed_at FROM nabwarrend_config", &[])
            .await?
            .try_get(0)?;
        assert_eq!(wed_at, Some(1_772_704_800_000));
        let divorce = test
            .request("DELETE", "/nabmastodond/wedding")?
            .body(Body::from(r#"{"spouse": "pom@ailleurs.social"}"#))?;
        let card = body_text(test.send(divorce).await?).await?;
        assert!(card.contains("propose-form"), "{card}");
        let statuses = posted
            .lock()
            .map(|posted| posted.clone())
            .unwrap_or_default();
        assert_eq!(statuses.len(), 3);
        assert!(
            statuses[0].starts_with("@pom@ailleurs.social Would you accept"),
            "{statuses:?}"
        );

        // Married in the Warren, then a code of the Warren under way: a
        // proposal refused by the route itself (a second tab, a request by
        // hand), no message sent, the state left as it was; the same for a
        // proposal received and accepted.
        let propose = || -> anyhow::Result<_> {
            Ok(test
                .request("PUT", "/nabmastodond/wedding")?
                .body(Body::from(r#"{"spouse": "eve@m.example"}"#))?)
        };
        let state = || async {
            db.query_one("SELECT spouse_pairing_state FROM nabmastodond_config", &[])
                .await?
                .try_get::<_, Option<String>>(0)
        };
        db.batch_execute(
            "UPDATE nabwarrend_config SET public_key = repeat('a', 64), wed_at = 1777809600000; \
             INSERT INTO nabwarrend_member VALUES (repeat('b', 64), 'Caramel', true, 1, 'spouse')",
        )
        .await?;
        let card = body_text(test.get("/nabmastodond/settings").await?).await?;
        assert!(
            !card.contains("propose-form")
                && card.contains("Already married in the Warren (with Caramel)"),
            "{card}"
        );
        let refused = test.send(propose()?).await?;
        assert_eq!(refused.status(), StatusCode::CONFLICT);
        let refused = body_json(refused).await?;
        assert!(
            refused["message"]
                .as_str()
                .is_some_and(|message| message.contains("divorce first in the Warren row")),
            "{refused}"
        );
        assert_eq!(state().await?, None);
        db.batch_execute(
            "DELETE FROM nabwarrend_member; UPDATE nabwarrend_config SET wed_at = NULL, \
             pairing_role = 'propose', pairing_intent = 'marry', pairing_code = 'a-b-c-d', \
             pairing_state = 'waiting', pairing_expires = now() + interval '5 minutes'",
        )
        .await?;
        let refused = test.send(propose()?).await?;
        assert_eq!(refused.status(), StatusCode::CONFLICT);
        assert_eq!(state().await?, None);
        db.batch_execute(
            "UPDATE nabmastodond_config SET spouse_pairing_state = 'waiting_approval', \
             spouse_handle = 'eve@m.example'",
        )
        .await?;
        let accept = [("accept", "true"), ("spouse", "eve@m.example")];
        let refused = test.post_form("/nabmastodond/wedding", &accept).await?;
        assert_eq!(refused.status(), StatusCode::CONFLICT);
        assert_eq!(state().await?.as_deref(), Some("waiting_approval"));
        // A code to give for a crush is no marriage: free again.
        db.batch_execute(
            "UPDATE nabwarrend_config SET pairing_intent = 'crush'; \
             UPDATE nabmastodond_config SET spouse_pairing_state = NULL, spouse_handle = NULL",
        )
        .await?;
        assert!(
            body_text(test.get("/nabmastodond/settings").await?)
                .await?
                .contains("propose-form")
        );
        assert_eq!(
            posted.lock().map(|posted| posted.len()).unwrap_or_default(),
            3
        );

        let disconnect = test
            .request("DELETE", "/nabmastodond/connect")?
            .body(Body::empty())?;
        let card = body_text(test.send(disconnect).await?).await?;
        assert!(
            card.contains("form action=\"/nabmastodond/connect\""),
            "{card}"
        );
        let missing = test.get("/nabmastodond/login").await?;
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
        Ok(())
    }
}
