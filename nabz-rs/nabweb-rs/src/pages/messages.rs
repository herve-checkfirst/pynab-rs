//! Card of the messages (pynab: nabmessagesd/views.py): enrolment on a voice
//! server, poll interval, messages written to other rabbits, last messages
//! received. Client of the server (pynab: nabmessagesd/client.py); the
//! server speaks French (texte, nom, jeton…).

use std::collections::HashMap;
use std::sync::Arc;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::response::Response;
use jiff::Timestamp;
use nabvoices::{DOORBELL_POLL_MINUTES, LocalState, MAX_TEXT, Tone};
use nabweb_settings::address::is_house_host;
use serde_json::{Value, json};
use tokio_postgres::Client;

use crate::app::{App, AppError, form_id, html, json_ok};
use crate::auth::Session;
use crate::dates;
use crate::db;
use crate::http::{MAX_JSON_BYTES, read_limited};
use crate::i18n::{Html, Lang, interpolate};
use crate::pages::{Alert, scheduled};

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

/// Host on a private network, where plain http is accepted: a host of the
/// house ([`is_house_host`]), or a name of a VPN (`.vpn`, a suffix no
/// public DNS serves either).
fn is_private(host: &str) -> bool {
    is_house_host(host) || host.trim_end_matches('.').ends_with(".vpn")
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

/// A refusal of the server, or no answer. Its detail (in English, for
/// the log) never goes to the page: the card says in plain words what
/// happened and what to do.
#[derive(Debug, PartialEq)]
pub enum ServerError {
    /// No answer (network, server down): worth trying again later.
    Unreachable(String),
    /// An answer with an error status, or not the one expected.
    Refused(String),
}

impl std::fmt::Display for ServerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ServerError::Unreachable(detail) => write!(f, "server unreachable: {detail}"),
            ServerError::Refused(detail) => write!(f, "server refused: {detail}"),
        }
    }
}

/// Error message of the server (FastAPI: a text, or a list of errors),
/// for the log: short, and its control characters (line breaks…) made
/// spaces, so that a server cannot write a line of its own in the log.
fn detail(body: &[u8]) -> String {
    let short = |text: String| {
        text.chars()
            .take(200)
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect::<String>()
    };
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
        .map_err(|error| ServerError::Unreachable(error.without_url().to_string()))?;
    let status = response.status().as_u16();
    let body = read_limited(&mut response, MAX_JSON_BYTES)
        .await
        .map_err(|error| ServerError::Unreachable(error.to_string()))?;
    if status >= 300 {
        return Err(ServerError::Refused(format!(
            "HTTP {status}: {}",
            detail(&body)
        )));
    }
    match serde_json::from_slice(&body) {
        Ok(Value::Object(object)) => Ok(object),
        Ok(_) => Err(unexpected()),
        Err(_) => Err(ServerError::Refused("unexpected answer (not JSON)".into())),
    }
}

fn unexpected() -> ServerError {
    ServerError::Refused("unexpected answer".into())
}

/// What the card says of a failure of the server (`unreachable`: no
/// answer; `refused`: an error), the detail in the log, under `what`.
fn said(lang: Lang, error: &ServerError, what: &str, unreachable: &str, refused: &str) -> String {
    tracing::warn!(%error, "message server: {what}");
    lang.t(match error {
        ServerError::Unreachable(_) => unreachable,
        ServerError::Refused(_) => refused,
    })
    .to_owned()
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

/// Who prepares the voices of the texts the rabbit says later, in advance
/// (the wishes, the welcome, the room, the scheduled messages).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceMaker {
    /// Its message server (this card).
    Server,
    /// The rabbit itself (1.23), without a message server or while its
    /// server does not answer ([`nabvoices::server_quiet`]): slowly, a few
    /// minutes a text, most of them at night.
    Rabbit,
    /// Nobody for now: the rabbit's own voice is not ready yet.
    Nobody(Waiting),
}

/// Why the rabbit's own voice is not ready yet ([`LocalState`], but ready).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waiting {
    /// The Piper model is being downloaded (percent).
    Downloading(u8),
    /// The Piper model is not there, nor being downloaded.
    Missing,
    /// espeak-ng is not installed.
    NoEspeak,
}

impl VoiceMaker {
    /// The maker when the server does not prepare the voices: the rabbit if
    /// its own voice is `local`ly ready, else nobody, and why.
    fn of_rabbit(local: LocalState) -> VoiceMaker {
        match local {
            LocalState::Ready => VoiceMaker::Rabbit,
            LocalState::Downloading(percent) => VoiceMaker::Nobody(Waiting::Downloading(percent)),
            LocalState::Missing => VoiceMaker::Nobody(Waiting::Missing),
            LocalState::NoEspeak => VoiceMaker::Nobody(Waiting::NoEspeak),
        }
    }

    /// The voices are prepared (by the server or by the rabbit).
    pub fn exists(self) -> bool {
        !matches!(self, VoiceMaker::Nobody(_))
    }

    /// The rabbit prepares them itself.
    pub fn by_rabbit(self) -> bool {
        self == VoiceMaker::Rabbit
    }

    /// What the pages say of it (the System page, this card): the style of
    /// the line (`ok`, `warn`) and its words, after « Rabbit's voice: ».
    /// The words of docs/messages.md, the same everywhere.
    pub fn state(self, lang: Lang) -> (&'static str, String) {
        let said = |msgid: &str| lang.t(msgid).to_owned();
        match self {
            VoiceMaker::Server => ("ok", said("prepared by the message server")),
            VoiceMaker::Rabbit => ("ok", said("prepared by the rabbit")),
            VoiceMaker::Nobody(Waiting::Downloading(percent)) => (
                "warn",
                interpolate(
                    lang.t("downloading (%(percent)s%%)"),
                    &[("percent", &percent.to_string())],
                ),
            ),
            VoiceMaker::Nobody(Waiting::NoEspeak) => (
                "warn",
                said(
                    "one part is still missing: the rabbit will install it by itself as soon as it is online",
                ),
            ),
            VoiceMaker::Nobody(Waiting::Missing) => (
                "warn",
                said("not downloaded yet: the rabbit will download it as soon as it is online"),
            ),
        }
    }

    /// The note of the cards while nobody prepares the voices (the
    /// birthdays, the welcome, the room, the scheduled messages): the
    /// [`state`](Self::state) of the rabbit's voice, and that it will speak.
    /// `lang` by reference, as the templates pass it.
    pub fn waiting_note(self, lang: &Lang) -> String {
        interpolate(
            lang.t("Rabbit's voice: %(state)s. The rabbit will speak once it is ready."),
            &[("state", &self.state(*lang).1)],
        )
    }
}

