//! The room (service "room", nabz 1.12): what the sensor of the board
//! measures, as nabd-rs tells it (`hardware.climate` of `gestalt`, shape in
//! [`nabclient::climate`]). Once a minute:
//!
//! - the measure is kept in the history (`nabd_climate_reading`, one row a
//!   minute, 8 days): the raw values of the board, so that a new correction
//!   corrects the past too, its steady temperature (without the heat of the
//!   rabbit: [`nabclient::climate::Steady`], the one the room is worked out
//!   from, alerts included), and the temperature of the processor. Nothing
//!   while the measure is not settled (the Pi just started), nor before the
//!   network set the clock (the Pi has none: rows of 1970 would break the
//!   chart);
//! - the alerts, if on (off at first): the air too dry or too humid for
//!   every settled measure of the last 30 minutes (a shower is not enough),
//!   said by the rabbit in a prepared voice. Then nothing for that side
//!   until the humidity comes back 5 points within the range, and never
//!   more than once a day (a day of the calendar, at the local time: one
//!   alert before midnight and another just after are possible). Nothing
//!   while the rabbit sleeps (the alert comes when it wakes up, if the air
//!   has not changed), nor while its voice is not ready, nor before the
//!   network set the clock (its hours, and so the sleep of the rabbit, are
//!   not known). Kept in memory: a restart of nabz may say an alert again.
//!   Since 1.15, an alert said is also told ([`crate::happenings`]) to the
//!   webhook of the automations (`room_alert`) and to the people of the
//!   warren row who receive the alerts (`crate::people::alerts`).
//!
//! The rabbit also tells the room when asked (the action `climate` of a
//! gesture, whose asr_event has the intent [`nabclient::climate::INTENT`]):
//! [`crate::actions::say_climate`].
//!
//! The room is the board corrected by the correction of `nabd_climate`, read
//! here every minute (not that of `gestalt`, which follows the table only
//! once nabd-rs read it again).
//!
//! Without a sensor (the recent boards), nabd-rs says `climate: null`:
//! nothing is kept, nothing said but the sound of a refusal.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, bail};
use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp};
use nabclient::climate::{
    Air, Board, Climate, Correction, INTENT, Reading, SAID_WITHIN_MINUTES, Speech, Thresholds,
};
use nabvoices::Tone;
use serde_json::Value;
use tokio::sync::watch;
use tokio_postgres::Client;

use crate::happenings::{Happening, Happenings};
use crate::nabd::{Event, Nabd, next_event};
use crate::weather_query::Lang;

/// The events of the action `climate`, for the subscriptions of nabz.
pub const SUBSCRIPTION: &str = "asr/nabz";
/// A measure a minute (that of nabd-rs).
const PERIOD: Duration = Duration::from_secs(60);
/// The history kept.
const KEPT: &str = "8 days";
/// An alert needs the air beyond its threshold for that long…
const ALERT_AFTER: SignedDuration = SignedDuration::from_mins(30);
/// … without a gap longer than this between two settled measures.
const GAP: SignedDuration = SignedDuration::from_mins(3);
/// After an alert, the humidity comes back this far within the range before
/// that side may be said again (points).
const HYSTERESIS: f64 = 5.0;

/// What nabd-rs says of the room in its answer to `gestalt`
/// ([`nabclient::gestalt`]); no sensor when it did not answer: nothing to
/// keep nor to say (the Rabbit page, for its part, says that the sensor
/// does not answer).
pub fn climate_of(gestalt: &Result<Value>) -> Climate {
    match gestalt {
        Ok(answer) => Climate::of_gestalt(answer),
        Err(error) => {
            tracing::debug!(error = format!("{error:#}"), "room asked of nabd-rs");
            Climate::NoSensor
        }
    }
}

/// What nabd-rs says of the room now.
pub async fn ask(address: &str) -> Climate {
    climate_of(&nabclient::gestalt(address).await)
}

/// The board of the rabbit has a sensor (`hardware.climate` not null); an
/// error if nabd-rs does not answer.
pub async fn has_sensor(address: &str) -> Result<bool> {
    let gestalt = nabclient::gestalt(address).await?;
    Ok(Climate::of_gestalt(&gestalt) != Climate::NoSensor)
}

/// The settings of the room that nabz uses (table `nabd_climate`): the
/// correction, the alerts.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Settings {
    pub correction: Correction,
    pub alerts: bool,
    pub thresholds: Thresholds,
}

