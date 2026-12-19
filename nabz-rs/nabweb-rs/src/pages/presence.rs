//! The Welcome home card (new in nabz; `presence` in the code,
//! `nabpresenced` for its tables, as the services of pynab): the phones
//! whose return the rabbit greets (nabz-rs/src/presence, and the daemon
//! nabz-bt), the absence that makes a return worth a greeting, the quiet
//! hours, the sleep while everyone is away, the phrases said after the
//! greeting, and the state nabz writes back (at home or away, last seen,
//! the problem of Bluetooth), never older than 24 hours. Saved in
//! nabpresenced_config and nabpresenced_phone (migration 0005_presence,
//! which creates the configuration row), nabpresenced_phrase (migration
//! 0009_voices, which adds the three phrases for everyone), then nabz is
//! told (SIGUSR1): it prepares the voices of the phrases in advance. The
//! contracts shared with nabz are the crates nabpresence and nabvoices.
//!
//! The card only knows the first name typed here: never the name a phone
//! gives over Bluetooth, which nabz-bt drops.
//!
//! Its name for the person is « Accueil au retour à la maison » (Welcome
//! home). The first phone added to an empty list turns the welcome on (the
//! migration keeps it off by default: nothing is asked of a phone before
//! someone adds one). Only the switch of the row (action `switch`) and the
//! button of the card (action `enable`) change `enabled`: the settings form
//! never does, so that a tab left open cannot turn off what another one
//! turned on. After an action, the card says what happened next to the form
//! concerned, in one element `data-card-message` ([`CardMessage`]) that
//! nabz.js scrolls to and focuses; a refused addition gives back what was
//! typed.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::response::Response;
use nabpresence::Address;
use nabpresence::address::{TYPED_MAX_LENGTH, Typo};
use nabpresence::settings::{
    DAY_MINUTES, Greeting, MAX_ABSENCE, MAX_NAME, MAX_PHONES, MAX_PHRASE, MAX_PHRASES, MIN_ABSENCE,
    valid_name, valid_phrase,
};
use nabpresence::status::{self as status, FORGET, PURGE, Problem};
use nabvoices::{MAX_TEXT, PLACEHOLDER, Tone};
use tokio_postgres::Client;

use crate::app::{App, AppError, html};
use crate::auth::Session;
use crate::dates::timesince;
use crate::i18n::{Lang, interpolate};
use crate::pages::choreographies;
use crate::pages::messages::voice_enrolled;

/// A phone, as the card shows it.
pub struct Phone {
    id: i32,
    name: String,
    address: String,
    greeting: String,
    /// Translated state (at home, away, not known yet).
    state: String,
    present: bool,
    /// "Seen … ago", translated; empty if not seen in the last 24 hours.
    seen: String,
    /// Its welcome says a phrase.
    speak: bool,
    /// Its own phrases.
    phrases: Vec<Phrase>,
    /// How many of its phrases (its own and those for everyone, with its
    /// first name) have their voice ready, translated.
    ready: String,
    /// The question of the dialog of its Remove button, with its first name.
    remove_question: String,
    /// What the dialog adds: its own phrases go with it (empty: it has none).
    remove_note: String,
}

/// A phrase of the welcome, as written in the card (with `{prénom}`).
pub struct Phrase {
    id: i32,
    text: String,
}

/// A choice of the greeting list: (key, label).
type Choice = (String, String);

/// A problem of Bluetooth, translated: what to do, in everyday words, and
/// the technical detail for whoever helps (empty: none).
pub struct ProblemText {
    text: String,
    detail: String,
}

/// What was typed in a refused addition, given back to its fields.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Typed {
    name: String,
    address: String,
    greeting: String,
}

/// Where the card says the outcome of an action: next to the form it
/// concerns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// The top of the card: an action of no particular form.
    Top,
    /// Under the list of the phones: a phone added or removed, the welcome
    /// turned on.
    Phones,
    /// Just above the button of the addition: its refusal.
    Add,
    /// Just above the button of the settings: their refusal.
    Settings,
    /// Under the title of the phrases.
    Phrases,
}

/// The tone of a message of the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AlertKind {
    Ok,
    Bad,
}

impl AlertKind {
    /// The class of its `.alert`.
    fn class(self) -> &'static str {
        match self {
            AlertKind::Ok => "ok",
            AlertKind::Bad => "bad",
        }
    }

    /// Its role: a refusal is announced at once, a confirmation politely.
    fn role(self) -> &'static str {
        match self {
            AlertKind::Ok => "status",
            AlertKind::Bad => "alert",
        }
    }
}

/// What the card says after an action (templates/nabpresenced/message.html,
/// the element `data-card-message`): one at most.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CardMessage {
    place: Place,
    kind: AlertKind,
    text: String,
}

/// A field of the addition, marked invalid after its refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Name,
    Address,
    Greeting,
}

/// What the card shows after an action.
#[derive(Debug, Default)]
struct Notices {
    message: Option<CardMessage>,
    /// What was typed in the refused addition.
    typed: Typed,
    /// The field of the refused addition.
    invalid: Option<Field>,
}

impl Notices {
    /// `field` is the one the refused addition is about.
    fn invalid(&self, field: Field) -> bool {
        self.invalid == Some(field)
    }
}

#[derive(Template)]
#[template(path = "nabpresenced/settings.html")]
struct Card {
    lang: Lang,
    csrf_token: String,
    notices: Notices,
    enabled: bool,
    absence_minutes: i32,
    /// When the first greeting comes, with the absence of the settings.
    first_greeting: String,
    quiet_start: String,
    quiet_end: String,
    sleep_when_away: bool,
    /// The problem of Bluetooth, shown only while the welcome is on.
    problem: Option<ProblemText>,
    phones: Vec<Phone>,
    greetings: Vec<Choice>,
    full: bool,
    /// The phrases for everyone.
    general: Vec<Phrase>,
    /// The rabbit is enrolled on a message server: the phrases can be said.
    voice_enrolled: bool,
    max_phrases: usize,
    max_phrase: usize,
    placeholder: &'static str,
    max_name: usize,
    max_address: usize,
    min_absence: i32,
    max_absence: i32,
}

impl Card {
    /// The message of the card if it goes at `place`. A full list has no
    /// form of addition: the refusal of one (another tab added the last
    /// phone meanwhile) goes to the top of the card.
    fn message_at(&self, place: Place) -> Option<&CardMessage> {
        let message = self.notices.message.as_ref()?;
        let shown = if self.full && message.place == Place::Add {
            Place::Top
        } else {
            message.place
        };
        (shown == place).then_some(message)
    }
}

/// `HH:MM` of minutes since midnight.
fn clock_time(minutes: i32) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// Minutes since midnight of `HH:MM` (or `H:MM`), as a time field sends it.
fn parse_clock_time(text: &str) -> Option<i32> {
    let (hours, minutes) = text.split_once(':')?;
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    if !digits(hours) || minutes.len() != 2 || !digits(minutes) || hours.len() > 2 {
        return None;
    }
    let (hours, minutes): (i32, i32) = (hours.parse().ok()?, minutes.parse().ok()?);
    let total = hours * 60 + minutes;
    (hours < 24 && minutes < 60 && total < i32::from(DAY_MINUTES)).then_some(total)
}

/// An address typed in the card ([`Address::from_typed`]: spaces, dots,
/// dashes, no separator, lower case), kept in the written form, the only
/// one of the table (`AA:BB:CC:DD:EE:FF`).
fn typed_address(text: &str) -> Result<String, Refusal> {
    Address::from_typed(text)
        .map(|address| address.to_string())
        .map_err(Refusal::Address)
}

/// The problem the card shows: the one written by nabz, only while the
/// welcome is on (off, nabz does not look for the phones).
fn shown_problem(lang: Lang, enabled: bool, key: &str) -> Option<ProblemText> {
    if enabled {
        problem_text(lang, key)
    } else {
        None
    }
}

/// The problem written by nabz, translated (None: none); an unknown key
/// (from another nabz) as it is.
fn problem_text(lang: Lang, key: &str) -> Option<ProblemText> {
    let Some(problem) = Problem::from_key(key) else {
        return Some(ProblemText {
            text: key.to_owned(),
            detail: String::new(),
        });
    };
    // What to do first, for anyone; then the cause, for whoever helps.
    const RESTART: &str = "The Bluetooth of the rabbit does not start. Restart the rabbit (System page). If it happens again, ask the person who installed the rabbit for help.";
    let (text, detail) = match problem {
        Problem::None => return None,
        Problem::NotSetUp => (
            "The Bluetooth of the rabbit is not installed. Ask the person who installed the rabbit for help: it is done once, on the rabbit itself.",
            "No socket /run/nabz-bt.sock: Bluetooth is not set up. On a rabbit installed from the nabz image it is done already; under DietPi, run once as root /opt/nabz/share/nabz-bt/activer-bluetooth.sh, then restart (documentation, Welcome home).",
        ),
        Problem::ServiceDown => (
            RESTART,
            "The Bluetooth daemon nabz-bt refuses the questions: it failed or was stopped (systemctl status nabz-bt, nabzctl logs nabz-bt).",
        ),
        Problem::NoAccess => (
            RESTART,
            "nabz may not reach /run/nabz-bt.sock (expected: owner root, group nabz, mode 0660).",
        ),
        Problem::NoAnswer => (
            "The Bluetooth of the rabbit does not answer for now. Wait a few minutes; if it happens again, restart the rabbit (System page).",
            "nabz-bt did not answer a question in time; if it happens again, restart nabz-bt.",
        ),
        Problem::NoController => (
            RESTART,
            "No Bluetooth controller (hci0): the rabbit was not restarted since Bluetooth was set up, or hciuart.service failed.",
        ),
        Problem::Controller => (
            RESTART,
            "The Bluetooth controller (hci0) does not answer as it should: see the log of nabz-bt.",
        ),
    };
    Some(ProblemText {
        text: lang.t(text).to_owned(),
        detail: lang.t(detail).to_owned(),
    })
}

/// When the first greeting comes, once a phone is added: never for the
/// first state nabz sees (docs/accueil.md), so at the next return after
/// `absence_minutes` away.
fn first_greeting(lang: Lang, absence_minutes: i32) -> String {
    interpolate(
        lang.t("The first greeting comes the next time the person comes home after at least %(minutes)s minutes away, outside the quiet hours."),
        &[("minutes", absence_minutes.to_string().as_str())],
    )
}

/// The label of a greeting of the list.
fn greeting_label(lang: Lang, greeting: &Greeting) -> String {
    let msgid = match greeting {
        Greeting::EarsAndLights => "Ears and lights",
        Greeting::Taichi => "Tai chi",
        Greeting::Surprise => "A mood sound (Surprises)",
        Greeting::Wakeup => "A wake-up sound (Clock)",
        Greeting::Choreography(name) => return name.clone(),
    };
    lang.t(msgid).to_owned()
}

