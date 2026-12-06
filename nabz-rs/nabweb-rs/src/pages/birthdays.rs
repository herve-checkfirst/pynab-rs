//! Card of the birthdays (pynab: nabbirthdayd/views.py, schedule.py,
//! voice.py): the list, the singing times, and "Sing now!" (PUT). The
//! wishes are said by the message server of the Messages card; nabz prepares
//! their sounds, the card only shows where they are.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::Arc;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::response::Response;
use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio_postgres::Client;

use crate::app::{App, AppError, html, json_ok};
use crate::auth::Session;
use crate::dates;
use crate::db;
use crate::i18n::{Html, Lang, escapejs, interpolate};

pub const MAX_TIMES: usize = 8;
pub const NAME_MAX_LENGTH: usize = 60;
pub const WISH_MAX_LENGTH: usize = 200;
/// Longest text of the message server (pynab: nabmessagesd/client.py).
pub const MESSAGE_MAX_LENGTH: usize = 300;
pub const DEFAULT_WISH: &str = "Joyeux anniversaire {prénom} !";
pub const PLACEHOLDER: &str = "{prénom}";
const VOICES: &str = "nabbirthdayd/sounds/nabbirthdayd/voices";
/// A leap year: any birthday, February 29 included, is a date of it.
const LEAP_YEAR: i16 = 2000;
const PRESETS: [(&str, &str); 3] = [
    ("09:00", "Once (9 am)"),
    ("09:00, 13:00, 19:00", "Three times (9 am, 1 pm, 7 pm)"),
    ("08:00, 19:30", "Morning and evening (8 am, 7:30 pm)"),
];

/// `HH:MM` of `9:00`, `09:00`, `9h`, `9h30`, `21H05`.
fn normalize_time(text: &str) -> Option<String> {
    let text = text.trim();
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    if !(1..=2).contains(&digits) {
        return None;
    }
    let (hour, rest) = text.split_at(digits);
    let minute = match rest.as_bytes() {
        [b':', m1, m2] if m1.is_ascii_digit() && m2.is_ascii_digit() => &rest[1..],
        [b'h' | b'H'] => "0",
        [b'h' | b'H', m1, m2] if m1.is_ascii_digit() && m2.is_ascii_digit() => &rest[1..],
        _ => return None,
    };
    let (hour, minute): (u8, u8) = (hour.parse().ok()?, minute.parse().ok()?);
    (hour < 24 && minute < 60).then(|| format!("{hour:02}:{minute:02}"))
}

/// Times separated by commas or semicolons, sorted, without duplicates:
/// 1 to MAX_TIMES of them.
pub fn parse_times(value: &str) -> Option<Vec<String>> {
    let mut times = BTreeSet::new();
    for part in value
        .split([',', ';'])
        .filter(|part| !part.trim().is_empty())
    {
        times.insert(normalize_time(part)?);
    }
    (!times.is_empty() && times.len() <= MAX_TIMES).then(|| times.into_iter().collect())
}

/// The day of a birthday in a year (February 29: the 28th, but in leap
/// years).
fn celebration(month: i8, day: i8, year: i16) -> Option<Date> {
    Date::new(year, month, day).ok().or_else(|| {
        (month == 2 && day == 29)
            .then(|| Date::new(year, 2, 28).ok())
            .flatten()
    })
}

/// Days before the next celebration (0: today).
pub fn days_until(month: i8, day: i8, today: Date) -> Option<i32> {
    let this_year = celebration(month, day, today.year())?;
    let next = if this_year >= today {
        this_year
    } else {
        celebration(month, day, today.year() + 1)?
    };
    Some(today.until(next).ok()?.get_days())
}

/// Age at the next celebration, if the year is known.
fn age_at_next(month: i8, day: i8, year: Option<i32>, today: Date) -> Option<i32> {
    let year = year.filter(|year| *year != 0)?;
    let next = today
        .checked_add(jiff::Span::new().days(days_until(month, day, today)?))
        .ok()?;
    Some(i32::from(next.year()) - year)
}

/// The text said before the song.
pub fn wish_text(name: &str, wish: &str) -> String {
    let wish = wish.trim();
    let wish = if wish.is_empty() { DEFAULT_WISH } else { wish };
    wish.replace(PLACEHOLDER, name)
}

/// Sound of a wish, named after its text (as nabz names it).
fn voice_file(root: &Path, text: &str) -> std::path::PathBuf {
    let digest = Sha256::digest(text.as_bytes());
    let key: String = digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    root.join(VOICES).join(format!("{key}.mp3"))
}

