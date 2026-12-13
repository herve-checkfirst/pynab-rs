//! Card of the messages (pynab: nabmessagesd/views.py): enrolment on a voice
//! server, poll interval, messages written to other rabbits, last messages
//! received. Client of the server (pynab: nabmessagesd/client.py); the
//! server speaks French (texte, nom, jeton…).

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::response::Response;
use jiff::Timestamp;
use nabvoices::{MAX_TEXT, Tone};
use serde_json::{Value, json};
use tokio_postgres::Client;

use crate::app::{App, AppError, html, json_ok};
use crate::auth::Session;
use crate::dates;
use crate::db;
use crate::http::{MAX_JSON_BYTES, read_limited};
use crate::i18n::{Html, Lang, interpolate};
use crate::pages::scheduled;

const API: &str = "/api/v1";
const RABBIT_NAME_MAX_LENGTH: usize = 60;
const POLL_MINUTES: std::ops::RangeInclusive<i32> = 1..=1440;
/// Received messages in the card ("Last messages"), the latest first.
const LAST_MESSAGES: i64 = 10;
/// Of them, those shown at once; the older ones are folded.
const SHOWN_MESSAGES: usize = 3;
const ALL_RABBITS: &str = "all";
/// NABZ-XXXX-XXXX-XXXX without dashes (the server accepts both).
const CODE_MIN_LENGTH: usize = 16;

/// Host on a private network: plain http is accepted there.
fn is_private(host: &str) -> bool {
    if host == "localhost"
        || [".local", ".lan", ".vpn"]
            .iter()
            .any(|end| host.ends_with(end))
    {
        return true;
    }
    match host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<IpAddr>()
    {
        Ok(IpAddr::V4(ip)) => ip.is_private() || ip.is_loopback() || ip.is_link_local(),
        Ok(IpAddr::V6(ip)) => {
            let first = ip.segments()[0];
            ip.is_loopback() || first & 0xfe00 == 0xfc00 || first & 0xffc0 == 0xfe80
        }
        Err(_) => false,
    }
}

/// Base URL of a server (`https://host[:port]`), without path: plain http
/// only on a private network (the token would travel in clear).
pub fn normalize_url(url: &str) -> Option<String> {
    let (scheme, rest) = url.trim().split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (netloc, tail) = rest.split_at(end);
    if !(tail.is_empty() || tail == "/") {
        return None;
    }
    let host_port = netloc.rsplit_once('@').map_or(netloc, |(_, host)| host);
    let host = if host_port.starts_with('[') {
        host_port.split_inclusive(']').next().unwrap_or(host_port)
    } else {
        host_port.split(':').next().unwrap_or(host_port)
    }
    .to_ascii_lowercase();
    match scheme.as_str() {
        _ if host.is_empty() => None,
        "https" => Some(format!("https://{netloc}")),
        "http" if is_private(&host) => Some(format!("http://{netloc}")),
        _ => None,
    }
}

/// The tone of the form; absent or empty: the normal one (a page loaded
/// before the choice existed), unknown: None.
pub fn tone_of_field(value: &str) -> Option<Tone> {
    if value.is_empty() {
        return Some(Tone::Normal);
    }
    Tone::from_name(value)
}

/// A refusal of the server, or no answer.
#[derive(Debug, PartialEq)]
pub struct ServerError(String);

impl std::fmt::Display for ServerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Error message of the server (FastAPI: a text, or a list of errors).
fn detail(body: &[u8]) -> String {
    let short = |text: String| text.chars().take(200).collect::<String>();
    match serde_json::from_slice::<Value>(body) {
        Ok(Value::Object(object)) => match object.get("detail") {
            Some(Value::Array(items)) => short(
                items
                    .iter()
                    .map(|item| match item.get("msg") {
                        Some(Value::String(message)) => message.clone(),
                        _ => item.to_string(),
                    })
                    .collect::<Vec<_>>()
                    .join("; "),
            ),
            Some(Value::String(text)) => short(text.clone()),
            Some(other) => short(other.to_string()),
            None => String::new(),
        },
        _ => short(String::from_utf8_lossy(body).into_owned()),
    }
}