/// The greetings offered: the built-in ones, then the saved choreographies.
async fn greetings(app: &App, lang: Lang) -> Vec<Choice> {
    let mut choices: Vec<Choice> = Greeting::BUILT_IN
        .iter()
        .map(|greeting| (greeting.key(), greeting_label(lang, greeting)))
        .collect();
    match choreographies::saved(choreographies::library(app)).await {
        Ok(saved) => choices.extend(saved.into_iter().map(|(name, model)| {
            let label = interpolate(
                lang.t("Choreography: %(title)s"),
                &[("title", model.title.as_str())],
            );
            (Greeting::Choreography(name).key(), label)
        })),
        Err(error) => tracing::warn!(%error, "choreographies not listed for Welcome home"),
    }
    choices
}

/// The phones, with what nabz wrote of them in the last 24 hours only
/// (older is emptied first: nabpresence::status::PURGE).
async fn phones(
    db: &Client,
    lang: Lang,
    phrases: &mut Phrases,
    voices: &Path,
) -> Result<Vec<Phone>, AppError> {
    db.execute(PURGE, &[]).await?;
    let rows = db
        .query(
            "SELECT id, name, address, greeting, \
             CASE WHEN state_at >= now() - interval '24 hours' THEN state ELSE 'unknown' END, \
             CASE WHEN last_seen >= now() - interval '24 hours' \
             THEN extract(epoch FROM now() - last_seen)::bigint END, speak_phrase \
             FROM nabpresenced_phone ORDER BY name",
            &[],
        )
        .await?;
    let mut phones = Vec::new();
    for row in rows {
        let id: i32 = row.try_get(0)?;
        let name: String = row.try_get(1)?;
        let key: String = row.try_get(4)?;
        let seconds: Option<i64> = row.try_get(5)?;
        let own = phrases.own.remove(&id).unwrap_or_default();
        let remove_question = interpolate(
            lang.t("Remove %(name)s's phone?"),
            &[("name", name.as_str())],
        );
        let remove_note = if own.is_empty() {
            String::new()
        } else {
            lang.t("Their own phrases will be removed too.").to_owned()
        };
        let texts: Vec<String> = own
            .iter()
            .chain(&phrases.general)
            .map(|phrase| nabvoices::fill(&phrase.text, &name))
            .collect();
        let state = status::State::from_key(&key).unwrap_or(status::State::Unknown);
        let state_text = match state {
            status::State::Present => lang.t("At home"),
            status::State::Absent => lang.t("Away"),
            status::State::Unknown => lang.t("Not known yet"),
        };
        phones.push(Phone {
            id,
            ready: ready_text(lang, &texts, voices),
            remove_question,
            remove_note,
            name,
            speak: row.try_get(6)?,
            phrases: own,
            address: row.try_get(2)?,
            greeting: row.try_get(3)?,
            present: state == status::State::Present,
            state: state_text.to_owned(),
            seen: seconds.map_or_else(String::new, |seconds| {
                // Under a minute, "0 minutes ago" reads oddly.
                if seconds < 60 {
                    return lang.t("seen just now").to_owned();
                }
                interpolate(
                    lang.t("seen %(time)s ago"),
                    &[("time", timesince(lang, seconds.max(0)).as_str())],
                )
            }),
        });
    }
    Ok(phones)
}

/// "3 phrases ready out of 5", translated: the voices of `texts` whose file
/// is in `voices` (made by nabz, crate nabvoices).
fn ready_text(lang: Lang, texts: &[String], voices: &Path) -> String {
    let ready = texts
        .iter()
        .filter(|text| nabvoices::path(voices, text, Tone::Normal).exists())
        .count();
    interpolate(
        lang.ngettext(
            "%(ready)s phrase ready out of %(count)s",
            "%(ready)s phrases ready out of %(count)s",
            u64::try_from(ready).unwrap_or(u64::MAX),
        ),
        &[
            ("ready", ready.to_string().as_str()),
            ("count", texts.len().to_string().as_str()),
        ],
    )
}

/// Every phrase of the welcome, in the order they were written.
#[derive(Default)]
struct Phrases {
    general: Vec<Phrase>,
    /// Those of each phone.
    own: HashMap<i32, Vec<Phrase>>,
}

async fn phrases(db: &Client) -> Result<Phrases, AppError> {
    let mut phrases = Phrases::default();
    for row in db
        .query(
            "SELECT id, phone_id, text::text FROM nabpresenced_phrase ORDER BY id",
            &[],
        )
        .await?
    {
        let phrase = Phrase {
            id: row.try_get(0)?,
            text: row.try_get(2)?,
        };
        match row.try_get::<_, Option<i32>>(1)? {
            Some(phone) => phrases.own.entry(phone).or_default().push(phrase),
            None => phrases.general.push(phrase),
        }
    }
    Ok(phrases)
}

/// The phrases for everyone that migration 0009 seeds are in French: on a
/// rabbit in another language, they become English the first time the
/// card is shown (the welcome is turned on from it), as long as they are
/// exactly those (nabvoices::localized_phrases). The table locked meanwhile
/// against a phrase added or removed in another tab.
async fn localize_phrases(app: &App, locale: &str) -> Result<(), AppError> {
    if nabvoices::is_french(locale) {
        return Ok(());
    }
    let mut db = app.db.dedicated().await?;
    let transaction = db.transaction().await?;
    transaction
        .batch_execute("LOCK TABLE nabpresenced_phrase IN SHARE ROW EXCLUSIVE MODE")
        .await?;
    let rows = transaction
        .query(
            "SELECT id, text::text FROM nabpresenced_phrase WHERE phone_id IS NULL ORDER BY id",
            &[],
        )
        .await?;
    let texts = rows
        .iter()
        .map(|row| row.try_get::<_, String>(1))
        .collect::<Result<Vec<_>, _>>()?;
    let current: Vec<&str> = texts.iter().map(String::as_str).collect();
    if let Some(english) = nabvoices::localized_phrases(&current, locale) {
        for (row, text) in rows.iter().zip(english) {
            let id: i32 = row.try_get(0)?;
            transaction
                .execute(
                    "UPDATE nabpresenced_phrase SET text = $2 WHERE id = $1",
                    &[&id, &text],
                )
                .await?;
        }
    }
    transaction.commit().await?;
    Ok(())
}

async fn render(app: &App, session: &Session, notices: Notices) -> Result<Response, AppError> {
    let card = app.card(session).await?;
    localize_phrases(app, &card.locale).await?;
    let db = app.db.client().await?;
    let row = db
        .query_one(
            "SELECT enabled, absence_minutes, quiet_start, quiet_end, sleep_when_away, problem \
             FROM nabpresenced_config WHERE id = 1",
            &[],
        )
        .await?;
    let mut phrases = phrases(&db).await?;
    let voices = app.settings.data_dir.join(nabvoices::VOICES_DIR);
    let phones = phones(&db, card.lang, &mut phrases, &voices).await?;
    let enabled: bool = row.try_get(0)?;
    let problem: String = row.try_get(5)?;
    let absence_minutes: i32 = row.try_get(1)?;
    html(
        &Card {
            full: phones.len() >= MAX_PHONES,
            greetings: greetings(app, card.lang).await,
            general: phrases.general,
            voice_enrolled: voice_enrolled(&db).await?,
            max_phrases: MAX_PHRASES,
            max_phrase: MAX_PHRASE,
            placeholder: PLACEHOLDER,
            problem: shown_problem(card.lang, enabled, &problem),
            lang: card.lang,
            csrf_token: card.csrf_token,
            notices,
            enabled,
            first_greeting: first_greeting(card.lang, absence_minutes),
            absence_minutes,
            quiet_start: clock_time(row.try_get(2)?),
            quiet_end: clock_time(row.try_get(3)?),
            sleep_when_away: row.try_get(4)?,
            phones,
            max_name: MAX_NAME,
            max_address: TYPED_MAX_LENGTH,
            min_absence: MIN_ABSENCE,
            max_absence: MAX_ABSENCE,
        },
        &card.locale,
    )
}

pub async fn settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    render(&app, &session, Notices::default()).await
}

/// An action of the card (the field `action` of its forms).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    /// The settings: absence, quiet hours, sleep while away.
    Settings,
    /// The switch of the row: on or off.
    Switch,
    Add,
    Greeting,
    Remove,
    /// The button of the card that turns the welcome on.
    Enable,
    Speak,
    AddPhrase,
    RemovePhrase,
}

impl Action {
    fn of(text: &str) -> Option<Action> {
        Some(match text {
            "settings" => Action::Settings,
            "switch" => Action::Switch,
            "add" => Action::Add,
            "greeting" => Action::Greeting,
            "remove" => Action::Remove,
            "enable" => Action::Enable,
            "speak" => Action::Speak,
            "add_phrase" => Action::AddPhrase,
            "remove_phrase" => Action::RemovePhrase,
            _ => return None,
        })
    }

    /// Where the card says its outcome (None: an unknown action).
    fn place(action: Option<Action>, refused: bool) -> Place {
        match action {
            Some(Action::Speak | Action::AddPhrase | Action::RemovePhrase) => Place::Phrases,
            Some(Action::Add) if refused => Place::Add,
            Some(Action::Settings) if refused => Place::Settings,
            _ if refused => Place::Top,
            _ => Place::Phones,
        }
    }
}

/// Why the card refused an action.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Refusal {
    Name,
    Address(Typo),
    Greeting,
    Full,
    /// Another phone has this first name.
    NameTaken,
    /// This phone is in the list already, under this first name.
    AddressTaken(String),
    Phrase,
    PhrasesFull,
    Absence,
    Time,
    InvalidValue,
    UnknownAction,
}

