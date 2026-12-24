//! The supply voltage of the Pi, watched: the `rpi_volt` sensor of the kernel
//! (raspberrypi-hwmon).
//!
//! About every 2 s, the kernel asks the firmware whether the voltage dropped
//! below about 4.63 V since its last question, and its `in0_lcrit_alarm`
//! holds the answer until the next one. A single reading (as /etat did) misses
//! a drop that ended earlier, and short drops (an ear motor that starts, a
//! loud sound) are the ones that make a rabbit crash. So nabd-rs reads the
//! alarm every second, twice per answer of the kernel (whose pace drifts: at
//! its own pace, a late reading would skip an answer), on a thread of its own
//! (the runtime of nabd-rs has one thread, busy at the moments the voltage
//! drops). It misses almost none: only a reading more than a second late
//! can. It counts the drops and keeps when the last one started, for the
//! `gestalt` packet (System page, /etat; shape in [`nabclient::supply`]).
//!
//! Off a Raspberry Pi there is no sensor, and while the sensor cannot be read
//! nothing is known: `gestalt` says nothing of the supply then.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use nabclient::supply::Supply;

/// Twice per answer of the kernel (raspberrypi-hwmon asks every 2 s).
const PERIOD: Duration = Duration::from_secs(1);
/// Without the sensor, it is looked for again: often at first (the driver
/// is a module, udev may load it after nabd-rs starts, while the ears are
/// calibrated, when a drop is likely), then every minute (off a Raspberry
/// Pi, for as long as nabd-rs runs: a look at a folder, cheap).
const LOOK_SOON: Duration = Duration::from_secs(2);
const SOON_FOR: Duration = Duration::from_secs(2 * 60);
const LOOK_LATER: Duration = Duration::from_secs(60);
/// After this many failed readings in a row, the sensor is looked for again:
/// a driver loaded again may be under another `hwmonN`.
const FAILURES_BEFORE_LOOKING: u32 = 10;
/// After a warning in the journal, none for that long: a supply that comes
/// and goes would write a line every few seconds (the kernel logs each
/// change already).
const QUIET: Duration = Duration::from_secs(10 * 60);

/// What is known of the supply.
#[derive(Debug, Default)]
struct Watched {
    /// The last reading worked: otherwise nothing is reported, an old
    /// reading would look current.
    readable: bool,
    /// The first reading that worked: the drops are those since then.
    since: Option<Instant>,
    low_now: bool,
    drops: u64,
    /// When the last drop started (the Pi's clock may still be wrong then).
    last_drop: Option<Instant>,
    /// No warning in the journal before then.
    quiet_until: Option<Instant>,
    /// The failure of the sensor is in the journal (once, until it reads).
    failure_told: bool,
}

impl Watched {
    /// One reading of the alarm, at `at`: the count of drops when a drop
    /// starts and is worth a warning.
    fn observe(&mut self, low: bool, at: Instant) -> Option<u64> {
        self.readable = true;
        self.failure_told = false;
        self.since.get_or_insert(at);
        let started = !self.low_now && low;
        self.low_now = low;
        if !started {
            return None;
        }
        self.drops = self.drops.saturating_add(1);
        self.last_drop = Some(at);
        if self.quiet_until.is_some_and(|until| at < until) {
            return None;
        }
        self.quiet_until = at.checked_add(QUIET);
        Some(self.drops)
    }

    /// A reading failed: true when it is worth a line (the first failure
    /// since the sensor last read, the very first reading included).
    fn failed(&mut self) -> bool {
        self.readable = false;
        !std::mem::replace(&mut self.failure_told, true)
    }

    /// What `gestalt` says, at `now`; `None` while the sensor cannot be read.
    fn report(&self, now: Instant) -> Option<Supply> {
        let since = |at: Instant| now.saturating_duration_since(at).as_secs();
        self.readable.then(|| Supply {
            low_now: self.low_now,
            drops: self.drops,
            last_drop_ago_s: self.last_drop.map(since),
            watched_for_s: self.since.map(since).unwrap_or(0),
        })
    }
}

/// The watch, shared with `gestalt`; cheap to clone.
#[derive(Debug, Clone, Default)]
pub struct SupplyWatch(Arc<Mutex<Watched>>);

impl SupplyWatch {
    /// No sensor: nothing to say (the tests' hardware).
    #[cfg(test)]
    pub fn none() -> SupplyWatch {
        SupplyWatch::default()
    }

    /// Watches the sensor under `root` (`/` on the rabbit), on a thread of
    /// its own, for as long as nabd-rs runs.
    pub fn start(root: &Path) -> SupplyWatch {
        let watch = SupplyWatch::default();
        let shared = Arc::clone(&watch.0);
        let root = root.to_owned();
        let thread = std::thread::Builder::new()
            .name("supply".to_owned())
            .spawn(move || watch_forever(&root, &shared));
        if let Err(error) = thread {
            tracing::warn!("supply voltage not watched: {error}");
        }
        watch
    }