/// Who prepares the voices of this rabbit ([`VoiceMaker`]): its server,
/// unless nabz marked it as not answering ([`nabvoices::server_quiet`]);
/// else the rabbit, once its own voice is ready.
pub async fn voice_maker(app: &App, db: &Client) -> Result<VoiceMaker, AppError> {
    let piper = app.piper_dir();
    if voice_enrolled(db).await? && !nabvoices::server_quiet(&piper) {
        return Ok(VoiceMaker::Server);
    }
    let locale = db::locale(db).await?;
    Ok(VoiceMaker::of_rabbit(nabvoices::local_ready(
        &piper, &locale,
    )))
}

/// Where the voice of a text said by the rabbit is (a birthday wish, a
/// scheduled message): `ready` (its file is there), `server_preparing`
/// (nabz asks the message server for it), `rabbit_preparing` (the rabbit
/// prepares it itself) or `not_yet` (nobody can yet: [`VoiceMaker::Nobody`]).
/// The failures are kept by nabz, in memory: a voice the server could not
/// say is « preparing » until it says it.
pub fn voice_status(ready: bool, maker: VoiceMaker) -> &'static str {
    match (ready, maker) {
        (true, _) => "ready",
        (false, VoiceMaker::Server) => "server_preparing",
        (false, VoiceMaker::Rabbit) => "rabbit_preparing",
        (false, VoiceMaker::Nobody(_)) => "not_yet",
    }
}

/// Is the rabbit enrolled on a message server (this card)? What says a
/// text at once (the answer of the recognition of songs, a message to
/// another rabbit) needs one: the rabbit's own voice takes minutes
/// ([`voice_maker`] for the voices prepared in advance).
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
    id: i32,
    received_at: String,
    sender: Option<Html>,
    text: String,
}

/// The fields of a form shown again after a refusal, so that nothing is
/// typed twice; empty (the defaults) otherwise. The two forms of messages
/// use it: to write to a rabbit (`recipient`, `tone`, `text`) and to
/// schedule (`date`, `time`, `tone`, `scheduled_text`).
#[derive(Debug, Default, PartialEq)]
pub struct Draft {
    pub recipient: String,
    pub date: String,
    pub time: String,
    pub tone: Tone,
    pub text: String,
}

impl Draft {
    /// The fields of `form`, its text in the field `text_field`.
    fn of_form(form: &HashMap<String, String>, text_field: &str) -> Draft {
        let field = |name: &str| form.get(name).map_or("", String::as_str);
        Draft {
            recipient: field("recipient").trim().to_owned(),
            date: field("date").trim().to_owned(),
            time: field("time").trim().to_owned(),
            tone: tone_of_field(field("tone").trim()).unwrap_or_default(),
            text: field(text_field).to_owned(),
        }
    }
}

/// Where the reply to an action goes: just above the button of its form,
/// or at the top of the card for the actions without a form of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Card,
    Enrol,
    Send,
    Schedule,
    /// Above the last messages received (their buttons are in the list).
    Received,
}

/// The answer to an action, shown just above the button of its form; the
/// page scrolls to it and gives it the focus (`data-card-message`).
pub struct Reply {
    pub place: Place,
    pub kind: Alert,
    pub text: String,
    /// The question asked before sending to every rabbit: a button
    /// confirms it.
    pub confirm_all: bool,
}

/// What the card shows after an action: its reply, and the fields kept
/// after a refusal.
#[derive(Default)]
struct Answer {
    reply: Option<Reply>,
    send: Draft,
    schedule: Draft,
}

#[derive(Template)]
#[template(path = "nabmessagesd/settings.html")]
struct Settings {
    lang: Lang,
    csrf_token: String,
    reply: Option<Reply>,
    config: Config,
    enrolled_as: Html,
    last_check: Option<Html>,
    rabbits: Vec<Rabbit>,
    rabbits_error: Option<String>,
    /// The last messages received: the latest ones (`SHOWN_MESSAGES`),
    /// then the older ones, folded.
    shown: Vec<Received>,
    older: Vec<Received>,
    /// The largest id of the messages listed: « Remove all » removes up to
    /// it, not a message arrived since the page was shown.
    upto: i32,
    message_max_length: usize,
    rabbit_name_max_length: usize,
    poll_minutes_min: i32,
    poll_minutes_max: i32,
    /// Under the interval: with a doorbell, the poll is only a fallback.
    doorbell_note: Html,
    all_rabbits: &'static str,
    tones: [Tone; 3],
    code_min_length: usize,
    /// The messages this rabbit says later (nabmessagesd/scheduled.html).
    scheduled: scheduled::Section,
    /// Who makes the voices: without a server, the rabbit itself may, and
    /// the card writes to this rabbit only (`send`).
    voice_maker: VoiceMaker,
    /// Its state, as the System page says it ([`VoiceMaker::state`]).
    voice_state: String,
    /// The fields of the two forms (kept after a refusal).
    send_draft: Draft,
    schedule_draft: Draft,
    /// The recipient kept is none of the list (none chosen, or a rabbit
    /// gone from the server): « Choose a rabbit » is selected, so that the
    /// browser does not pick the first rabbit by itself.
    no_recipient: bool,
}

impl Settings {
    /// The reply is that of a message (its place, above « Send now »).
    fn send_replied(&self) -> bool {
        self.reply
            .as_ref()
            .is_some_and(|reply| reply.place == Place::Send)
    }
}

/// The note under the interval: with a doorbell (nabz, messages/doorbell.rs),
/// the messages come at once and the poll is only a fallback, spaced out.
fn doorbell_note(lang: Lang) -> Html {
    lang.blocktrans(
        "If the message server rings the rabbit (its doorbell), messages come at once; checking is then only a fallback, at most once every %(minutes)s minutes.",
        [("minutes", DOORBELL_POLL_MINUTES.to_string().as_str())],
    )
}

/// Whether `recipient` (the field kept) is none of the options: every
/// rabbit, or one of `rabbits`.
fn recipient_unlisted(recipient: &str, rabbits: &[Rabbit]) -> bool {
    recipient != ALL_RABBITS
        && !rabbits
            .iter()
            .any(|rabbit| rabbit.id.to_string() == recipient)
}