impl Refusal {
    fn message(&self, lang: Lang) -> String {
        let counted = |msgid: &str, count: usize| {
            interpolate(lang.t(msgid), &[("count", count.to_string().as_str())])
        };
        match self {
            Refusal::Name => counted(
                "A first name has 1 to %(count)s characters, on one line, without invisible characters.",
                MAX_NAME,
            ),
            Refusal::Address(Typo::Digits(count)) => interpolate(
                lang.ngettext(
                    "This address has %(count)s digit or letter instead of 12. Copy it again as the phone shows it, for example 00:11:22:33:44:55.",
                    "This address has %(count)s digits or letters instead of 12. Copy it again as the phone shows it, for example 00:11:22:33:44:55.",
                    u64::try_from(*count).unwrap_or(u64::MAX),
                ),
                &[("count", count.to_string().as_str())],
            ),
            Refusal::Address(Typo::Character(character)) => interpolate(
                lang.t("An address holds only digits and the letters A to F: “%(character)s” is not one of them (a letter O instead of a zero?). Copy it again as the phone shows it, for example 00:11:22:33:44:55."),
                &[("character", shown_character(*character).as_str())],
            ),
            Refusal::Address(Typo::Shape) => lang
                .t("This address does not look like a Bluetooth address. Copy it again as the phone shows it: 6 pairs of digits or letters, for example 00:11:22:33:44:55.")
                .to_owned(),
            Refusal::Address(Typo::NotADevice) => lang
                .t("This address belongs to no phone (all zeros or all F). Copy it again as the phone shows it, for example 00:11:22:33:44:55.")
                .to_owned(),
            Refusal::Greeting => lang.t("Unknown greeting.").to_owned(),
            Refusal::Full => counted("%(count)s phones at most.", MAX_PHONES),
            Refusal::NameTaken => lang
                .t("Another phone has this first name. Choose another one, for example with the initial of the last name.")
                .to_owned(),
            Refusal::AddressTaken(name) => interpolate(
                lang.t("This phone is already in the list: it is %(name)s's."),
                &[("name", name.as_str())],
            ),
            Refusal::Phrase => interpolate(
                lang.t("A phrase has 1 to %(count)s characters, on one line, without invisible characters, and at most %(placeholders)s times %(placeholder)s."),
                &[
                    ("count", MAX_PHRASE.to_string().as_str()),
                    ("placeholders", MAX_PLACEHOLDERS.to_string().as_str()),
                    ("placeholder", PLACEHOLDER),
                ],
            ),
            Refusal::PhrasesFull => counted("%(count)s phrases at most.", MAX_PHRASES),
            Refusal::Absence => interpolate(
                lang.t("The absence is from %(min)s to %(max)s minutes."),
                &[
                    ("min", MIN_ABSENCE.to_string().as_str()),
                    ("max", MAX_ABSENCE.to_string().as_str()),
                ],
            ),
            Refusal::Time => lang
                .t("A time is written HH:MM, from 00:00 to 23:59.")
                .to_owned(),
            Refusal::InvalidValue => lang.t("Invalid value").to_owned(),
            Refusal::UnknownAction => lang.t("Unknown action").to_owned(),
        }
    }

    /// The field of the addition it concerns, marked invalid (None: none in
    /// particular).
    fn field(&self) -> Option<Field> {
        match self {
            Refusal::Name | Refusal::NameTaken => Some(Field::Name),
            Refusal::Address(_) | Refusal::AddressTaken(_) => Some(Field::Address),
            Refusal::Greeting => Some(Field::Greeting),
            _ => None,
        }
    }
}

/// A refused character as the message shows it: a control character has no
/// glyph, so its code (`U+0001`); any other as it is.
fn shown_character(character: char) -> String {
    if character.is_control() {
        format!("U+{:04X}", u32::from(character))
    } else {
        character.to_string()
    }
}

/// What an action did, for the confirmation of the card.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Done {
    /// Saved, nothing to say (the card shows it).
    Saved,
    /// A phone added; `turned_on`: the first one, which turned the welcome on.
    Added { name: String, turned_on: bool },
    /// A phone removed, with its first name.
    Removed(String),
    /// The welcome turned on by the button of the card.
    TurnedOn,
    /// A phrase of the welcome added.
    PhraseAdded,
    /// A phrase of the welcome deleted.
    PhraseDeleted,
}

impl Done {
    fn confirmation(&self, lang: Lang) -> Option<String> {
        let named = |msgid: &str, name: &str| interpolate(lang.t(msgid), &[("name", name)]);
        match self {
            Done::Saved => None,
            Done::Added { name, turned_on } => {
                let added = named("%(name)s's phone added.", name);
                Some(if *turned_on {
                    format!("{added} {}", lang.t("Welcome home is now on."))
                } else {
                    added
                })
            }
            Done::Removed(name) => Some(named("%(name)s's phone removed.", name)),
            Done::TurnedOn => Some(lang.t("Welcome home is on.").to_owned()),
            Done::PhraseAdded => Some(lang.t("Phrase added.").to_owned()),
            Done::PhraseDeleted => Some(lang.t("Phrase deleted.").to_owned()),
        }
    }
}

/// The settings of the form (action `settings`), checked; never `enabled`
/// (the switch of the row, action `switch`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CardSettings {
    absence_minutes: i32,
    quiet_start: i32,
    quiet_end: i32,
    sleep_when_away: bool,
}

fn checked_settings(field: impl Fn(&str) -> String) -> Result<CardSettings, Refusal> {
    let absence_minutes = field("absence_minutes")
        .parse::<i32>()
        .ok()
        .filter(|minutes| (MIN_ABSENCE..=MAX_ABSENCE).contains(minutes))
        .ok_or(Refusal::Absence)?;
    Ok(CardSettings {
        absence_minutes,
        quiet_start: parse_clock_time(&field("quiet_start")).ok_or(Refusal::Time)?,
        quiet_end: parse_clock_time(&field("quiet_end")).ok_or(Refusal::Time)?,
        sleep_when_away: field("sleep_when_away") == "on",
    })
}

/// A greeting of the form: a built-in one, or a choreography saved now.
async fn checked_greeting(app: &App, key: &str) -> Result<String, Refusal> {
    let greeting = Greeting::from_key(key).ok_or(Refusal::Greeting)?;
    if let Greeting::Choreography(name) = &greeting {
        let saved = choreographies::saved(choreographies::library(app))
            .await
            .unwrap_or_default();
        if !saved.iter().any(|(saved, _)| saved == name) {
            return Err(Refusal::Greeting);
        }
    }
    Ok(greeting.key())
}

/// Characters of [`PLACEHOLDER`] (checked by a test).
const PLACEHOLDER_CHARS: usize = 8;
/// The most [`PLACEHOLDER`] in a phrase: with the longest first name in
/// each, the text said stays within what the message server accepts
/// ([`MAX_TEXT`]).
const MAX_PLACEHOLDERS: usize = (MAX_TEXT - MAX_PHRASE) / (MAX_NAME - PLACEHOLDER_CHARS);

/// A phrase of the form, trimmed: [`valid_phrase`], with at most
/// [`MAX_PLACEHOLDERS`] first names.
fn checked_phrase(text: &str) -> Result<String, Refusal> {
    let text = text.trim();
    if valid_phrase(text) && text.matches(PLACEHOLDER).count() <= MAX_PLACEHOLDERS {
        Ok(text.to_owned())
    } else {
        Err(Refusal::Phrase)
    }
}

/// Adds a phrase for `phone` (None: for everyone), at most [`MAX_PHRASES`]
/// for each, as [`add_phone`] counts its phones.
async fn add_phrase(
    app: &App,
    phone: Option<i32>,
    text: &str,
) -> Result<Result<(), Refusal>, AppError> {
    let mut db = app.db.dedicated().await?;
    let transaction = db.transaction().await?;
    transaction
        .batch_execute("LOCK TABLE nabpresenced_phrase IN SHARE ROW EXCLUSIVE MODE")
        .await?;
    let count: i64 = transaction
        .query_one(
            "SELECT count(*) FROM nabpresenced_phrase WHERE phone_id IS NOT DISTINCT FROM $1",
            &[&phone],
        )
        .await?
        .try_get(0)?;
    if usize::try_from(count).is_ok_and(|count| count >= MAX_PHRASES) {
        return Ok(Err(Refusal::PhrasesFull));
    }
    // A phone removed meanwhile (another tab): nothing added.
    let added = transaction
        .execute(
            "INSERT INTO nabpresenced_phrase (phone_id, text) SELECT $1, $2 \
             WHERE $1::integer IS NULL OR EXISTS (SELECT 1 FROM nabpresenced_phone WHERE id = $1)",
            &[&phone, &text],
        )
        .await?;
    transaction.commit().await?;
    Ok(if added == 0 {
        Err(Refusal::InvalidValue)
    } else {
        Ok(())
    })
}

/// Adds a phone, at most [`MAX_PHONES`]: the count and the insertion in one
/// transaction, the table locked against another addition meanwhile (a
/// connection of its own: the shared one may serve another request). The
/// first phone of an empty list turns the welcome on: whoever adds a phone
/// wants it greeted. A first name or an address already in the list is
/// refused, the address first (the phone is there already, under its first
/// name).
async fn add_phone(
    app: &App,
    name: &str,
    address: &str,
    greeting: &str,
) -> Result<Result<Done, Refusal>, AppError> {
    let mut db = app.db.dedicated().await?;
    let transaction = db.transaction().await?;
    transaction
        .batch_execute("LOCK TABLE nabpresenced_phone IN SHARE ROW EXCLUSIVE MODE")
        .await?;
    let count: i64 = transaction
        .query_one("SELECT count(*) FROM nabpresenced_phone", &[])
        .await?
        .try_get(0)?;
    if usize::try_from(count).is_ok_and(|count| count >= MAX_PHONES) {
        return Ok(Err(Refusal::Full));
    }
    // The columns are UNIQUE: the table locked, nothing else adds one.
    let taken = transaction
        .query_opt(
            "SELECT name, address = $2 FROM nabpresenced_phone WHERE name = $1 OR address = $2 \
             ORDER BY address = $2 DESC LIMIT 1",
            &[&name, &address],
        )
        .await?;
    if let Some(row) = taken {
        return Ok(Err(if row.try_get(1)? {
            Refusal::AddressTaken(row.try_get(0)?)
        } else {
            Refusal::NameTaken
        }));
    }
    transaction
        .execute(
            "INSERT INTO nabpresenced_phone (name, address, greeting) VALUES ($1, $2, $3)",
            &[&name, &address, &greeting],
        )
        .await?;
    let turned_on = count == 0 && transaction.execute(TURN_ON, &[]).await? == 1;
    transaction.commit().await?;
    Ok(Ok(Done::Added {
        name: name.to_owned(),
        turned_on,
    }))
}

/// Turns the welcome on; one row changed if it was off.
const TURN_ON: &str = "UPDATE nabpresenced_config SET enabled = true WHERE id = 1 AND NOT enabled";

