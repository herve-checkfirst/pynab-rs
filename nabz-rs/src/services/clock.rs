//! Clock: sleep and wake-up times, hourly chime (replaces the Python daemon
//! nabclockd).
//!
//! Settings come from the card (table nabclockd_config), possibly one set
//! per day of the week. Until 3 am, the settings of the previous day apply,
//! so that a bedtime can be set after midnight. A tag, the voice ("go to
//! sleep") or the head button override the schedule until it agrees.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use jiff::civil::Weekday;
use serde_json::json;
use tokio::sync::watch;
use tokio_postgres::Client;

use crate::choreographies::{Library, Usage};
use crate::nabd::{self, Event, Nabd};

const DAYS: [&str; 7] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];

/// Settings of the card.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Settings {
    /// (wakeup hour, wakeup minute, sleep hour, sleep minute) every day…
    pub every_day: [Option<i32>; 4],
    /// …or per day, Monday first.
    pub per_day: [[Option<i32>; 4]; 7],
    pub settings_per_day: bool,
    pub chime_hour: bool,
    pub play_sounds: bool,
    /// Sleep (true) or wake up (false) until the schedule agrees.
    pub sleep_override: Option<bool>,
}

/// What to do now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    ClearOverride,
    Sleep,
    WakeUp,
    Chime(i8),
    ResetLastChime,
}

/// Decision at each minute (pure). `day` is the day whose settings apply
/// (the previous one until 3 am); `asleep` the state of the rabbit as last
/// reported (None: unknown, or just asked to change).
pub fn decide(
    settings: &Settings,
    (hour, minute): (i8, i8),
    day: Weekday,
    asleep: Option<bool>,
    last_chime: Option<i8>,
) -> Vec<Action> {
    let mut actions = Vec::new();
    let mut should_sleep = scheduled(settings, (hour, minute), day);
    if let Some(forced) = settings.sleep_override {
        if should_sleep == Some(forced) {
            actions.push(Action::ClearOverride);
        } else {
            should_sleep = Some(forced);
        }
    }
    if let (Some(should), Some(is)) = (should_sleep, asleep)
        && should != is
    {
        actions.push(if should {
            Action::Sleep
        } else {
            Action::WakeUp
        });
    }
    if should_sleep != Some(true) && minute == 0 && settings.chime_hour && last_chime != Some(hour)
    {
        actions.push(Action::Chime(hour));
    }
    if minute > 5 {
        // Account for time drifts.
        actions.push(Action::ResetLastChime);
    }
    actions
}

/// What the schedule of `day` says at (`hour`, `minute`), without the
/// override: sleep (true), awake (false), or nothing (no schedule set).
pub fn scheduled(settings: &Settings, (hour, minute): (i8, i8), day: Weekday) -> Option<bool> {
    let times = if settings.settings_per_day {
        settings.per_day[usize::from(day.to_monday_zero_offset().unsigned_abs())]
    } else {
        settings.every_day
    };
    let now = (i32::from(hour), i32::from(minute));
    match times {
        [Some(wake_h), Some(wake_m), Some(sleep_h), Some(sleep_m)] => {
            let (wake, sleep) = ((wake_h, wake_m), (sleep_h, sleep_m));
            Some(if wake < sleep {
                now < wake || now >= sleep
            } else {
                now < wake && now >= sleep
            })
        }
        _ => None,
    }
}

/// What the schedule says now, and the override (the welcome by phone
/// sleeps and wakes through it).
pub(crate) async fn schedule_now(db: &Client) -> Result<(Option<bool>, Option<bool>)> {
    let settings = read_settings(db).await?;
    let now = super::local_now();
    Ok((
        scheduled(&settings, (now.hour(), now.minute()), settings_day(&now)),
        settings.sleep_override,
    ))
}

/// Day whose settings apply: until 3 am (wall clock), the previous one.
pub fn settings_day(now: &jiff::Zoned) -> Weekday {
    if now.hour() < 3 {
        now.weekday().wrapping_sub(1)
    } else {
        now.weekday()
    }
}