/// Calls the server; returns its JSON object.
async fn call(
    app: &App,
    method: reqwest::Method,
    url: String,
    token: Option<&str>,
    body: Option<Value>,
) -> Result<serde_json::Map<String, Value>, ServerError> {
    let mut request = app.http.request(method, url);
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    if let Some(body) = body {
        request = request.json(&body);
    }
    let mut response = request
        .send()
        .await
        .map_err(|error| ServerError(format!("server unreachable: {}", error.without_url())))?;
    let status = response.status().as_u16();
    let body = read_limited(&mut response, MAX_JSON_BYTES)
        .await
        .map_err(|error| ServerError(format!("server unreachable: {error}")))?;
    if status >= 300 {
        return Err(ServerError(format!("HTTP {status}: {}", detail(&body))));
    }
    match serde_json::from_slice(&body) {
        Ok(Value::Object(object)) => Ok(object),
        Ok(_) => Err(ServerError("unexpected answer".into())),
        Err(_) => Err(ServerError("unexpected answer (not JSON)".into())),
    }
}

fn unexpected() -> ServerError {
    ServerError("unexpected answer".into())
}

/// Exchanges a one-time code for the token of this rabbit: (id, name, token).
async fn enrol(
    app: &App,
    server: &str,
    code: &str,
    name: &str,
) -> Result<(i32, String, String), ServerError> {
    let body = json!({"code": code, "nom": name});
    let answer = call(
        app,
        reqwest::Method::POST,
        format!("{server}{API}/enrolement"),
        None,
        Some(body),
    )
    .await?;
    let id = answer
        .get("lapin_id")
        .and_then(Value::as_i64)
        .and_then(|id| i32::try_from(id).ok());
    let text = |field: &str| answer.get(field).and_then(Value::as_str).map(str::to_owned);
    match (id, text("nom"), text("jeton")) {
        (Some(id), Some(name), Some(token)) => Ok((id, name, token)),
        _ => Err(unexpected()),
    }
}

/// The rabbits that can receive a message: (id, name).
async fn list_rabbits(
    app: &App,
    server: &str,
    token: &str,
) -> Result<Vec<(i64, String)>, ServerError> {
    let answer = call(
        app,
        reqwest::Method::GET,
        format!("{server}{API}/lapins"),
        Some(token),
        None,
    )
    .await?;
    let rabbits = answer
        .get("lapins")
        .and_then(Value::as_array)
        .ok_or_else(unexpected)?;
    rabbits
        .iter()
        .map(|rabbit| {
            let id = rabbit.get("id").and_then(Value::as_i64);
            let name = rabbit.get("nom").and_then(Value::as_str);
            id.zip(name)
                .map(|(id, name)| (id, name.to_owned()))
                .ok_or_else(unexpected)
        })
        .collect()
}

/// Body of `POST /messages`. The tone is sent only when it is not the
/// normal one: a server older than the field still accepts every message
/// said normally (nothing tells how it would treat an unknown field).
fn message_body(text: &str, rabbits: Option<Vec<i64>>, tone: Tone) -> Value {
    let mut body = json!({"texte": text, "lapins": rabbits});
    if !tone.is_normal() {
        body["ton"] = Value::from(tone.as_str());
    }
    body
}

/// Writes a message to these rabbits (None: every rabbit), in this tone.
async fn send_message(
    app: &App,
    server: &str,
    token: &str,
    text: &str,
    rabbits: Option<Vec<i64>>,
    tone: Tone,
) -> Result<(), ServerError> {
    let body = message_body(text, rabbits, tone);
    let answer = call(
        app,
        reqwest::Method::POST,
        format!("{server}{API}/messages"),
        Some(token),
        Some(body),
    )
    .await?;
    answer
        .get("id")
        .and_then(Value::as_i64)
        .map(|_| ())
        .ok_or_else(unexpected)
}

/// The singleton, created with the defaults of the database if absent.
pub async fn ensure(db: &Client) -> Result<(), AppError> {
    db::singleton(db, "nabmessagesd_config").await?;
    Ok(())
}