async fn render(app: &App, session: &Session, answer: Answer) -> Result<Response, AppError> {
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
                rabbits_error = Some(said(
                    lang,
                    &error,
                    "list of rabbits",
                    "Rabbit list unavailable: the message server does not answer. Try again later.",
                    "Rabbit list unavailable: the message server refused to give it. Try again \
                     later; if it happens again, ask its administrator.",
                ));
            }
        }
    }
    let rows = db
        .query(
            "SELECT id, received_at, sender, text FROM nabmessagesd_received \
             WHERE id NOT IN (SELECT received_id FROM nabmessagesd_removed) \
             ORDER BY received_at DESC, id DESC LIMIT $1",
            &[&LAST_MESSAGES],
        )
        .await?;
    let mut shown = Vec::new();
    for row in rows {
        let sender: String = row.try_get(2)?;
        shown.push(Received {
            id: row.try_get(0)?,
            received_at: dates::format_utc(lang, row.try_get(1)?, "j F, H:i"),
            sender: (!sender.is_empty())
                .then(|| lang.blocktrans("from %(sender)s", [("sender", sender.as_str())])),
            text: row.try_get(3)?,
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
    let voice_maker = voice_maker(app, &db).await?;
    let scheduled = scheduled::section(app, &db, lang, voice_maker).await?;
    // Without the list, the form of the message is not shown: the question
    // before every rabbit has no button to confirm it (that of the form),
    // and the error of the list says what happened.
    let reply = answer
        .reply
        .filter(|reply| !(reply.confirm_all && rabbits_error.is_some()));
    let settings = Settings {
        csrf_token: card.csrf_token,
        reply,
        no_recipient: recipient_unlisted(&answer.send.recipient, &rabbits),
        config,
        enrolled_as,
        last_check,
        rabbits,
        rabbits_error,
        upto: shown.iter().map(|message| message.id).max().unwrap_or(0),
        older: shown.split_off(SHOWN_MESSAGES.min(shown.len())),
        shown,
        message_max_length: MAX_TEXT,
        rabbit_name_max_length: RABBIT_NAME_MAX_LENGTH,
        poll_minutes_min: *POLL_MINUTES.start(),
        poll_minutes_max: *POLL_MINUTES.end(),
        doorbell_note: doorbell_note(lang),
        all_rabbits: ALL_RABBITS,
        tones: Tone::ALL,
        code_min_length: CODE_MIN_LENGTH,
        scheduled,
        voice_maker,
        voice_state: voice_maker.state(lang).1,
        send_draft: answer.send,
        schedule_draft: answer.schedule,
        lang,
    };
    html(&settings, &card.locale)
}

pub async fn settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    render(&app, &session, Answer::default()).await
}

/// Result of an action.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// Done, with a notice or not.
    Done(Option<String>),
    /// Done, with a notice that warns (the time chosen falls in the sleep
    /// of the rabbit).
    Warned(String),
    /// Not done: the reason, and what to do.
    Refused(String),
    /// Every rabbit chosen: asked once more before the message goes.
    ConfirmAll,
}

fn refusal(lang: Lang, msgid: &str, values: &[(&str, &str)]) -> Outcome {
    Outcome::Refused(interpolate(lang.t(msgid), values))
}

/// The refusal of an empty text.
pub const WRITE_THE_MESSAGE: &str = "Write the message the rabbit must say.";

/// The text of a message as typed (fields `text`, `scheduled_text`),
/// trimmed, its line breaks counted as the page counts them: one character
/// each, though the browser sends two (CR LF). Refused when empty, or
/// longer than [`MAX_TEXT`] (the `maxlength` of the field: a page from
/// another version, a text pasted by a script), or without a letter nor a
/// digit (« ... », an emoji: nothing the voice can say, the message would
/// be lost).
pub fn typed_text(lang: Lang, typed: &str) -> Result<String, Outcome> {
    let text = typed.replace("\r\n", "\n").replace('\r', "\n");
    let text = text.trim();
    match text.chars().count() {
        0 => Err(refusal(lang, WRITE_THE_MESSAGE, &[])),
        count if count > MAX_TEXT => Err(refusal(
            lang,
            "The message is too long: %(max)s characters at most.",
            &[("max", &MAX_TEXT.to_string())],
        )),
        _ if !text.chars().any(char::is_alphanumeric) => Err(refusal(lang, SIGNS_ONLY, &[])),
        _ => Ok(text.to_owned()),
    }
}

/// The refusal of a text without a letter nor a digit ([`typed_text`]).
const SIGNS_ONLY: &str = "Write words or numbers: the rabbit cannot say signs alone.";

/// The actions of the card (field `action`), read once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Enrol,
    Forget,
    Interval,
    Send,
    Schedule,
    Unschedule,
    /// A message received removed from the list (field `id`), or all of
    /// those shown (field `id`: the largest id shown, so that a message
    /// arrived since stays).
    Remove,
    RemoveAll,
}

impl Action {
    fn of_field(value: &str) -> Option<Action> {
        Some(match value {
            "enrol" => Action::Enrol,
            "forget" => Action::Forget,
            "interval" => Action::Interval,
            "send" => Action::Send,
            "schedule" => Action::Schedule,
            "unschedule" => Action::Unschedule,
            "remove" => Action::Remove,
            "remove_all" => Action::RemoveAll,
            _ => return None,
        })
    }

    /// Where its reply goes (see [`Reply`]): above the button of its form;
    /// an enrolment `done` (its form gone) and the other actions at the top
    /// of the card. Every action but the interval (a save) has a reply:
    /// without one, nabz.js would show « Saved. ».
    fn place(self, done: bool) -> Place {
        match self {
            Action::Enrol if !done => Place::Enrol,
            Action::Send => Place::Send,
            // The deletion: its button is in the list, just above the form.
            Action::Schedule | Action::Unschedule => Place::Schedule,
            Action::Remove | Action::RemoveAll => Place::Received,
            Action::Enrol | Action::Forget | Action::Interval => Place::Card,
        }
    }
}

/// The rabbits a message is written to (field `recipient`).
#[derive(Debug, PartialEq)]
enum Recipient {
    All,
    One(i64),
}

/// The recipient of the form; None when none is chosen (the first option,
/// empty) or the value is not one of the list.
fn recipient_of_field(value: &str) -> Option<Recipient> {
    match value.trim() {
        ALL_RABBITS => Some(Recipient::All),
        id => id.parse().ok().map(Recipient::One),
    }
}

/// The message server did not answer a message.
const SERVER_SILENT: &str = "The message server does not answer. Check the rabbit's Internet \
                             connection, then try again in a few minutes.";