/// A birthday of the table.
struct Row {
    id: i64,
    name: String,
    month: i32,
    day: i32,
    year: Option<i32>,
    wish: String,
    voice_request: Option<i32>,
    voice_request_text: String,
    voice_error: String,
    voice_failed_at: Option<Timestamp>,
}

async fn birthdays(db: &Client) -> Result<Vec<Row>, AppError> {
    let rows = db
        .query(
            "SELECT id::bigint, name, month, day, year, wish, voice_request, voice_request_text, \
             voice_error, voice_failed_at FROM nabbirthdayd_birthday ORDER BY month, day, name",
            &[],
        )
        .await?;
    rows.iter()
        .map(|row| {
            Ok(Row {
                id: row.try_get(0)?,
                name: row.try_get(1)?,
                month: row.try_get(2)?,
                day: row.try_get(3)?,
                year: row.try_get(4)?,
                wish: row.try_get(5)?,
                voice_request: row.try_get(6)?,
                voice_request_text: row.try_get(7)?,
                voice_error: row.try_get(8)?,
                voice_failed_at: row.try_get(9)?,
            })
        })
        .collect()
}

/// Where the sound of a wish is (`voice.status`): ready, off (rabbit not
/// enrolled), failed (refused by the server less than a day ago), or
/// preparing.
fn voice_status(
    row: &Row,
    text: &str,
    ready: bool,
    enrolled: bool,
    now: Timestamp,
) -> &'static str {
    if ready {
        return "ready";
    }
    if !enrolled {
        return "off";
    }
    let failed = row.voice_request_text == text
        && row.voice_request.is_none()
        && row.voice_failed_at.is_some_and(|failed_at| {
            now.duration_since(failed_at) < SignedDuration::from_hours(24)
        });
    if failed { "failed" } else { "preparing" }
}

fn month_day(row: &Row) -> Option<(i8, i8)> {
    Some((i8::try_from(row.month).ok()?, i8::try_from(row.day).ok()?))
}

/// Today in the rabbit's time zone.
fn rabbit_today(app: &App) -> Date {
    Timestamp::now()
        .to_zoned(dates::rabbit_zone(&app.settings.timezone_file))
        .date()
}

/// Names of the next birthday (several people may share it).
fn next_names(rows: &[Row], today: Date) -> Vec<String> {
    let days: Vec<Option<i32>> = rows
        .iter()
        .map(|row| month_day(row).and_then(|(month, day)| days_until(month, day, today)))
        .collect();
    let Some(soonest) = days.iter().flatten().min() else {
        return Vec::new();
    };
    rows.iter()
        .zip(&days)
        .filter(|(_, days)| days.as_ref() == Some(soonest))
        .map(|(row, _)| row.name.clone())
        .collect()
}

pub struct Birthday {
    id: i64,
    name: String,
    wish: String,
    wish_text: String,
    voice: &'static str,
    voice_error: String,
    days: i32,
    /// `j F`, and the date of the edit form (`YYYY-MM-DD`).
    date: String,
    edit_date: String,
    unknown_year: &'static str,
    age: Option<String>,
    when: Html,
}

#[derive(Template)]
#[template(path = "nabbirthdayd/settings.html")]
struct Settings {
    lang: Lang,
    csrf_token: String,
    error: Option<String>,
    voice_enrolled: bool,
    birthdays: Vec<Birthday>,
    name_max_length: usize,
    wish_max_length: usize,
    default_wish: Html,
    wish_placeholder: Html,
    wish_help: Html,
    times: String,
    times_help: Html,
    presets: Vec<(&'static str, &'static str)>,
    next_song: Option<Html>,
    confirm_text: Html,
    delete_text: Html,
    save_text: Html,
}

/// Is the rabbit enrolled on a message server (Messages card)?
pub async fn voice_enrolled(db: &Client) -> Result<bool, AppError> {
    crate::pages::messages::ensure(db).await?;
    let row = db
        .query_one(
            "SELECT server_url <> '' AND token <> '' FROM nabmessagesd_config WHERE id = 1",
            &[],
        )
        .await?;
    Ok(row.try_get(0)?)
}

async fn ensure(db: &Client) -> Result<(), AppError> {
    db::singleton(
        db,
        "INSERT INTO nabbirthdayd_config (id, times) VALUES (1, '09:00') ON CONFLICT (id) DO NOTHING",
    )
    .await?;
    Ok(())
}

