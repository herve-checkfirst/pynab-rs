//! Clock: sleep and wake-up times, hourly chime (replaces the Python daemon
//! nabclockd).
//!
//! Settings come from the card (table nabclockd_config), possibly one set
//! per day of the week. Until 3 am, the settings of the previous day apply,
//! so that a bedtime can be set after midnight. A tag, the voice ("go to
//! sleep") or the head button override the schedule until it agrees.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use jiff::Timestamp;
use jiff::civil::Weekday;
use nabweb_settings::sleep::{self, SleepSchedule, SleepTimes};
use serde_json::json;
use tokio::sync::watch;
use tokio::time::Instant;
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
    /// The hour alone, without a short remark (`nabclockd_chime`).
    pub simple_chime: bool,
    pub play_sounds: bool,
    /// Sleep (true) or wake up (false) until the schedule agrees.
    pub sleep_override: Option<bool>,
}

impl Settings {
    /// The times of the card, for the rule of the sleep.
    fn sleep_schedule(&self) -> SleepSchedule {
        SleepSchedule {
            per_day: self.settings_per_day,
            every_day: SleepTimes::of_columns(self.every_day),
            days: self.per_day.map(SleepTimes::of_columns),
        }
    }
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

/// A state reported by nabd (`asleep_now`, any state but "playing"), after
/// `last_reported` (None: none yet), the clock having asked for `requested`
/// with its last sleep or wakeup packet (None: nothing pending). Returns the
/// override to save, and what is still requested.
///
/// nabd only falls asleep or wakes up when a client asks it to. A change
/// the clock did not ask for came from someone else (Telegram, MQTT,
/// nabzctl, an application…): it is kept as a sleep or wakeup tag is, until
/// the schedule agrees, instead of being reverted at the next minute (pynab,
/// commit 19a9c78b). Each change between asleep and awake ends the request.
/// How long the clock's own sleep or wakeup request is remembered: nabd
/// follows it within seconds (after the sound, if any). A request never
/// followed (nabd busy, restarted) must not hide, later, a change asked by
/// another client.
const REQUEST_KEPT: Duration = Duration::from_secs(5 * 60);

/// The clock's request (asleep or not, and when it was sent) still pending
/// at `now`: forgotten after [`REQUEST_KEPT`].
fn pending_request(requested: Option<(bool, Instant)>, now: Instant) -> Option<bool> {
    requested
        .filter(|(_, sent)| now.saturating_duration_since(*sent) < REQUEST_KEPT)
        .map(|(asleep, _)| asleep)
}

pub fn follow_external_change(
    last_reported: Option<bool>,
    asleep_now: bool,
    requested: Option<bool>,
) -> (Option<bool>, Option<bool>) {
    match last_reported {
        Some(before) if before != asleep_now => {
            let external = requested != Some(asleep_now);
            (external.then_some(asleep_now), None)
        }
        _ => (None, requested),
    }
}

/// What the schedule of `day` says at (`hour`, `minute`), without the
/// override: sleep (true), awake (false), or nothing (no schedule set). The
/// rule is shared with nabweb-rs (`nabweb_settings::sleep`).
pub fn scheduled(settings: &Settings, time: (i8, i8), day: Weekday) -> Option<bool> {
    settings.sleep_schedule().asleep(day, time)
}

/// What the schedule says now, and the override (Welcome home
/// sleeps and wakes through it).
pub(crate) async fn schedule_now(db: &Client) -> Result<(Option<bool>, Option<bool>)> {
    let settings = read_settings(db).await?;
    let now = super::local_now();
    Ok((
        scheduled(&settings, (now.hour(), now.minute()), settings_day(&now)),
        settings.sleep_override,
    ))
}

/// Whether the rabbit should sleep now: the override, else the schedule
/// (the rule of [`decide`]). A book read in the interactive mode closes
/// then: nabd keeps the sleep of the clock waiting until that mode ends.
pub(crate) async fn bedtime(db: &Client) -> Result<bool> {
    let (scheduled, override_) = schedule_now(db).await?;
    Ok(override_.or(scheduled) == Some(true))
}

/// The times of sleep of the Clock card (the exquisite corpses draw their
/// moments while the rabbit is awake).
pub(crate) async fn sleep_schedule(db: &Client) -> Result<SleepSchedule> {
    Ok(read_settings(db).await?.sleep_schedule())
}

/// Day whose settings apply: until 3 am (wall clock), the previous one.
pub fn settings_day(now: &jiff::Zoned) -> Weekday {
    sleep::settings_day(now.datetime())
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
        simple_chime: simple_chime(db).await,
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

/// The hour alone (`nabclockd_chime`, nabweb-rs's migration 0023), or a
/// short remark with it: the remark too without the table (a database not
/// migrated yet) or its row.
async fn simple_chime(db: &Client) -> bool {
    let row = db
        .query_opt("SELECT simple FROM nabclockd_chime WHERE id = 1", &[])
        .await;
    match row.and_then(|row| row.map(|row| row.try_get(0)).transpose()) {
        Ok(simple) => simple.unwrap_or(false),
        Err(error) => {
            tracing::warn!(%error, "nabclockd_chime");
            false
        }
    }
}

pub(crate) async fn set_override(db: &Client, value: Option<bool>) -> Result<()> {
    db.execute(
        "UPDATE nabclockd_config SET sleep_wakeup_override = $1 WHERE id = 1",
        &[&value],
    )
    .await?;
    Ok(())
}

/// Set once the clock is synchronized ([`watch_synchronization`]), never
/// cleared.
static SYNCHRONIZED: AtomicBool = AtomicBool::new(false);

/// The clock was synchronized (NTP) since boot: until then, no chime or
/// sleep. Cheap (an atomic): every service may ask as often as it likes.
pub(crate) fn synchronized_since_boot() -> bool {
    SYNCHRONIZED.load(Ordering::Relaxed)
}

/// Looks every [`SYNCHRONIZED_POLL`] whether the clock is synchronized,
/// away from the services' thread, until the first yes, which is kept
/// (without systemd-timesyncd, the kernel says "unsynchronized" again some
/// hours after the last adjustment: the clock stays right meanwhile). Two
/// signs: the file systemd-timesyncd touches when it sets the clock, newer
/// than the boot; or, without it (DietPi stops timesyncd once the clock is
/// set, and the file goes with it), the kernel's own flag, as `timedatectl`
/// reads it (NTPSynchronized: adjtimex, STA_UNSYNC cleared).
pub async fn watch_synchronization() {
    loop {
        let synchronized =
            tokio::task::spawn_blocking(|| timesyncd_since_boot() || kernel_synchronized()).await;
        if synchronized.unwrap_or(false) {
            break;
        }
        tokio::time::sleep(SYNCHRONIZED_POLL).await;
    }
    SYNCHRONIZED.store(true, Ordering::Relaxed);
    tracing::info!("clock synchronized");
}

fn timesyncd_since_boot() -> bool {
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

/// The clock is looked at this often until it is synchronized.
const SYNCHRONIZED_POLL: Duration = Duration::from_secs(5);

/// Waits until `synchronized` (a service whose dates must be right: the
/// warren signs and checks the dates of its Nostr events); Ok(false): the
/// settings changed meanwhile (`reload`: to read again).
pub(crate) async fn wait_synchronized(
    reload: &mut watch::Receiver<()>,
    synchronized: impl Fn() -> bool,
) -> Result<bool> {
    while !synchronized() {
        tokio::select! {
            () = tokio::time::sleep(SYNCHRONIZED_POLL) => {}
            changed = reload.changed() => {
                changed?;
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// The longest sleep of [`sleep_until_wall`] before it reads the wall clock
/// again.
const WALL_SLICE: Duration = Duration::from_secs(60);

/// Sleeps until the wall clock (`now`: [`Timestamp::now`], but in the
/// tests) reads `until`, by slices of at most [`WALL_SLICE`], reading it
/// again after each. A sleep of tokio alone follows the monotonic clock,
/// which a jump of the wall clock (NTP, or by hand) leaves behind: here
/// the wait ends never early, and at most a slice late.
pub(crate) async fn sleep_until_wall(until: Timestamp, now: impl Fn() -> Timestamp) {
    loop {
        let left = super::time_until(until, now());
        if left.is_zero() {
            return;
        }
        tokio::time::sleep(left.min(WALL_SLICE)).await;
    }
}

/// `timedatectl show -p NTPSynchronized --value`: "yes" or "no".
fn kernel_synchronized() -> bool {
    std::process::Command::new("timedatectl")
        .args(["show", "--property=NTPSynchronized", "--value"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .is_ok_and(|output| output.status.success() && says_yes(&output.stdout))
}

fn says_yes(output: &[u8]) -> bool {
    output.trim_ascii() == b"yes"
}

async fn chime(nabd: &Nabd, hour: i8, simple: bool) -> Result<()> {
    let mut packet = nabclient::chime::announcement(hour, simple, &super::expires_in(3));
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
    bedtime: Arc<crate::speaker::Bedtime>,
    mut reload: watch::Receiver<()>,
) -> Result<()> {
    let mut events = nabd.events();
    let mut asleep = state
        .borrow()
        .as_deref()
        .filter(|s| *s != "playing")
        .map(|s| s == "asleep");
    // The last state nabd reported (asleep or not), and the one the clock
    // asked for (follow_external_change).
    let mut last_reported = asleep;
    let mut requested: Option<(bool, Instant)> = None;
    let mut last_chime: Option<i8> = None;
    let mut warned = false;
    // The idle state that follows a sleep/wakeup sound must not count as
    // "the rabbit just went idle".
    let mut ignore_next_idle = false;
    let mut last_idle: Option<SystemTime> = None;
    // The music of a phone at night just ended (the Bluetooth speaker): a
    // sleep decided now is silent, as the rabbit was before the music.
    let mut after_night = false;
    loop {
        let settings = read_settings(&db).await?;
        let now = super::local_now();
        if synchronized_since_boot() {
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
                    // Awake for a phone at night (the Bluetooth speaker): the
                    // clock decides again when the music ends (night_over).
                    Action::Sleep if bedtime.night() => {}
                    Action::Sleep => {
                        // The music of a phone stops (the Bluetooth speaker).
                        bedtime.ring();
                        let idle_for = last_idle.and_then(|idle| idle.elapsed().ok());
                        // Not right after boot (idle for less than a second).
                        if settings.play_sounds
                            && !after_night
                            && idle_for.is_some_and(|idle| idle > Duration::from_secs(1))
                        {
                            ignore_next_idle = true;
                            transition_sound(&nabd, Usage::Sleep).await?;
                        }
                        nabd.send(&json!({"type": "sleep"})).await?;
                        asleep = None;
                        requested = Some((true, Instant::now()));
                    }
                    Action::WakeUp => {
                        if settings.play_sounds {
                            ignore_next_idle = true;
                            transition_sound(&nabd, Usage::Wakeup).await?;
                        }
                        nabd.send(&json!({"type": "wakeup"})).await?;
                        asleep = None;
                        requested = Some((false, Instant::now()));
                    }
                    Action::Chime(hour) => {
                        chime(&nabd, hour, settings.simple_chime).await?;
                        last_chime = Some(hour);
                    }
                    Action::ResetLastChime => last_chime = None,
                }
            }
        } else if !warned {
            tracing::warn!("clock not synchronized: no chime or sleep for now");
            warned = true;
        }
        after_night = false;
        let wait = Duration::from_secs(u64::try_from(60 - now.second()).unwrap_or(60));
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            changed = reload.changed() => changed?,
            () = bedtime.night_over() => after_night = true,
            event = nabd::next_event(&mut events) => match event {
                None => return Ok(()),
                Some(Event::State(state)) if state != "playing" => {
                    let asleep_now = state == "asleep";
                    // Woken for a phone at night: asked by nabz, not by
                    // someone else.
                    let requested_now = if bedtime.night() {
                        Some(asleep_now)
                    } else {
                        pending_request(requested, Instant::now())
                    };
                    let (external, still_requested) =
                        follow_external_change(last_reported, asleep_now, requested_now);
                    if let Some(value) = external {
                        tracing::info!(asleep = value, "sleep or wakeup asked by another client: kept");
                        set_override(&db, Some(value)).await?;
                    }
                    requested = requested.filter(|_| still_requested.is_some());
                    last_reported = Some(asleep_now);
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
                    let hour = nabclient::chime::announced_hour(now.hour(), now.minute());
                    chime(&nabd, hour, settings.simple_chime).await?;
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

    /// Without the network time, the service waits (paused time: the
    /// minutes pass in an instant); a change of the settings stops the wait.
    #[tokio::test(start_paused = true)]
    async fn unsynchronized_clock_delays_the_service() -> Result<()> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let (changed, mut reload) = watch::channel(());
        let looks = AtomicUsize::new(0);
        let start = tokio::time::Instant::now();
        let ready =
            wait_synchronized(&mut reload, || looks.fetch_add(1, Ordering::Relaxed) >= 3).await?;
        assert!(ready);
        assert_eq!(start.elapsed(), SYNCHRONIZED_POLL * 3);
        let never = wait_synchronized(&mut reload, || false);
        changed.send(())?;
        assert!(!never.await?);
        Ok(())
    }

    /// A wall clock for the tests: it follows the time of tokio (paused),
    /// moved by `jump`.
    struct FakeWall {
        start: Instant,
        base: Timestamp,
        jumped: std::cell::Cell<jiff::SignedDuration>,
    }

    impl FakeWall {
        fn new() -> FakeWall {
            FakeWall {
                start: Instant::now(),
                base: Timestamp::constant(1_800_000_000, 0),
                jumped: std::cell::Cell::new(jiff::SignedDuration::ZERO),
            }
        }

        fn now(&self) -> Timestamp {
            let elapsed = jiff::SignedDuration::try_from(self.start.elapsed()).unwrap_or_default();
            self.base + elapsed + self.jumped.get()
        }

        /// Moves the wall clock by `minutes` after `after` (time of tokio).
        async fn jump_after(&self, after: Duration, minutes: i64) {
            tokio::time::sleep(after).await;
            self.jumped
                .set(self.jumped.get() + jiff::SignedDuration::from_mins(minutes));
            std::future::pending::<()>().await;
        }
    }

    /// How long (time of tokio) `sleep_until_wall` waits for `minutes`
    /// ahead on `wall`, the clock moved by `jump` (minutes) after `after`.
    async fn waited(wall: &FakeWall, minutes: i64, after: Duration, jump: i64) -> Duration {
        let until = wall.now() + jiff::SignedDuration::from_mins(minutes);
        tokio::select! {
            () = sleep_until_wall(until, || wall.now()) => {}
            () = wall.jump_after(after, jump) => {}
        }
        wall.start.elapsed()
    }

    const MINUTE: Duration = Duration::from_secs(60);

    /// Without a jump, the wait ends right at the time.
    #[tokio::test(start_paused = true)]
    async fn wall_clock_reached() {
        let wall = FakeWall::new();
        assert_eq!(waited(&wall, 60, Duration::MAX, 0).await, 60 * MINUTE);
        // A time past: no wait.
        let wall = FakeWall::new();
        assert_eq!(waited(&wall, -5, Duration::MAX, 0).await, Duration::ZERO);
    }

    /// The clock set forward (NTP after a boot hours behind) beyond the
    /// time: the wait ends within a slice, not an hour later.
    #[tokio::test(start_paused = true)]
    async fn wall_clock_jumps_forward() {
        let wall = FakeWall::new();
        let time = waited(&wall, 60, 5 * MINUTE + Duration::from_secs(10), 120).await;
        assert!(time > 5 * MINUTE && time <= 6 * MINUTE, "{time:?}");
    }

    /// The clock set back: the wait goes on until the wall clock reads the
    /// time, never earlier.
    #[tokio::test(start_paused = true)]
    async fn wall_clock_jumps_back() {
        let wall = FakeWall::new();
        let time = waited(&wall, 10, MINUTE + Duration::from_secs(30), -60).await;
        assert_eq!(time, 70 * MINUTE);
    }

    #[test]
    fn timedatectl_answer() {
        assert!(says_yes(b"yes\n"));
        assert!(!says_yes(b"no\n"));
        assert!(!says_yes(b""));
        assert!(!says_yes(b"yes, maybe"));
    }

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
    fn sleep_or_wakeup_asked_by_another_client() {
        // Asleep without the clock asking (Telegram, MQTT…): kept.
        assert_eq!(
            follow_external_change(Some(false), true, None),
            (Some(true), None)
        );
        assert_eq!(
            follow_external_change(Some(true), false, None),
            (Some(false), None)
        );
        // Asked by the clock: nothing, and the request is over.
        assert_eq!(
            follow_external_change(Some(false), true, Some(true)),
            (None, None)
        );
        assert_eq!(
            follow_external_change(Some(true), false, Some(false)),
            (None, None)
        );
        // The opposite of the request: someone else was faster.
        assert_eq!(
            follow_external_change(Some(true), false, Some(true)),
            (Some(false), None)
        );
        // First state reported: nothing to compare with.
        assert_eq!(follow_external_change(None, true, None), (None, None));
        assert_eq!(
            follow_external_change(None, true, Some(true)),
            (None, Some(true))
        );
        // No change (idle after the sound before a sleep): the request waits.
        assert_eq!(
            follow_external_change(Some(false), false, Some(true)),
            (None, Some(true))
        );
    }

    /// An old request of the clock, never followed, is forgotten: a change
    /// seen later is another client's.
    #[test]
    fn old_request_forgotten() {
        let sent = Instant::now();
        assert_eq!(pending_request(Some((true, sent)), sent), Some(true));
        let later = sent + REQUEST_KEPT - Duration::from_secs(1);
        assert_eq!(pending_request(Some((false, sent)), later), Some(false));
        assert_eq!(
            pending_request(Some((true, sent)), sent + REQUEST_KEPT),
            None
        );
        assert_eq!(pending_request(None, sent), None);
    }

    /// The override saved after an external sleep: no wakeup at the next
    /// minute, while the schedule says awake; at the scheduled bedtime, the
    /// override is cleared and the schedule rules again.
    /// A phone played at night past the wake-up time (the Bluetooth
    /// speaker): woken by nabz (night), not by someone else; at 7:00 the
    /// rabbit is already awake, nothing; the music ends at 7:30: the speaker
    /// sends no sleep, the clock decides again: awake, nothing either, and
    /// no override written. At night, the clock puts it back to sleep.
    #[test]
    fn lever_pendant_la_musique_de_nuit() {
        let s = settings((7, 0), (22, 0));
        // 6:50, woken for the phone: asked (Bedtime::night).
        assert_eq!(
            follow_external_change(Some(true), false, Some(false)),
            (None, None)
        );
        // Awake already: no wakeup (only the chime of the hour).
        assert_eq!(
            decide(&s, (7, 0), Weekday::Monday, Some(false), None),
            [Action::Chime(7)]
        );
        assert_eq!(
            decide(&s, (7, 30), Weekday::Monday, Some(false), None),
            [Action::ResetLastChime]
        );
        // Nothing changes on the rabbit: nothing to take for another's.
        assert_eq!(
            follow_external_change(Some(false), false, None),
            (None, None)
        );
        // The same music ended at 2:00: the clock's own sleep.
        assert_eq!(
            decide(&s, (2, 0), Weekday::Tuesday, Some(false), None),
            [Action::Sleep]
        );
    }

    #[test]
    fn external_sleep_overrides_schedule() {
        let mut s = settings((7, 0), (22, 0));
        let (saved, _) = follow_external_change(Some(false), true, None);
        s.sleep_override = saved;
        assert_eq!(
            decide(&s, (15, 10), Weekday::Monday, Some(true), None),
            vec![Action::ResetLastChime]
        );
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
    fn day_of_the_settings_at_clock_changes() {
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

    /// The flags of the card, and the hour alone of the table of nabz: the
    /// short remark too without the table (a database not migrated yet).
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn read_settings_postgres() -> Result<()> {
        let db = crate::testdb::scratch_database("nabz_test_clock").await?;
        db.batch_execute(
            "INSERT INTO nabclockd_config (id) VALUES (1) ON CONFLICT (id) DO NOTHING; \
             UPDATE nabclockd_config SET chime_hour = false, settings_per_day = true, \
             play_wakeup_sleep_sounds = false, sleep_wakeup_override = true",
        )
        .await?;
        let settings = read_settings(&db).await?;
        assert!(!settings.chime_hour && settings.settings_per_day && !settings.play_sounds);
        assert_eq!(settings.sleep_override, Some(true));
        assert!(!settings.simple_chime);
        db.execute("UPDATE nabclockd_chime SET simple = true", &[])
            .await?;
        assert!(read_settings(&db).await?.simple_chime);
        db.execute("DROP TABLE nabclockd_chime", &[]).await?;
        assert!(!read_settings(&db).await?.simple_chime);
        Ok(())
    }
}
