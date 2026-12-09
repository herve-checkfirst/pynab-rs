//! The card of the welcome by phone (new in nabz; `presence` in the code,
//! `nabpresenced` for its tables, as the services of pynab): the phones
//! whose return the rabbit greets (nabz-rs/src/presence, and the daemon
//! nabz-bt), the absence that makes a return worth a greeting, the quiet
//! hours, the sleep while everyone is away, and the state nabz writes back
//! (at home or away, last seen, the problem of Bluetooth), never older than
//! 24 hours. Saved in nabpresenced_config and nabpresenced_phone (migration
//! 0005_presence, which creates the configuration row), then nabz is told
//! (SIGUSR1). The contract shared with nabz is the crate nabpresence.
//!
//! The card only knows the first name typed here: never the name a phone
//! gives over Bluetooth, which nabz-bt drops.

use std::collections::HashMap;
use std::sync::Arc;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::response::Response;
use nabpresence::Address;
use nabpresence::address::TEXT_LENGTH;
use nabpresence::settings::{
    DAY_MINUTES, Greeting, MAX_ABSENCE, MAX_NAME, MAX_PHONES, MIN_ABSENCE, valid_name,
};
use nabpresence::status::{self as status, FORGET, PURGE, Problem};
use tokio_postgres::Client;

use crate::app::{App, AppError, html};
use crate::auth::Session;
use crate::dates::timesince;
use crate::i18n::{Lang, interpolate};
use crate::pages::choreographies;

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
}

/// A choice of the greeting list: (key, label).
type Choice = (String, String);

#[derive(Template)]
#[template(path = "nabpresenced/settings.html")]
struct Card {
    lang: Lang,
    csrf_token: String,
    error: Option<String>,
    enabled: bool,
    absence_minutes: i32,
    quiet_start: String,
    quiet_end: String,
    sleep_when_away: bool,
    /// The problem of Bluetooth, translated (empty: none).
    problem: String,
    phones: Vec<Phone>,
    greetings: Vec<Choice>,
    full: bool,
    max_name: usize,
    max_address: usize,
    min_absence: i32,
    max_absence: i32,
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

/// An address typed in the card: spaces around, lower case and `-` are
/// accepted (Android shows `aa:bb:…`, some write `AA-BB-…`); kept in the
/// upper case form, the only one of the table.
fn normalized_address(text: &str) -> Option<String> {
    let text = text.trim().to_ascii_uppercase().replace('-', ":");
    text.parse::<Address>()
        .ok()
        .map(|address| address.to_string())
}

/// The problem written by nabz, translated (empty: none); an unknown key
/// (from another nabz) as it is.
fn problem_text(lang: Lang, key: &str) -> String {
    let Some(problem) = Problem::from_key(key) else {
        return key.to_owned();
    };
    let msgid = match problem {
        Problem::None => return String::new(),
        Problem::NotSetUp => {
            "Bluetooth is not set up on this rabbit yet: run activer-bluetooth.sh once (see the help below)."
        }
        Problem::ServiceDown => {
            "The Bluetooth service of the rabbit (nabz-bt) refuses the questions: it failed or was stopped (systemctl status nabz-bt)."
        }
        Problem::NoAccess => "The service of the welcome by phone may not reach nabz-bt.",
        Problem::NoAnswer => "The Bluetooth service of the rabbit does not answer.",
        Problem::NoController => {
            "The rabbit has no Bluetooth controller (hci0): restart the rabbit after setting Bluetooth up."
        }
        Problem::Controller => "The Bluetooth controller does not answer as it should.",
    };
    lang.t(msgid).to_owned()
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
        Err(error) => tracing::warn!(%error, "choreographies not listed for the welcome by phone"),
    }
    choices
}

