//! Card of the clock (pynab: nabclockd/views.py): wake up and sleep times (one
//! set, or one per day), chime, sounds, time zone of the system; and the
//! data of its NFC tags (sleep or wake up).

use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{Context, Result};
use askama::Template;
use axum::Extension;
use axum::extract::{Form, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;
use tokio_postgres::Client;
use tokio_postgres::types::ToSql;

use crate::app::{App, AppError, Sound, html, json_error, play_now, refused_asleep};
use crate::auth::Session;
use crate::commands::TIMEZONE_TOOL;
use crate::i18n::Lang;
use crate::pages::nabz::{PLAY_EXPIRATION, PLAY_WAIT};

/// Time zones offered: `pytz.common_timezones` of pytz 2024.1, the version
/// of pynab's `requirements.txt`.
const TIMEZONES: &str = include_str!("../../data/common_timezones.txt");

/// Days of the week: column suffix, id of the fields, name (msgid).
const DAYS: [(&str, &str, &str); 7] = [
    ("monday", "Monday", "Monday"),
    ("tuesday", "Tuesday", "Tuesday"),
    ("wednesday", "Wednesday", "Wednesday"),
    ("thursday", "Thursday", "Thursday"),
    ("friday", "Friday", "Friday"),
    ("saturday", "Saturday", "Saturday"),
    ("sunday", "Sunday", "Sunday"),
];

/// Wake up and sleep times (columns `wakeup_hour`, `wakeup_min`,
/// `sleep_hour`, `sleep_min`, with a day suffix or not).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Times {
    pub wakeup_hour: i32,
    pub wakeup_min: i32,
    pub sleep_hour: i32,
    pub sleep_min: i32,
}

impl Default for Times {
    fn default() -> Self {
        Times {
            wakeup_hour: 7,
            wakeup_min: 0,
            sleep_hour: 22,
            sleep_min: 0,
        }
    }
}

impl Times {
    pub fn wakeup(&self) -> String {
        clock_time(self.wakeup_hour, self.wakeup_min)
    }

    pub fn sleep(&self) -> String {
        clock_time(self.sleep_hour, self.sleep_min)
    }
}

/// `07:05`, as the Django template writes it (a 0 below 10).
fn clock_time(hour: i32, minute: i32) -> String {
    let pad = |value: i32| {
        if value < 10 {
            format!("0{value}")
        } else {
            value.to_string()
        }
    };
    format!("{}:{}", pad(hour), pad(minute))
}

/// Table `nabclockd_config`, except `sleep_wakeup_override`, which nabz
/// writes (the tag and the bot's /dormir): the card never overwrites it;
/// and `simple_chime`, the hour alone (table `nabclockd_chime`, of nabz:
/// the tables of pynab keep the schema of Django).
#[derive(Debug, Clone, PartialEq)]
pub struct ClockConfig {
    pub every_day: Times,
    pub days: [Times; 7],
    pub chime_hour: bool,
    pub play_wakeup_sleep_sounds: bool,
    pub settings_per_day: bool,
    pub simple_chime: bool,
}

/// Defaults of the Django model, the same as the database's
/// (`migrations/0007_settings.sql`; a test compares them).
impl Default for ClockConfig {
    fn default() -> Self {
        ClockConfig {
            every_day: Times::default(),
            days: [Times::default(); 7],
            chime_hour: true,
            play_wakeup_sleep_sounds: true,
            settings_per_day: false,
            simple_chime: false,
        }
    }
}

const TIME_FIELDS: [&str; 4] = ["wakeup_hour", "wakeup_min", "sleep_hour", "sleep_min"];
const FLAG_COLUMNS: [&str; 3] = ["chime_hour", "play_wakeup_sleep_sounds", "settings_per_day"];

/// Columns in the order of `ClockConfig::values`.
fn columns() -> Vec<String> {
    let mut columns: Vec<String> = TIME_FIELDS.iter().map(|field| field.to_string()).collect();
    for (day, ..) in DAYS {
        columns.extend(TIME_FIELDS.iter().map(|field| format!("{field}_{day}")));
    }
    columns.extend(FLAG_COLUMNS.iter().map(|column| column.to_string()));
    columns
}

impl ClockConfig {
    fn times(&self) -> impl Iterator<Item = &Times> {
        std::iter::once(&self.every_day).chain(self.days.iter())
    }

    fn hours(&self) -> Vec<i32> {
        self.times()
            .flat_map(|t| [t.wakeup_hour, t.wakeup_min, t.sleep_hour, t.sleep_min])
            .collect()
    }