    /// What is known now; `None` without a sensor, or while it cannot be read.
    pub fn now(&self) -> Option<Supply> {
        lock(&self.0).report(Instant::now())
    }

    /// A watch that knows `supply` (the tests of `gestalt`).
    #[cfg(test)]
    pub fn knowing(supply: Supply) -> SupplyWatch {
        let now = Instant::now();
        let ago = |seconds| now.checked_sub(Duration::from_secs(seconds));
        let watched = Watched {
            readable: true,
            since: ago(supply.watched_for_s),
            low_now: supply.low_now,
            drops: supply.drops,
            last_drop: supply.last_drop_ago_s.and_then(ago),
            ..Watched::default()
        };
        SupplyWatch(Arc::new(Mutex::new(watched)))
    }
}

fn lock(watched: &Mutex<Watched>) -> MutexGuard<'_, Watched> {
    watched.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Looks for the sensor, reads it until it is lost, looks for it again.
fn watch_forever(root: &Path, watched: &Mutex<Watched>) {
    let started = Instant::now();
    let mut missing_told = false;
    loop {
        let Some(alarm) = find_alarm(root) else {
            if !std::mem::replace(&mut missing_told, true) {
                tracing::info!("no supply voltage sensor (rpi_volt) for now: looked for again");
            }
            let soon = started.elapsed() < SOON_FOR;
            std::thread::sleep(if soon { LOOK_SOON } else { LOOK_LATER });
            continue;
        };
        if std::mem::take(&mut missing_told) {
            tracing::info!("supply voltage sensor found: supply watched");
        }
        read_until_lost(&alarm, watched, PERIOD);
    }
}

/// Reads `alarm` every `period` until [`FAILURES_BEFORE_LOOKING`] readings
/// in a row fail.
fn read_until_lost(alarm: &Path, watched: &Mutex<Watched>, period: Duration) {
    let mut failures = 0;
    let mut due = Instant::now();
    while failures < FAILURES_BEFORE_LOOKING {
        // A sysfs attribute: the value the kernel holds, read at once (no
        // question to the firmware).
        let reading = read_alarm(alarm);
        let mut state = lock(watched);
        match reading {
            Ok(low) => {
                failures = 0;
                let reads_again = state.failure_told;
                let warning = state.observe(low, Instant::now());
                drop(state);
                if reads_again {
                    tracing::info!("supply voltage sensor reads again");
                }
                if let Some(drops) = warning {
                    tracing::warn!(
                        drops,
                        "supply voltage too low, likely cause: power supply too weak, cable too \
                         long or bad contact (drops: count since nabd-rs started; no further \
                         warning for 10 min)"
                    );
                }
            }
            Err(error) => {
                failures += 1;
                if state.failed() {
                    drop(state);
                    tracing::warn!(
                        "supply voltage sensor unreadable, not reported until it reads again: \
                         {error:#}"
                    );
                }
            }
        }
        // A steady pace: each reading a period after the previous one was
        // due, not after it ended.
        let now = Instant::now();
        due = due
            .checked_add(period)
            .filter(|due| *due > now)
            .unwrap_or(now);
        std::thread::sleep(due.saturating_duration_since(now));
    }
}

/// `in0_lcrit_alarm` of the hwmon sensor named `rpi_volt`, under `root`.
fn find_alarm(root: &Path) -> Option<PathBuf> {
    std::fs::read_dir(root.join("sys/class/hwmon"))
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .find(|sensor| {
            std::fs::read_to_string(sensor.join("name")).is_ok_and(|name| name.trim() == "rpi_volt")
        })
        .map(|sensor| sensor.join("in0_lcrit_alarm"))
        .filter(|alarm| alarm.is_file())
}