/// Applies the action of the form (None: unknown).
async fn apply_action(
    app: &App,
    db: &Client,
    action: Option<Action>,
    form: &HashMap<String, String>,
) -> Result<Result<Done, Refusal>, AppError> {
    let field = |name: &str| form.get(name).map_or("", |value| value.trim()).to_owned();
    let Some(action) = action else {
        return Ok(Err(Refusal::UnknownAction));
    };
    match action {
        Action::Settings => {
            let settings = match checked_settings(field) {
                Ok(settings) => settings,
                Err(refusal) => return Ok(Err(refusal)),
            };
            db.execute(
                "UPDATE nabpresenced_config SET absence_minutes = $1, \
                 quiet_start = $2, quiet_end = $3, sleep_when_away = $4 WHERE id = 1",
                &[
                    &settings.absence_minutes,
                    &settings.quiet_start,
                    &settings.quiet_end,
                    &settings.sleep_when_away,
                ],
            )
            .await?;
        }
        Action::Switch => {
            // As a browser sends a checkbox: "on", or absent.
            let enabled = field("enabled") == "on";
            db.execute(
                "UPDATE nabpresenced_config SET enabled = $1 WHERE id = 1",
                &[&enabled],
            )
            .await?;
            if !enabled {
                // Nothing is kept of a welcome turned off.
                db.execute(FORGET, &[]).await?;
            }
        }
        Action::Add => {
            let name = field("name");
            if !valid_name(&name) {
                return Ok(Err(Refusal::Name));
            }
            let address = match typed_address(&field("address")) {
                Ok(address) => address,
                Err(refusal) => return Ok(Err(refusal)),
            };
            let greeting = match checked_greeting(app, &field("greeting")).await {
                Ok(greeting) => greeting,
                Err(refusal) => return Ok(Err(refusal)),
            };
            return add_phone(app, &name, &address, &greeting).await;
        }
        Action::Greeting => {
            let Ok(id) = field("id").parse::<i32>() else {
                return Ok(Err(Refusal::InvalidValue));
            };
            let greeting = match checked_greeting(app, &field("greeting")).await {
                Ok(greeting) => greeting,
                Err(refusal) => return Ok(Err(refusal)),
            };
            db.execute(
                "UPDATE nabpresenced_phone SET greeting = $2 WHERE id = $1",
                &[&id, &greeting],
            )
            .await?;
        }
        Action::Remove => {
            let Ok(id) = field("id").parse::<i32>() else {
                return Ok(Err(Refusal::InvalidValue));
            };
            // Its phrases go with it (ON DELETE CASCADE); nabz removes their
            // voices at its next cleaning. Already removed (another tab):
            // nothing to confirm.
            let removed = db
                .query_opt(
                    "DELETE FROM nabpresenced_phone WHERE id = $1 RETURNING name",
                    &[&id],
                )
                .await?;
            if let Some(row) = removed {
                return Ok(Ok(Done::Removed(row.try_get(0)?)));
            }
        }
        Action::Enable => {
            // Already on (another tab): said the same way.
            db.execute(TURN_ON, &[]).await?;
            return Ok(Ok(Done::TurnedOn));
        }
        Action::Speak => {
            let Ok(id) = field("id").parse::<i32>() else {
                return Ok(Err(Refusal::InvalidValue));
            };
            db.execute(
                "UPDATE nabpresenced_phone SET speak_phrase = $2 WHERE id = $1",
                &[&id, &(field("speak") == "on")],
            )
            .await?;
        }
        Action::AddPhrase => {
            // Empty: a phrase for everyone.
            let phone = match field("phone").as_str() {
                "" => None,
                id => match id.parse::<i32>() {
                    Ok(id) => Some(id),
                    Err(_) => return Ok(Err(Refusal::InvalidValue)),
                },
            };
            let text = match checked_phrase(&field("text")) {
                Ok(text) => text,
                Err(refusal) => return Ok(Err(refusal)),
            };
            return Ok(add_phrase(app, phone, &text)
                .await?
                .map(|()| Done::PhraseAdded));
        }
        Action::RemovePhrase => {
            let Ok(id) = field("id").parse::<i32>() else {
                return Ok(Err(Refusal::InvalidValue));
            };
            // Already removed (another tab): nothing to confirm.
            if db
                .execute("DELETE FROM nabpresenced_phrase WHERE id = $1", &[&id])
                .await?
                == 1
            {
                return Ok(Ok(Done::PhraseDeleted));
            }
        }
    }
    Ok(Ok(Done::Saved))
}

/// What the card says of the outcome of `action` ([`Action::place`]): a
/// refusal next to its form (the addition keeps what was typed and marks
/// its field), a confirmation next to the list.
fn notices(
    lang: Lang,
    action: Option<Action>,
    form: &HashMap<String, String>,
    outcome: Result<Done, Refusal>,
) -> Notices {
    let refusal = match outcome {
        Ok(done) => {
            return Notices {
                message: done.confirmation(lang).map(|text| CardMessage {
                    place: Action::place(action, false),
                    kind: AlertKind::Ok,
                    text,
                }),
                ..Notices::default()
            };
        }
        Err(refusal) => refusal,
    };
    let message = Some(CardMessage {
        place: Action::place(action, true),
        kind: AlertKind::Bad,
        text: refusal.message(lang),
    });
    if action != Some(Action::Add) {
        return Notices {
            message,
            ..Notices::default()
        };
    }
    let field = |name: &str| form.get(name).cloned().unwrap_or_default();
    Notices {
        message,
        typed: Typed {
            name: field("name"),
            address: field("address"),
            greeting: field("greeting"),
        },
        invalid: refusal.field(),
    }
}