async fn act(
    app: &App,
    db: &Client,
    lang: Lang,
    action: Action,
    form: &HashMap<String, String>,
) -> Result<Outcome, AppError> {
    let field = |name: &str| form.get(name).map_or("", String::as_str);
    match action {
        Action::Enrol => {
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
                    "Enter the name of the rabbit (%(max)s characters at most).",
                    &[("max", &max)],
                ));
            }
            let code = field("code").trim();
            if code.chars().count() < CODE_MIN_LENGTH {
                return Ok(refusal(
                    lang,
                    "Enter the code given by the administrator.",
                    &[],
                ));
            }
            let (id, name, token) = match enrol(app, &server, code, name).await {
                Ok(answer) => answer,
                Err(error) => {
                    return Ok(Outcome::Refused(said(
                        lang,
                        &error,
                        "enrolment",
                        "Enrolment failed: the message server does not answer. Check its \
                         address and the rabbit's Internet connection, then try again.",
                        "Enrolment refused by the message server. Check the code (it is used \
                         only once), or ask the administrator for a new one.",
                    )));
                }
            };
            ensure(db).await?;
            db.execute(
                "UPDATE nabmessagesd_config SET server_url = $1, token = $2, rabbit_name = $3, \
                 rabbit_id = $4, next_poll = NULL, last_error = '' WHERE id = 1",
                &[&server, &token, &name, &id],
            )
            .await?;
            Ok(Outcome::Done(Some(
                lang.t("Enrolled. The rabbit checks its messages now.")
                    .to_owned(),
            )))
        }
        Action::Forget => {
            ensure(db).await?;
            db.execute(
                "UPDATE nabmessagesd_config SET token = '', next_poll = NULL WHERE id = 1",
                &[],
            )
            .await?;
            Ok(Outcome::Done(Some(
                lang.t("Server forgotten: the rabbit no longer checks its messages.")
                    .to_owned(),
            )))
        }
        Action::Interval => {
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
            Ok(Outcome::Done(None))
        }
        Action::Send => send(app, db, lang, form).await,
        Action::Schedule => scheduled::schedule(app, db, lang, form).await,
        Action::Unschedule => scheduled::unschedule(db, lang, form).await,
        // The rows stay in nabmessagesd_received: nabz reads them so as
        // never to say a message twice (its acknowledgement lost). nabz
        // removes the audio itself, two days after it was received, and
        // nabweb cannot write its folder.
        Action::Remove => {
            one_row(
                db,
                lang,
                form_id(form),
                "INSERT INTO nabmessagesd_removed (received_id) \
                 SELECT id FROM nabmessagesd_received WHERE id = $1 ON CONFLICT DO NOTHING",
                "Message removed.",
                // Gone already: removed from another page, or all of them
                // meanwhile.
                "This message is no longer in the list: it was removed meanwhile.",
            )
            .await
        }
        Action::RemoveAll => {
            let Some(upto) = form_id(form) else {
                return Ok(refusal(lang, "Invalid value", &[]));
            };
            db.execute(
                "INSERT INTO nabmessagesd_removed (received_id) \
                 SELECT id FROM nabmessagesd_received WHERE id <= $1 ON CONFLICT DO NOTHING",
                &[&upto],
            )
            .await?;
            Ok(Outcome::Done(Some(
                lang.t("All the messages received are removed.").to_owned(),
            )))
        }
    }
}

/// An action on one row of a list, `id` of the form ([`form_id`]): the
/// `statement` run with it changes that row, and `done` is said; no id, or
/// no row changed (gone meanwhile), the refusal `gone`.
pub async fn one_row(
    db: &Client,
    lang: Lang,
    id: Option<i32>,
    statement: &str,
    done: &str,
    gone: &str,
) -> Result<Outcome, AppError> {
    let Some(id) = id else {
        return Ok(refusal(lang, gone, &[]));
    };
    Ok(if db.execute(statement, &[&id]).await? == 1 {
        Outcome::Done(Some(lang.t(done).to_owned()))
    } else {
        refusal(lang, gone, &[])
    })
}

/// Action `send`: the message of the form (recipient, tone, text), written
/// at once; to every rabbit only once confirmed (`all_rabbits_confirmed`).
/// When the rabbit prepares the voices itself (no server, or a server that
/// does not answer), to this rabbit only ([`scheduled::as_ready`]).
async fn send(
    app: &App,
    db: &Client,
    lang: Lang,
    form: &HashMap<String, String>,
) -> Result<Outcome, AppError> {
    let field = |name: &str| form.get(name).map_or("", String::as_str);
    let text = match typed_text(lang, field("text")) {
        Ok(text) => text,
        Err(refused) => return Ok(refused),
    };
    let Some(tone) = tone_of_field(field("tone").trim()) else {
        return Ok(refusal(lang, "Unknown tone.", &[]));
    };
    let (config, _) = load(db).await?;
    let maker = voice_maker(app, db).await?;
    if !config.enrolled || maker.by_rabbit() {
        // To this rabbit only, with its own voice (no recipient to choose).
        return scheduled::as_ready(app, db, lang, maker, &text, tone).await;
    }
    const CHOOSE: &str = "Choose a rabbit in the “To” list.";
    let Some(recipient) = recipient_of_field(field("recipient")) else {
        return Ok(refusal(lang, CHOOSE, &[]));
    };
    if recipient == Recipient::All && field("all_rabbits_confirmed") != "yes" {
        return Ok(Outcome::ConfirmAll);
    }
    const REFUSED: &str = "The message server refused the message. Try again later.";
    // The name of the rabbit, for the notice; a rabbit no longer on the
    // server is refused before anything is sent.
    let (rabbits, name) = match recipient {
        Recipient::All => (None, None),
        Recipient::One(id) => match list_rabbits(app, &config.server_url, &config.token).await {
            Ok(list) => match list.into_iter().find(|(rabbit, _)| *rabbit == id) {
                Some((_, name)) => (Some(vec![id]), Some(name)),
                None => return Ok(refusal(lang, CHOOSE, &[])),
            },
            Err(error) => {
                let text = said(lang, &error, "list of rabbits", SERVER_SILENT, REFUSED);
                return Ok(Outcome::Refused(text));
            }
        },
    };
    if let Err(error) =
        send_message(app, &config.server_url, &config.token, &text, rabbits, tone).await
    {
        let text = said(lang, &error, "message not sent", SERVER_SILENT, REFUSED);
        return Ok(Outcome::Refused(text));
    }
    let notice = match name {
        Some(name) => interpolate(
            lang.t("Message sent to %(name)s. It will be said in a few minutes."),
            &[("name", &name)],
        ),
        None => lang
            .t("Message sent to all the rabbits. It will be said in a few minutes.")
            .to_owned(),
    };
    Ok(Outcome::Done(Some(notice)))
}

