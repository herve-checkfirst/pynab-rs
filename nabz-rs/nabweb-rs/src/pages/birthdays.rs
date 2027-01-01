//! Card of the birthdays (pynab: nabbirthdayd/views.py, schedule.py,
//! voice.py): the list, the singing times, and "Sing now!" (PUT). The
//! wishes are said by the message server of the Messages row; nabz prepares
//! their voices (the crate nabvoices), the card only shows whether they are
//! ready. Since 1.20, the International Rabbit Day: in the list, and its
//! setting (table `nabbirthdayd_rabbit_day`, migration 0027): its switch,
//! saved alone, its phrase, and « Try now » (the PUT of "Sing now!",
//! `?feast=rabbit_day`).

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, Query, State};
use axum::response::Response;
use jiff::Timestamp;
use jiff::civil::Date;
use nabpresence::warren::{anniversary_wish, named};
use nabvoices::{
    MAX_TEXT, PLACEHOLDER, RabbitDay, Tone, default_wish, is_french, rabbit_day_name,
    rabbit_day_phrase, rabbit_day_text, wish_text,
};
use nabweb_settings::calendar::{next_anniversary, next_rabbit_day};
use serde_json::{Value, json};
use tokio_postgres::Client;

use crate::app::{App, AppError, html, json_error, json_ok, refused_asleep};
use crate::auth::Session;
use crate::dates;
use crate::db;
use crate::i18n::{Html, Lang, interpolate};
use crate::pages::messages::{VoiceMaker, voice_maker, voice_status};

pub const MAX_TIMES: usize = 8;
pub const NAME_MAX_LENGTH: usize = 60;
pub const WISH_MAX_LENGTH: usize = 200;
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

/// Days before the next celebration (0: today).
pub fn days_until(month: i8, day: i8, today: Date) -> Option<i32> {
    let next = nabweb_settings::calendar::next_celebration(month, day, today)?;
    Some(today.until(next).ok()?.get_days())
}

/// The day of a wedding of the Warren (`nabwarrend_config.wed_at`,
/// milliseconds) in the time zone of the rabbit.
pub fn wedding_day(at: i64, zone: &jiff::tz::TimeZone) -> Option<Date> {
    Some(
        Timestamp::from_millisecond(at)
            .ok()?
            .to_zoned(zone.clone())
            .date(),
    )
}

/// Age at the next celebration, if the year is known.
fn age_at_next(month: i8, day: i8, year: Option<i32>, today: Date) -> Option<i32> {
    let year = year.filter(|year| *year != 0)?;
    let next = today
        .checked_add(jiff::Span::new().days(days_until(month, day, today)?))
        .ok()?;
    Some(i32::from(next.year()) - year)
}

/// A birthday of the table.
struct Row {
    id: i64,
    name: String,
    month: i32,
    day: i32,
    year: Option<i32>,
    wish: String,
}

async fn birthdays(db: &Client) -> Result<Vec<Row>, AppError> {
    let rows = db
        .query(
            "SELECT id::bigint, name, month, day, year, wish FROM nabbirthdayd_birthday \
             ORDER BY month, day, name",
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
            })
        })
        .collect()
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
    /// A feast shown, never edited in the list (a wedding of the Warren or
    /// of Mastodon, the Rabbit Day): where it changes. None: a birthday of
    /// the table.
    elsewhere: Option<&'static str>,
    id: i64,
    name: String,
    wish_text: String,
    voice: &'static str,
    /// « Wish ready », or « Phrase ready » (the Rabbit Day).
    ready: &'static str,
    days: i32,
    /// `j F`.
    date: String,
    /// The fields of the form for an edit (JSON, nabz.js: data-fill).
    fill: String,
    /// The age at the next birthday, or the name of the next wedding
    /// anniversary (« noces de luzerne »).
    age: Option<String>,
    when: Html,
}