async fn read_settings(db: &Client) -> Result<Settings> {
    let mut columns = vec![
        "wakeup_hour".to_owned(),
        "wakeup_min".to_owned(),
        "sleep_hour".to_owned(),
        "sleep_min".to_owned(),
    ];
    for day in DAYS {
        for prefix in ["wakeup_hour", "wakeup_min", "sleep_hour", "sleep_min"] {
            columns.push(format!("{prefix}_{day}"));
        }
    }
    let query = format!(
        "SELECT {}, settings_per_day, chime_hour, play_wakeup_sleep_sounds, sleep_wakeup_override \
         FROM nabclockd_config WHERE id = 1",
        columns.join(", ")
    );
    let Some(row) = db.query_opt(&query, &[]).await? else {
        return Ok(Settings::default());
    };
    let mut settings = Settings {
        settings_per_day: row.try_get(32)?,
        chime_hour: row.try_get(33)?,
        play_sounds: row.try_get(34)?,
        sleep_override: row.try_get(35)?,
        ..Settings::default()
    };
    for index in 0..4 {
        settings.every_day[index] = row.try_get(index)?;
    }
    for (day, times) in settings.per_day.iter_mut().enumerate() {
        for (index, time) in times.iter_mut().enumerate() {
            *time = row.try_get(4 + day * 4 + index)?;
        }
    }
    Ok(settings)
}

pub(crate) async fn set_override(db: &Client, value: Option<bool>) -> Result<()> {
    db.execute(
        "UPDATE nabclockd_config SET sleep_wakeup_override = $1 WHERE id = 1",
        &[&value],
    )
    .await?;
    Ok(())
}

/// The clock was synchronized (NTP) since boot: until then, no chime nor sleep.
pub(crate) fn synchronized_since_boot() -> bool {
    let boot = std::fs::read_to_string("/proc/stat").ok().and_then(|stat| {
        stat.lines()
            .find_map(|line| line.strip_prefix("btime "))
            .and_then(|seconds| seconds.trim().parse::<u64>().ok())
    });
    let synchronized = std::fs::metadata("/run/systemd/timesync/synchronized")
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok());
    matches!((boot, synchronized), (Some(boot), Some(synchronized)) if synchronized.as_secs() > boot)
}

async fn chime(nabd: &Nabd, hour: i8) -> Result<()> {
    let mut packet = json!({
        "type": "message",
        "signature": {"audio": ["nabclockd/signature.mp3"]},
        "body": [{"audio": [format!("nabclockd/{hour}/*.mp3")]}],
        "expiration": super::expires_in(3),
    });
    Library::default().apply(Usage::Chime, &mut packet).await;
    nabd.send(&packet).await
}

/// Sound before going to sleep or waking up (sleep/*.mp3, wakeup/*.mp3:
/// the folder is the key of the usage), with the choreography chosen in the
/// page Choreographies, if any.
async fn transition_sound(nabd: &Nabd, usage: Usage) -> Result<()> {
    let folder = usage.key();
    let mut packet = json!({
        "type": "message",
        "body": [{"audio": [format!("{folder}/*.mp3")], "choreography": null}],
        "request_id": format!("{folder}_sound"),
    });
    Library::default().apply(usage, &mut packet).await;
    nabd.send(&packet).await
}