/// The settings; an error without the table (a database not migrated yet).
pub async fn settings(db: &Client) -> Result<Settings, tokio_postgres::Error> {
    let row = db
        .query_opt(
            "SELECT temperature_offset, humidity_offset, alerts, too_dry, too_humid \
             FROM nabd_climate WHERE id = 1",
            &[],
        )
        .await?;
    Ok(match row {
        Some(row) => Settings {
            correction: Correction::of_columns(row.try_get(0)?, row.try_get(1)?),
            alerts: row.try_get(2)?,
            thresholds: Thresholds {
                too_dry: row.try_get(3)?,
                too_humid: row.try_get(4)?,
            },
        },
        None => Settings::default(),
    })
}

/// How the rabbit says the room: its language and the unit of the weather,
/// as the weather of elsewhere reads them.
pub async fn speech(db: &Client) -> Speech {
    let rabbit = crate::weather_query::rabbit(db).await;
    Speech {
        french: rabbit.lang == Lang::French,
        fahrenheit: rabbit.fahrenheit,
    }
}

/// The folder of the prepared voices.
pub fn voices() -> PathBuf {
    crate::services::data_path(nabvoices::VOICES_DIR)
}

/// What the rabbit says of `board`, by `settings`: the temperature, then the
/// word of the air if its voice is ready in `folder`.
pub fn announcement(
    board: Board,
    settings: &Settings,
    speech: Speech,
    folder: &Path,
    expiration: &str,
) -> Value {
    nabclient::climate::announcement(
        board,
        settings.correction,
        settings.thresholds,
        speech,
        |text| nabvoices::ready(folder, text, Tone::Normal),
        expiration,
    )
}

/// Whether a measure goes into the history: settled, the clock set.
fn kept(reading: &Reading, clock_set: bool) -> bool {
    reading.settled && clock_set
}

/// The alerts as they stand: kept in memory.
#[derive(Debug, Default)]
struct Alerts {
    /// The last settled measure.
    last: Option<Timestamp>,
    /// The air dry, humid, since then (each measure since beyond).
    dry_since: Option<Timestamp>,
    humid_since: Option<Timestamp>,
    /// The side said, until the humidity comes back within the range.
    said_side: Option<Air>,
    /// The day of the last alert.
    said_on: Option<Date>,
}

impl Alerts {
    /// A settled measure of `humidity` at `at`, on `today`: the alert to say
    /// now, if the rabbit `can_say` it (marked said then). A clock that goes
    /// back (set again by the network) starts the count over, as a gap does:
    /// it does not hold the alerts back.
    fn step(
        &mut self,
        at: Timestamp,
        today: Date,
        humidity: f64,
        thresholds: Thresholds,
        can_say: bool,
    ) -> Option<Air> {
        if self
            .last
            .is_none_or(|last| at < last || at.duration_since(last) > GAP)
        {
            self.dry_since = None;
            self.humid_since = None;
        }
        self.last = Some(at);
        let too_dry = f64::from(thresholds.too_dry);
        let too_humid = f64::from(thresholds.too_humid);
        self.dry_since = (humidity < too_dry).then(|| self.dry_since.unwrap_or(at));
        self.humid_since = (humidity > too_humid).then(|| self.humid_since.unwrap_or(at));
        let back = match self.said_side {
            Some(Air::Dry) => humidity >= too_dry + HYSTERESIS,
            Some(Air::Humid) => humidity <= too_humid - HYSTERESIS,
            _ => true,
        };
        if back {
            self.said_side = None;
        }
        // Once a day of the calendar (the documented rule): an alert at
        // 23:50 and another at 00:10 are possible, on two days.
        if self.said_on == Some(today) {
            return None;
        }
        let lasted = |since: Option<Timestamp>| {
            since.is_some_and(|since| at.duration_since(since) >= ALERT_AFTER)
        };
        let due = [(Air::Dry, self.dry_since), (Air::Humid, self.humid_since)]
            .into_iter()
            .find(|&(air, since)| lasted(since) && self.said_side != Some(air))
            .map(|(air, _)| air)?;
        if !can_say {
            return None;
        }
        self.said_side = Some(due);
        self.said_on = Some(today);
        Some(due)
    }