/// The phones, with what nabz wrote of them in the last 24 hours only
/// (older is emptied first: nabpresence::status::PURGE).
async fn phones(db: &Client, lang: Lang) -> Result<Vec<Phone>, AppError> {
    db.execute(PURGE, &[]).await?;
    let rows = db
        .query(
            "SELECT id, name, address, greeting, \
             CASE WHEN state_at >= now() - interval '24 hours' THEN state ELSE 'unknown' END, \
             CASE WHEN last_seen >= now() - interval '24 hours' \
             THEN extract(epoch FROM now() - last_seen)::bigint END \
             FROM nabpresenced_phone ORDER BY name",
            &[],
        )
        .await?;
    let mut phones = Vec::new();
    for row in rows {
        let key: String = row.try_get(4)?;
        let seconds: Option<i64> = row.try_get(5)?;
        let state = status::State::from_key(&key).unwrap_or(status::State::Unknown);
        let state_text = match state {
            status::State::Present => lang.t("At home"),
            status::State::Absent => lang.t("Away"),
            status::State::Unknown => lang.t("Not known yet"),
        };
        phones.push(Phone {
            id: row.try_get(0)?,
            name: row.try_get(1)?,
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

async fn render(app: &App, session: &Session, error: Option<String>) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let row = db
        .query_one(
            "SELECT enabled, absence_minutes, quiet_start, quiet_end, sleep_when_away, problem \
             FROM nabpresenced_config WHERE id = 1",
            &[],
        )
        .await?;
    let card = app.card(session).await?;
    let phones = phones(&db, card.lang).await?;
    let enabled: bool = row.try_get(0)?;
    let problem: String = row.try_get(5)?;
    html(
        &Card {
            full: phones.len() >= MAX_PHONES,
            greetings: greetings(app, card.lang).await,
            problem: if enabled {
                problem_text(card.lang, &problem)
            } else {
                String::new()
            },
            lang: card.lang,
            csrf_token: card.csrf_token,
            error,
            enabled,
            absence_minutes: row.try_get(1)?,
            quiet_start: clock_time(row.try_get(2)?),
            quiet_end: clock_time(row.try_get(3)?),
            sleep_when_away: row.try_get(4)?,
            phones,
            max_name: MAX_NAME,
            max_address: TEXT_LENGTH,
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
    render(&app, &session, None).await
}

/// Why the card refused an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    Name,
    Address,
    Greeting,
    Full,
    Taken,
    Absence,
    Time,
    InvalidValue,
    UnknownAction,
}

impl Refusal {
    fn message(self, lang: Lang) -> String {
        let counted = |msgid: &str, count: usize| {
            interpolate(lang.t(msgid), &[("count", count.to_string().as_str())])
        };
        match self {
            Refusal::Name => counted(
                "A first name has 1 to %(count)s characters, on one line, without invisible characters.",
                MAX_NAME,
            ),
            Refusal::Address => lang
                .t("A Bluetooth address is six pairs of hexadecimal digits separated by colons, such as 00:11:22:33:44:55.")
                .to_owned(),
            Refusal::Greeting => lang.t("Unknown greeting.").to_owned(),
            Refusal::Full => counted("%(count)s phones at most.", MAX_PHONES),
            Refusal::Taken => lang
                .t("This first name or address is already in the list.")
                .to_owned(),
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
}

/// The settings of the form (action `settings`), checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CardSettings {
    enabled: bool,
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
        enabled: field("enabled") == "on",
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

/// Adds a phone, at most [`MAX_PHONES`]: the count and the insertion in one
/// transaction, the table locked against another addition meanwhile (a
/// connection of its own: the shared one may serve another request).
async fn add_phone(
    app: &App,
    name: &str,
    address: &str,
    greeting: &str,
) -> Result<Result<(), Refusal>, AppError> {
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
    let added = transaction
        .execute(
            "INSERT INTO nabpresenced_phone (name, address, greeting) VALUES ($1, $2, $3) \
             ON CONFLICT DO NOTHING",
            &[&name, &address, &greeting],
        )
        .await?;
    transaction.commit().await?;
    Ok(if added == 0 {
        Err(Refusal::Taken)
    } else {
        Ok(())
    })
}

/// Applies the action of the form.
async fn apply_action(
    app: &App,
    db: &Client,
    form: &HashMap<String, String>,
) -> Result<Result<(), Refusal>, AppError> {
    let field = |name: &str| form.get(name).map_or("", |value| value.trim()).to_owned();
    match field("action").as_str() {
        "settings" => {
            let settings = match checked_settings(field) {
                Ok(settings) => settings,
                Err(refusal) => return Ok(Err(refusal)),
            };
            db.execute(
                "UPDATE nabpresenced_config SET enabled = $1, absence_minutes = $2, \
                 quiet_start = $3, quiet_end = $4, sleep_when_away = $5 WHERE id = 1",
                &[
                    &settings.enabled,
                    &settings.absence_minutes,
                    &settings.quiet_start,
                    &settings.quiet_end,
                    &settings.sleep_when_away,
                ],
            )
            .await?;
            if !settings.enabled {
                // Nothing is kept of a welcome turned off.
                db.execute(FORGET, &[]).await?;
            }
        }
        "add" => {
            let name = field("name");
            if !valid_name(&name) {
                return Ok(Err(Refusal::Name));
            }
            let Some(address) = normalized_address(&field("address")) else {
                return Ok(Err(Refusal::Address));
            };
            let greeting = match checked_greeting(app, &field("greeting")).await {
                Ok(greeting) => greeting,
                Err(refusal) => return Ok(Err(refusal)),
            };
            return add_phone(app, &name, &address, &greeting).await;
        }
        "greeting" => {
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
        "remove" => {
            let Ok(id) = field("id").parse::<i32>() else {
                return Ok(Err(Refusal::InvalidValue));
            };
            db.execute("DELETE FROM nabpresenced_phone WHERE id = $1", &[&id])
                .await?;
        }
        _ => return Ok(Err(Refusal::UnknownAction)),
    }
    Ok(Ok(()))
}

pub async fn save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let lang = Lang::of_locale(&app.locale().await?);
    let error = match apply_action(&app, &db, &form).await? {
        Ok(()) => {
            app.privileged.reload("nabpresenced").await;
            None
        }
        Err(refusal) => Some(refusal.message(lang)),
    };
    render(&app, &session, error).await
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
        ] {
            assert_eq!(normalized_address(typed).as_deref(), Some(kept), "{typed}");
        }
        for refused in [
            "",
            "AA:BB:CC:DD:EE",
            "AA:BB:CC:DD:EE:0G",
            "AABBCCDDEE01",
            "AA:BB:CC:DD:EE:01:02",
            "00:00:00:00:00:00",
            "FF:FF:FF:FF:FF:FF",
            "AA:BB:CC:DD:EE:01'; DROP TABLE x; --",
            "AA:BB:CC:DD:EE:0\u{1}",
        ] {
            assert_eq!(normalized_address(refused), None, "{refused:?}");
        }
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
            ("enabled", "on"),
            ("absence_minutes", "30"),
            ("quiet_start", "22:00"),
            ("quiet_end", "08:00"),
        ];
        assert_eq!(
            form(&good),
            Ok(CardSettings {
                enabled: true,
                absence_minutes: 30,
                quiet_start: 1320,
                quiet_end: 480,
                sleep_when_away: false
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
    fn problems_translated() {
        let english = Lang::of_locale("en_US");
        assert_eq!(problem_text(english, Problem::None.key()), "");
        assert!(problem_text(english, Problem::NotSetUp.key()).contains("activer-bluetooth.sh"));
        assert!(problem_text(english, Problem::ServiceDown.key()).contains("nabz-bt"));
        for problem in Problem::ALL.into_iter().skip(1) {
            assert!(
                !problem_text(english, problem.key()).is_empty(),
                "{problem:?}"
            );
        }
        assert_eq!(problem_text(english, "autre"), "autre");
        assert_eq!(
            Refusal::Full.message(english),
            format!("{MAX_PHONES} phones at most.")
        );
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
                card.contains("alert bad\" role=\"alert\">"),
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
        // Turned off: every state forgotten.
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
        // MAX_PHONES at most.
        for number in 0..=MAX_PHONES {
            let address = format!("AA:BB:CC:DD:EE:{number:02X}");
            test.post_form(
                CARD,
                &[
                    ("action", "add"),
                    ("name", &format!("Personne {number}")),
                    ("address", &address),
                    EARS,
                ],
            )
            .await?;
        }
        let count: i64 = db
            .query_one("SELECT count(*) FROM nabpresenced_phone", &[])
            .await?
            .try_get(0)?;
        assert_eq!(usize::try_from(count)?, MAX_PHONES);
        Ok(())
    }
}