pub async fn save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let lang = Lang::of_locale(&app.locale().await?);
    let action = Action::of_field(form.get("action").map_or("", String::as_str));
    let outcome = match action {
        Some(action) => act(&app, &db, lang, action, &form).await?,
        None => refusal(lang, "Unknown action", &[]),
    };
    let done = matches!(outcome, Outcome::Done(_) | Outcome::Warned(_));
    let reply = |kind, text| Reply {
        place: action.map_or(Place::Card, |action| action.place(done)),
        kind,
        text,
        confirm_all: false,
    };
    let mut answer = Answer::default();
    match outcome {
        Outcome::Done(notice) => answer.reply = notice.map(|text| reply(Alert::Ok, text)),
        Outcome::Warned(text) => answer.reply = Some(reply(Alert::Warn, text)),
        Outcome::Refused(text) => answer.reply = Some(reply(Alert::Bad, text)),
        Outcome::ConfirmAll => {
            answer.reply = Some(Reply {
                confirm_all: true,
                ..reply(
                    Alert::Warn,
                    lang.t("Send this message to all the rabbits of the server?")
                        .to_owned(),
                )
            })
        }
    }
    if done {
        app.privileged.reload("nabmessagesd").await;
    } else {
        // Not done: what was typed comes back, nothing to type twice.
        match action {
            Some(Action::Send) => answer.send = Draft::of_form(&form, "text"),
            Some(Action::Schedule) => answer.schedule = Draft::of_form(&form, "scheduled_text"),
            _ => {}
        }
    }
    render(&app, &session, answer).await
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
        let said = Lang::French.t("Enter the name of the rabbit (%(max)s characters at most).");
        assert_eq!(
            said,
            "Indiquez le nom du lapin (%(max)s caractères au plus)."
        );
    }

    #[test]
    fn four_states_of_a_voice() {
        let nobody = VoiceMaker::Nobody(Waiting::Missing);
        assert_eq!(voice_status(true, VoiceMaker::Server), "ready");
        // Prepared before the rabbit left its server: still said.
        assert_eq!(voice_status(true, nobody), "ready");
        assert_eq!(voice_status(false, VoiceMaker::Server), "server_preparing");
        assert_eq!(voice_status(false, VoiceMaker::Rabbit), "rabbit_preparing");
        assert_eq!(voice_status(false, nobody), "not_yet");
    }

    /// Without the server, the rabbit once its voice is ready; else the
    /// reason, in plain words (the vocabulary of docs/messages.md).
    #[test]
    fn who_prepares_the_voices() {
        let nobody = VoiceMaker::of_rabbit(LocalState::Downloading(40));
        assert_eq!(nobody, VoiceMaker::Nobody(Waiting::Downloading(40)));
        assert_eq!(VoiceMaker::of_rabbit(LocalState::Ready), VoiceMaker::Rabbit);
        assert!(!nobody.exists());
        assert!(VoiceMaker::Rabbit.exists() && VoiceMaker::Rabbit.by_rabbit());
        assert!(!VoiceMaker::Server.by_rabbit());
        let french = |maker: VoiceMaker| maker.state(Lang::French);
        assert_eq!(french(nobody), ("warn", "en téléchargement (40 %)".into()));
        assert_eq!(
            nobody.state(Lang::English),
            ("warn", "downloading (40%)".into())
        );
        assert_eq!(
            french(VoiceMaker::Rabbit),
            ("ok", "préparée par le lapin".into())
        );
        assert_eq!(
            french(VoiceMaker::Server),
            ("ok", "préparée par le serveur de messages".into())
        );
        assert_eq!(
            french(VoiceMaker::of_rabbit(LocalState::NoEspeak)).1,
            "un élément manque encore : le lapin l'installera tout seul dès qu'il aura Internet"
        );
        assert_eq!(
            VoiceMaker::of_rabbit(LocalState::Missing).state(Lang::French),
            (
                "warn",
                "pas encore téléchargée : le lapin la téléchargera dès qu'il aura Internet".into()
            )
        );
        assert_eq!(
            nobody.waiting_note(&Lang::French),
            "Voix du lapin : en téléchargement (40 %). Le lapin parlera dès qu'elle sera prête."
        );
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
        assert_eq!(normalize_url("http://8.8.8.8:8000"), None);
        // The names of the house (is_house_host), and of a VPN.
        for local in [
            "http://voix",
            "http://voix.home",
            "http://voix.home.arpa",
            "http://voix.internal",
            "http://voix.local.",
            "http://voix.maison.vpn",
            "http://[fd00::5]:8000",
        ] {
            assert_eq!(normalize_url(local).as_deref(), Some(local), "{local}");
        }
        // Under a name of the Internet ending like one: refused.
        for public in ["http://voix.local.example.org", "http://vpn.example.org"] {
            assert_eq!(normalize_url(public), None, "{public}");
        }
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
        // A line break of the server never makes a line of its own in the
        // log.
        assert_eq!(
            detail(br#"{"detail": "a\nINFO forged\r\u0007"}"#),
            "a INFO forged  "
        );
        assert_eq!(detail(b"a\nb"), "a b");
    }

    /// A line break counts one character, as in the counter of the page:
    /// 300 characters for the browser are accepted, though it sends 301;
    /// beyond, the refusal says the limit.
    #[test]
    fn crlf_counts_as_one_character() {
        let lang = Lang::English;
        let typed = format!("{}\r\nb", "a".repeat(298));
        assert_eq!(
            typed_text(lang, &typed),
            Ok(format!("{}\nb", "a".repeat(298)))
        );
        assert_eq!(typed_text(lang, " a\rb "), Ok("a\nb".to_owned()));
        assert_eq!(
            typed_text(lang, &"a".repeat(MAX_TEXT)).map(|text| text.chars().count()),
            Ok(MAX_TEXT)
        );
        assert_eq!(
            typed_text(lang, &format!("{}\r\nbb", "a".repeat(298))),
            Err(Outcome::Refused(
                "The message is too long: 300 characters at most.".into()
            ))
        );
        assert_eq!(
            typed_text(lang, " \r\n "),
            Err(Outcome::Refused(WRITE_THE_MESSAGE.into()))
        );
        for signs in ["...", "😀", "[[ ]] !?"] {
            assert_eq!(
                typed_text(lang, signs),
                Err(Outcome::Refused(SIGNS_ONLY.into())),
                "{signs}"
            );
        }
        assert_eq!(typed_text(lang, "42 !"), Ok("42 !".to_owned()));
        assert_eq!(typed_text(lang, "Ça va ?"), Ok("Ça va ?".to_owned()));
        assert_eq!(
            Lang::French.t("The message is too long: %(max)s characters at most."),
            "Le message est trop long : %(max)s caractères au plus."
        );
    }

    /// No recipient by default: the empty first option, or anything not
    /// in the list, is refused before anything is sent.
    #[test]
    fn recipient_is_required() {
        assert_eq!(recipient_of_field(""), None);
        assert_eq!(recipient_of_field("  "), None);
        assert_eq!(recipient_of_field("Pom"), None);
        assert_eq!(recipient_of_field("all"), Some(Recipient::All));
        assert_eq!(recipient_of_field(" 8 "), Some(Recipient::One(8)));
        assert_eq!(
            Lang::French.t("Choose a rabbit in the “To” list."),
            "Choisissez un lapin dans la liste « À »."
        );
    }

    /// What a refused form keeps; an unknown tone comes back normal.
    #[test]
    fn draft_of_a_refused_form() {
        let form: HashMap<String, String> = [
            ("recipient", " 8 "),
            ("tone", "calme"),
            ("text", " Coucou "),
            ("scheduled_text", "Plus tard"),
            ("date", "2026-12-16"),
            ("time", "07:30"),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
        let draft = Draft::of_form(&form, "text");
        assert_eq!(
            draft,
            Draft {
                recipient: "8".into(),
                date: "2026-12-16".into(),
                time: "07:30".into(),
                tone: Tone::Calme,
                text: " Coucou ".into(),
            }
        );
        assert_eq!(Draft::of_form(&form, "scheduled_text").text, "Plus tard");
        let odd: HashMap<String, String> = [("tone".to_owned(), "joyeux".to_owned())].into();
        assert_eq!(Draft::of_form(&odd, "text"), Draft::default());
    }

    /// Each action is read once; its reply goes above its button.
    #[test]
    fn place_of_the_reply() {
        let place = |action: &str, done: bool| Action::of_field(action).map(|a| a.place(done));
        assert_eq!(place("send", false), Some(Place::Send));
        assert_eq!(place("enrol", false), Some(Place::Enrol));
        // Enrolled: the form of the enrolment is gone.
        assert_eq!(place("enrol", true), Some(Place::Card));
        assert_eq!(place("schedule", false), Some(Place::Schedule));
        assert_eq!(place("unschedule", true), Some(Place::Schedule));
        assert_eq!(place("remove", false), Some(Place::Received));
        assert_eq!(place("remove_all", true), Some(Place::Received));
        assert_eq!(place("interval", true), Some(Place::Card));
        assert_eq!(place("forget", true), Some(Place::Card));
        assert_eq!(place("Send", false), None);
        assert_eq!(place("", false), None);
    }

    /// The technical detail of a failure goes to the log; the page says
    /// what happened and what to do, in French.
    #[test]
    fn failures_in_plain_words() {
        let silent = ServerError::Unreachable("error sending request".into());
        let refused = ServerError::Refused("HTTP 502: Bad gateway".into());
        let french = |error| {
            said(
                Lang::French,
                error,
                "test",
                SERVER_SILENT,
                "Message refused",
            )
        };
        assert_eq!(
            french(&silent),
            "Le serveur de messages ne répond pas. Vérifiez la connexion Internet du lapin, \
             puis réessayez dans quelques minutes."
        );
        assert!(!french(&refused).contains("HTTP"));
        assert_eq!(refused.to_string(), "server refused: HTTP 502: Bad gateway");
    }

    /// The card, rendered without a database: a rabbit to choose first
    /// (no default), every rabbit last, the reply above the button of its
    /// form, what was typed kept.
    #[test]
    fn card_asks_for_a_rabbit() -> anyhow::Result<()> {
        let card = |reply: Option<Reply>, send_draft: Draft, rabbits_error: Option<String>| {
            let rabbits = vec![
                Rabbit {
                    id: 7,
                    name: "Nabz".into(),
                    this_rabbit: true,
                },
                Rabbit {
                    id: 8,
                    name: "Pom".into(),
                    this_rabbit: false,
                },
            ];
            Settings {
                lang: Lang::English,
                csrf_token: String::new(),
                reply,
                config: Config {
                    enrolled: true,
                    server_url: "https://voice.example.org".into(),
                    token: "jeton".into(),
                    rabbit_name: "Nabz".into(),
                    rabbit_id: Some(7),
                    poll_minutes: 1,
                    last_error: String::new(),
                },
                enrolled_as: Html::default(),
                last_check: None,
                no_recipient: recipient_unlisted(&send_draft.recipient, &rabbits),
                rabbits,
                rabbits_error,
                shown: Vec::new(),
                older: Vec::new(),
                upto: 0,
                message_max_length: MAX_TEXT,
                rabbit_name_max_length: RABBIT_NAME_MAX_LENGTH,
                poll_minutes_min: 1,
                poll_minutes_max: 1440,
                doorbell_note: Html::default(),
                all_rabbits: ALL_RABBITS,
                tones: Tone::ALL,
                code_min_length: CODE_MIN_LENGTH,
                scheduled: scheduled::Section {
                    items: Vec::new(),
                    voice_maker: VoiceMaker::Server,
                    full: false,
                    today: "2026-12-15".into(),
                    full_note: String::new(),
                    text_max: MAX_TEXT,
                    tones: Tone::ALL,
                },
                voice_maker: VoiceMaker::Server,
                voice_state: String::new(),
                send_draft,
                schedule_draft: Draft::default(),
            }
            .render()
        };
        let fresh = card(None, Draft::default(), None)?;
        let options = fresh
            .split_once("<select id=\"messagesRecipient\" name=\"recipient\" required>")
            .and_then(|(_, rest)| rest.split_once("</select>"))
            .map(|(options, _)| options)
            .context("no recipient list")?;
        assert!(
            options
                .trim_start()
                .starts_with("<option value=\"\" disabled selected>Choose a rabbit</option>"),
            "{options}"
        );
        assert!(
            options
                .trim_end()
                .ends_with("<option value=\"all\">All rabbits</option>"),
            "{options}"
        );
        assert!(!options.contains("selected>Pom"), "{options}");
        assert!(
            fresh.contains("<label for=\"messagesText\">Message</label>"),
            "{fresh}"
        );
        assert!(
            fresh.contains("required placeholder=\"Your message"),
            "{fresh}"
        );
        assert!(fresh.contains("/ 300 characters</p>"), "{fresh}");
        assert!(!fresh.contains("data-card-message"), "{fresh}");

        // Refused: the reply just above « Send now », the fields kept.
        let refused = || Reply {
            place: Place::Send,
            kind: Alert::Bad,
            text: "Le serveur <b>".into(),
            confirm_all: false,
        };
        let draft = Draft {
            recipient: "8".into(),
            tone: Tone::Calme,
            text: "Coucou <3".into(),
            ..Draft::default()
        };
        let again = card(Some(refused()), draft, None)?;
        let (before, _) = again
            .split_once("Send now</button>")
            .context("no button Send now")?;
        let (_, reply) = before
            .rsplit_once("<p class=\"alert bad\" role=\"alert\" data-card-message>")
            .context("no reply above Send now")?;
        assert!(reply.starts_with("Le serveur &#60;b&#62;</p>"), "{reply}");
        assert!(
            again.contains("<option value=\"8\" selected>Pom</option>"),
            "{again}"
        );
        assert!(
            again.contains("<option value=\"\" disabled>Choose a rabbit"),
            "{again}"
        );
        assert!(again.contains("value=\"calme\" checked>"), "{again}");
        assert!(again.contains(">Coucou &#60;3</textarea>"), "{again}");
        assert_eq!(again.matches("data-card-message").count(), 1, "{again}");

        // Every rabbit: asked once more, with the button that confirms.
        let confirm = Reply {
            place: Place::Send,
            kind: Alert::Warn,
            text: "Send this message to all the rabbits of the server?".into(),
            confirm_all: true,
        };
        let all = Draft {
            recipient: ALL_RABBITS.into(),
            text: "Youpi".into(),
            ..Draft::default()
        };
        let asked = card(Some(confirm), all, None)?;
        assert!(
            asked.contains("<option value=\"all\" selected>All rabbits</option>"),
            "{asked}"
        );
        assert!(
            asked.contains(
                "<button type=\"submit\" class=\"btn\" name=\"all_rabbits_confirmed\" \
                 value=\"yes\">Send to all the rabbits</button>"
            ),
            "{asked}"
        );
        // Not sent after all: a button that renounces, and how to choose
        // one rabbit.
        assert!(
            asked
                .contains("<button type=\"button\" class=\"btn\" data-reload>Do not send</button>"),
            "{asked}"
        );
        assert!(
            asked.contains("For a single rabbit, choose it in the “To” list."),
            "{asked}"
        );
        assert_eq!(asked.matches("data-card-message").count(), 1, "{asked}");

        // A rabbit gone from the server: « Choose a rabbit » selected, not
        // the first rabbit the browser would pick.
        let gone = Draft {
            recipient: "99".into(),
            text: "Coucou".into(),
            ..Draft::default()
        };
        let gone = card(Some(refused()), gone, None)?;
        assert!(
            gone.contains("<option value=\"\" disabled selected>Choose a rabbit</option>"),
            "{gone}"
        );
        assert!(!gone.contains("\" selected>"), "{gone}");

        // Without the list: what to do, and a button to try again.
        let unavailable = card(
            None,
            Draft::default(),
            Some("Rabbit list unavailable".into()),
        )?;
        assert!(
            unavailable.contains(
                "<p class=\"alert bad\" role=\"alert\" data-card-message>Rabbit list unavailable</p>"
            ),
            "{unavailable}"
        );
        assert!(
            unavailable.contains("data-reload>Try again</button>"),
            "{unavailable}"
        );
        assert!(!unavailable.contains("messagesRecipient"), "{unavailable}");

        // A send refused while the list is unavailable (the server down):
        // the refusal still has its place, the only card message, and
        // what was typed is shown, not lost in silence.
        let typed = Draft {
            recipient: "8".into(),
            text: "Coucou <3".into(),
            ..Draft::default()
        };
        let down = card(
            Some(refused()),
            typed,
            Some("Rabbit list unavailable".into()),
        )?;
        assert_eq!(down.matches("data-card-message").count(), 1, "{down}");
        assert!(
            down.contains(
                "<p class=\"alert bad\" role=\"alert\" data-card-message>Le serveur &#60;b&#62;</p>"
            ),
            "{down}"
        );
        assert!(
            down.contains("<p class=\"alert bad\" role=\"alert\">Rabbit list unavailable</p>"),
            "{down}"
        );
        assert!(down.contains("Not sent: <em>Coucou &#60;3</em>"), "{down}");
        // A message sent, then the list failing: the notice is still said.
        let sent = Reply {
            place: Place::Send,
            kind: Alert::Ok,
            text: "Message sent to Pom.".into(),
            confirm_all: false,
        };
        let down = card(
            Some(sent),
            Draft::default(),
            Some("Rabbit list unavailable".into()),
        )?;
        assert!(
            down.contains("role=\"status\" data-card-message>Message sent to Pom.</p>"),
            "{down}"
        );
        assert_eq!(down.matches("data-card-message").count(), 1, "{down}");
        Ok(())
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
            card.contains("Enrolment refused by the message server."),
            "{card}"
        );
        assert!(!card.contains("HTTP 403"), "{card}");
        let good = [
            ("action", "enrol"),
            ("server_url", &server[..]),
            ("code", "NABZ-0000-0000-0000"),
            ("rabbit_name", "Nabz"),
        ];
        let card = body_text(test.post_form("/nabmessagesd/settings", &good).await?).await?;
        assert!(card.contains("Enrolled as <strong>Nabz</strong>"), "{card}");
        assert!(
            card.contains("data-card-message>Enrolled. The rabbit checks its messages now.</p>"),
            "{card}"
        );
        assert!(
            card.contains("<option value=\"7\">Nabz (this rabbit)</option>"),
            "{card}"
        );
        // No recipient, or one not on the server: refused, nothing sent,
        // the text kept.
        for recipient in ["", "99"] {
            let fields = [
                ("action", "send"),
                ("recipient", recipient),
                ("text", "Coucou"),
            ];
            let card = body_text(test.post_form("/nabmessagesd/settings", &fields).await?).await?;
            assert!(card.contains("Choose a rabbit in the “To” list."), "{card}");
            assert!(card.contains(">Coucou</textarea>"), "{card}");
        }
        // The tone: offered, normal by default (absent: normal), unknown
        // refused before the server is called.
        assert!(
            card.contains("name=\"tone\" id=\"messagesTone-normal\" value=\"normal\" checked>"),
            "{card}"
        );
        assert!(card.contains("value=\"enjoue\">"), "{card}");
        let send = [("action", "send"), ("recipient", "8"), ("text", "Coucou")];
        let card = body_text(test.post_form("/nabmessagesd/settings", &send).await?).await?;
        assert!(card.contains("Message sent to Pom."), "{card}");
        assert!(!card.contains(">Coucou</textarea>"), "{card}");
        // Every rabbit: asked first (nothing sent), then sent once confirmed.
        let mut cheerful = vec![
            ("action", "send"),
            ("recipient", "all"),
            ("text", "Youpi"),
            ("tone", "enjoue"),
        ];
        let card = body_text(test.post_form("/nabmessagesd/settings", &cheerful).await?).await?;
        assert!(
            card.contains("Send this message to all the rabbits of the server?"),
            "{card}"
        );
        assert!(card.contains(">Youpi</textarea>"), "{card}");
        cheerful.push(("all_rabbits_confirmed", "yes"));
        let card = body_text(test.post_form("/nabmessagesd/settings", &cheerful).await?).await?;
        assert!(card.contains("Message sent to all the rabbits."), "{card}");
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
        assert!(!card.contains("Message sent"), "{card}");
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
        remove_received(&test).await?;
        let card = body_text(
            test.post_form(
                "/nabmessagesd/settings",
                &[("action", "interval"), ("poll_minutes", "0")],
            )
            .await?,
        )
        .await?;
        assert!(card.contains("Invalid value"), "{card}");
        let card = body_text(
            test.post_form("/nabmessagesd/settings", &[("action", "forget")])
                .await?,
        )
        .await?;
        assert!(card.contains("Server forgotten"), "{card}");
        let token: String = db
            .query_one("SELECT token FROM nabmessagesd_config", &[])
            .await?
            .try_get(0)?;
        assert_eq!(token, "");
        Ok(())
    }

    /// The messages received of [`enrol_and_send`] (five, the card
    /// enrolled): each removed by its button, then all those shown at
    /// once; a forged removal (no token) and an id unknown or invalid
    /// remove nothing. The rows stay, for nabz ([`message_efface_jamais_redit`]).
    async fn remove_received(test: &TestApp) -> anyhow::Result<()> {
        let db = test.app.db.client().await?;
        let removed = || async {
            let row = db
                .query_one("SELECT count(*) FROM nabmessagesd_removed", &[])
                .await?;
            anyhow::Ok(row.try_get::<_, i64>(0)?)
        };
        let id: i32 = db
            .query_one(
                "SELECT id FROM nabmessagesd_received WHERE message_id = 1",
                &[],
            )
            .await?
            .try_get(0)?;
        let card = body_text(test.get("/nabmessagesd/settings").await?).await?;
        assert!(
            card.contains(&format!(
                "class=\"btn small danger\" data-action=\"remove\" data-id=\"{id}\""
            )),
            "{card}"
        );
        assert_eq!(card.matches("data-action=\"remove\"").count(), 5, "{card}");
        // Each button named apart: the time and the sender of its message.
        assert!(
            card.contains("aria-label=\"Remove · 5 March, 09:07 · from Pom\""),
            "{card}"
        );
        let upto: i32 = db
            .query_one("SELECT max(id) FROM nabmessagesd_received", &[])
            .await?
            .try_get(0)?;
        assert!(
            card.contains(&format!("data-action=\"remove_all\" data-id=\"{upto}\"")),
            "{card}"
        );
        // Without the token of the session: refused before the card.
        let (cookie, _) = test.login()?;
        let forged = axum::http::Request::post("/nabmessagesd/settings")
            .header(axum::http::header::ORIGIN, "http://lapin.local")
            .header(axum::http::header::COOKIE, cookie)
            .header(
                axum::http::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .body(axum::body::Body::from(format!("action=remove&id={id}")))?;
        let response = test.send(forged).await?;
        assert_eq!(response.status(), axum::http::StatusCode::FORBIDDEN);
        assert_eq!(removed().await?, 0);
        let id = id.to_string();
        let card = body_text(
            test.post_form(
                "/nabmessagesd/settings",
                &[("action", "remove"), ("id", &id)],
            )
            .await?,
        )
        .await?;
        assert!(
            card.contains("role=\"status\" data-card-message>Message removed.</p>"),
            "{card}"
        );
        assert!(!card.contains("Bonjour &#60;b&#62;"), "{card}");
        assert!(card.contains("Older messages (1)"), "{card}");
        assert_eq!(removed().await?, 1);
        // Removed already, unknown, not a number, none: refused, nothing
        // removed.
        for id in [id.as_str(), "999999", "x", ""] {
            let card = body_text(
                test.post_form(
                    "/nabmessagesd/settings",
                    &[("action", "remove"), ("id", id)],
                )
                .await?,
            )
            .await?;
            assert!(
                card.contains("This message is no longer in the list"),
                "{card}"
            );
        }
        assert_eq!(removed().await?, 1);
        // « Remove all » without its bound: refused, nothing removed.
        let card = body_text(
            test.post_form("/nabmessagesd/settings", &[("action", "remove_all")])
                .await?,
        )
        .await?;
        assert!(card.contains("Invalid value"), "{card}");
        assert_eq!(removed().await?, 1);
        // A message arrived after the card was shown: « Remove all » leaves
        // it in the list.
        db.execute(
            "INSERT INTO nabmessagesd_received (message_id, text, sender, received_at) \
             VALUES (6, 'Arrivé après', 'Pom', now())",
            &[],
        )
        .await?;
        let upto = upto.to_string();
        let card = body_text(
            test.post_form(
                "/nabmessagesd/settings",
                &[("action", "remove_all"), ("id", &upto)],
            )
            .await?,
        )
        .await?;
        assert!(
            card.contains("All the messages received are removed."),
            "{card}"
        );
        assert!(card.contains("Arrivé après"), "{card}");
        assert_eq!(card.matches("data-action=\"remove\"").count(), 1, "{card}");
        assert_eq!(removed().await?, 5);
        db.execute(
            "DELETE FROM nabmessagesd_received WHERE message_id = 6",
            &[],
        )
        .await?;
        // An empty list: no heading, no button.
        let card = body_text(test.get("/nabmessagesd/settings").await?).await?;
        assert!(!card.contains("Last messages"), "{card}");
        assert!(!card.contains("data-action=\"remove"), "{card}");
        // The rows stay: nabz reads them.
        let rows: i64 = db
            .query_one("SELECT count(*) FROM nabmessagesd_received", &[])
            .await?
            .try_get(0)?;
        assert_eq!(rows, 5);
        // In French.
        assert_eq!(Lang::French.t("Remove all"), "Tout retirer");
        for msgid in [
            "Remove this message from the list?",
            "It disappears from this list for good.",
            "Remove all the messages received?",
            "Message removed.",
            "All the messages received are removed.",
            "This message is no longer in the list: it was removed meanwhile.",
        ] {
            assert!(crate::i18n::has_french(msgid), "{msgid}");
        }
        Ok(())
    }

    /// A message removed from the list keeps its row in
    /// nabmessagesd_received, which nabz reads before saying a message
    /// (src/messages, `poll`): the server listing it again (its
    /// acknowledgement lost) never has it said twice. Its row deleted (as
    /// a 1.18 gone back does), the removal goes with it.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn message_efface_jamais_redit() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        let db = test.app.db.client().await?;
        let id: i32 = db
            .query_one(
                "INSERT INTO nabmessagesd_received (message_id, text, sender, received_at) \
                 VALUES (42, 'Coucou', 'Pom', now()) RETURNING id",
                &[],
            )
            .await?
            .try_get(0)?;
        let id = id.to_string();
        test.post_form(
            "/nabmessagesd/settings",
            &[("action", "remove"), ("id", &id)],
        )
        .await?;
        let removed = || async {
            let row = db
                .query_one("SELECT count(*) FROM nabmessagesd_removed", &[])
                .await?;
            anyhow::Ok(row.try_get::<_, i64>(0)?)
        };
        assert_eq!(removed().await?, 1);
        // The query of nabz.
        let said = db
            .query_opt(
                "SELECT 1 FROM nabmessagesd_received WHERE message_id = $1",
                &[&42_i32],
            )
            .await?;
        assert!(said.is_some());
        db.execute("DELETE FROM nabmessagesd_received", &[]).await?;
        assert_eq!(removed().await?, 0);
        Ok(())
    }
}