    /// [`Alerts::step`] for `reading`, the board corrected by `settings`
    /// (the database, not the room of `gestalt`). Nothing, not even counted,
    /// until the `clock_set` by the network: its hours, the day and the
    /// sleep of the rabbit are not known.
    fn step_reading(
        &mut self,
        at: Timestamp,
        today: Date,
        reading: &Reading,
        settings: &Settings,
        clock_set: bool,
        can_say: bool,
    ) -> Option<Air> {
        if !clock_set {
            return None;
        }
        let room = nabclient::climate::room(reading.board, settings.correction);
        self.step(at, today, room.humidity, settings.thresholds, can_say)
    }
}

/// The temperature of the processor (°C), if it can be read.
fn soc_temperature() -> Option<f64> {
    let text = std::fs::read_to_string("/sys/class/thermal/thermal_zone0/temp").ok()?;
    text.trim().parse::<f64>().ok().map(|milli| milli / 1000.0)
}

/// Keeps `reading` in the history, at the minute, and forgets what is older
/// than [`KEPT`], and what is dated after now (a clock set too far ahead,
/// then back: its rows would take the place of the measures to come).
async fn store(db: &Client, reading: &Reading, soc: Option<f64>) -> Result<()> {
    // `real`: 6 significant digits, more than the chip measures.
    #[allow(clippy::cast_possible_truncation)]
    let real = |value: f64| value as f32;
    db.execute(
        "INSERT INTO nabd_climate_reading \
         (at, board_temperature, board_humidity, board_steady_temperature, soc_temperature) \
         VALUES (date_trunc('minute', now()), $1, $2, $3, $4) ON CONFLICT (at) DO NOTHING",
        &[
            &real(reading.board.temperature),
            &real(reading.board.humidity),
            &real(reading.board.steady_temperature),
            &soc.map(real),
        ],
    )
    .await?;
    db.execute(
        &format!(
            "DELETE FROM nabd_climate_reading WHERE at < now() - interval '{KEPT}' OR at > now()"
        ),
        &[],
    )
    .await?;
    Ok(())
}

/// The service: a minute of the room, and the action that asks for it.
pub async fn run(
    db: Arc<Client>,
    nabd: Arc<Nabd>,
    state: watch::Receiver<Option<String>>,
    happenings: Happenings,
) -> Result<()> {
    let mut events = nabd.events();
    let mut ticks = tokio::time::interval(PERIOD);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut watch = RoomWatch::default();
    loop {
        tokio::select! {
            _ = ticks.tick() => watch.minute(&db, &nabd, &state, &happenings).await,
            event = next_event(&mut events) => match event {
                Some(Event::Asr { intent, .. }) if intent == INTENT => {
                    crate::actions::say_climate(&db, &nabd).await;
                }
                Some(_) => {}
                None => bail!("nabd gone"),
            },
        }
    }
}

/// What the service keeps from a minute to the next.
#[derive(Debug, Default)]
struct RoomWatch {
    alerts: Alerts,
    /// The table could not be read: told once, until it can.
    unreadable_told: bool,
}