#[derive(Template)]
#[template(path = "nabbirthdayd/settings.html")]
struct Settings {
    lang: Lang,
    csrf_token: String,
    error: Option<String>,
    /// Who prepares the voices of the wishes (nobody yet: the rabbit sings
    /// only, until its own voice is ready).
    voice_maker: VoiceMaker,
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
    rabbit_day: RabbitDay,
    /// The phrase of the year of the next Rabbit Day.
    default_phrase: Html,
    /// « Next one: Saturday 25 September 2027. »
    next_rabbit_day: Option<Html>,
    /// An example of a phrase of the card, and what becomes of it.
    phrase_placeholder: &'static str,
    phrase_help: Html,
}

/// The setting of the International Rabbit Day (1.20), as nabz reads it
/// (`nabvoices::SQL_RABBIT_DAY`); its row exists ([`ensure`]).
async fn rabbit_day(db: &Client) -> Result<RabbitDay, AppError> {
    let row = db.query_one(nabvoices::SQL_RABBIT_DAY, &[]).await?;
    Ok(RabbitDay {
        enabled: row.try_get(0)?,
        phrase: row.try_get(1)?,
    })
}

/// The wedding of this rabbit, celebrated as a birthday (nabz sings it),
/// as nabz reads it (`nabpresence::warren::SQL_WEDDING`, the Warren first):
/// the name of this rabbit and of its spouse, its day, and whether it was
/// made on Mastodon.
struct Wedding {
    me: String,
    spouse: String,
    day: Date,
    on_mastodon: bool,
}

async fn wedding(db: &Client, zone: &jiff::tz::TimeZone) -> Result<Option<Wedding>, AppError> {
    let Some(row) = db.query_opt(nabpresence::warren::SQL_WEDDING, &[]).await? else {
        return Ok(None);
    };
    let Some(day) = wedding_day(row.try_get(2)?, zone) else {
        return Ok(None);
    };
    Ok(Some(Wedding {
        me: row.try_get(0)?,
        spouse: row.try_get::<_, Option<String>>(1)?.unwrap_or_default(),
        day,
        on_mastodon: row.try_get(3)?,
    }))
}