pub async fn save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let lang = Lang::of_locale(&app.locale().await?);
    let action = form
        .get("action")
        .and_then(|action| Action::of(action.trim()));
    let outcome = apply_action(&app, &db, action, &form).await?;
    if outcome.is_ok() {
        app.privileged.reload("nabpresenced").await;
    }
    render(&app, &session, notices(lang, action, &form, outcome)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_typed_in_the_card() {
        for (typed, kept) in [
            ("AA:BB:CC:DD:EE:01", "AA:BB:CC:DD:EE:01"),
            (" aa:bb:cc:dd:ee:01 ", "AA:BB:CC:DD:EE:01"),
            ("00-11-22-33-44-55", "00:11:22:33:44:55"),
            ("001122334455", "00:11:22:33:44:55"),
            ("00 11 22 33 44 55", "00:11:22:33:44:55"),
            ("0011.2233.4455", "00:11:22:33:44:55"),
            ("00:11-22.33 44:55", "00:11:22:33:44:55"),
        ] {
            assert_eq!(typed_address(typed).as_deref(), Ok(kept), "{typed}");
        }
        for (refused, typo) in [
            ("", Typo::Digits(0)),
            ("AA:BB:CC:DD:EE", Typo::Digits(10)),
            ("AA:BB:CC:DD:EE:01:02", Typo::Digits(14)),
            ("AA:BB:CC:DD:EE:0G", Typo::Character('G')),
            (
                "AA:BB:CC:DD:EE:01'; DROP TABLE x; --",
                Typo::Character('\''),
            ),
            ("AA:BB:CC:DD:EE:0\u{1}", Typo::Character('\u{1}')),
            // Invisible format characters of a copy: ignored.
            ("\u{200E}AA:BB:CC:DD:EE:0G", Typo::Character('G')),
            ("A:ABB:CC:DD:EE:01", Typo::Shape),
            ("00:00:00:00:00:00", Typo::NotADevice),
            ("FF:FF:FF:FF:FF:FF", Typo::NotADevice),
        ] {
            assert_eq!(
                typed_address(refused),
                Err(Refusal::Address(typo)),
                "{refused:?}"
            );
        }
        // Each refusal says what to do, with the made-up example.
        let english = Lang::of_locale("en_US");
        for typo in [
            Typo::Digits(10),
            Typo::Character('O'),
            Typo::Shape,
            Typo::NotADevice,
        ] {
            let message = Refusal::Address(typo).message(english);
            assert!(message.contains("00:11:22:33:44:55"), "{message}");
        }
        assert!(
            Refusal::Address(Typo::Digits(10))
                .message(english)
                .contains("10 digits")
        );
        assert!(
            Refusal::Address(Typo::Character('O'))
                .message(english)
                .contains("“O”")
        );
        // A control character has no glyph: shown by its code.
        let control = Refusal::Address(Typo::Character('\u{1}')).message(english);
        assert!(
            control.contains("“U+0001”") && !control.contains('\u{1}'),
            "{control}"
        );
        assert_eq!(shown_character('\u{7F}'), "U+007F");
        assert_eq!(shown_character('é'), "é");
        assert_eq!(
            typed_address("\u{200E}aa:bb:cc:dd:ee:01\u{FEFF}").as_deref(),
            Ok("AA:BB:CC:DD:EE:01")
        );
        // All zeros: six pairs indeed, but no phone; said apart.
        let zeros = Refusal::Address(Typo::NotADevice).message(english);
        assert!(
            zeros.contains("all zeros") && !zeros.contains("6 pairs"),
            "{zeros}"
        );
        // The field of the card takes what the tolerant reading takes.
        assert!("00 : 11 : 22 : 33 : 44 : 55".len() <= TYPED_MAX_LENGTH);
    }

    #[test]
    fn times_of_the_card() {
        assert_eq!(parse_clock_time("22:00"), Some(1320));
        assert_eq!(parse_clock_time("8:05"), Some(485));
        assert_eq!(parse_clock_time("00:00"), Some(0));
        assert_eq!(parse_clock_time("23:59"), Some(1439));
        for refused in [
            "", "24:00", "12:60", "12", "12:5", "-1:00", "+1:00", "1:00:00", "٣:00",
        ] {
            assert_eq!(parse_clock_time(refused), None, "{refused}");
        }
        assert_eq!(clock_time(485), "08:05");
        assert_eq!(parse_clock_time(&clock_time(1439)), Some(1439));
    }

    #[test]
    fn settings_of_the_form() {
        let form = |fields: &[(&str, &str)]| {
            let fields: HashMap<String, String> = fields
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect();
            checked_settings(move |name| fields.get(name).cloned().unwrap_or_default())
        };
        let good = [
            ("sleep_when_away", "on"),
            ("absence_minutes", "30"),
            ("quiet_start", "22:00"),
            ("quiet_end", "08:00"),
        ];
        assert_eq!(
            form(&good),
            Ok(CardSettings {
                absence_minutes: 30,
                quiet_start: 1320,
                quiet_end: 480,
                sleep_when_away: true
            })
        );
        let mut low = good;
        low[1] = ("absence_minutes", "4");
        assert_eq!(form(&low), Err(Refusal::Absence));
        let mut high = good;
        high[1] = ("absence_minutes", "1441");
        assert_eq!(form(&high), Err(Refusal::Absence));
        let mut time = good;
        time[2] = ("quiet_start", "25:00");
        assert_eq!(form(&time), Err(Refusal::Time));
    }

    #[test]
    fn phrases_of_the_form() {
        assert_eq!(PLACEHOLDER.chars().count(), PLACEHOLDER_CHARS);
        assert_eq!(MAX_PLACEHOLDERS, 5, "the number written in docs/accueil.md");
        assert_eq!(
            checked_phrase("  Te revoilà, {prénom} !  "),
            Ok("Te revoilà, {prénom} !".to_owned())
        );
        assert_eq!(checked_phrase("Bonjour !"), Ok("Bonjour !".to_owned()));
        // The most first names, the phrase as long as it may be: the text
        // said with the longest first name is still accepted by the server.
        let most = PLACEHOLDER.repeat(MAX_PLACEHOLDERS);
        let longest = format!("{most}{}", "a".repeat(MAX_PHRASE - most.chars().count()));
        assert_eq!(checked_phrase(&longest), Ok(longest.clone()));
        let said = nabvoices::fill(&longest, &"é".repeat(MAX_NAME));
        assert!(said.chars().count() <= MAX_TEXT, "{}", said.chars().count());
        for refused in [
            String::new(),
            "   ".to_owned(),
            "a".repeat(MAX_PHRASE + 1),
            "Bonjour\n{prénom}".to_owned(),
            "Bonjour {prénom}\u{200B}".to_owned(),
            PLACEHOLDER.repeat(MAX_PLACEHOLDERS + 1),
        ] {
            assert_eq!(
                checked_phrase(&refused),
                Err(Refusal::Phrase),
                "{refused:?}"
            );
        }
    }

    #[test]
    fn phrases_ready() -> anyhow::Result<()> {
        let english = Lang::of_locale("en_US");
        let voices = tempfile::tempdir()?;
        let texts = ["Bonjour Léa !".to_owned(), "Te revoilà, Léa !".to_owned()];
        assert_eq!(
            ready_text(english, &texts, voices.path()),
            "0 phrases ready out of 2"
        );
        std::fs::write(nabvoices::path(voices.path(), &texts[1], Tone::Normal), b"")?;
        assert_eq!(
            ready_text(english, &texts, voices.path()),
            "1 phrase ready out of 2"
        );
        assert_eq!(
            ready_text(Lang::French, &texts, voices.path()),
            "1 phrase prête sur 2"
        );
        Ok(())
    }

    #[test]
    fn problems_translated() -> anyhow::Result<()> {
        let english = Lang::of_locale("en_US");
        assert!(problem_text(english, Problem::None.key()).is_none());
        // Everyday words first, the technical detail apart, for whoever helps.
        for problem in Problem::ALL.into_iter().skip(1) {
            let Some(shown) = problem_text(english, problem.key()) else {
                anyhow::bail!("{problem:?}: not shown");
            };
            assert!(
                !shown.text.is_empty() && !shown.detail.is_empty(),
                "{problem:?}"
            );
            for jargon in [
                "nabz-bt",
                "hci0",
                "systemctl",
                "root",
                "/opt",
                ".sh",
                "socket",
            ] {
                assert!(!shown.text.contains(jargon), "{problem:?}: {}", shown.text);
            }
        }
        let detail = |problem: Problem| {
            problem_text(english, problem.key()).map_or_else(String::new, |shown| shown.detail)
        };
        assert!(detail(Problem::NotSetUp).contains("activer-bluetooth.sh"));
        assert!(detail(Problem::ServiceDown).contains("systemctl status nabz-bt"));
        assert!(detail(Problem::NoController).contains("hci0"));
        let unknown = problem_text(english, "autre");
        assert_eq!(
            unknown.map(|shown| (shown.text, shown.detail)),
            Some(("autre".to_owned(), String::new()))
        );
        assert_eq!(
            Refusal::Full.message(english),
            format!("{MAX_PHONES} phones at most.")
        );
        // Off, nabz does not look for the phones: no problem shown.
        let key = Problem::NotSetUp.key();
        assert!(shown_problem(english, false, key).is_none());
        assert!(shown_problem(english, true, key).is_some());
        assert!(shown_problem(english, true, Problem::None.key()).is_none());
        // Two different problems, two different words.
        let text = |problem: Problem| {
            problem_text(Lang::French, problem.key()).map_or_else(String::new, |shown| shown.text)
        };
        assert!(text(Problem::NotSetUp).contains("n'est pas installé"));
        assert!(text(Problem::ServiceDown).contains("ne démarre pas"));
        Ok(())
    }

    #[test]
    fn actions_of_the_form() {
        for (text, action) in [
            ("settings", Action::Settings),
            ("switch", Action::Switch),
            ("add", Action::Add),
            ("greeting", Action::Greeting),
            ("remove", Action::Remove),
            ("enable", Action::Enable),
            ("speak", Action::Speak),
            ("add_phrase", Action::AddPhrase),
            ("remove_phrase", Action::RemovePhrase),
        ] {
            assert_eq!(Action::of(text), Some(action), "{text}");
        }
        for unknown in ["", "Add", "inconnue", "add "] {
            assert_eq!(Action::of(unknown), None, "{unknown:?}");
        }
    }

    #[test]
    fn notices_next_to_their_form() {
        let english = Lang::of_locale("en_US");
        let form = |fields: &[(&str, &str)]| -> HashMap<String, String> {
            fields
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect()
        };
        let place = |notices: &Notices| notices.message.as_ref().map(|message| message.place);
        let kind = |notices: &Notices| notices.message.as_ref().map(|message| message.kind);
        // A refused addition: above its button, with what was typed.
        let add = form(&[
            ("action", "add"),
            ("name", " Léa "),
            ("address", "00:11:22:33:44:5G"),
            ("greeting", "taichi"),
        ]);
        let adding = Some(Action::Add);
        let refused = notices(
            english,
            adding,
            &add,
            Err(Refusal::Address(Typo::Character('G'))),
        );
        assert_eq!(place(&refused), Some(Place::Add));
        assert_eq!(kind(&refused), Some(AlertKind::Bad));
        assert_eq!(
            refused.typed,
            Typed {
                name: " Léa ".to_owned(),
                address: "00:11:22:33:44:5G".to_owned(),
                greeting: "taichi".to_owned(),
            }
        );
        assert!(refused.invalid(Field::Address) && !refused.invalid(Field::Name));
        let invalid = |refusal: Refusal| notices(english, adding, &add, Err(refusal)).invalid;
        assert_eq!(invalid(Refusal::Name), Some(Field::Name));
        assert_eq!(invalid(Refusal::NameTaken), Some(Field::Name));
        assert_eq!(
            invalid(Refusal::AddressTaken("Tom".to_owned())),
            Some(Field::Address)
        );
        assert_eq!(invalid(Refusal::Greeting), Some(Field::Greeting));
        assert_eq!(invalid(Refusal::Full), None);
        // The settings: above their button; the switch, another action: at
        // the top.
        let at = |action: &str, outcome: Result<Done, Refusal>| {
            let fields = form(&[("action", action)]);
            place(&notices(english, Action::of(action), &fields, outcome))
        };
        assert_eq!(at("settings", Err(Refusal::Absence)), Some(Place::Settings));
        assert_eq!(at("switch", Err(Refusal::InvalidValue)), Some(Place::Top));
        assert_eq!(at("remove", Err(Refusal::InvalidValue)), Some(Place::Top));
        assert_eq!(at("x", Err(Refusal::UnknownAction)), Some(Place::Top));
        assert_eq!(at("add_phrase", Err(Refusal::Phrase)), Some(Place::Phrases));
        assert_eq!(
            at("remove_phrase", Ok(Done::PhraseDeleted)),
            Some(Place::Phrases)
        );
        assert_eq!(
            at("remove", Ok(Done::Removed("Tom".to_owned()))),
            Some(Place::Phones)
        );
        assert_eq!(at("enable", Ok(Done::TurnedOn)), Some(Place::Phones));
        // Saved: nothing to say (nabz.js says "Saved.").
        assert_eq!(at("settings", Ok(Done::Saved)), None);
        assert_eq!(at("switch", Ok(Done::Saved)), None);
        let phrase = notices(
            english,
            Some(Action::AddPhrase),
            &form(&[("action", "add_phrase"), ("text", "Coucou")]),
            Err(Refusal::Phrase),
        );
        assert_eq!(phrase.typed, Typed::default());
        assert_eq!(phrase.invalid, None);
        // A success: the confirmation, the fields empty.
        let added = notices(
            english,
            adding,
            &add,
            Ok(Done::Added {
                name: "Léa".to_owned(),
                turned_on: true,
            }),
        );
        assert_eq!(
            added.message,
            Some(CardMessage {
                place: Place::Phones,
                kind: AlertKind::Ok,
                text: "Léa's phone added. Welcome home is now on.".to_owned(),
            })
        );
        assert_eq!(added.typed, Typed::default());
        assert_eq!(added.invalid, None);
        let confirmation = |done: Done| done.confirmation(english);
        assert_eq!(
            confirmation(Done::Added {
                name: "Tom".to_owned(),
                turned_on: false
            })
            .as_deref(),
            Some("Tom's phone added.")
        );
        assert_eq!(
            confirmation(Done::Removed("Tom".to_owned())).as_deref(),
            Some("Tom's phone removed.")
        );
        assert_eq!(
            confirmation(Done::TurnedOn).as_deref(),
            Some("Welcome home is on.")
        );
        assert_eq!(confirmation(Done::Saved), None);
        assert_eq!(
            Refusal::AddressTaken("Tom".to_owned()).message(english),
            "This phone is already in the list: it is Tom's."
        );
        // In French, as the catalogue says.
        assert_eq!(
            Done::Added {
                name: "Léa".to_owned(),
                turned_on: true
            }
            .confirmation(Lang::French)
            .as_deref(),
            Some("Téléphone de Léa ajouté. L'accueil est maintenant allumé.")
        );
        assert!(
            Refusal::Address(Typo::Digits(1))
                .message(Lang::French)
                .starts_with("Cette adresse a 1 chiffre ou lettre au lieu de 12.")
        );
        assert!(
            Refusal::Address(Typo::Digits(11))
                .message(Lang::French)
                .starts_with("Cette adresse a 11 chiffres ou lettres au lieu de 12.")
        );
        assert_eq!(
            Refusal::AddressTaken("Tom".to_owned()).message(Lang::French),
            "Ce téléphone est déjà dans la liste : c'est celui de Tom."
        );
        // One msgid for the detail, as the third-party applications say it.
        assert_eq!(Lang::French.t("Detail for help"), "Détail pour l'aide");
    }

    /// The card without the database: a phone, the welcome on or off, a
    /// problem, a notice.
    fn card(enabled: bool, problem: &str, notices: Notices) -> Card {
        let lang = Lang::of_locale("en_US");
        let phone = Phone {
            id: 7,
            name: "Léa".to_owned(),
            address: "00:11:22:33:44:55".to_owned(),
            greeting: "ears-and-lights".to_owned(),
            state: lang.t("At home").to_owned(),
            present: true,
            seen: String::new(),
            speak: false,
            phrases: Vec::new(),
            ready: String::new(),
            remove_question: interpolate(lang.t("Remove %(name)s's phone?"), &[("name", "Léa")]),
            remove_note: lang.t("Their own phrases will be removed too.").to_owned(),
        };
        Card {
            lang,
            csrf_token: "jeton".to_owned(),
            notices,
            enabled,
            absence_minutes: 30,
            first_greeting: first_greeting(lang, 30),
            quiet_start: clock_time(1320),
            quiet_end: clock_time(480),
            sleep_when_away: false,
            problem: shown_problem(lang, enabled, problem),
            phones: vec![phone],
            greetings: Greeting::BUILT_IN
                .iter()
                .map(|greeting| (greeting.key(), greeting_label(lang, greeting)))
                .collect(),
            full: false,
            general: Vec::new(),
            voice_enrolled: false,
            max_phrases: MAX_PHRASES,
            max_phrase: MAX_PHRASE,
            placeholder: PLACEHOLDER,
            max_name: MAX_NAME,
            max_address: TYPED_MAX_LENGTH,
            min_absence: MIN_ABSENCE,
            max_absence: MAX_ABSENCE,
        }
    }

    #[test]
    fn card_says_the_welcome_is_off() -> anyhow::Result<()> {
        let off = card(false, "none", Notices::default()).render()?;
        assert!(off.contains("Welcome home is off"), "{off}");
        assert!(off.contains("data-action=\"enable\""), "{off}");
        assert!(off.contains("Turn Welcome home on"), "{off}");
        assert!(!off.contains("To check:"), "{off}");
        assert!(!off.contains("data-card-message"), "{off}");
        let on = card(true, "none", Notices::default()).render()?;
        assert!(!on.contains("Welcome home is off") && !on.contains("data-action=\"enable\""));
        // The switch: its own form, before the content of the row (the order
        // of the focus); the settings never send `enabled`.
        assert!(
            on.contains("name=\"enabled\" form=\"nabpresenced-switch\"")
                && on.contains("id=\"nabpresenced-switch\" action=\"/nabpresenced/settings\" data-card-form data-action=\"switch\""),
            "{on}"
        );
        assert_eq!(on.matches("name=\"enabled\"").count(), 1, "{on}");
        let switch = on.find("row-switch");
        let content = on.find("<details class=\"service\">");
        assert!(
            switch.is_some_and(|switch| content.is_some_and(|content| switch < content)),
            "{on}"
        );
        assert!(
            on.contains("To check:") && on.contains("at least 30 minutes"),
            "{on}"
        );
        assert!(on.contains("At home"), "{on}");
        // Lines, not a table; the dialog names the person and her phrases.
        assert!(!on.contains("<table"), "{on}");
        assert!(
            on.contains("data-confirm=\"Remove Léa&#39;s phone?\""),
            "{on}"
        );
        assert!(on.contains("data-confirm-note=\"Their own phrases"), "{on}");
        // The jargon only in the detail of a problem.
        assert!(
            !on.contains("activer-bluetooth.sh") && !on.contains("root"),
            "{on}"
        );
        let problem = card(true, Problem::NotSetUp.key(), Notices::default()).render()?;
        assert!(
            problem.contains("<details><summary>Detail for help</summary>"),
            "{problem}"
        );
        assert!(problem.contains("activer-bluetooth.sh"), "{problem}");
        Ok(())
    }

    #[test]
    fn card_keeps_what_was_typed() -> anyhow::Result<()> {
        let english = Lang::of_locale("en_US");
        let add = [
            ("action", "add"),
            ("name", "Zoé <b>"),
            ("address", "00:11:22:33:44:5G"),
            ("greeting", "taichi"),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
        let refused = notices(
            english,
            Some(Action::Add),
            &add,
            Err(Refusal::Address(Typo::Character('G'))),
        );
        let html = card(true, "none", refused).render()?;
        // Escaped, given back, the error just above the button Add.
        assert!(
            html.contains("value=\"Zoé &#60;b&#62;\"") || html.contains("value=\"Zoé &lt;b&gt;\""),
            "{html}"
        );
        assert!(html.contains("value=\"00:11:22:33:44:5G\""), "{html}");
        assert!(
            html.contains("<option value=\"taichi\" selected>"),
            "{html}"
        );
        assert_eq!(html.matches("data-card-message").count(), 1, "{html}");
        let error = html.find("id=\"presenceAddError\"");
        let add_button = html.find(">Add</button>");
        assert!(
            error.is_some_and(|error| add_button.is_some_and(|button| error < button)),
            "{html}"
        );
        assert!(html.contains("aria-invalid=\"true\""), "{html}");
        // A confirmation: one message, the fields empty.
        let added = notices(
            english,
            Some(Action::Add),
            &add,
            Ok(Done::Added {
                name: "Zoé".to_owned(),
                turned_on: false,
            }),
        );
        let html = card(true, "none", added).render()?;
        assert_eq!(html.matches("data-card-message").count(), 1, "{html}");
        // The apostrophe escaped as any text of a template.
        assert!(html.contains("Zoé&#39;s phone added."), "{html}");
        assert!(
            html.contains("id=\"presenceName\" name=\"name\" value=\"\""),
            "{html}"
        );
        assert!(!html.contains("aria-invalid"), "{html}");
        Ok(())
    }

    /// The list filled by another tab meanwhile: the form of addition is
    /// gone, its refusal is said at the top of the card, never lost.
    #[test]
    fn card_full_says_the_refused_addition() -> anyhow::Result<()> {
        let english = Lang::of_locale("en_US");
        let add = [("action", "add"), ("name", "Zoé")]
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect();
        let refused = notices(english, Some(Action::Add), &add, Err(Refusal::Full));
        let mut full = card(true, "none", refused);
        full.full = true;
        let html = full.render()?;
        assert!(!html.contains("data-action=\"add\""), "{html}");
        assert_eq!(html.matches("data-card-message").count(), 1, "{html}");
        assert!(
            html.contains(&format!(
                "<p class=\"alert bad\" role=\"alert\" id=\"presenceAddError\" data-card-message>{MAX_PHONES} phones at most.</p>"
            )),
            "{html}"
        );
        // At the top: before the list of the phones.
        let message = html.find("data-card-message");
        let list = html.find("<ul class=\"lines\">");
        assert!(
            message.is_some_and(|message| list.is_some_and(|list| message < list)),
            "{html}"
        );
        // Not full: just above the button Add.
        let refused = notices(english, Some(Action::Add), &add, Err(Refusal::NameTaken));
        let html = card(true, "none", refused).render()?;
        assert_eq!(html.matches("data-card-message").count(), 1, "{html}");
        let message = html.find("data-card-message");
        let form = html.find("data-action=\"add\"");
        assert!(
            message.is_some_and(|message| form.is_some_and(|form| message > form)),
            "{html}"
        );
        assert!(
            html.contains("name=\"name\" value=\"Zoé\" maxlength=\"40\" autocomplete=\"off\" class=\"grow\" aria-invalid=\"true\""),
            "{html}"
        );
        Ok(())
    }

    /// As every card: no change without the CSRF token of the session, nor
    /// from another site (refused before the database is reached).
    #[tokio::test]
    async fn csrf_like_the_other_cards() -> anyhow::Result<()> {
        use crate::app::tests::TestApp;
        use axum::body::Body;
        use axum::http::StatusCode;
        use axum::http::header::{CONTENT_TYPE, COOKIE, HOST, ORIGIN};
        let test = TestApp::new(|_| {})?;
        let (cookie, token) = test.login()?;
        let post = |origin: &str, body: String| {
            axum::extract::Request::post("/nabpresenced/settings")
                .header(HOST, "lapin.local")
                .header(ORIGIN, origin)
                .header(COOKIE, &cookie)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(body))
        };
        let add = "action=add&name=Alice&address=AA%3ABB%3ACC%3ADD%3AEE%3A01";
        for request in [
            post("http://lapin.local", add.to_owned())?,
            post(
                "http://lapin.local",
                format!("csrfmiddlewaretoken=forged&{add}"),
            )?,
            post(
                "http://evil.example",
                format!("csrfmiddlewaretoken={token}&{add}"),
            )?,
        ] {
            assert_eq!(test.send(request).await?.status(), StatusCode::FORBIDDEN);
        }
        Ok(())
    }

    /// The card with the database: settings, phones added, refused,
    /// changed and removed; the state nabz writes is shown, never more.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn welcome_card() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_text};
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_carte_accueil").await?;
        crate::migrate::migrate(&mut db).await?;
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_carte_accueil");
        })?;
        const CARD: &str = "/nabpresenced/settings";
        let card = body_text(
            test.post_form(
                CARD,
                &[
                    ("action", "add"),
                    ("name", "Alice"),
                    ("address", "aa:bb:cc:dd:ee:01"),
                    ("greeting", "taichi"),
                ],
            )
            .await?,
        )
        .await?;
        assert!(
            card.contains("Alice") && card.contains("AA:BB:CC:DD:EE:01"),
            "{card}"
        );
        const EARS: (&str, &str) = ("greeting", "ears-and-lights");
        let refused: [&[(&str, &str)]; 10] = [
            &[
                ("action", "add"),
                ("name", "Alice"),
                ("address", "AA:BB:CC:DD:EE:02"),
                EARS,
            ],
            &[
                ("action", "add"),
                ("name", "Bruno"),
                ("address", "AA:BB:CC:DD:EE:01"),
                EARS,
            ],
            &[
                ("action", "add"),
                ("name", "Bruno"),
                ("address", "pas une adresse"),
                EARS,
            ],
            &[
                ("action", "add"),
                ("name", ""),
                ("address", "AA:BB:CC:DD:EE:02"),
                EARS,
            ],
            &[
                ("action", "add"),
                ("name", "Bruno\u{202E}"),
                ("address", "AA:BB:CC:DD:EE:02"),
                EARS,
            ],
            &[
                ("action", "add"),
                ("name", "Bruno"),
                ("address", "AA:BB:CC:DD:EE:02"),
            ],
            &[
                ("action", "add"),
                ("name", "Bruno"),
                ("address", "AA:BB:CC:DD:EE:02"),
                ("greeting", "chor:absente"),
            ],
            &[
                ("action", "settings"),
                ("absence_minutes", "0"),
                ("quiet_start", "22:00"),
                ("quiet_end", "08:00"),
            ],
            &[("action", "remove"), ("id", "x")],
            &[("action", "inconnue")],
        ];
        for fields in refused {
            let card = body_text(test.post_form(CARD, fields).await?).await?;
            assert!(
                card.contains("alert bad\" role=\"alert\"") && card.contains("data-card-message"),
                "{fields:?}: {card}"
            );
        }
        test.post_form(
            CARD,
            &[
                ("action", "settings"),
                ("enabled", "on"),
                ("absence_minutes", "45"),
                ("quiet_start", "23:30"),
                ("quiet_end", "07:00"),
                ("sleep_when_away", "on"),
            ],
        )
        .await?;
        let row = db
            .query_one(
                "SELECT enabled, absence_minutes, quiet_start, quiet_end, sleep_when_away \
                 FROM nabpresenced_config",
                &[],
            )
            .await?;
        assert!(row.try_get::<_, bool>(0)? && row.try_get::<_, bool>(4)?);
        assert_eq!(
            (
                row.try_get::<_, i32>(1)?,
                row.try_get::<_, i32>(2)?,
                row.try_get::<_, i32>(3)?
            ),
            (45, 1410, 420)
        );
        // nabz writes the state and a problem: the card shows them.
        db.batch_execute(
            "UPDATE nabpresenced_phone SET state = 'present', state_at = now(), \
             last_seen = now() - interval '5 minutes'; \
             UPDATE nabpresenced_config SET problem = 'not-set-up'",
        )
        .await?;
        let card = body_text(test.get("/nabpresenced/settings").await?).await?;
        // The test base is in French.
        assert!(
            card.contains("À la maison") && card.contains("5\u{a0}minutes"),
            "{card}"
        );
        assert!(card.contains("activer-bluetooth.sh"), "{card}");
        // Older than 24 hours: neither shown nor kept.
        db.batch_execute(
            "UPDATE nabpresenced_phone SET state_at = now() - interval '25 hours', \
             last_seen = now() - interval '2 days'",
        )
        .await?;
        let card = body_text(test.get("/nabpresenced/settings").await?).await?;
        assert!(
            card.contains("Pas encore connu") && !card.contains("vu il y a"),
            "{card}"
        );
        let kept: i64 = db
            .query_one(
                "SELECT count(*) FROM nabpresenced_phone WHERE state_at IS NOT NULL \
                 OR last_seen IS NOT NULL OR state <> 'unknown'",
                &[],
            )
            .await?
            .try_get(0)?;
        assert_eq!(kept, 0);
        // The settings without `enabled` (a browser sends nothing for a
        // switch off, and the switch is no longer in their form): still on,
        // the states kept.
        db.batch_execute(
            "UPDATE nabpresenced_phone SET state = 'present', state_at = now(), last_seen = now()",
        )
        .await?;
        test.post_form(
            CARD,
            &[
                ("action", "settings"),
                ("absence_minutes", "45"),
                ("quiet_start", "23:30"),
                ("quiet_end", "07:00"),
            ],
        )
        .await?;
        let still: (bool, i64) = {
            let row = db
                .query_one(
                    "SELECT enabled, (SELECT count(*) FROM nabpresenced_phone \
                     WHERE last_seen IS NOT NULL) FROM nabpresenced_config",
                    &[],
                )
                .await?;
            (row.try_get(0)?, row.try_get(1)?)
        };
        assert_eq!(still, (true, 1));
        // Turned off by the switch: every state forgotten.
        test.post_form(CARD, &[("action", "switch")]).await?;
        let enabled: bool = db
            .query_one("SELECT enabled FROM nabpresenced_config", &[])
            .await?
            .try_get(0)?;
        assert!(!enabled);
        let kept: i64 = db
            .query_one(
                "SELECT count(*) FROM nabpresenced_phone WHERE last_seen IS NOT NULL",
                &[],
            )
            .await?
            .try_get(0)?;
        assert_eq!(kept, 0);
        assert!(card.contains("value=\"23:30\""), "{card}");
        let id: i32 = db
            .query_one("SELECT id FROM nabpresenced_phone", &[])
            .await?
            .try_get(0)?;
        let id = id.to_string();
        test.post_form(
            CARD,
            &[("action", "greeting"), ("id", &id), ("greeting", "wakeup")],
        )
        .await?;
        let greeting: String = db
            .query_one("SELECT greeting FROM nabpresenced_phone", &[])
            .await?
            .try_get(0)?;
        assert_eq!(greeting, "wakeup");
        test.post_form(CARD, &[("action", "remove"), ("id", &id)])
            .await?;
        // MAX_PHONES at most: the one too many is refused at the top of the
        // card, which has no form of addition any more.
        let mut card = String::new();
        for number in 0..=MAX_PHONES {
            let address = format!("AA:BB:CC:DD:EE:{number:02X}");
            card = body_text(
                test.post_form(
                    CARD,
                    &[
                        ("action", "add"),
                        ("name", &format!("Personne {number}")),
                        ("address", &address),
                        EARS,
                    ],
                )
                .await?,
            )
            .await?;
        }
        let count: i64 = db
            .query_one("SELECT count(*) FROM nabpresenced_phone", &[])
            .await?
            .try_get(0)?;
        assert_eq!(usize::try_from(count)?, MAX_PHONES);
        assert!(
            card.contains(&format!(
                "data-card-message>{MAX_PHONES} téléphones au plus.</p>"
            )) && !card.contains("data-action=\"add\""),
            "{card}"
        );
        Ok(())
    }

    /// On a rabbit in English, the three phrases seeded in French become
    /// English when the card is shown; changed by the user, or on a French
    /// rabbit, they stay as they are.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn phrases_in_the_language_of_the_rabbit_postgres() -> anyhow::Result<()> {
        use crate::app::tests::TestApp;
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_carte_phrases_langue").await?;
        crate::migrate::migrate(&mut db).await?;
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_carte_phrases_langue");
        })?;
        const CARD: &str = "/nabpresenced/settings";
        let general = || async {
            let texts: Vec<String> = db
                .query(
                    "SELECT text::text FROM nabpresenced_phrase WHERE phone_id IS NULL ORDER BY id",
                    &[],
                )
                .await?
                .iter()
                .map(|row| row.try_get(0))
                .collect::<Result<_, _>>()?;
            anyhow::Ok(texts)
        };
        crate::db::set_locale(&db, "fr_FR").await?;
        test.get(CARD).await?;
        assert_eq!(general().await?, nabvoices::DEFAULT_PHRASES);
        crate::db::set_locale(&db, "en_US").await?;
        test.get(CARD).await?;
        assert_eq!(general().await?, nabvoices::DEFAULT_PHRASES_EN);
        // Once English, back to French: kept (no longer the seeded ones).
        crate::db::set_locale(&db, "fr_FR").await?;
        test.get(CARD).await?;
        assert_eq!(general().await?, nabvoices::DEFAULT_PHRASES_EN);
        // A seeded phrase changed by the user: none translated.
        db.batch_execute(
            "DELETE FROM nabpresenced_phrase; INSERT INTO nabpresenced_phrase (text) VALUES \
             ('Bonjour {prénom} !'), ('Te revoilà, {prénom} !'), ('Salut {prénom}');",
        )
        .await?;
        crate::db::set_locale(&db, "de_DE").await?;
        test.get(CARD).await?;
        assert_eq!(
            general().await?,
            [
                "Bonjour {prénom} !",
                "Te revoilà, {prénom} !",
                "Salut {prénom}"
            ]
        );
        Ok(())
    }

    /// The phrases of the welcome with the database: greyed without a
    /// message server, the three offered for everyone, the box of a phone,
    /// its own phrases (10 at most), refusals, the voices ready shown.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn phrases_of_the_welcome_postgres() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_text};
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_carte_phrases").await?;
        crate::migrate::migrate(&mut db).await?;
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_carte_phrases");
        })?;
        const CARD: &str = "/nabpresenced/settings";
        let add_phone = [
            ("action", "add"),
            ("name", "Léa"),
            ("address", "AA:BB:CC:DD:EE:01"),
            ("greeting", "ears-and-lights"),
        ];
        let card = body_text(test.post_form(CARD, &add_phone).await?).await?;
        // Not enrolled: greyed, the three phrases offered shown.
        assert!(
            card.contains("<fieldset class=\"bare\" disabled>"),
            "{card}"
        );
        assert!(
            card.contains("inscrivez le lapin dans la ligne Messages"),
            "{card}"
        );
        for offered in [
            "Bonjour {prénom} !",
            "Te revoilà, {prénom} !",
            "Contente de te revoir, {prénom}.",
        ] {
            assert!(card.contains(offered), "{offered}: {card}");
        }
        db.batch_execute(
            "UPDATE nabmessagesd_config SET server_url = 'https://voix.example', token = 'jeton'",
        )
        .await?;
        let card = body_text(test.get(CARD).await?).await?;
        assert!(card.contains("<fieldset class=\"bare\">"), "{card}");
        let lea: i32 = db
            .query_one("SELECT id FROM nabpresenced_phone", &[])
            .await?
            .try_get(0)?;
        let lea_id = lea.to_string();
        // The box: ticked, then the phrases of Léa.
        test.post_form(
            CARD,
            &[("action", "speak"), ("id", &lea_id), ("speak", "on")],
        )
        .await?;
        let speak: bool = db
            .query_one("SELECT speak_phrase FROM nabpresenced_phone", &[])
            .await?
            .try_get(0)?;
        assert!(speak);
        let card = body_text(
            test.post_form(
                CARD,
                &[
                    ("action", "add_phrase"),
                    ("phone", &lea_id),
                    ("text", "  Salut {prénom} "),
                ],
            )
            .await?,
        )
        .await?;
        assert!(card.contains("0 phrase prête sur 4"), "{card}");
        // A voice made by nabz: counted.
        let voices = test.directory.path().join(nabvoices::VOICES_DIR);
        std::fs::create_dir_all(&voices)?;
        std::fs::write(nabvoices::path(&voices, "Salut Léa", Tone::Normal), b"")?;
        let card = body_text(test.get(CARD).await?).await?;
        assert!(card.contains("1 phrase prête sur 4"), "{card}");
        let own: Vec<String> = db
            .query(
                "SELECT text::text FROM nabpresenced_phrase WHERE phone_id = $1",
                &[&lea],
            )
            .await?
            .iter()
            .map(|row| row.try_get(0))
            .collect::<Result<_, _>>()?;
        assert_eq!(own, ["Salut {prénom}"]);
        // Refused: empty, too long, a new line, an unknown phone, a bad id.
        let long = "a".repeat(MAX_PHRASE + 1);
        let refused: [&[(&str, &str)]; 6] = [
            &[("action", "add_phrase"), ("phone", ""), ("text", "  ")],
            &[("action", "add_phrase"), ("phone", ""), ("text", &long)],
            &[
                ("action", "add_phrase"),
                ("phone", ""),
                ("text", "Bonjour\n{prénom}"),
            ],
            &[
                ("action", "add_phrase"),
                ("phone", "999999"),
                ("text", "Coucou"),
            ],
            &[("action", "add_phrase"), ("phone", "x"), ("text", "Coucou")],
            &[("action", "remove_phrase"), ("id", "x")],
        ];
        for fields in refused {
            let card = body_text(test.post_form(CARD, fields).await?).await?;
            assert!(
                card.contains("alert bad\" role=\"alert\"") && card.contains("data-card-message"),
                "{fields:?}: {card}"
            );
        }
        // For everyone: 10 at most (3 offered, 7 more).
        for number in 0..=MAX_PHRASES {
            let text = format!("Phrase {number}");
            test.post_form(
                CARD,
                &[("action", "add_phrase"), ("phone", ""), ("text", &text)],
            )
            .await?;
        }
        let general: i64 = db
            .query_one(
                "SELECT count(*) FROM nabpresenced_phrase WHERE phone_id IS NULL",
                &[],
            )
            .await?
            .try_get(0)?;
        assert_eq!(usize::try_from(general)?, MAX_PHRASES);
        let card = body_text(
            test.post_form(
                CARD,
                &[("action", "add_phrase"), ("phone", ""), ("text", "De trop")],
            )
            .await?,
        )
        .await?;
        assert!(card.contains("10 phrases au plus."), "{card}");
        // Removed.
        let offered: i32 = db
            .query_one(
                "SELECT id FROM nabpresenced_phrase WHERE text = 'Bonjour {prénom} !'",
                &[],
            )
            .await?
            .try_get(0)?;
        test.post_form(
            CARD,
            &[("action", "remove_phrase"), ("id", &offered.to_string())],
        )
        .await?;
        let gone: i64 = db
            .query_one(
                "SELECT count(*) FROM nabpresenced_phrase WHERE text = 'Bonjour {prénom} !'",
                &[],
            )
            .await?
            .try_get(0)?;
        assert_eq!(gone, 0);
        // The box unticked: the switch sends nothing.
        test.post_form(CARD, &[("action", "speak"), ("id", &lea_id)])
            .await?;
        let speak: bool = db
            .query_one("SELECT speak_phrase FROM nabpresenced_phone", &[])
            .await?
            .try_get(0)?;
        assert!(!speak);
        Ok(())
    }

    /// The first phone added to an empty list turns the welcome on; with
    /// phones already, an addition leaves it as it is, and the button of the
    /// card turns it on. A refused addition keeps what was typed; the
    /// address is taken as the person writes it.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn premier_telephone_allume_l_accueil_postgres() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_text};
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_carte_premier").await?;
        crate::migrate::migrate(&mut db).await?;
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_carte_premier");
        })?;
        const CARD: &str = "/nabpresenced/settings";
        let enabled = || async {
            anyhow::Ok(
                db.query_one("SELECT enabled FROM nabpresenced_config", &[])
                    .await?
                    .try_get::<_, bool>(0)?,
            )
        };
        let add = |name: &'static str, address: &'static str| {
            [
                ("action", "add"),
                ("name", name),
                ("address", address),
                ("greeting", "ears-and-lights"),
            ]
        };
        // The switch of the row, turned off: a browser sends no `enabled`.
        const OFF: [(&str, &str); 1] = [("action", "switch")];
        assert!(!enabled().await?, "off by default (migration 0005)");
        // The first phone, typed with spaces and in lower case: on.
        let card = body_text(
            test.post_form(CARD, &add("Léa", "aa bb cc dd ee 01"))
                .await?,
        )
        .await?;
        assert!(enabled().await?);
        assert!(
            card.contains("Téléphone de Léa ajouté. L&#39;accueil est maintenant allumé."),
            "{card}"
        );
        let address: String = db
            .query_one("SELECT address FROM nabpresenced_phone", &[])
            .await?
            .try_get(0)?;
        assert_eq!(address, "AA:BB:CC:DD:EE:01");
        // Off with a phone: a second one leaves it off, and the card says so.
        test.post_form(CARD, &OFF).await?;
        assert!(!enabled().await?);
        let card = body_text(test.post_form(CARD, &add("Tom", "AABBCCDDEE02")).await?).await?;
        assert!(!enabled().await?);
        assert!(card.contains("Téléphone de Tom ajouté.") && !card.contains("maintenant allumé"));
        assert!(
            card.contains("Accueil éteint") && card.contains("Allumer l&#39;accueil"),
            "{card}"
        );
        // Its button turns it on.
        let card = body_text(test.post_form(CARD, &[("action", "enable")]).await?).await?;
        assert!(enabled().await?);
        assert!(card.contains("L&#39;accueil est allumé."), "{card}");
        // A refused addition: what was typed is given back, nothing added.
        let card = body_text(
            test.post_form(
                CARD,
                &[
                    ("action", "add"),
                    ("name", "Zoé"),
                    ("address", "AA:BB:CC:DD:EE:0G"),
                    ("greeting", "taichi"),
                ],
            )
            .await?,
        )
        .await?;
        assert!(
            card.contains("value=\"Zoé\"") && card.contains("value=\"AA:BB:CC:DD:EE:0G\""),
            "{card}"
        );
        assert!(
            card.contains("<option value=\"taichi\" selected>"),
            "{card}"
        );
        assert!(
            card.contains("id=\"presenceAddError\" data-card-message"),
            "{card}"
        );
        // Removed: named in the dialog and in the confirmation.
        assert!(card.contains("Retirer le téléphone de Tom ?"), "{card}");
        let tom: i32 = db
            .query_one("SELECT id FROM nabpresenced_phone WHERE name = 'Tom'", &[])
            .await?
            .try_get(0)?;
        let card = body_text(
            test.post_form(CARD, &[("action", "remove"), ("id", &tom.to_string())])
                .await?,
        )
        .await?;
        assert!(card.contains("Téléphone de Tom retiré."), "{card}");
        // The list emptied, the welcome off: the next first phone turns it on.
        let lea: i32 = db
            .query_one("SELECT id FROM nabpresenced_phone", &[])
            .await?
            .try_get(0)?;
        test.post_form(CARD, &[("action", "remove"), ("id", &lea.to_string())])
            .await?;
        test.post_form(CARD, &OFF).await?;
        test.post_form(CARD, &add("Léa", "AA:BB:CC:DD:EE:01"))
            .await?;
        assert!(enabled().await?);
        Ok(())
    }

    /// A tab left open on the card, the welcome off and the list empty;
    /// another one adds the first phone, which turns it on. The settings
    /// saved from the first tab leave it on; only the switch turns it off,
    /// and on again.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn onglet_perime_n_eteint_pas_l_accueil_postgres() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_text};
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_carte_onglet").await?;
        crate::migrate::migrate(&mut db).await?;
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_carte_onglet");
        })?;
        const CARD: &str = "/nabpresenced/settings";
        let enabled = || async {
            anyhow::Ok(
                db.query_one("SELECT enabled FROM nabpresenced_config", &[])
                    .await?
                    .try_get::<_, bool>(0)?,
            )
        };
        test.post_form(
            CARD,
            &[
                ("action", "add"),
                ("name", "Léa"),
                ("address", "AA:BB:CC:DD:EE:01"),
                ("greeting", "ears-and-lights"),
            ],
        )
        .await?;
        assert!(enabled().await?);
        // The stale tab: its settings, without `enabled`, even with "off".
        for stale in [None, Some(("enabled", ""))] {
            let mut fields = vec![
                ("action", "settings"),
                ("absence_minutes", "10"),
                ("quiet_start", "22:00"),
                ("quiet_end", "08:00"),
            ];
            fields.extend(stale);
            test.post_form(CARD, &fields).await?;
            assert!(enabled().await?, "{fields:?}");
        }
        let absence: i32 = db
            .query_one("SELECT absence_minutes FROM nabpresenced_config", &[])
            .await?
            .try_get(0)?;
        assert_eq!(absence, 10);
        // The switch: off, then on again.
        let card = body_text(test.post_form(CARD, &[("action", "switch")]).await?).await?;
        assert!(!enabled().await?);
        assert!(card.contains("Accueil éteint"), "{card}");
        test.post_form(CARD, &[("action", "switch"), ("enabled", "on")])
            .await?;
        assert!(enabled().await?);
        Ok(())
    }

    /// Two additions at the same time on an empty list (two tabs, two
    /// people): both phones added, the welcome turned on once, said once.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn deux_ajouts_simultanes_postgres() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_text};
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_carte_simultanes").await?;
        crate::migrate::migrate(&mut db).await?;
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_carte_simultanes");
        })?;
        const CARD: &str = "/nabpresenced/settings";
        let add = |name: &'static str, address: &'static str| {
            [
                ("action", "add"),
                ("name", name),
                ("address", address),
                ("greeting", "ears-and-lights"),
            ]
        };
        let (lea, tom) = (
            add("Léa", "AA:BB:CC:DD:EE:01"),
            add("Tom", "AA:BB:CC:DD:EE:02"),
        );
        let (first, second) = tokio::join!(test.post_form(CARD, &lea), test.post_form(CARD, &tom));
        let cards = [body_text(first?).await?, body_text(second?).await?];
        let said = cards
            .iter()
            .filter(|card| card.contains("maintenant allumé"))
            .count();
        assert_eq!(said, 1, "{cards:?}");
        let row = db
            .query_one(
                "SELECT enabled, (SELECT count(*) FROM nabpresenced_phone) FROM nabpresenced_config",
                &[],
            )
            .await?;
        assert!(row.try_get::<_, bool>(0)?);
        assert_eq!(row.try_get::<_, i64>(1)?, 2);
        Ok(())
    }

    /// A first name or an address already in the list: refused, its field
    /// marked, the address said with the first name that has it.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn deja_dans_la_liste_postgres() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_text};
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_carte_deja").await?;
        crate::migrate::migrate(&mut db).await?;
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_carte_deja");
        })?;
        const CARD: &str = "/nabpresenced/settings";
        let add = |name: &'static str, address: &'static str| {
            [
                ("action", "add"),
                ("name", name),
                ("address", address),
                ("greeting", "ears-and-lights"),
            ]
        };
        test.post_form(CARD, &add("Léa", "AA:BB:CC:DD:EE:01"))
            .await?;
        // The same phone, typed otherwise, under another first name.
        let card = body_text(
            test.post_form(CARD, &add("Tom", "aa-bb-cc-dd-ee-01"))
                .await?,
        )
        .await?;
        assert!(
            card.contains("Ce téléphone est déjà dans la liste : c&#39;est celui de Léa."),
            "{card}"
        );
        assert!(
            card.contains(
                "aria-describedby=\"presenceAddError presenceAddressHelp\" aria-invalid=\"true\""
            ),
            "{card}"
        );
        // Both taken: the phone first.
        let card = body_text(
            test.post_form(CARD, &add("Léa", "AA:BB:CC:DD:EE:01"))
                .await?,
        )
        .await?;
        assert!(card.contains("c&#39;est celui de Léa"), "{card}");
        // The first name only.
        let card = body_text(
            test.post_form(CARD, &add("Léa", "AA:BB:CC:DD:EE:02"))
                .await?,
        )
        .await?;
        assert!(
            card.contains("Un autre téléphone a déjà ce prénom.")
                && card.contains(
                    "class=\"grow\" aria-invalid=\"true\" aria-describedby=\"presenceAddError\""
                ),
            "{card}"
        );
        let count: i64 = db
            .query_one("SELECT count(*) FROM nabpresenced_phone", &[])
            .await?
            .try_get(0)?;
        assert_eq!(count, 1);
        Ok(())
    }

    /// A phone removed from the card takes its own phrases with it, never
    /// those for everyone.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn telephone_supprime_emporte_ses_phrases_postgres() -> anyhow::Result<()> {
        use crate::app::tests::TestApp;
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_carte_phrases_retirees").await?;
        crate::migrate::migrate(&mut db).await?;
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_carte_phrases_retirees");
        })?;
        const CARD: &str = "/nabpresenced/settings";
        test.post_form(
            CARD,
            &[
                ("action", "add"),
                ("name", "Tom"),
                ("address", "AA:BB:CC:DD:EE:02"),
                ("greeting", "ears-and-lights"),
            ],
        )
        .await?;
        let tom: i32 = db
            .query_one("SELECT id FROM nabpresenced_phone", &[])
            .await?
            .try_get(0)?;
        let tom = tom.to_string();
        for text in ["Salut {prénom}", "Re, {prénom}"] {
            test.post_form(
                CARD,
                &[("action", "add_phrase"), ("phone", &tom), ("text", text)],
            )
            .await?;
        }
        let count = || async {
            let row = db
                .query_one(
                    "SELECT count(*) FILTER (WHERE phone_id IS NOT NULL), \
                     count(*) FILTER (WHERE phone_id IS NULL) FROM nabpresenced_phrase",
                    &[],
                )
                .await?;
            anyhow::Ok((row.try_get::<_, i64>(0)?, row.try_get::<_, i64>(1)?))
        };
        assert_eq!(count().await?, (2, 3));
        test.post_form(CARD, &[("action", "remove"), ("id", &tom)])
            .await?;
        assert_eq!(count().await?, (0, 3));
        Ok(())
    }
}