    fn flags(&self) -> [bool; 3] {
        [
            self.chime_hour,
            self.play_wakeup_sleep_sounds,
            self.settings_per_day,
        ]
    }

    /// Reads the singleton, created with the defaults of the database if
    /// absent (`Config.load()`).
    pub async fn load(db: &Client) -> Result<ClockConfig> {
        crate::db::singleton(db, "nabclockd_config").await?;
        let columns = columns();
        let select = format!(
            "SELECT {} FROM nabclockd_config WHERE id = 1",
            columns.join(", ")
        );
        let row = db
            .query_one(&select, &[])
            .await
            .context("nabclockd_config")?;
        let mut config = ClockConfig::default();
        let all_times = std::iter::once(&mut config.every_day).chain(config.days.iter_mut());
        for (index, times) in all_times.enumerate() {
            let column = index * 4;
            times.wakeup_hour = row.try_get(column)?;
            times.wakeup_min = row.try_get(column + 1)?;
            times.sleep_hour = row.try_get(column + 2)?;
            times.sleep_min = row.try_get(column + 3)?;
        }
        let first_flag = TIME_FIELDS.len() * 8;
        config.chime_hour = row.try_get(first_flag)?;
        config.play_wakeup_sleep_sounds = row.try_get(first_flag + 1)?;
        config.settings_per_day = row.try_get(first_flag + 2)?;
        crate::db::singleton(db, "nabclockd_chime").await?;
        config.simple_chime = db
            .query_one("SELECT simple FROM nabclockd_chime WHERE id = 1", &[])
            .await
            .context("nabclockd_chime")?
            .try_get(0)?;
        Ok(config)
    }

    pub async fn save(&self, db: &Client) -> Result<()> {
        let assignments: Vec<String> = columns()
            .iter()
            .enumerate()
            .map(|(index, column)| format!("{column} = ${}", index + 1))
            .collect();
        let update = format!(
            "UPDATE nabclockd_config SET {} WHERE id = 1",
            assignments.join(", ")
        );
        let (hours, flags) = (self.hours(), self.flags());
        let parameters: Vec<&(dyn ToSql + Sync)> = hours
            .iter()
            .map(|value| value as &(dyn ToSql + Sync))
            .chain(flags.iter().map(|value| value as &(dyn ToSql + Sync)))
            .collect();
        db.execute(&update, &parameters)
            .await
            .context("nabclockd_config")?;
        crate::db::singleton(db, "nabclockd_chime").await?;
        db.execute(
            "UPDATE nabclockd_chime SET simple = $1 WHERE id = 1",
            &[&self.simple_chime],
        )
        .await
        .context("nabclockd_chime")?;
        Ok(())
    }

    /// Applies the fields of the card's form, as Django does: absent
    /// fields keep their value. Times are checked (Django saved any
    /// number, or failed with an error 500).
    pub fn apply(&mut self, form: &HashMap<String, String>) -> Result<(), String> {
        let flag = |name: &str| form.get(name).map(|value| value == "true");
        let time = |name: &str| {
            form.get(name)
                .map(|value| parse_time(name, value))
                .transpose()
        };
        if let Some(chime) = flag("chime_hour") {
            self.chime_hour = chime;
        }
        if let Some(simple) = flag("simple_chime") {
            self.simple_chime = simple;
        }
        set_times(
            &mut self.every_day,
            time("wakeup_time")?,
            time("sleep_time")?,
        );
        for (times, (day, ..)) in self.days.iter_mut().zip(DAYS) {
            let wakeup = time(&format!("wakeup_time_{day}"))?;
            let sleep = time(&format!("sleep_time_{day}"))?;
            set_times(times, wakeup, sleep);
        }
        if let Some(play) = flag("play_wakeup_sleep_sounds") {
            self.play_wakeup_sleep_sounds = play;
        }
        if let Some(per_day) = flag("settings_per_day") {
            self.settings_per_day = per_day;
        }
        Ok(())
    }
}

fn set_times(times: &mut Times, wakeup: Option<(i32, i32)>, sleep: Option<(i32, i32)>) {
    if let Some((hour, minute)) = wakeup {
        times.wakeup_hour = hour;
        times.wakeup_min = minute;
    }
    if let Some((hour, minute)) = sleep {
        times.sleep_hour = hour;
        times.sleep_min = minute;
    }
}