async fn ensure(db: &Client) -> Result<(), AppError> {
    db::singleton(db, "nabbirthdayd_config").await?;
    db::singleton(db, "nabbirthdayd_rabbit_day").await?;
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
    let maker = voice_maker(app, &db).await?;
    let card = app.card(session).await?;
    let lang = card.lang;
    let default = default_wish(&card.locale);
    let zone = dates::rabbit_zone(&app.settings.timezone_file);
    let now = Timestamp::now();
    let today = now.to_zoned(zone.clone()).date();
    let when = |days: i32| match days {
        0 => Html(lang.t("today").to_owned()),
        1 => Html(lang.t("tomorrow").to_owned()),
        days => lang.blocktrans("in %(days)s days", [("days", days.to_string().as_str())]),
    };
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
        let text = wish_text(&row.name, &row.wish, default);
        let voices = app.voices_dir();
        let ready = nabvoices::prepared(&voices, &text, Tone::Normal);
        let age = age_at_next(month, day, row.year, today)
            .filter(|age| *age != 0)
            .map(|age| {
                let count = u64::try_from(age).unwrap_or_default();
                interpolate(
                    lang.ngettext("%(age)s year", "%(age)s years", count),
                    &[("age", &age.to_string())],
                )
            });
        let date_time = date.at(0, 0, 0, 0);
        items.push(Birthday {
            elsewhere: None,
            id: row.id,
            voice: voice_status(ready, maker),
            ready: lang.t("Wish ready"),
            date: dates::format(lang, date_time, "j F"),
            fill: json!({
                "id": row.id,
                "name": row.name,
                "date": format!(
                    "{}-{}",
                    row.year
                        .filter(|year| *year != 0)
                        .unwrap_or(i32::from(LEAP_YEAR)),
                    dates::format(lang, date_time, "m-d")
                ),
                "unknown_year": if row.year.is_some_and(|year| year != 0) { "" } else { "1" },
                "wish_kind": if row.wish.is_empty() { "default" } else { "custom" },
                "wish": row.wish,
            })
            .to_string(),
            name: row.name,
            wish_text: text,
            days,
            age,
            when: when(days),
        });
    }
    if let Some(wedding) = wedding(&db, &zone).await? {
        let french = lang == Lang::French;
        if let Some((next, years)) = next_anniversary(wedding.day, today) {
            let days = today.until(next).map_or(0, |span| span.get_days());
            let text =
                anniversary_wish(years, &wedding.me, &wedding.spouse, french).unwrap_or_default();
            let ready = nabvoices::prepared(&app.voices_dir(), &text, Tone::Normal);
            items.push(Birthday {
                elsewhere: Some(lang.t(if wedding.on_mastodon {
                    "Wedding made on Mastodon."
                } else {
                    "Date to change in the Warren row."
                })),
                id: 0,
                name: interpolate(
                    lang.t("Wedding with %(spouse)s"),
                    &[("spouse", named(&wedding.spouse, french))],
                ),
                wish_text: text,
                voice: voice_status(ready, maker),
                ready: lang.t("Wish ready"),
                days,
                date: dates::format(lang, wedding.day.at(0, 0, 0, 0), "j F"),
                fill: String::new(),
                age: nabpresence::warren::wedding(years, french),
                when: when(days),
            });
        }
    }
    // The Rabbit Day (1.20), if celebrated: its phrase as nabz says it.
    let setting = rabbit_day(&db).await?;
    let french = is_french(&card.locale);
    let next_day = next_rabbit_day(today);
    if let (true, Some(next)) = (setting.enabled, next_day) {
        let days = today.until(next).map_or(0, |span| span.get_days());
        let text = rabbit_day_text(&setting.phrase, next.year(), french);
        let ready = nabvoices::prepared(&app.voices_dir(), &text, Tone::Normal);
        items.push(Birthday {
            elsewhere: Some(lang.t("To set below, in “International Rabbit Day”.")),
            id: 0,
            name: lang.t("International Rabbit Day").to_owned(),
            wish_text: text,
            voice: voice_status(ready, maker),
            ready: lang.t("Phrase ready"),
            days,
            date: dates::format(lang, next.at(0, 0, 0, 0), "j F"),
            fill: String::new(),
            age: None,
            when: when(days),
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
        voice_maker: maker,
        birthdays: items,
        name_max_length: NAME_MAX_LENGTH,
        wish_max_length: WISH_MAX_LENGTH,
        default_wish: lang.blocktrans("Default: <em>%(wish)s</em>", [("wish", default)]),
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
            .map(|(times, label)| (*times, lang.t(label)))
            .collect(),
        next_song,
        default_phrase: lang.blocktrans(
            "Default: <em>%(wish)s</em>",
            [(
                "wish",
                rabbit_day_phrase(next_day.map_or(today.year(), |next| next.year()), french),
            )],
        ),
        next_rabbit_day: next_day.map(|next| {
            let date = dates::format(lang, next.at(0, 0, 0, 0), "l j F Y");
            lang.blocktrans("Next one: %(date)s.", [("date", date.as_str())])
        }),
        phrase_placeholder: lang.t("Happy day to all rabbits!"),
        phrase_help: lang.blocktrans(
            "The rabbit says this text as written, %(max)s characters at most.",
            [("max", WISH_MAX_LENGTH.to_string().as_str())],
        ),
        rabbit_day: setting,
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
    Err(Refusal(interpolate(lang.t(msgid), values)))
}

/// The custom text of the field `field` (its choice `<field>_kind`
/// custom: 1 to [`WISH_MAX_LENGTH`] characters, trimmed, else refused with
/// `msgid`), or "" for the default one.
fn custom<'a>(
    lang: Lang,
    form: &'a HashMap<String, String>,
    field: &str,
    msgid: &str,
) -> Result<&'a str, Refusal> {
    let value = |name: &str| form.get(name).map_or("", String::as_str);
    if value(&format!("{field}_kind")) != "custom" {
        return Ok("");
    }
    let text = value(field).trim();
    if !(1..=WISH_MAX_LENGTH).contains(&text.chars().count()) {
        let max = WISH_MAX_LENGTH.to_string();
        return refuse(lang, msgid, &[("max", &max)]);
    }
    Ok(text)
}

