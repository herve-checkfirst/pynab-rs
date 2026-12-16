//! The rule of the sleep of the rabbit, the same for nabz (its clock puts
//! the rabbit to sleep and wakes it up) and nabweb-rs (the card of the
//! messages warns of a message scheduled while the rabbit sleeps). Without
//! input or output: each reads the settings of the Clock card its own way.

use jiff::civil::{DateTime, Weekday};

/// Until this hour (excluded), the times of the day before apply, so that
/// a bedtime can be set after midnight.
pub const DAY_STARTS_AT: i8 = 3;

/// The wake-up and bedtime of a day, (hour, minute) each, as the Clock
/// card saves them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SleepTimes {
    pub wakeup: (i32, i32),
    pub bedtime: (i32, i32),
}

impl SleepTimes {
    /// The times of the four columns of the Clock card (wake-up hour and
    /// minute, bedtime hour and minute); None if one is missing.
    pub fn of_columns(columns: [Option<i32>; 4]) -> Option<SleepTimes> {
        match columns {
            [
                Some(wakeup_hour),
                Some(wakeup_min),
                Some(sleep_hour),
                Some(sleep_min),
            ] => Some(SleepTimes {
                wakeup: (wakeup_hour, wakeup_min),
                bedtime: (sleep_hour, sleep_min),
            }),
            _ => None,
        }
    }

    /// Asleep at `(hour, minute)`: from the bedtime to the wake-up, across
    /// midnight when the wake-up comes first in the day, else a nap within
    /// the day. The same time for both: never asleep.
    pub fn asleep(self, (hour, minute): (i8, i8)) -> bool {
        let now = (i32::from(hour), i32::from(minute));
        if self.wakeup < self.bedtime {
            now < self.wakeup || now >= self.bedtime
        } else {
            now < self.wakeup && now >= self.bedtime
        }
    }
}

/// The times of the Clock card: the same every day, or one set per day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SleepSchedule {
    pub per_day: bool,
    pub every_day: Option<SleepTimes>,
    /// Monday first.
    pub days: [Option<SleepTimes>; 7],
}

impl SleepSchedule {
    /// The times that apply on `day`; None: no schedule.
    pub fn times(&self, day: Weekday) -> Option<SleepTimes> {
        if self.per_day {
            // to_monday_zero_offset: 0 to 6, always an index of `days`.
            self.days[usize::from(day.to_monday_zero_offset().unsigned_abs())]
        } else {
            self.every_day
        }
    }

    /// What the schedule of `day` (see [`settings_day`]) says at `(hour,
    /// minute)`: asleep (true), awake (false), or nothing (no schedule).
    pub fn asleep(&self, day: Weekday, time: (i8, i8)) -> Option<bool> {
        self.times(day).map(|times| times.asleep(time))
    }

    /// What the schedule says at `at`, a wall-clock time of the rabbit.
    pub fn asleep_at(&self, at: DateTime) -> Option<bool> {
        self.asleep(settings_day(at), (at.hour(), at.minute()))
    }
}

/// The day whose times apply at `at` (wall clock): the day before until
/// [`DAY_STARTS_AT`].
pub fn settings_day(at: DateTime) -> Weekday {
    if at.hour() < DAY_STARTS_AT {
        at.weekday().wrapping_sub(1)
    } else {
        at.weekday()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn times(wakeup: (i32, i32), bedtime: (i32, i32)) -> Option<SleepTimes> {
        Some(SleepTimes { wakeup, bedtime })
    }

    fn at(text: &str) -> anyhow::Result<DateTime> {
        Ok(text.parse()?)
    }

    /// Up at 07:00, in bed at 22:00 every day; on Saturday (index 5) up at
    /// 09:30; on Sunday (index 6) a nap from 13:00 to 14:00.
    fn schedule() -> SleepSchedule {
        let every_day = times((7, 0), (22, 0));
        let mut days = [every_day; 7];
        days[5] = times((9, 30), (22, 0));
        days[6] = times((14, 0), (13, 0));
        SleepSchedule {
            per_day: true,
            every_day,
            days,
        }
    }

    /// The table of cases shared by nabz and nabweb-rs: (time, asleep).
    /// 2026-12-19 is a Saturday, 2026-12-21 a Monday.
    #[test]
    fn table_of_cases() -> anyhow::Result<()> {
        let schedule = schedule();
        let cases = [
            // Until 3 am, Friday's times (up at 07:00): asleep; from 3 am,
            // Saturday's (up at 09:30): still asleep at 07:00.
            ("2026-12-19T02:59", Some(true)),
            ("2026-12-19T03:00", Some(true)),
            ("2026-12-19T07:00", Some(true)),
            ("2026-12-19T09:30", Some(false)),
            // Monday 01:00: Sunday's times (wrapping_sub), the nap only:
            // awake.
            ("2026-12-21T01:00", Some(false)),
            ("2026-12-21T03:00", Some(true)),
            // Sunday's nap.
            ("2026-12-20T12:59", Some(false)),
            ("2026-12-20T13:00", Some(true)),
            ("2026-12-20T13:59", Some(true)),
            ("2026-12-20T14:00", Some(false)),
            // In bed at 22:00, the minute before awake.
            ("2026-12-16T21:59", Some(false)),
            ("2026-12-16T22:00", Some(true)),
        ];
        for (time, asleep) in cases {
            assert_eq!(schedule.asleep_at(at(time)?), asleep, "{time}");
        }
        Ok(())
    }

    /// The same time for the wake-up and the bedtime: never asleep.
    #[test]
    fn same_wakeup_and_bedtime() -> anyhow::Result<()> {
        let same = SleepSchedule {
            per_day: false,
            every_day: times((7, 0), (7, 0)),
            days: [None; 7],
        };
        for time in ["2026-12-16T00:00", "2026-12-16T07:00", "2026-12-16T23:59"] {
            assert_eq!(same.asleep_at(at(time)?), Some(false), "{time}");
        }
        Ok(())
    }

    /// In bed at 00:00: asleep from midnight to the wake-up, awake the
    /// minute before midnight.
    #[test]
    fn bedtime_at_midnight() -> anyhow::Result<()> {
        let midnight = SleepSchedule {
            per_day: false,
            every_day: times((7, 0), (0, 0)),
            days: [None; 7],
        };
        assert_eq!(midnight.asleep_at(at("2026-12-16T23:59")?), Some(false));
        assert_eq!(midnight.asleep_at(at("2026-12-17T00:00")?), Some(true));
        assert_eq!(midnight.asleep_at(at("2026-12-17T06:59")?), Some(true));
        assert_eq!(midnight.asleep_at(at("2026-12-17T07:00")?), Some(false));
        Ok(())
    }

    /// No schedule (a column missing, or a day without times): nothing.
    #[test]
    fn no_schedule() -> anyhow::Result<()> {
        assert_eq!(
            SleepTimes::of_columns([Some(7), Some(0), None, Some(0)]),
            None
        );
        assert_eq!(
            SleepTimes::of_columns([Some(7), Some(5), Some(22), Some(30)]),
            times((7, 5), (22, 30))
        );
        let mut schedule = schedule();
        schedule.days[4] = None;
        // Friday 12:00 without times; Saturday 02:00 too (Friday's).
        assert_eq!(schedule.asleep_at(at("2026-12-18T12:00")?), None);
        assert_eq!(schedule.asleep_at(at("2026-12-19T02:00")?), None);
        schedule.per_day = false;
        assert_eq!(schedule.asleep_at(at("2026-12-18T12:00")?), Some(false));
        Ok(())
    }
}