/// `HH:MM` of the clock picker.
fn parse_time(field: &str, text: &str) -> Result<(i32, i32), String> {
    let invalid = || format!("{field}: HH:MM");
    let (hour, minute) = text.split_once(':').ok_or_else(invalid)?;
    let hour: i32 = hour.trim().parse().map_err(|_| invalid())?;
    let minute: i32 = minute.trim().parse().map_err(|_| invalid())?;
    if (0..24).contains(&hour) && (0..60).contains(&minute) {
        Ok((hour, minute))
    } else {
        Err(invalid())
    }
}

/// Name of the time zone of the rabbit (`dates::rabbit_zone`: Debian 13
/// Trixie, the image of nabz, has no /etc/timezone); "" if it has none.
fn system_timezone(app: &App) -> String {
    crate::dates::rabbit_zone(&app.settings.timezone_file)
        .iana_name()
        .unwrap_or_default()
        .to_owned()
}

/// Changes the time zone of the system, if it is one of the list and
/// another. Failures are logged, as with Django.
async fn set_system_timezone(app: &App, zone: &str) {
    if !TIMEZONES.lines().any(|known| known == zone) || zone == system_timezone(app) {
        return;
    }
    let input = format!("{zone}\n");
    if let Err(error) = app.privileged.run(&[TIMEZONE_TOOL], Some(&input)).await {
        tracing::warn!(zone, "time zone: {error:#}");
    }
}

pub struct TimezoneChoice {
    name: &'static str,
    selected: bool,
}

pub struct Day {
    name: &'static str,
    id: &'static str,
    label: &'static str,
    times: Times,
}

impl Day {
    fn weekend(&self) -> bool {
        matches!(self.name, "saturday" | "sunday")
    }
}

#[derive(Template)]
#[template(path = "nabclockd/settings.html")]
struct Settings {
    lang: Lang,
    csrf_token: String,
    config: ClockConfig,
    days: Vec<Day>,
    timezones: Vec<TimezoneChoice>,
}

fn render(
    app: &App,
    session: &Session,
    locale: &str,
    config: ClockConfig,
) -> Result<Response, AppError> {
    let current = system_timezone(app);
    let days = DAYS
        .iter()
        .zip(config.days)
        .map(|(&(name, id, label), times)| Day {
            name,
            id,
            label,
            times,
        })
        .collect();
    let settings = Settings {
        lang: Lang::of_locale(locale),
        csrf_token: app.auth.csrf_token(session),
        days,
        timezones: TIMEZONES
            .lines()
            .map(|name| TimezoneChoice {
                name,
                selected: name == current,
            })
            .collect(),
        config,
    };
    html(&settings, locale)
}

pub async fn settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let config = ClockConfig::load(&*app.db.client().await?).await?;
    render(&app, &session, &locale, config)
}

pub async fn save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let mut config = ClockConfig::load(&db).await?;
    if let Err(message) = config.apply(&form) {
        return Ok(json_error(StatusCode::BAD_REQUEST, &message));
    }
    if let Some(zone) = form.get("timezone") {
        set_system_timezone(&app, zone).await;
    }
    config.save(&db).await?;
    app.privileged.reload("nabclockd").await;
    let locale = app.locale().await?;
    render(&app, &session, &locale, config)
}

/// PUT `simple_chime=true|false`: the rabbit tells the time now, as at the
/// hour (`nabclient::chime`), with the choice of the card, saved or not.
/// Refused while it sleeps.
pub async fn say_now(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Some(refused) = refused_asleep(&app).await {
        return refused;
    }
    let now = jiff::Timestamp::now();
    let time = now.to_zoned(crate::dates::rabbit_zone(&app.settings.timezone_file));
    let hour = nabclient::chime::announced_hour(time.hour(), time.minute());
    let simple = form
        .get("simple_chime")
        .is_some_and(|value| value == "true");
    let expiration = (now + PLAY_EXPIRATION).to_string();
    let packet = nabclient::chime::announcement(hour, simple, &expiration);
    play_now(&app, packet, PLAY_WAIT, json!({}), Sound::Other).await
}

/// Action of a tag, from its data: one byte, 1 to wake up, else sleep
/// (pynab: nabclockd/rfid_data.py).
fn tag_action(data: &str) -> &'static str {
    match data.as_bytes().first() {
        Some(1) => "wakeup",
        _ => "sleep",
    }
}

#[derive(Template)]
#[template(path = "nabclockd/rfid-data.html")]
struct RfidData {
    lang: Lang,
    kind: &'static str,
}