/// Where the voice of a text said by the rabbit is (a birthday wish, a
/// scheduled message): ready (its file is there), preparing (nabz asks the
/// message server for it), or off (the rabbit is not enrolled on one). The
/// failures are kept by nabz, in memory: a voice the server could not say
/// is "preparing" until it says it.
pub fn voice_status(ready: bool, enrolled: bool) -> &'static str {
    match (ready, enrolled) {
        (true, _) => "ready",
        (false, true) => "preparing",
        (false, false) => "off",
    }
}

/// Is the rabbit enrolled on a message server (this card), which makes
/// the voices?
pub async fn voice_enrolled(db: &Client) -> Result<bool, AppError> {
    ensure(db).await?;
    let row = db
        .query_one(
            "SELECT server_url <> '' AND token <> '' FROM nabmessagesd_config WHERE id = 1",
            &[],
        )
        .await?;
    Ok(row.try_get(0)?)
}

struct Config {
    enrolled: bool,
    server_url: String,
    token: String,
    rabbit_name: String,
    rabbit_id: Option<i32>,
    poll_minutes: i32,
    last_error: String,
}

async fn load(db: &Client) -> Result<(Config, Option<Timestamp>), AppError> {
    ensure(db).await?;
    let row = db
        .query_one(
            "SELECT server_url, token, rabbit_name, rabbit_id, poll_minutes, last_error, last_poll \
             FROM nabmessagesd_config WHERE id = 1",
            &[],
        )
        .await?;
    let (server_url, token): (String, String) = (row.try_get(0)?, row.try_get(1)?);
    Ok((
        Config {
            enrolled: !server_url.is_empty() && !token.is_empty(),
            server_url,
            token,
            rabbit_name: row.try_get(2)?,
            rabbit_id: row.try_get(3)?,
            poll_minutes: row.try_get(4)?,
            last_error: row.try_get(5)?,
        },
        row.try_get(6)?,
    ))
}

pub struct Rabbit {
    id: i64,
    name: String,
    this_rabbit: bool,
}

pub struct Received {
    received_at: String,
    sender: Option<Html>,
    text: String,
}

#[derive(Template)]
#[template(path = "nabmessagesd/settings.html")]
struct Settings {
    lang: Lang,
    csrf_token: String,
    error: Option<String>,
    notice: Option<String>,
    config: Config,
    enrolled_as: Html,
    last_check: Option<Html>,
    rabbits: Vec<Rabbit>,
    rabbits_error: Option<Html>,
    /// The last messages received: the latest ones (`SHOWN_MESSAGES`),
    /// then the older ones, folded.
    shown: Vec<Received>,
    older: Vec<Received>,
    message_max_length: usize,
    rabbit_name_max_length: usize,
    poll_minutes_min: i32,
    poll_minutes_max: i32,
    all_rabbits: &'static str,
    tones: [Tone; 3],
    code_min_length: usize,
    /// The messages this rabbit says later (nabmessagesd/scheduled.html).
    scheduled: scheduled::Section,
}