async fn render(app: &App, session: &Session, error: Option<String>) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    ensure(&db).await?;
    let config = db
        .query_one(
            "SELECT times, next_performance, next_names FROM nabbirthdayd_config WHERE id = 1",
            &[],
        )
        .await?;
    let times: String = config.try_get(0)?;
    let next_performance: Option<Timestamp> = config.try_get(1)?;
    let names: Option<Value> = config.try_get(2)?;
    let enrolled = voice_enrolled(&db).await?;
    let card = app.card(session).await?;
    let lang = card.lang;
    let zone = dates::rabbit_zone(&app.settings.timezone_file);
    let now = Timestamp::now();
    let today = now.to_zoned(zone.clone()).date();
    let mut items = Vec::new();
    for row in birthdays(&db).await? {
        let Some((month, day)) = month_day(&row) else {
            continue;
        };
        let (Some(days), Ok(date)) = (
            days_until(month, day, today),
            Date::new(LEAP_YEAR, month, day),
        ) else {
            continue;
        };
        let text = wish_text(&row.name, &row.wish);
        let ready = voice_file(&app.settings.data_dir, &text).exists();
        let age = age_at_next(month, day, row.year, today)
            .filter(|age| *age != 0)
            .map(|age| {
                let count = u64::try_from(age).unwrap_or_default();
                interpolate(
                    lang.ngettext("%(age)s year", "%(age)s years", count),
                    &[("age", &age.to_string())],
                )
            });
        let when = match days {
            0 => Html(lang.gettext("today").to_owned()),
            1 => Html(lang.gettext("tomorrow").to_owned()),
            days => lang.blocktrans("in %(days)s days", [("days", days.to_string().as_str())]),
        };
        let date_time = date.at(0, 0, 0, 0);
        items.push(Birthday {
            id: row.id,
            voice: voice_status(&row, &text, ready, enrolled, now),
            date: dates::format(lang, date_time, "j F"),
            edit_date: format!(
                "{}-{}",
                row.year
                    .filter(|year| *year != 0)
                    .unwrap_or(i32::from(LEAP_YEAR)),
                dates::format(lang, date_time, "m-d")
            ),
            unknown_year: if row.year.is_some_and(|year| year != 0) {
                ""
            } else {
                "1"
            },
            name: row.name,
            wish: row.wish,
            wish_text: text,
            voice_error: row.voice_error,
            days,
            age,
            when,
        });
    }
    items.sort_by_key(|item| (item.days, item.name.to_lowercase()));
    let next_song = next_performance.map(|instant| {
        let local = instant.to_zoned(zone).datetime();
        let names: Vec<&str> = names
            .as_ref()
            .and_then(Value::as_array)
            .map(|names| names.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let when = dates::format(lang, local, "l j F, H:i");
        lang.blocktrans(
            "Next song: %(when)s (%(names)s).",
            [
                ("when", when.as_str()),
                ("names", names.join(", ").as_str()),
            ],
        )
    });
    let placeholder = [("placeholder", PLACEHOLDER)];
    let settings = Settings {
        error,
        voice_enrolled: enrolled,
        birthdays: items,
        name_max_length: NAME_MAX_LENGTH,
        wish_max_length: WISH_MAX_LENGTH,
        default_wish: lang.blocktrans("Default: <em>%(wish)s</em>", [("wish", DEFAULT_WISH)]),
        wish_placeholder: lang.blocktrans("Happy birthday %(placeholder)s, …", placeholder),
        wish_help: lang.blocktrans("%(placeholder)s is replaced by the name.", placeholder),
        // As Django: the times as saved, once checked.
        times: parse_times(&times).map_or(times, |times| times.join(", ")),
        times_help: lang.blocktrans(
            "Comma-separated, up to %(max)s per day.",
            [("max", MAX_TIMES.to_string().as_str())],
        ),
        presets: PRESETS
            .iter()
            .map(|(times, label)| (*times, lang.gettext(label)))
            .collect(),
        next_song,
        confirm_text: escapejs(lang.gettext("Confirm?")),
        delete_text: escapejs(lang.gettext("Delete")),
        save_text: escapejs(lang.gettext("Save the birthday")),
        lang,
        csrf_token: card.csrf_token,
    };
    html(&settings, &card.locale)
}

pub async fn settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    render(&app, &session, None).await
}

/// A refused action: the message shown on the card.
struct Refusal(String);

fn refuse<T>(lang: Lang, msgid: &str, values: &[(&str, &str)]) -> Result<T, Refusal> {
    Err(Refusal(interpolate(lang.gettext(msgid), values)))
}