/// Form of the tag data, in the NFC tags page.
pub async fn rfid_data(
    State(app): State<Arc<App>>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let kind = tag_action(query.get("data").map_or("", String::as_str));
    let lang = Lang::of_locale(&locale);
    html(&RfidData { lang, kind }, &locale)
}

/// Data of a tag for an action: `{"data": "\u0000"}` (sleep) or `"\u0001"`.
pub async fn rfid_serialize(Form(form): Form<HashMap<String, String>>) -> Response {
    match crate::pages::tags::chosen(&form, "type", &["sleep", "wakeup"]) {
        Ok("wakeup") => axum::Json(json!({ "data": "\u{1}" })).into_response(),
        Ok(_) => axum::Json(json!({ "data": "\u{0}" })).into_response(),
        Err(refused) => refused.into_response(),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn form(fields: &[(&str, &str)]) -> HashMap<String, String> {
        fields
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn times_as_django_writes_them() {
        assert_eq!(clock_time(7, 5), "07:05");
        assert_eq!(clock_time(22, 30), "22:30");
        assert_eq!(Times::default().sleep(), "22:00");
    }

    #[test]
    fn applies_the_form() {
        let mut config = ClockConfig::default();
        let fields = form(&[
            ("chime_hour", "false"),
            ("simple_chime", "true"),
            ("wakeup_time", "06:45"),
            ("sleep_time_sunday", "21:15"),
            ("settings_per_day", "true"),
            ("timezone", "Europe/Paris"),
        ]);
        assert_eq!(config.apply(&fields), Ok(()));
        assert!(!config.chime_hour);
        assert!(config.simple_chime);
        assert!(config.settings_per_day);
        assert!(config.play_wakeup_sleep_sounds, "absent: kept");
        assert_eq!(config.every_day.wakeup(), "06:45");
        assert_eq!(config.every_day.sleep(), "22:00");
        assert_eq!(config.days[6].sleep(), "21:15");
        assert_eq!(config.days[6].wakeup(), "07:00");
        assert_eq!(config.days[0], Times::default());
    }

    #[test]
    fn refuses_bad_times() {
        for bad in ["7h30", "24:00", "07:60", "-1:00", "07:00:00", "", ":"] {
            let mut config = ClockConfig::default();
            let result = config.apply(&form(&[("wakeup_time_monday", bad)]));
            assert_eq!(result, Err("wakeup_time_monday: HH:MM".into()), "{bad}");
            assert_eq!(config, ClockConfig::default());
        }
        assert_eq!(parse_time("t", " 7:05 "), Ok((7, 5)));
    }

    #[test]
    fn columns_and_values_agree() {
        let config = ClockConfig::default();
        assert_eq!(columns().len(), config.hours().len() + config.flags().len());
        assert_eq!(columns().len(), 35);
        assert_eq!(columns()[4], "wakeup_hour_monday");
        assert_eq!(columns()[34], "settings_per_day");
    }

    #[test]
    fn timezones_of_pytz() {
        assert_eq!(TIMEZONES.lines().count(), 433);
        assert!(TIMEZONES.lines().any(|zone| zone == "Europe/Paris"));
        assert_eq!(TIMEZONES.lines().last(), Some("UTC"));
    }

    #[test]
    fn tag_actions() {
        assert_eq!(tag_action(""), "sleep");
        assert_eq!(tag_action("\u{0}"), "sleep");
        assert_eq!(tag_action("\u{1}"), "wakeup");
        assert_eq!(tag_action("\u{2}"), "sleep");
    }
}

#[cfg(test)]
mod database_tests {
    use super::*;
    use crate::app::tests::{TestApp, body_json, body_text};
    use std::path::Path;

    /// A fake sudo: logs its arguments in `calls`, the standard input of
    /// the time zone tool in `timezone-input`.
    fn fake_sudo(directory: &Path) -> anyhow::Result<String> {
        let script = directory.join("fake-sudo");
        let body = format!(
            "#!/bin/sh\necho \"$*\" >> {dir}/calls\n\
             [ \"$1\" = {TIMEZONE_TOOL} ] && cat > {dir}/timezone-input\nexit 0\n",
            dir = directory.display()
        );
        crate::fake_tools::executable(&script, &body)?;
        Ok(script.to_string_lossy().into_owned())
    }

    /// Without /etc/timezone (Debian 13), the zone of the system is the
    /// one selected.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn card_without_etc_timezone() -> anyhow::Result<()> {
        let scripts = tempfile::tempdir()?;
        let test = clock_app(scripts.path()).await?;
        std::fs::remove_file(&test.app.settings.timezone_file)?;
        let card = body_text(test.get("/nabclockd/settings").await?).await?;
        // The system's zone, if it has a name and is in the list.
        let system = jiff::tz::TimeZone::try_system().ok();
        let zone = system.as_ref().and_then(jiff::tz::TimeZone::iana_name);
        if let Some(zone) = zone.filter(|zone| TIMEZONES.lines().any(|known| known == *zone)) {
            assert!(
                card.contains(&format!(
                    "<option value=\"{zone}\" selected>{zone}</option>"
                )),
                "{card}"
            );
        }
        assert!(!card.contains("Europe/Paris\" selected"), "{card}");
        Ok(())
    }

    async fn clock_app(scripts: &Path) -> anyhow::Result<TestApp> {
        let sudo = fake_sudo(scripts)?;
        let test = TestApp::with_database(|settings| settings.sudo = vec![sudo]).await?;
        std::fs::write(test.directory.path().join("timezone"), "Europe/Paris\n")?;
        crate::db::set_locale(&*test.app.db.client().await?, "en_US").await?;
        Ok(test)
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn card_with_defaults() -> anyhow::Result<()> {
        let scripts = tempfile::tempdir()?;
        let test = clock_app(scripts.path()).await?;
        let card = body_text(test.get("/nabclockd/settings").await?).await?;
        assert!(
            card.contains("id=\"wakeupTime\" name=\"wakeup_time\" type=\"time\" value=\"07:00\""),
            "{card}"
        );
        assert!(
            card.contains(
                "id=\"sleepTimeSunday\" name=\"sleep_time_sunday\" type=\"time\" value=\"22:00\""
            ),
            "{card}"
        );
        assert!(card.contains("<option value=\"Europe/Paris\" selected>Europe/Paris</option>"));
        assert!(
            card.contains(
                "<option value=\"false\" selected>The time, with a short remark picked at random</option>"
            ),
            "{card}"
        );
        // The choice, shown when the chime is on; Listen sends it, saved or not.
        assert!(
            card.contains("data-shown-when=\"chime_hour=true\""),
            "{card}"
        );
        assert!(card.contains("data-put=\"/nabclockd/settings\" data-with=\"simple_chime\""));
        assert!(
            card.contains("name=\"chime_hour\" data-bool checked>"),
            "{card}"
        );
        assert!(
            card.contains("name=\"settings_per_day\" data-bool>"),
            "{card}"
        );
        // The days, shown by the script when the switch is on.
        assert!(
            card.contains("data-shown-when=\"settings_per_day=true\""),
            "{card}"
        );
        let db = test.app.db.client().await?;
        assert_eq!(ClockConfig::load(&db).await?, ClockConfig::default());
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn save_the_card() -> anyhow::Result<()> {
        let scripts = tempfile::tempdir()?;
        let test = clock_app(scripts.path()).await?;
        let db = test.app.db.client().await?;
        ClockConfig::load(&db).await?;
        // Written by nabz: never by the card.
        db.execute(
            "UPDATE nabclockd_config SET sleep_wakeup_override = true",
            &[],
        )
        .await?;
        let fields = [
            ("chime_hour", "false"),
            ("simple_chime", "true"),
            ("settings_per_day", "true"),
            ("wakeup_time", "06:30"),
            ("sleep_time", "21:45"),
            ("wakeup_time_saturday", "09:00"),
            ("timezone", "Asia/Tokyo"),
            ("play_wakeup_sleep_sounds", "true"),
        ];
        let card = body_text(test.post_form("/nabclockd/settings", &fields).await?).await?;
        assert!(card.contains("value=\"09:00\""));
        assert!(
            card.contains("name=\"settings_per_day\" data-bool checked>"),
            "{card}"
        );

        let config = ClockConfig::load(&db).await?;
        assert!(!config.chime_hour && config.settings_per_day && config.play_wakeup_sleep_sounds);
        assert!(config.simple_chime);
        assert!(card.contains("<option value=\"true\" selected>Just the time</option>"));
        assert_eq!(config.every_day.wakeup(), "06:30");
        assert_eq!(config.every_day.sleep(), "21:45");
        assert_eq!(config.days[5].wakeup(), "09:00");
        let row = db
            .query_one("SELECT sleep_wakeup_override FROM nabclockd_config", &[])
            .await?;
        assert_eq!(row.try_get::<_, Option<bool>>(0)?, Some(true));

        let calls = std::fs::read_to_string(scripts.path().join("calls"))?;
        assert_eq!(
            calls,
            format!(
                "{TIMEZONE_TOOL}\n\
                 /bin/systemctl kill --signal=SIGUSR1 --kill-who=main nabz.service\n"
            )
        );
        let input = std::fs::read_to_string(scripts.path().join("timezone-input"))?;
        assert_eq!(input, "Asia/Tokyo\n");

        // Unknown or same time zone: the tool is not run.
        std::fs::remove_file(scripts.path().join("calls"))?;
        test.post_form("/nabclockd/settings", &[("timezone", "Mars/Olympus")])
            .await?;
        test.post_form("/nabclockd/settings", &[("timezone", "Europe/Paris")])
            .await?;
        let calls = std::fs::read_to_string(scripts.path().join("calls"))?;
        assert!(!calls.contains(TIMEZONE_TOOL), "{calls}");
        // A field absent keeps its value: the choice too.
        assert!(ClockConfig::load(&db).await?.simple_chime);
        Ok(())
    }

    /// Listen: the hour of the rabbit, with its signature, and the choice of
    /// the card (sent, not saved); refused while the rabbit sleeps.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn say_the_time() -> anyhow::Result<()> {
        for (state, simple, status) in [
            ("idle", "true", StatusCode::OK),
            ("idle", "false", StatusCode::OK),
            ("asleep", "true", StatusCode::CONFLICT),
        ] {
            let (nabd, mut packets) =
                crate::nabd::tests::fake_nabd(state, Some(json!({"status": "ok"}))).await?;
            let test = TestApp::with_database(|settings| settings.nabd = nabd).await?;
            let request = test
                .request("PUT", "/nabclockd/settings")?
                .header("content-type", "application/x-www-form-urlencoded")
                .body(axum::body::Body::from(format!("simple_chime={simple}")))?;
            assert_eq!(test.send(request).await?.status(), status, "{state}");
            let mut told = None;
            while let Ok(packet) = packets.try_recv() {
                if packet["type"] == "message" {
                    told = Some(packet);
                }
            }
            let Some(told) = told else {
                assert_eq!(state, "asleep", "nothing told");
                continue;
            };
            assert_eq!(told["signature"]["audio"][0], "nabclockd/signature.mp3");
            let audio = told["body"][0]["audio"][0].as_str().unwrap_or_default();
            let hour = audio
                .split('/')
                .nth(1)
                .and_then(|hour| hour.parse::<i8>().ok());
            assert!(hour.is_some_and(|hour| (0..24).contains(&hour)), "{audio}");
            assert_eq!(audio.contains("/1.mp3;"), simple == "true", "{audio}");
            assert!(
                !ClockConfig::load(&*test.app.db.client().await?)
                    .await?
                    .simple_chime
            );
        }
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn bad_time() -> anyhow::Result<()> {
        let scripts = tempfile::tempdir()?;
        let test = clock_app(scripts.path()).await?;
        let response = test
            .post_form(
                "/nabclockd/settings",
                &[("chime_hour", "false"), ("sleep_time", "25:00")],
            )
            .await?;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            body_json(response).await?,
            json!({"status": "error", "message": "sleep_time: HH:MM"})
        );
        let db = test.app.db.client().await?;
        assert_eq!(ClockConfig::load(&db).await?, ClockConfig::default());
        assert!(!scripts.path().join("calls").exists(), "nabz not reloaded");
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn tag_data() -> anyhow::Result<()> {
        let scripts = tempfile::tempdir()?;
        let test = clock_app(scripts.path()).await?;
        crate::db::set_locale(&*test.app.db.client().await?, "fr_FR").await?;
        let form = body_text(test.get("/nabclockd/rfid-data?data=%01").await?).await?;
        assert!(
            form.contains("<option value=\"wakeup\"  selected>Réveil</option>"),
            "{form}"
        );
        let form = body_text(test.get("/nabclockd/rfid-data").await?).await?;
        assert!(
            form.contains("<option value=\"sleep\"  selected>"),
            "{form}"
        );
        let response = test
            .post_form("/nabclockd/rfid-data", &[("type", "wakeup")])
            .await?;
        assert_eq!(body_json(response).await?, json!({"data": "\u{1}"}));
        Ok(())
    }
}