impl RoomWatch {
    /// The measure of the minute; an alert said is told (`happenings`) to
    /// the webhook of the automations and to the people alerted.
    async fn minute(
        &mut self,
        db: &Client,
        nabd: &Nabd,
        state: &watch::Receiver<Option<String>>,
        happenings: &Happenings,
    ) {
        let climate = ask(crate::nabd::ADDRESS).await;
        let Some(reading) = climate.reading().filter(|reading| reading.settled) else {
            return;
        };
        let settings = match settings(db).await {
            Ok(settings) => {
                self.unreadable_told = false;
                settings
            }
            Err(error) => {
                if !std::mem::replace(&mut self.unreadable_told, true) {
                    tracing::error!(%error, "room: nabd_climate unreadable, nothing kept");
                }
                return;
            }
        };
        let clock_set = crate::services::clock::synchronized_since_boot();
        if kept(reading, clock_set) {
            let soc = tokio::task::spawn_blocking(soc_temperature)
                .await
                .ok()
                .flatten();
            if let Err(error) = store(db, reading, soc).await {
                tracing::warn!(error = format!("{error:#}"), "room: measure not kept");
            }
        }
        let now = crate::services::local_now();
        let asleep = state.borrow().as_deref() == Some("asleep");
        let speech = speech(db).await;
        let folder = voices();
        let voices_ready = nabvoices::all_ready(
            &folder,
            &nabclient::climate::alerts(speech.french),
            Tone::Normal,
        );
        let can_say = settings.alerts && !asleep && voices_ready;
        let alert = self.alerts.step_reading(
            now.timestamp(),
            now.date(),
            reading,
            &settings,
            clock_set,
            can_say,
        );
        let Some(air) = alert else {
            return;
        };
        let Some(text) = air.alert(speech.french) else {
            return;
        };
        let Some(resource) = nabvoices::ready(&folder, text, Tone::Normal) else {
            return;
        };
        tracing::info!(?air, "room: alert said");
        let packet = nabclient::command(
            vec![resource],
            &crate::services::expires_in(SAID_WITHIN_MINUTES),
        );
        match nabd.send(&packet).await {
            Ok(()) => happenings.tell(Happening::RoomAlert(air)),
            Err(error) => tracing::warn!(error = format!("{error:#}"), "room: alert not sent"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn reading(settled: bool) -> Reading {
        Reading::new(Board::new(30.0, 35.0), Correction::default(), settled, 12)
    }

    #[test]
    fn warmup_not_stored() {
        assert!(!kept(&reading(false), true));
        assert!(kept(&reading(true), true));
    }

    #[test]
    fn no_row_before_clock_set() {
        assert!(!kept(&reading(true), false));
    }

    /// The measure of the minute kept, raw and steady; the rows older than 8
    /// days and those dated after now (a clock that went back) forgotten.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn store_postgres() -> Result<()> {
        let db = crate::testdb::scratch_database("nabz_test_climate").await?;
        db.batch_execute(
            "INSERT INTO nabd_climate_reading (at, board_temperature, board_humidity) VALUES \
             (now() - interval '9 days', 20, 50), (now() - interval '1 hour', 21, 51), \
             (now() + interval '1 hour', 22, 52)",
        )
        .await?;
        let mut heated = reading(true);
        heated.board.steady_temperature = 29.0;
        store(&db, &heated, Some(48.5)).await?;
        let rows = db
            .query(
                "SELECT board_temperature::float8, board_steady_temperature::float8 \
                 FROM nabd_climate_reading ORDER BY at",
                &[],
            )
            .await?;
        let kept = rows
            .iter()
            .map(|row| Ok((row.try_get(0)?, row.try_get(1)?)))
            .collect::<Result<Vec<(f64, Option<f64>)>, tokio_postgres::Error>>()?;
        assert_eq!(kept, [(21.0, None), (30.0, Some(29.0))]);
        Ok(())
    }

    /// An hour of music: the board 1.7 °C warmer, so 4 points drier on the
    /// room with the default thresholds near; its steady temperature, as
    /// nabd-rs says it, keeps the room as it was: no alert "too dry".
    #[test]
    fn music_says_no_alert() -> Result<()> {
        let start: Timestamp = START.parse()?;
        // 33 % in the room at 30.97 °C on the board: 3 points above the
        // threshold of 30 %.
        let settings = Settings::default();
        let steady = 30.97;
        let cool = nabclient::climate::room(Board::new(steady, 20.0), settings.correction);
        assert!(cool.humidity > 31.0 && cool.humidity < 35.0, "{cool:?}");
        let vapour =
            |temperature: f64| 6.112 * (17.62 * temperature / (243.12 + temperature)).exp();
        let mut alerts = Alerts::default();
        let mut said = Vec::new();
        for minute in 0..60 {
            let measured = steady + 1.7;
            let board = Board {
                steady_temperature: steady,
                ..Board::new(measured, 20.0 * vapour(steady) / vapour(measured))
            };
            let heated = Reading::new(board, settings.correction, true, 0);
            let at = start + SignedDuration::from_mins(minute);
            said.extend(alerts.step_reading(at, DAY, &heated, &settings, true, true));
            // Taken as measured, the room would have been too dry.
            let taken = nabclient::climate::room(
                Board::new(board.temperature, board.humidity),
                settings.correction,
            );
            assert!(taken.humidity < 30.0, "{taken:?}");
        }
        assert_eq!(said, []);
        Ok(())
    }

    const START: &str = "2026-12-26T08:00:00Z";
    const DAY: Date = jiff::civil::date(2026, 12, 26);

    /// Measures every minute from `from` (minutes after START) for `minutes`,
    /// at `humidity`: the alerts said.
    fn minutes(
        alerts: &mut Alerts,
        from: i64,
        minutes: i64,
        humidity: f64,
        day: Date,
        can_say: bool,
    ) -> Result<Vec<Air>> {
        let start: Timestamp = START.parse()?;
        let mut said = Vec::new();
        for minute in from..from + minutes {
            let at = start + SignedDuration::from_mins(minute);
            said.extend(alerts.step(at, day, humidity, Thresholds::default(), can_say));
        }
        Ok(said)
    }

    /// A shower is not enough: thirty minutes beyond the threshold.
    #[test]
    fn half_an_hour_beyond() -> Result<()> {
        let mut alerts = Alerts::default();
        assert_eq!(minutes(&mut alerts, 0, 30, 80.0, DAY, true)?, []);
        assert_eq!(minutes(&mut alerts, 30, 1, 80.0, DAY, true)?, [Air::Humid]);
        // A gap of more than 3 minutes (the rabbit unplugged) starts over.
        let mut alerts = Alerts::default();
        assert_eq!(minutes(&mut alerts, 0, 20, 20.0, DAY, true)?, []);
        assert_eq!(minutes(&mut alerts, 24, 20, 20.0, DAY, true)?, []);
        assert_eq!(minutes(&mut alerts, 44, 11, 20.0, DAY, true)?, [Air::Dry]);
        // One measure back within the range starts over too.
        let mut alerts = Alerts::default();
        assert_eq!(minutes(&mut alerts, 0, 29, 75.0, DAY, true)?, []);
        assert_eq!(minutes(&mut alerts, 29, 1, 65.0, DAY, true)?, []);
        assert_eq!(minutes(&mut alerts, 30, 29, 75.0, DAY, true)?, []);
        Ok(())
    }

    #[test]
    fn alert_skipped_asleep() -> Result<()> {
        let mut alerts = Alerts::default();
        // Asleep (or the alerts off, or the voice not ready): nothing.
        assert_eq!(minutes(&mut alerts, 0, 60, 20.0, DAY, false)?, []);
        // Awake, the air unchanged: said at once, once.
        assert_eq!(minutes(&mut alerts, 60, 5, 20.0, DAY, true)?, [Air::Dry]);
        Ok(())
    }

    /// The clock set again an hour back (by the network): the count starts
    /// over, the alert comes half an hour later, not an hour and a half.
    #[test]
    fn clock_back() -> Result<()> {
        let mut alerts = Alerts::default();
        assert_eq!(minutes(&mut alerts, 0, 20, 80.0, DAY, true)?, []);
        assert_eq!(minutes(&mut alerts, -60, 30, 80.0, DAY, true)?, []);
        assert_eq!(minutes(&mut alerts, -30, 1, 80.0, DAY, true)?, [Air::Humid]);
        Ok(())
    }

    /// The clock not set by the network yet: nothing said, nothing counted;
    /// once set, half an hour beyond the threshold as usual.
    #[test]
    fn no_alert_before_clock_set() -> Result<()> {
        let start: Timestamp = START.parse()?;
        let humid = Settings {
            correction: Correction {
                temperature_offset: 0.0,
                humidity_offset: 50.0,
            },
            ..Settings::default()
        };
        let mut alerts = Alerts::default();
        let said = |alerts: &mut Alerts, from: i64, count: i64, clock_set: bool| -> Vec<Air> {
            (from..from + count)
                .filter_map(|minute| {
                    let at = start + SignedDuration::from_mins(minute);
                    alerts.step_reading(at, DAY, &reading(true), &humid, clock_set, true)
                })
                .collect()
        };
        assert_eq!(said(&mut alerts, 0, 60, false), []);
        assert_eq!(said(&mut alerts, 60, 30, true), []);
        assert_eq!(said(&mut alerts, 90, 1, true), [Air::Humid]);
        Ok(())
    }

    #[test]
    fn alert_hysteresis() -> Result<()> {
        let next = DAY.tomorrow()?;
        let after = next.tomorrow()?;
        let mut alerts = Alerts::default();
        assert_eq!(minutes(&mut alerts, 0, 31, 75.0, DAY, true)?, [Air::Humid]);
        // Around the threshold, the same day then the next: nothing.
        assert_eq!(minutes(&mut alerts, 31, 60, 71.0, DAY, true)?, []);
        assert_eq!(minutes(&mut alerts, 91, 5, 66.0, DAY, true)?, []);
        assert_eq!(minutes(&mut alerts, 96, 60, 75.0, next, true)?, []);
        // Too dry the same day: never more than one alert a day.
        let mut alerts = Alerts::default();
        assert_eq!(minutes(&mut alerts, 0, 31, 75.0, DAY, true)?, [Air::Humid]);
        assert_eq!(minutes(&mut alerts, 31, 40, 20.0, DAY, true)?, []);
        // Back 5 points within the range: said again, another day.
        let mut alerts = Alerts::default();
        assert_eq!(minutes(&mut alerts, 0, 31, 75.0, DAY, true)?, [Air::Humid]);
        assert_eq!(minutes(&mut alerts, 31, 2, 65.0, DAY, true)?, []);
        assert_eq!(minutes(&mut alerts, 33, 40, 75.0, DAY, true)?, []);
        assert_eq!(
            minutes(&mut alerts, 73, 31, 75.0, after, true)?,
            [Air::Humid]
        );
        Ok(())
    }

    /// nabd-rs not told yet of a new correction (its `gestalt` corrects by
    /// −15 °C, the database by the default): the alert and the
    /// announcement follow the database.
    #[test]
    fn the_database_corrects() -> Result<()> {
        let mut told = reading(true);
        told.correction = Correction {
            temperature_offset: -15.0,
            humidity_offset: 0.0,
        };
        told = Reading::new(told.board, told.correction, true, 12);
        // 30 °C and 35 % on the board: 15 °C and 87 % for gestalt.
        assert!(told.room.humidity > 80.0, "{told:?}");
        let start: Timestamp = START.parse()?;
        let mut alerts = Alerts::default();
        let database = Settings::default();
        for minute in 0..40 {
            let at = start + SignedDuration::from_mins(minute);
            assert_eq!(
                alerts.step_reading(at, DAY, &told, &database, true, true),
                None
            );
        }
        // The database corrected by −15 °C, gestalt by the default.
        let humid = Settings {
            correction: told.correction,
            ..Settings::default()
        };
        let mut alerts = Alerts::default();
        let said: Vec<Air> = (0..31)
            .filter_map(|minute| {
                let at = start + SignedDuration::from_mins(minute);
                alerts.step_reading(at, DAY, &reading(true), &humid, true, true)
            })
            .collect();
        assert_eq!(said, [Air::Humid]);
        let folder = tempfile::tempdir()?;
        let speech = Speech {
            french: true,
            fahrenheit: false,
        };
        let packet = announcement(told.board, &database, speech, folder.path(), "x");
        assert_eq!(packet["sequence"][0]["audio"][0], "nabweatherd/temp/22.mp3");
        Ok(())
    }

    #[test]
    fn say_climate_without_voice() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let speech = Speech {
            french: true,
            fahrenheit: false,
        };
        let reading = reading(true);
        let packet = announcement(
            reading.board,
            &Settings::default(),
            speech,
            folder.path(),
            "x",
        );
        // The temperature alone: 30 − 7.7 = 22.3, said 22.
        assert_eq!(
            packet["sequence"][0]["audio"],
            json!(["nabweatherd/temp/22.mp3", "nabweatherd/degree.mp3"])
        );
        // The voice of the word ready: said after it. 35 % on the board is
        // 54 % in the room: a pleasant air.
        let word = Air::Pleasant.phrase(true);
        std::fs::write(nabvoices::path(folder.path(), word, Tone::Normal), b"ID3")?;
        let packet = announcement(
            reading.board,
            &Settings::default(),
            speech,
            folder.path(),
            "x",
        );
        assert_eq!(
            packet["sequence"][0]["audio"][2],
            json!(nabvoices::resource(word, Tone::Normal))
        );
        assert_eq!(packet["expiration"], "x");
        Ok(())
    }

    #[test]
    fn fahrenheit_follows_weather() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let speech = Speech {
            french: false,
            fahrenheit: true,
        };
        let packet = announcement(
            reading(true).board,
            &Settings::default(),
            speech,
            folder.path(),
            "x",
        );
        // 22.3 °C is 72.1 °F.
        assert_eq!(
            packet["sequence"][0]["audio"],
            json!(["nabweatherd/temp/72.mp3", "nabweatherd/degree_f.mp3"])
        );
        Ok(())
    }
}