async fn render(
    app: &App,
    session: &Session,
    error: Option<String>,
    notice: Option<String>,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let (config, last_poll) = load(&db).await?;
    let card = app.card(session).await?;
    let lang = card.lang;
    let (mut rabbits, mut rabbits_error) = (Vec::new(), None);
    if config.enrolled {
        match list_rabbits(app, &config.server_url, &config.token).await {
            Ok(list) => {
                rabbits = list
                    .into_iter()
                    .map(|(id, name)| Rabbit {
                        this_rabbit: config.rabbit_id.is_some_and(|own| i64::from(own) == id),
                        id,
                        name,
                    })
                    .collect();
            }
            Err(error) => {
                let error = error.to_string();
                rabbits_error = Some(lang.blocktrans(
                    "Rabbit list unavailable: %(error)s",
                    [("error", error.as_str())],
                ));
            }
        }
    }
    let rows = db
        .query(
            "SELECT received_at, sender, text FROM nabmessagesd_received ORDER BY received_at DESC LIMIT $1",
            &[&LAST_MESSAGES],
        )
        .await?;
    let mut shown = Vec::new();
    for row in rows {
        let sender: String = row.try_get(1)?;
        shown.push(Received {
            received_at: dates::format_utc(lang, row.try_get(0)?, "j F, H:i"),
            sender: (!sender.is_empty())
                .then(|| lang.blocktrans("from %(sender)s", [("sender", sender.as_str())])),
            text: row.try_get(2)?,
        });
    }
    let enrolled_as = lang.blocktrans(
        "Enrolled as <strong>%(name)s</strong> on %(server)s.",
        [
            ("name", config.rabbit_name.as_str()),
            ("server", config.server_url.as_str()),
        ],
    );
    let last_check = last_poll.map(|when| {
        let when = dates::format_utc(lang, when, "j F, H:i");
        lang.blocktrans("Last check: %(when)s.", [("when", when.as_str())])
    });
    let scheduled = scheduled::section(app, &db, lang, config.enrolled).await?;
    let settings = Settings {
        csrf_token: card.csrf_token,
        error,
        notice,
        config,
        enrolled_as,
        last_check,
        rabbits,
        rabbits_error,
        older: shown.split_off(SHOWN_MESSAGES.min(shown.len())),
        shown,
        message_max_length: MAX_TEXT,
        rabbit_name_max_length: RABBIT_NAME_MAX_LENGTH,
        poll_minutes_min: *POLL_MINUTES.start(),
        poll_minutes_max: *POLL_MINUTES.end(),
        all_rabbits: ALL_RABBITS,
        tones: Tone::ALL,
        code_min_length: CODE_MIN_LENGTH,
        scheduled,
        lang,
    };
    html(&settings, &card.locale)
}

pub async fn settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    render(&app, &session, None, None).await
}

/// Result of an action: a notice, or the reason of a refusal.
pub type Outcome = Result<Option<String>, String>;

fn refusal(lang: Lang, msgid: &str, values: &[(&str, &str)]) -> Outcome {
    Err(interpolate(lang.t(msgid), values))
}

async fn act(
    app: &App,
    db: &Client,
    lang: Lang,
    form: &HashMap<String, String>,
) -> Result<Outcome, AppError> {
    let field = |name: &str| form.get(name).map_or("", String::as_str);
    match field("action") {
        "enrol" => {
            let Some(server) = normalize_url(field("server_url")) else {
                return Ok(refusal(
                    lang,
                    "Invalid server address (e.g. https://voice.example.org).",
                    &[],
                ));
            };
            let name = field("rabbit_name").trim();
            if !(1..=RABBIT_NAME_MAX_LENGTH).contains(&name.chars().count()) {
                let max = RABBIT_NAME_MAX_LENGTH.to_string();
                return Ok(refusal(
                    lang,
                    // Not the msgid of nabbirthdayd (« prénom »), whose
                    // catalog comes first.
                    "Please enter the name of the rabbit (%(max)s characters at most).",
                    &[("max", &max)],
                ));
            }
            let code = field("code").trim();
            if code.chars().count() < CODE_MIN_LENGTH {
                return Ok(refusal(
                    lang,
                    "Please enter the code given by the administrator.",
                    &[],
                ));
            }
            let (id, name, token) = match enrol(app, &server, code, name).await {
                Ok(answer) => answer,
                Err(error) => {
                    return Ok(refusal(
                        lang,
                        "Enrolment refused: %(error)s",
                        &[("error", &error.to_string())],
                    ));
                }
            };
            ensure(db).await?;
            db.execute(
                "UPDATE nabmessagesd_config SET server_url = $1, token = $2, rabbit_name = $3, \
                 rabbit_id = $4, next_poll = NULL, last_error = '' WHERE id = 1",
                &[&server, &token, &name, &id],
            )
            .await?;
            Ok(Ok(None))
        }
        "forget" => {
            ensure(db).await?;
            db.execute(
                "UPDATE nabmessagesd_config SET token = '', next_poll = NULL WHERE id = 1",
                &[],
            )
            .await?;
            Ok(Ok(None))
        }
        "interval" => {
            let minutes = field("poll_minutes")
                .trim()
                .parse::<i32>()
                .ok()
                .filter(|m| POLL_MINUTES.contains(m));
            let Some(minutes) = minutes else {
                return Ok(refusal(lang, "Invalid value", &[]));
            };
            ensure(db).await?;
            db.execute(
                "UPDATE nabmessagesd_config SET poll_minutes = $1, next_poll = NULL WHERE id = 1",
                &[&minutes],
            )
            .await?;
            Ok(Ok(None))
        }
        "send" => {
            let text = field("text").trim();
            if !(1..=MAX_TEXT).contains(&text.chars().count()) {
                let max = MAX_TEXT.to_string();
                return Ok(refusal(
                    lang,
                    "Please write a message (%(max)s characters at most).",
                    &[("max", &max)],
                ));
            }
            let recipient = field("recipient");
            let rabbits = if recipient == ALL_RABBITS {
                None
            } else {
                match recipient.trim().parse::<i64>() {
                    Ok(id) => Some(vec![id]),
                    Err(_) => return Ok(refusal(lang, "Please choose a rabbit.", &[])),
                }
            };
            let Some(tone) = tone_of_field(field("tone").trim()) else {
                return Ok(refusal(lang, "Unknown tone.", &[]));
            };
            let (config, _) = load(db).await?;
            if let Err(error) =
                send_message(app, &config.server_url, &config.token, text, rabbits, tone).await
            {
                return Ok(refusal(
                    lang,
                    "Message refused: %(error)s",
                    &[("error", &error.to_string())],
                ));
            }
            let notice = "Message sent. It will be said in a few minutes, once its voice is ready \
                          and the rabbit has checked its messages.";
            Ok(Ok(Some(lang.t(notice).to_owned())))
        }
        "schedule" => scheduled::schedule(app, db, lang, form).await,
        "unschedule" => scheduled::unschedule(db, form).await,
        _ => Ok(refusal(lang, "Unknown action", &[])),
    }
}