/// Every minute: sleep, wake up and chime according to the card, and
/// follow the tags and the button; runs until nabd goes away.
pub async fn run(
    db: Arc<Client>,
    nabd: Arc<Nabd>,
    state: watch::Receiver<Option<String>>,
    mut reload: watch::Receiver<()>,
) -> Result<()> {
    let mut events = nabd.events();
    let mut asleep = state
        .borrow()
        .as_deref()
        .filter(|s| *s != "playing")
        .map(|s| s == "asleep");
    let mut last_chime: Option<i8> = None;
    let mut synchronized = false;
    let mut warned = false;
    // The idle state that follows a sleep/wakeup sound must not count as
    // "the rabbit just went idle".
    let mut ignore_next_idle = false;
    let mut last_idle: Option<SystemTime> = None;
    loop {
        let settings = read_settings(&db).await?;
        let now = super::local_now();
        synchronized = synchronized || synchronized_since_boot();
        if synchronized {
            let actions = decide(
                &settings,
                (now.hour(), now.minute()),
                settings_day(&now),
                asleep,
                last_chime,
            );
            for action in actions {
                match action {
                    Action::ClearOverride => set_override(&db, None).await?,
                    Action::Sleep => {
                        let idle_for = last_idle.and_then(|idle| idle.elapsed().ok());
                        // Not right after boot (idle for less than a second).
                        if settings.play_sounds
                            && idle_for.is_some_and(|idle| idle > Duration::from_secs(1))
                        {
                            ignore_next_idle = true;
                            transition_sound(&nabd, Usage::Sleep).await?;
                        }
                        nabd.send(&json!({"type": "sleep"})).await?;
                        asleep = None;
                    }
                    Action::WakeUp => {
                        if settings.play_sounds {
                            ignore_next_idle = true;
                            transition_sound(&nabd, Usage::Wakeup).await?;
                        }
                        nabd.send(&json!({"type": "wakeup"})).await?;
                        asleep = None;
                    }
                    Action::Chime(hour) => {
                        chime(&nabd, hour).await?;
                        last_chime = Some(hour);
                    }
                    Action::ResetLastChime => last_chime = None,
                }
            }
        } else if !warned {
            tracing::warn!("clock not synchronized: no chime nor sleep for now");
            warned = true;
        }
        let wait = Duration::from_secs(u64::try_from(60 - now.second()).unwrap_or(60));
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            changed = reload.changed() => changed?,
            event = nabd::next_event(&mut events) => match event {
                None => return Ok(()),
                Some(Event::State(state)) if state != "playing" => {
                    if settings.play_sounds && state == "idle" {
                        if ignore_next_idle {
                            ignore_next_idle = false;
                            continue;
                        }
                        last_idle = Some(SystemTime::now());
                    }
                    asleep = Some(state == "asleep");
                }
                Some(Event::Rfid { app, data, .. }) if app == "nabclockd" => {
                    // Data of a Clock tag: 0 = sleep, 1 = wake up.
                    let wakeup = data.is_some_and(|data| data.as_bytes().first() == Some(&1));
                    set_override(&db, Some(!wakeup)).await?;
                }
                Some(Event::Asr { intent, .. }) if intent == "nabclockd/sleep" => {
                    set_override(&db, Some(true)).await?;
                }
                Some(Event::Asr { intent, .. }) if intent == "nabclockd/clock" => {
                    let now = super::local_now();
                    let hour = if now.minute() < 55 { now.hour() } else { (now.hour() + 1) % 24 };
                    chime(&nabd, hour).await?;
                }
                Some(Event::Button(button)) if button == "click" => set_override(&db, Some(false)).await?,
                Some(_) => {}
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(wake: (i32, i32), sleep: (i32, i32)) -> Settings {
        Settings {
            every_day: [Some(wake.0), Some(wake.1), Some(sleep.0), Some(sleep.1)],
            chime_hour: true,
            ..Settings::default()
        }
    }

    #[test]
    fn sleeps_and_wakes_at_the_set_times() {
        let s = settings((7, 30), (22, 0));
        let monday = Weekday::Monday;
        assert_eq!(
            decide(&s, (22, 0), monday, Some(false), None),
            vec![Action::Sleep]
        );
        assert_eq!(
            decide(&s, (7, 30), monday, Some(true), None),
            vec![Action::WakeUp, Action::ResetLastChime]
        );
        assert!(
            decide(&s, (12, 10), monday, Some(false), None)
                .iter()
                .all(|a| *a == Action::ResetLastChime)
        );
    }

    #[test]
    fn bedtime_after_midnight() {
        // Wake at 8:00, sleep at 1:00: asleep from 1:00 to 8:00.
        let s = settings((8, 0), (1, 0));
        assert_eq!(
            decide(&s, (2, 0), Weekday::Monday, Some(false), None),
            vec![Action::Sleep]
        );
        assert_eq!(
            decide(&s, (23, 59), Weekday::Monday, Some(false), None).len(),
            1
        );
    }

    #[test]
    fn chime_once_per_hour_when_awake() {
        let s = settings((7, 0), (22, 0));
        assert_eq!(
            decide(&s, (9, 0), Weekday::Monday, Some(false), None),
            vec![Action::Chime(9)]
        );
        assert_eq!(
            decide(&s, (9, 0), Weekday::Monday, Some(false), Some(9)),
            vec![]
        );
        // Asleep: no chime.
        assert_eq!(
            decide(&s, (23, 0), Weekday::Monday, Some(true), None),
            vec![]
        );
    }

    #[test]
    fn override_until_the_schedule_agrees() {
        let mut s = settings((7, 0), (22, 0));
        s.sleep_override = Some(true); // "go to sleep" at 15:00
        assert_eq!(
            decide(&s, (15, 10), Weekday::Monday, Some(false), None),
            vec![Action::Sleep, Action::ResetLastChime]
        );
        // At 22:00 the schedule agrees: the override is cleared.
        assert_eq!(
            decide(&s, (22, 0), Weekday::Monday, Some(true), None),
            vec![Action::ClearOverride]
        );
    }

    #[test]
    fn settings_per_day() {
        let mut s = settings((7, 0), (22, 0));
        s.settings_per_day = true;
        s.per_day[5] = [Some(9), Some(0), Some(23), Some(0)]; // Saturday
        assert_eq!(
            decide(&s, (8, 0), Weekday::Saturday, Some(false), None),
            vec![Action::Sleep]
        );
        // Friday has no settings: no sleep, only the chime.
        assert_eq!(
            decide(&s, (8, 0), Weekday::Friday, Some(false), None),
            vec![Action::Chime(8)]
        );
    }

    #[test]
    fn previous_day_until_3_am() {
        let zone = jiff::tz::TimeZone::get("Europe/Paris").unwrap_or(jiff::tz::TimeZone::UTC);
        let at = |text: &str| {
            text.parse::<jiff::civil::DateTime>()
                .ok()
                .and_then(|dt| dt.to_zoned(zone.clone()).ok())
        };
        // Saturday 28 November 2026.
        assert_eq!(
            at("2026-11-28T02:59").map(|now| settings_day(&now)),
            Some(Weekday::Friday)
        );
        assert_eq!(
            at("2026-11-28T03:00").map(|now| settings_day(&now)),
            Some(Weekday::Saturday)
        );
    }

    #[test]
    fn jour_des_reglages_aux_changements_d_heure() {
        let at = |text: &str| text.parse::<jiff::Zoned>().ok();
        // Spring: at 03:30 (clocks jumped from 02:00 to 03:00), Sunday.
        assert_eq!(
            at("2026-03-29T03:30+02:00[Europe/Paris]").map(|now| settings_day(&now)),
            Some(Weekday::Sunday)
        );
        // Autumn: the second 02:30 (after 03:00 became 02:00) is still
        // before 3 am: Saturday.
        assert_eq!(
            at("2026-10-25T02:30+01:00[Europe/Paris]").map(|now| settings_day(&now)),
            Some(Weekday::Saturday)
        );
        assert_eq!(
            at("2026-10-25T03:00+01:00[Europe/Paris]").map(|now| settings_day(&now)),
            Some(Weekday::Sunday)
        );
    }

    #[test]
    fn nothing_without_settings() {
        let s = Settings {
            chime_hour: true,
            ..Settings::default()
        };
        assert_eq!(
            decide(&s, (9, 0), Weekday::Monday, Some(false), None),
            vec![Action::Chime(9)]
        );
    }
}