async fn save_birthday(
    app: &App,
    db: &Client,
    lang: Lang,
    form: &HashMap<String, String>,
) -> Result<Result<(), Refusal>, AppError> {
    let field = |name: &str| form.get(name).map_or("", String::as_str);
    let name = field("name").trim();
    if !(1..=NAME_MAX_LENGTH).contains(&name.chars().count()) {
        let max = NAME_MAX_LENGTH.to_string();
        return Ok(refuse(
            lang,
            "Please enter a name (%(max)s characters at most).",
            &[("max", &max)],
        ));
    }
    let date = field("date");
    let Some(date) = (date.len() == 10)
        .then(|| date.parse::<Date>().ok())
        .flatten()
    else {
        return Ok(refuse(lang, "Please enter a valid date.", &[]));
    };
    let unknown_year = !field("unknown_year").is_empty();
    if !unknown_year && date > rabbit_today(app) {
        return Ok(refuse(lang, "The date of birth is in the future.", &[]));
    }
    let mut wish = "";
    if field("wish_kind") == "custom" {
        wish = field("wish").trim();
        if !(1..=WISH_MAX_LENGTH).contains(&wish.chars().count()) {
            let max = WISH_MAX_LENGTH.to_string();
            return Ok(refuse(
                lang,
                "Please enter a wish (%(max)s characters at most).",
                &[("max", &max)],
            ));
        }
    }
    if wish_text(name, wish).chars().count() > MESSAGE_MAX_LENGTH {
        let max = MESSAGE_MAX_LENGTH.to_string();
        let msgid = "The wish is too long once the name is put in (%(max)s characters at most).";
        return Ok(refuse(lang, msgid, &[("max", &max)]));
    }
    let (month, day) = (i32::from(date.month()), i32::from(date.day()));
    let year = (!unknown_year).then(|| i32::from(date.year()));
    let id = field("id");
    if id.is_empty() {
        db.execute(
            "INSERT INTO nabbirthdayd_birthday (name, month, day, year, wish, voice_request_text, voice_error) \
             VALUES ($1, $2, $3, $4, $5, '', '')",
            &[&name, &month, &day, &year, &wish],
        )
        .await?;
        return Ok(Ok(()));
    }
    // Only these columns: nabz may save the voice ones meanwhile.
    let changed = match id.trim().parse::<i64>() {
        Ok(id) => {
            db.execute(
                "UPDATE nabbirthdayd_birthday SET name = $2, month = $3, day = $4, year = $5, wish = $6 \
                 WHERE id = $1::bigint",
                &[&id, &name, &month, &day, &year, &wish],
            )
            .await?
        }
        Err(_) => 0,
    };
    Ok(if changed == 0 {
        refuse(lang, "Invalid value", &[])
    } else {
        Ok(())
    })
}

pub async fn save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    ensure(&db).await?;
    let lang = Lang::of_locale(&app.locale().await?);
    let done = match form.get("action").map(String::as_str) {
        Some("save") => save_birthday(&app, &db, lang, &form).await?,
        Some("delete") => match form.get("id").and_then(|id| id.trim().parse::<i64>().ok()) {
            Some(id) => {
                db.execute(
                    "DELETE FROM nabbirthdayd_birthday WHERE id = $1::bigint",
                    &[&id],
                )
                .await?;
                Ok(())
            }
            None => refuse(lang, "Invalid value", &[]),
        },
        Some("times") => match parse_times(form.get("times").map_or("", String::as_str)) {
            Some(times) => {
                db.execute(
                    "UPDATE nabbirthdayd_config SET times = $1 WHERE id = 1",
                    &[&times.join(", ")],
                )
                .await?;
                Ok(())
            }
            None => {
                let max = MAX_TIMES.to_string();
                let msgid =
                    "Invalid times: use HH:MM, 9h or 9h30, separated by commas (at most %(max)s).";
                refuse(lang, msgid, &[("max", &max)])
            }
        },
        _ => refuse(lang, "Unknown action", &[]),
    };
    let error = match done {
        Ok(()) => {
            app.privileged.reload("nabbirthdayd").await;
            None
        }
        Err(Refusal(message)) => Some(message),
    };
    render(&app, &session, error).await
}