pub async fn save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let lang = Lang::of_locale(&app.locale().await?);
    match act(&app, &db, lang, &form).await? {
        Ok(notice) => {
            app.privileged.reload("nabmessagesd").await;
            render(&app, &session, None, notice).await
        }
        Err(error) => render(&app, &session, Some(error), None).await,
    }
}

/// PUT: poll now.
pub async fn poll_now(State(app): State<Arc<App>>) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    ensure(&db).await?;
    db.execute(
        "UPDATE nabmessagesd_config SET next_poll = now() WHERE id = 1",
        &[],
    )
    .await?;
    app.privileged.reload("nabmessagesd").await;
    Ok(json_ok(json!({})))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_text};
    use crate::http::tests::serve;
    use anyhow::Context;
    use axum::routing::{get, post};

    /// The name of the rabbit refused says « nom du lapin », not the
    /// « prénom » of the birthdays (their catalog comes first).
    #[test]
    fn nom_du_lapin_pas_prenom() {
        let said =
            Lang::French.t("Please enter the name of the rabbit (%(max)s characters at most).");
        assert_eq!(
            said,
            "Indiquez le nom du lapin (%(max)s caractères au plus)."
        );
    }

    #[test]
    fn three_states_of_a_voice() {
        assert_eq!(voice_status(true, true), "ready");
        // Made before the rabbit left its server: still said.
        assert_eq!(voice_status(true, false), "ready");
        assert_eq!(voice_status(false, true), "preparing");
        assert_eq!(voice_status(false, false), "off");
    }

    #[test]
    fn server_urls() {
        assert_eq!(
            normalize_url(" https://Voice.example.org/ ").as_deref(),
            Some("https://Voice.example.org")
        );
        // A local IPv4 address (link-local: the private ranges stay out of
        // the tree, see outils/export-public.sh), and a public one refused
        // over plain HTTP.
        assert_eq!(
            normalize_url("http://169.254.1.5:8000").as_deref(),
            Some("http://169.254.1.5:8000")
        );
        assert_eq!(normalize_url("http://192.0.2.5:8000"), None);
        assert_eq!(
            normalize_url("http://example.lan").as_deref(),
            Some("http://example.lan")
        );
        assert_eq!(
            normalize_url("http://[::1]:80").as_deref(),
            Some("http://[::1]:80")
        );
        assert_eq!(normalize_url("http://voice.example.org"), None);
        assert_eq!(normalize_url("https://voice.example.org/api"), None);
        assert_eq!(normalize_url("https://voice.example.org?x=1"), None);
        assert_eq!(normalize_url("ftp://voice.example.org"), None);
        assert_eq!(normalize_url("voice.example.org"), None);
    }

    #[test]
    fn details() {
        assert_eq!(detail(br#"{"detail": "invalid code"}"#), "invalid code");
        assert_eq!(
            detail(br#"{"detail": [{"msg": "a"}, {"msg": "b"}]}"#),
            "a; b"
        );
        assert_eq!(detail(b"Bad gateway"), "Bad gateway");
    }

    #[test]
    fn tones() {
        assert_eq!(tone_of_field(""), Some(Tone::Normal));
        for tone in Tone::ALL {
            assert_eq!(tone_of_field(tone.as_str()), Some(tone));
        }
        assert_eq!(tone_of_field("joyeux"), None);
        let french: Vec<&str> = Tone::ALL
            .iter()
            .map(|tone| Lang::French.t(tone.label()))
            .collect();
        assert_eq!(french, ["Normal", "Enjoué", "Calme"]);
        assert_eq!(Lang::French.t("Unknown tone."), "Ton inconnu.");
        assert_eq!(tone_of_field("Calme"), None);
        assert_eq!(
            message_body("Coucou", None, Tone::Normal),
            json!({"texte": "Coucou", "lapins": null})
        );
        assert_eq!(
            message_body("Coucou", Some(vec![8]), Tone::Enjoue),
            json!({"texte": "Coucou", "lapins": [8], "ton": "enjoue"})
        );
    }

    /// Bodies of the messages received by the fake server.
    type Received = Arc<std::sync::Mutex<Vec<Value>>>;

    /// A fake message server: code "NABZ-0000-0000-0000" enrols rabbit 7;
    /// the bodies of the messages written are kept in `received`.
    async fn fake_server(received: Received) -> anyhow::Result<String> {
        let routes = axum::Router::new()
            .route(
                "/api/v1/enrolement",
                post(|axum::Json(body): axum::Json<Value>| async move {
                    if body["code"] == "NABZ-0000-0000-0000" {
                        (
                            axum::http::StatusCode::OK,
                            axum::Json(json!({"lapin_id": 7, "nom": body["nom"], "jeton": "t0k"})),
                        )
                    } else {
                        (
                            axum::http::StatusCode::FORBIDDEN,
                            axum::Json(json!({"detail": "invalid code"})),
                        )
                    }
                }),
            )
            .route(
                "/api/v1/lapins",
                get(|| async {
                    axum::Json(
                        json!({"lapins": [{"id": 7, "nom": "Nabz"}, {"id": 8, "nom": "Pom"}]}),
                    )
                }),
            )
            .route(
                "/api/v1/messages",
                post(move |axum::Json(body): axum::Json<Value>| {
                    if let Ok(mut bodies) = received.lock() {
                        bodies.push(body);
                    }
                    async { axum::Json(json!({"id": 1})) }
                }),
            );
        Ok(format!("http://{}", serve(routes).await?))
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn enrol_and_send() -> anyhow::Result<()> {
        let received = Received::default();
        let server = fake_server(Arc::clone(&received)).await?;
        let test = TestApp::with_database(|_| {}).await?;
        crate::db::set_locale(&*test.app.db.client().await?, "en_US").await?;
        let bad = [
            ("action", "enrol"),
            ("server_url", &server[..]),
            ("code", "NABZ-1111-1111-1111"),
            ("rabbit_name", "Nabz"),
        ];
        let card = body_text(test.post_form("/nabmessagesd/settings", &bad).await?).await?;
        assert!(
            card.contains("Enrolment refused: HTTP 403: invalid code"),
            "{card}"
        );
        let good = [
            ("action", "enrol"),
            ("server_url", &server[..]),
            ("code", "NABZ-0000-0000-0000"),
            ("rabbit_name", "Nabz"),
        ];
        let card = body_text(test.post_form("/nabmessagesd/settings", &good).await?).await?;
        assert!(card.contains("Enrolled as <strong>Nabz</strong>"), "{card}");
        assert!(
            card.contains("<option value=\"7\">Nabz (this rabbit)</option>"),
            "{card}"
        );
        // The tone: offered, normal by default (absent: normal), unknown
        // refused before the server is called.
        assert!(
            card.contains("name=\"tone\" id=\"messagesTone-normal\" value=\"normal\" checked>"),
            "{card}"
        );
        assert!(card.contains("value=\"enjoue\">"), "{card}");
        let send = [("action", "send"), ("recipient", "8"), ("text", "Coucou")];
        let card = body_text(test.post_form("/nabmessagesd/settings", &send).await?).await?;
        assert!(card.contains("Message sent."), "{card}");
        let cheerful = [
            ("action", "send"),
            ("recipient", "all"),
            ("text", "Youpi"),
            ("tone", "enjoue"),
        ];
        let card = body_text(test.post_form("/nabmessagesd/settings", &cheerful).await?).await?;
        assert!(card.contains("Message sent."), "{card}");
        let calm = [
            ("action", "send"),
            ("recipient", "7"),
            ("text", "Chut"),
            ("tone", "calme"),
        ];
        test.post_form("/nabmessagesd/settings", &calm).await?;
        let normal = [
            ("action", "send"),
            ("recipient", "7"),
            ("text", "Bonjour"),
            ("tone", "normal"),
        ];
        test.post_form("/nabmessagesd/settings", &normal).await?;
        let unknown = [
            ("action", "send"),
            ("recipient", "8"),
            ("text", "Coucou"),
            ("tone", "joyeux"),
        ];
        let card = body_text(test.post_form("/nabmessagesd/settings", &unknown).await?).await?;
        assert!(card.contains("Unknown tone."), "{card}");
        assert!(!card.contains("Message sent."), "{card}");
        let bodies = received
            .lock()
            .map(|bodies| bodies.clone())
            .unwrap_or_default();
        assert_eq!(
            bodies,
            vec![
                json!({"texte": "Coucou", "lapins": [8]}),
                json!({"texte": "Youpi", "lapins": null, "ton": "enjoue"}),
                json!({"texte": "Chut", "lapins": [7], "ton": "calme"}),
                json!({"texte": "Bonjour", "lapins": [7]}),
            ]
        );
        let db = test.app.db.client().await?;
        db.execute(
            "INSERT INTO nabmessagesd_received (message_id, text, sender, received_at) \
             VALUES (1, 'Bonjour <b>', 'Pom', '2026-03-05 09:07:00+00')",
            &[],
        )
        .await?;
        let card = body_text(test.get("/nabmessagesd/settings").await?).await?;
        assert!(
            card.contains("5 March, 09:07 · from Pom</span>Bonjour &#60;b&#62;"),
            "{card}"
        );
        assert!(!card.contains("Older messages"), "{card}");
        for id in 2..=5 {
            db.execute(
                "INSERT INTO nabmessagesd_received (message_id, text, sender, received_at) \
                 VALUES ($1, 'Plus récent', 'Pom', '2026-03-06 09:07:00+00')",
                &[&id],
            )
            .await?;
        }
        let card = body_text(test.get("/nabmessagesd/settings").await?).await?;
        // The oldest two of five are folded.
        let (shown, folded) = card
            .split_once("Older messages (2)")
            .context("no fold for the older messages")?;
        assert_eq!(shown.matches("Plus récent").count(), 3, "{card}");
        assert!(
            folded.contains("Plus récent") && folded.contains("Bonjour"),
            "{card}"
        );
        let card = body_text(
            test.post_form(
                "/nabmessagesd/settings",
                &[("action", "interval"), ("poll_minutes", "0")],
            )
            .await?,
        )
        .await?;
        assert!(card.contains("Invalid value"), "{card}");
        test.post_form("/nabmessagesd/settings", &[("action", "forget")])
            .await?;
        let token: String = db
            .query_one("SELECT token FROM nabmessagesd_config", &[])
            .await?
            .try_get(0)?;
        assert_eq!(token, "");
        Ok(())
    }
}