/// The phrase of the Rabbit Day: that of the year, or a message of the
/// card. Its switch is saved alone (`rabbit_day_enabled`): never refused
/// for a phrase being written.
async fn save_rabbit_day(
    db: &Client,
    lang: Lang,
    form: &HashMap<String, String>,
) -> Result<Result<(), Refusal>, AppError> {
    let phrase = match custom(
        lang,
        form,
        "phrase",
        "Enter a phrase (%(max)s characters at most).",
    ) {
        Ok(phrase) => phrase,
        Err(refusal) => return Ok(Err(refusal)),
    };
    db.execute(
        "UPDATE nabbirthdayd_rabbit_day SET phrase = $1 WHERE id = 1",
        &[&phrase],
    )
    .await?;
    Ok(Ok(()))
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
            "Enter a name (%(max)s characters at most).",
            &[("max", &max)],
        ));
    }
    let date = field("date");
    let Some(date) = (date.len() == 10)
        .then(|| date.parse::<Date>().ok())
        .flatten()
    else {
        return Ok(refuse(lang, "Enter a valid date.", &[]));
    };
    let unknown_year = !field("unknown_year").is_empty();
    if !unknown_year && date > rabbit_today(app) {
        return Ok(refuse(lang, "The date of birth is in the future.", &[]));
    }
    let wish = match custom(
        lang,
        form,
        "wish",
        "Enter a wish (%(max)s characters at most).",
    ) {
        Ok(wish) => wish,
        Err(refusal) => return Ok(Err(refusal)),
    };
    if wish_text(name, wish, default_wish(&app.locale().await?))
        .chars()
        .count()
        > MAX_TEXT
    {
        let max = MAX_TEXT.to_string();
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
        Some("rabbit_day") => save_rabbit_day(&db, lang, &form).await?,
        Some("rabbit_day_enabled") => {
            // The switch (data-bool): "true" or "false".
            let enabled = form.get("enabled").is_some_and(|value| value == "true");
            db.execute(
                "UPDATE nabbirthdayd_rabbit_day SET enabled = $1 WHERE id = 1",
                &[&enabled],
            )
            .await?;
            Ok(())
        }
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

/// The query of the PUT: « Sing now! » without one, « Try now » with
/// `?feast=rabbit_day`; any other feast refused.
#[derive(Debug, serde::Deserialize)]
pub struct SingNow {
    feast: Option<SungFeast>,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum SungFeast {
    RabbitDay,
}

/// PUT, "Sing now!": due at once, with the names of the next birthday;
/// « Try now » (`?feast=rabbit_day`), with the Rabbit Day, if celebrated
/// (the family is greeted on its day only: nabz).
pub async fn sing_now(
    State(app): State<Arc<App>>,
    Query(query): Query<SingNow>,
) -> Result<Response, AppError> {
    if let Some(refused) = refused_asleep(&app).await {
        return Ok(refused);
    }
    let db = app.db.client().await?;
    ensure(&db).await?;
    let locale = app.locale().await?;
    let lang = Lang::of_locale(&locale);
    let mut names = if query.feast == Some(SungFeast::RabbitDay) {
        if !rabbit_day(&db).await?.enabled {
            return Ok(json_error(
                axum::http::StatusCode::CONFLICT,
                lang.t("International Rabbit Day is off: turn it on first."),
            ));
        }
        vec![rabbit_day_name(is_french(&locale)).to_owned()]
    } else {
        next_names(&birthdays(&db).await?, rabbit_today(&app))
    };
    if names.is_empty() {
        names.push(lang.t("test").to_owned());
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

    /// The wedding of the rabbit in the list, shown only (no Edit, no
    /// Delete), with the wish the rabbit says and where its date changes:
    /// from the Warren, else from Mastodon, and on Mastodon only a wedding
    /// made since 1.17 (with its date).
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn weddings_shown() -> anyhow::Result<()> {
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_noces").await?;
        crate::migrate::migrate(&mut db).await?;
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_noces");
        })?;
        crate::db::set_locale(&db, "fr_FR").await?;
        let card = || async { body_text(test.get("/nabbirthdayd/settings").await?).await };
        assert!(!card().await?.contains("Mariage avec"));
        // Married on Mastodon before 1.17: no date, no anniversary.
        db.batch_execute(
            "DELETE FROM nabmastodond_config; \
             INSERT INTO nabmastodond_config (id, instance, spouse_handle, spouse_pairing_state, \
             spouse_pairing_date) VALUES (1, 'mastodon.example', 'ami@mastodon.example', 'married', \
             now() - interval '2 years' + interval '10 days'); \
             UPDATE nabwarrend_config SET name = 'Pompon'",
        )
        .await?;
        assert!(!card().await?.contains("Mariage avec"));
        // Married on Mastodon two years ago, since 1.17: the spouse by its
        // name before the @.
        db.batch_execute(
            "UPDATE nabwarrend_config SET mastodon_wed_at = \
             (extract(epoch FROM now() - interval '2 years' + interval '10 days') * 1000)::bigint",
        )
        .await?;
        let html = card().await?;
        assert!(html.contains("Mariage avec ami"), "{html}");
        assert!(!html.contains("ami@mastodon.example"), "{html}");
        assert!(
            html.contains("noces de luzerne") && html.contains("dans 10 jours"),
            "{html}"
        );
        assert!(
            html.contains("Noces de luzerne ! Pompon et ami sont mariés depuis 2 ans.")
                && html.contains("Mariage fait sur Mastodon."),
            "{html}"
        );
        assert!(
            !html.contains("data-fill=") && !html.contains("data-action=\"delete\""),
            "{html}"
        );
        // Married in the Warren too (nabz would refuse it), its spouse
        // without a name: the Warren wins, « un lapin ».
        db.batch_execute(
            "UPDATE nabwarrend_config SET public_key = repeat('a', 64), wed_at = \
             (extract(epoch FROM now() - interval '1 year' + interval '3 days') * 1000)::bigint; \
             INSERT INTO nabwarrend_member VALUES (repeat('b', 64), '', true, 1, 'spouse')",
        )
        .await?;
        let html = card().await?;
        assert!(
            html.contains("Mariage avec un lapin") && html.contains("noces de trèfle"),
            "{html}"
        );
        assert!(
            html.contains("Noces de trèfle ! Pompon et un lapin sont mariés depuis un an.")
                && html.contains("Date à changer dans la ligne Garenne."),
            "{html}"
        );
        assert!(!html.contains("Mariage avec ami"), "{html}");
        Ok(())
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
        assert!(
            card.contains("&#34;date&#34;:&#34;2001-02-03&#34;"),
            "{card}"
        );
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

    /// The International Rabbit Day (1.20): on by default, in the list
    /// (no Edit, no Delete) and in its form, its switch saved alone; turned
    /// off, gone from the list, without « Try now », the phrase kept; a
    /// phrase empty or too long refused; « Try now » names the Day for
    /// nabz, refused once it is off (said why), and any other feast.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn rabbit_day_card() -> anyhow::Result<()> {
        let test = &TestApp::with_database(|_| {}).await?;
        let db = test.app.db.client().await?;
        crate::db::set_locale(&db, "fr_FR").await?;
        let card = body_text(test.get("/nabbirthdayd/settings").await?).await?;
        let listed = "À régler plus bas, dans « Journée internationale du lapin ».";
        assert!(card.contains(listed), "{card}");
        assert!(card.contains("data-autosave checked>"), "{card}");
        assert!(
            card.contains("<p class=\"note\">À venir : samedi "),
            "{card}"
        );
        assert!(card.contains("Bonne fête à tous les lapins !"), "{card}");
        assert!(card.contains("Essayer maintenant"), "{card}");
        assert!(!card.contains("data-fill="), "{card}");
        assert!(
            card.contains("<span class=\"tag ok\">"),
            "on: it will do something"
        );
        let save = |fields: &'static [(&'static str, &'static str)]| async move {
            body_text(test.post_form("/nabbirthdayd/settings", fields).await?).await
        };
        let long = "a".repeat(WISH_MAX_LENGTH + 1);
        for phrase in ["  ", long.as_str()] {
            let fields = [
                ("action", "rabbit_day"),
                ("phrase_kind", "custom"),
                ("phrase", phrase),
            ];
            let card = body_text(test.post_form("/nabbirthdayd/settings", &fields).await?).await?;
            assert!(
                card.contains("Saisissez une phrase (200 caractères au plus)."),
                "{card}"
            );
        }
        let card = save(&[
            ("action", "rabbit_day"),
            ("phrase_kind", "custom"),
            ("phrase", " Bonne fête {prénom} ! "),
        ])
        .await?;
        assert!(card.contains("<em>Bonne fête {prénom} !</em>"), "{card}");
        let row = db
            .query_one("SELECT enabled, phrase FROM nabbirthdayd_rabbit_day", &[])
            .await?;
        assert_eq!(
            (row.try_get::<_, bool>(0)?, row.try_get::<_, String>(1)?),
            (true, "Bonne fête {prénom} !".to_owned())
        );
        let put = |url: &'static str| async move {
            let request = test.request("PUT", url)?.body(axum::body::Body::empty())?;
            test.send(request).await
        };
        let try_now = || put("/nabbirthdayd/settings?feast=rabbit_day");
        assert_eq!(try_now().await?.status(), axum::http::StatusCode::OK);
        assert_eq!(
            put("/nabbirthdayd/settings?feast=noel").await?.status(),
            axum::http::StatusCode::BAD_REQUEST
        );
        let names = db
            .query_one("SELECT next_names FROM nabbirthdayd_config", &[])
            .await?
            .try_get::<_, Value>(0)?;
        assert_eq!(names, json!(["Journée internationale du lapin"]));
        // Off by its switch: the phrase kept.
        let card = save(&[("action", "rabbit_day_enabled"), ("enabled", "false")]).await?;
        assert!(!card.contains(listed), "{card}");
        assert!(!card.contains("Essayer maintenant"), "{card}");
        assert!(card.contains("Aucun anniversaire"), "{card}");
        let refused = try_now().await?;
        assert_eq!(refused.status(), axum::http::StatusCode::CONFLICT);
        assert_eq!(
            body_json(refused).await?["message"],
            "La Journée internationale du lapin est éteinte : allumez-la d'abord."
        );
        let row = db
            .query_one("SELECT enabled, phrase FROM nabbirthdayd_rabbit_day", &[])
            .await?;
        assert_eq!(
            (row.try_get::<_, bool>(0)?, row.try_get::<_, String>(1)?),
            (false, "Bonne fête {prénom} !".to_owned())
        );
        // The phrase of the year again; on again.
        save(&[("action", "rabbit_day"), ("phrase_kind", "default")]).await?;
        save(&[("action", "rabbit_day_enabled"), ("enabled", "true")]).await?;
        let row = db
            .query_one("SELECT enabled, phrase FROM nabbirthdayd_rabbit_day", &[])
            .await?;
        assert_eq!(
            (row.try_get::<_, bool>(0)?, row.try_get::<_, String>(1)?),
            (true, String::new())
        );
        Ok(())
    }
}