/// The alarm: true when the voltage is too low.
fn read_alarm(alarm: &Path) -> Result<bool> {
    let text =
        std::fs::read_to_string(alarm).with_context(|| format!("reading {}", alarm.display()))?;
    match text.trim() {
        "0" => Ok(false),
        "1" => Ok(true),
        other => bail!("{}: unexpected {other:?}", alarm.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `second` seconds after `start`.
    fn at(start: Instant, second: u64) -> Instant {
        start + Duration::from_secs(second)
    }

    #[test]
    fn a_drop_counts_once_however_long() {
        let start = Instant::now();
        let mut supply = Watched::default();
        assert_eq!(supply.observe(false, at(start, 10)), None);
        assert_eq!(supply.observe(true, at(start, 12)), Some(1));
        assert_eq!(supply.observe(true, at(start, 13)), None);
        assert_eq!(supply.observe(true, at(start, 14)), None);
        assert_eq!(supply.observe(false, at(start, 15)), None);
        assert_eq!(
            supply.report(at(start, 112)),
            Some(Supply {
                low_now: false,
                drops: 1,
                last_drop_ago_s: Some(100),
                watched_for_s: 102,
            })
        );
    }

    #[test]
    fn the_last_drop_is_the_latest_start() {
        let start = Instant::now();
        let mut supply = Watched::default();
        supply.observe(true, at(start, 12));
        supply.observe(false, at(start, 14));
        supply.observe(true, at(start, 100));
        assert_eq!(
            supply.report(at(start, 100)),
            Some(Supply {
                low_now: true,
                drops: 2,
                last_drop_ago_s: Some(0),
                watched_for_s: 88,
            })
        );
    }

    /// A supply that comes and goes: every drop counted, one warning per
    /// 10 min in the journal.
    #[test]
    fn the_journal_is_spared() {
        let start = Instant::now();
        let mut supply = Watched::default();
        let mut warnings = Vec::new();
        for second in (0..1300).step_by(2) {
            let low = second % 4 == 0;
            if let Some(drops) = supply.observe(low, at(start, second)) {
                warnings.push((second, drops));
            }
        }
        assert_eq!(warnings, [(0, 1), (600, 151), (1200, 301)]);
        assert_eq!(supply.drops, 325);
    }

    #[test]
    fn never_dropped() {
        let mut supply = Watched::default();
        let start = Instant::now();
        // Nothing read yet: nothing said.
        assert_eq!(supply.report(start), None);
        supply.observe(false, start);
        assert_eq!(supply.report(start), Some(Supply::default()));
    }

    /// A failed reading, the very first one included: one line until the
    /// sensor reads again, nothing reported meanwhile, the count kept.
    #[test]
    fn an_unreadable_sensor_says_nothing() {
        let start = Instant::now();
        let mut supply = Watched::default();
        assert!(supply.failed());
        assert!(!supply.failed());
        assert_eq!(supply.report(start), None);
        supply.observe(true, start);
        assert!(supply.failed());
        assert!(!supply.failed());
        assert_eq!(supply.report(start), None);
        assert_eq!(supply.observe(true, at(start, 1)), None);
        assert_eq!(supply.report(at(start, 1)).map(|s| s.drops), Some(1));
    }

    #[test]
    fn the_sensor_is_found_by_its_name() -> Result<()> {
        let root = tempfile::tempdir()?;
        assert_eq!(find_alarm(root.path()), None);
        let write = |path: &str, text: &str| -> Result<()> {
            let path = root.path().join(path);
            std::fs::create_dir_all(path.parent().context("no parent")?)?;
            std::fs::write(path, text)?;
            Ok(())
        };
        write("sys/class/hwmon/hwmon0/name", "cpu_thermal\n")?;
        write("sys/class/hwmon/hwmon1/name", "rpi_volt\n")?;
        // The name alone is not enough: the alarm must be there.
        assert_eq!(find_alarm(root.path()), None);
        write("sys/class/hwmon/hwmon1/in0_lcrit_alarm", "0\n")?;
        let alarm = root.path().join("sys/class/hwmon/hwmon1/in0_lcrit_alarm");
        assert_eq!(find_alarm(root.path()), Some(alarm.clone()));
        assert!(!read_alarm(&alarm)?);
        write("sys/class/hwmon/hwmon1/in0_lcrit_alarm", "1\n")?;
        assert!(read_alarm(&alarm)?);
        write("sys/class/hwmon/hwmon1/in0_lcrit_alarm", "?\n")?;
        assert!(read_alarm(&alarm).is_err());
        std::fs::remove_file(&alarm)?;
        assert!(read_alarm(&alarm).is_err());
        Ok(())
    }

    /// A sensor that goes away is given up after a few readings, to be
    /// looked for again (under another hwmonN).
    #[test]
    fn a_lost_sensor_is_given_up() -> Result<()> {
        let root = tempfile::tempdir()?;
        let watched = Mutex::new(Watched::default());
        let begun = Instant::now();
        read_until_lost(
            &root.path().join("gone"),
            &watched,
            Duration::from_millis(10),
        );
        // Ten failed readings, a period apart (the first one at once).
        let took = begun.elapsed();
        assert!(took >= Duration::from_millis(90), "{took:?}");
        assert!(lock(&watched).failure_told);
        assert_eq!(lock(&watched).report(Instant::now()), None);
        Ok(())
    }

    #[test]
    fn without_a_sensor_nothing_is_said() {
        assert_eq!(SupplyWatch::none().now(), None);
    }
}