/// PUT, "Sing now!": due at once, with the names of the next birthday.
pub async fn sing_now(State(app): State<Arc<App>>) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    ensure(&db).await?;
    let mut names = next_names(&birthdays(&db).await?, rabbit_today(&app));
    if names.is_empty() {
        let lang = Lang::of_locale(&app.locale().await?);
        names.push(lang.gettext("test").to_owned());
    }
    db.execute(
        "UPDATE nabbirthdayd_config SET next_performance = date_trunc('second', now()), \
         next_names = $1 WHERE id = 1",
        &[&json!(names)],
    )
    .await?;
    app.privileged.reload("nabbirthdayd").await;
    Ok(json_ok(json!({})))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_json, body_text};
    use jiff::civil::date;

    #[test]
    fn times() {
        assert_eq!(
            parse_times("19h30; 9:00, 9h, , 21H05").as_deref(),
            Some(&["09:00".to_owned(), "19:30".to_owned(), "21:05".to_owned()][..])
        );
        for bad in ["", "9:", "24:00", "9:60", "9h3", "123:00", "midi"] {
            assert_eq!(parse_times(bad), None, "{bad}");
        }
        let many = (1..=9)
            .map(|hour| format!("{hour}:00"))
            .collect::<Vec<_>>()
            .join(",");
        assert_eq!(parse_times(&many), None);
    }

    #[test]
    fn days_and_ages() {
        let today = date(2027, 3, 1);
        assert_eq!(days_until(3, 1, today), Some(0));
        assert_eq!(days_until(2, 28, today), Some(364));
        // February 29, on the 28th in 2028? 2028 is a leap year.
        assert_eq!(days_until(2, 29, today), Some(365));
        assert_eq!(days_until(2, 29, date(2026, 2, 1)), Some(27));
        assert_eq!(age_at_next(3, 2, Some(2000), today), Some(27));
        assert_eq!(age_at_next(3, 2, None, today), None);
        assert_eq!(days_until(2, 30, today), None);
    }

    #[test]
    fn wishes() {
        assert_eq!(wish_text("Léa", ""), "Joyeux anniversaire Léa !");
        assert_eq!(wish_text("Léa", " Bravo {prénom} "), "Bravo Léa");
        let file = voice_file(Path::new(nabtags::DATA_DIR), "Joyeux anniversaire Léa !");
        assert_eq!(file.extension().and_then(|e| e.to_str()), Some("mp3"));
        assert_eq!(file.file_stem().map(|s| s.len()), Some(16));
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn card() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        std::fs::write(test.directory.path().join("timezone"), "Europe/Paris\n")?;
        let db = test.app.db.client().await?;
        crate::db::set_locale(&db, "fr_FR").await?;
        let fields = [
            ("action", "save"),
            ("name", " Léa "),
            ("date", "2001-02-03"),
            ("wish_kind", "default"),
        ];
        let card = body_text(test.post_form("/nabbirthdayd/settings", &fields).await?).await?;
        assert!(card.contains("3 février"), "{card}");
        assert!(card.contains("data-date=\"2001-02-03\""), "{card}");
        let future = [("action", "save"), ("name", "Bob"), ("date", "2999-01-01")];
        let card = body_text(test.post_form("/nabbirthdayd/settings", &future).await?).await?;
        assert!(
            card.contains("La date de naissance est dans le futur."),
            "{card}"
        );
        let times = [("action", "times"), ("times", "19h, 8:30")];
        let card = body_text(test.post_form("/nabbirthdayd/settings", &times).await?).await?;
        assert!(card.contains("value=\"08:30, 19:00\""), "{card}");
        let unknown = body_text(
            test.post_form("/nabbirthdayd/settings", &[("action", "dance")])
                .await?,
        )
        .await?;
        assert!(unknown.contains("Action inconnue"), "{unknown}");

        let request = test
            .request("PUT", "/nabbirthdayd/settings")?
            .body(axum::body::Body::empty())?;
        assert_eq!(
            body_json(test.send(request).await?).await?,
            json!({"status": "ok"})
        );
        let row = db
            .query_one("SELECT next_names FROM nabbirthdayd_config", &[])
            .await?;
        assert_eq!(row.try_get::<_, Value>(0)?, json!(["Léa"]));
        let card = body_text(test.get("/nabbirthdayd/settings").await?).await?;
        assert!(card.contains("Prochaine chanson"), "{card}");
        let id = db
            .query_one("SELECT id::bigint FROM nabbirthdayd_birthday", &[])
            .await?
            .try_get::<_, i64>(0)?;
        let id = id.to_string();
        let delete = [("action", "delete"), ("id", id.as_str())];
        test.post_form("/nabbirthdayd/settings", &delete).await?;
        assert_eq!(
            db.query("SELECT id FROM nabbirthdayd_birthday", &[])
                .await?
                .len(),
            0
        );
        Ok(())
    }
}
