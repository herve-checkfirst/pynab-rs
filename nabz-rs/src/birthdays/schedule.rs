//! Scheduling of the birthdays (no database, no I/O).
//!
//! A birthday is (month, day, name). Times are "HH:MM" in the rabbit's time
//! zone. February 29 birthdays are celebrated on February 28 in non-leap
//! years. Instants are Unix timestamps (seconds).

use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;

/// Look one year and a day ahead: enough to reach every birthday.
const SEARCH_DAYS: usize = 367;
/// A performance missed by at most this delay (reboot, "Sing now!") is
/// still played.
pub const CATCH_UP_S: i64 = 3600;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Birthday {
    pub month: i8,
    pub day: i8,
    pub name: String,
}

/// HH:MM times of the card ("09:00, 13:00"), sorted; invalid ones skipped
/// (the card validates them).
pub fn parse_times(value: &str) -> Vec<Time> {
    let mut times: Vec<Time> = value
        .split([',', ';'])
        .filter_map(|part| {
            let (hour, minute) = part.trim().split_once(':')?;
            Time::new(hour.parse().ok()?, minute.parse().ok()?, 0, 0).ok()
        })
        .collect();
    times.sort();
    times.dedup();
    times
}

/// Date on which a birthday is celebrated in a given year.
pub fn celebration_date(month: i8, day: i8, year: i16) -> Option<Date> {
    let leap = Date::new(year, 1, 1).is_ok_and(|date| date.in_leap_year());
    if month == 2 && day == 29 && !leap {
        return Date::new(year, 2, 28).ok();
    }
    Date::new(year, month, day).ok()
}

pub fn celebrated_on(month: i8, day: i8, date: Date) -> bool {
    celebration_date(month, day, date.year()) == Some(date)
}

/// The next day a birthday is celebrated, `today` included; None for a day
/// that is in no year (April 31).
pub fn next_celebration(month: i8, day: i8, today: Date) -> Option<Date> {
    let this_year = celebration_date(month, day, today.year())?;
    if this_year >= today {
        return Some(this_year);
    }
    celebration_date(month, day, today.year().checked_add(1)?)
}

/// Instant of a date and time in the zone. A time skipped by the spring
/// clock change (02:30 when clocks jump from 02:00 to 03:00) is moved
/// forward by the gap (03:30).
pub fn local_timestamp(date: Date, time: Time, zone: &TimeZone) -> Option<jiff::Timestamp> {
    date.to_datetime(time)
        .to_zoned(zone.clone())
        .ok()
        .map(|zoned| zoned.timestamp())
}

/// [`local_timestamp`] in seconds, as the birthdays count.
pub fn local_instant(date: Date, time: Time, zone: &TimeZone) -> Option<i64> {
    local_timestamp(date, time, zone).map(jiff::Timestamp::as_second)
}

pub fn local_date(instant: i64, zone: &TimeZone) -> Option<Date> {
    jiff::Timestamp::from_second(instant)
        .ok()
        .map(|timestamp| timestamp.to_zoned(zone.clone()).date())
}

/// First (instant, names) strictly after `now`, or None without birthday.
pub fn next_performance(
    birthdays: &[Birthday],
    times: &[Time],
    now: i64,
    zone: &TimeZone,
) -> Option<(i64, Vec<String>)> {
    let mut date = local_date(now, zone)?;
    for _ in 0..SEARCH_DAYS {
        let mut names: Vec<String> = birthdays
            .iter()
            .filter(|birthday| celebrated_on(birthday.month, birthday.day, date))
            .map(|birthday| birthday.name.clone())
            .collect();
        names.sort();
        if !names.is_empty() {
            for time in times {
                if let Some(when) = local_instant(date, *time, zone).filter(|when| *when > now) {
                    return Some((when, names));
                }
            }
        }
        date = date.tomorrow().ok()?;
    }
    None
}

/// Decision at each wake-up: a saved performance that is due, late by at
/// most CATCH_UP_S, and after the last one `played`, is kept so that it is
/// played; otherwise the next one after `now` and `played` is computed. The
/// saved date is reset after each performance, and `played` stays ahead of
/// a clock set back after it: a performance is never played twice.
pub fn due_or_next(
    saved: Option<(i64, Vec<String>)>,
    birthdays: &[Birthday],
    times: &[Time],
    now: i64,
    played: Option<i64>,
    zone: &TimeZone,
) -> Option<(i64, Vec<String>)> {
    let new = |when: i64| played.is_none_or(|played| when > played);
    match saved {
        Some((when, names)) if when <= now && now - when <= CATCH_UP_S && new(when) => {
            Some((when, names))
        }
        _ => next_performance(
            birthdays,
            times,
            played.map_or(now, |played| played.max(now)),
            zone,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paris() -> TimeZone {
        TimeZone::get("Europe/Paris").unwrap_or(TimeZone::UTC)
    }

    fn at(date: &str, time: &str) -> i64 {
        let date: Date = date.parse().unwrap_or_default();
        let time: Time = time.parse().unwrap_or_default();
        local_instant(date, time, &paris()).unwrap_or_default()
    }

    fn lea(month: i8, day: i8) -> Vec<Birthday> {
        vec![Birthday {
            month,
            day,
            name: "Léa".to_owned(),
        }]
    }

    #[test]
    fn times_sorted_without_duplicates() {
        let times = parse_times("19:00, 09:00;09:00, n'importe");
        assert_eq!(
            times,
            vec![Time::constant(9, 0, 0, 0), Time::constant(19, 0, 0, 0)]
        );
    }

    #[test]
    fn february_29_on_the_28th_in_common_years() {
        assert_eq!(celebration_date(2, 29, 2027), Date::new(2027, 2, 28).ok());
        assert_eq!(celebration_date(2, 29, 2028), Date::new(2028, 2, 29).ok());
    }

    #[test]
    fn next_celebration_today_or_later() {
        let today = Date::new(2027, 3, 1).unwrap_or_default();
        assert_eq!(next_celebration(3, 1, today), Some(today));
        assert_eq!(next_celebration(2, 28, today), Date::new(2028, 2, 28).ok());
        // February 29 of a leap year to come.
        assert_eq!(next_celebration(2, 29, today), Date::new(2028, 2, 29).ok());
        assert_eq!(next_celebration(4, 31, today), None);
    }

    #[test]
    fn next_time_today_then_next_year() {
        let times = parse_times("09:00, 19:00");
        let now = at("2026-11-28", "12:00");
        assert_eq!(
            next_performance(&lea(11, 28), &times, now, &paris()),
            Some((at("2026-11-28", "19:00"), vec!["Léa".to_owned()]))
        );
        let evening = at("2026-11-28", "20:00");
        assert_eq!(
            next_performance(&lea(11, 28), &times, evening, &paris()).map(|(when, _)| when),
            Some(at("2027-11-28", "09:00"))
        );
    }

    #[test]
    fn spring_gap_moves_the_time_forward() {
        // 29 March 2026: clocks jump from 02:00 to 03:00 in Paris.
        let date = Date::new(2026, 3, 29).unwrap_or_default();
        let skipped = local_instant(date, Time::constant(2, 30, 0, 0), &paris());
        assert_eq!(skipped, Some(at("2026-03-29", "03:30")));
    }

    #[test]
    fn people_celebrated_the_same_day_sung_together() {
        let birthdays = vec![
            Birthday {
                month: 3,
                day: 4,
                name: "Tom".to_owned(),
            },
            Birthday {
                month: 3,
                day: 4,
                name: "Léa".to_owned(),
            },
        ];
        let next = next_performance(
            &birthdays,
            &parse_times("09:00"),
            at("2027-03-01", "00:00"),
            &paris(),
        );
        assert_eq!(
            next.map(|(_, names)| names),
            Some(vec!["Léa".to_owned(), "Tom".to_owned()])
        );
    }

    #[test]
    fn due_performance_kept_within_catch_up() {
        let times = parse_times("09:00");
        let when = at("2026-11-28", "09:00");
        let saved = Some((when, vec!["Léa".to_owned()]));
        assert_eq!(
            due_or_next(
                saved.clone(),
                &lea(11, 28),
                &times,
                when + 600,
                None,
                &paris()
            ),
            saved
        );
        // Too late: the next one (next year).
        let late = due_or_next(
            saved,
            &lea(11, 28),
            &times,
            when + CATCH_UP_S + 1,
            None,
            &paris(),
        );
        assert_eq!(late.map(|(at_, _)| at_), Some(at("2027-11-28", "09:00")));
    }

    /// The clock set back after a performance (NTP): not played again,
    /// whether the saved date was reset or not; the next one comes.
    #[test]
    fn clock_set_back_after_a_performance() {
        let times = parse_times("09:00, 19:00");
        let when = at("2026-11-28", "09:00");
        let back = when - 120;
        let evening = Some((at("2026-11-28", "19:00"), vec!["Léa".to_owned()]));
        assert_eq!(
            due_or_next(None, &lea(11, 28), &times, back, Some(when), &paris()),
            evening
        );
        let saved = Some((when, vec!["Léa".to_owned()]));
        assert_eq!(
            due_or_next(saved, &lea(11, 28), &times, when + 5, Some(when), &paris()),
            evening
        );
        // Without the last performance, the clock set back would sing it twice.
        assert_eq!(
            due_or_next(None, &lea(11, 28), &times, back, None, &paris()).map(|(at_, _)| at_),
            Some(when)
        );
    }

    /// The clock set forward past a time: sung late within CATCH_UP_S (once:
    /// then it is the last played), skipped beyond.
    #[test]
    fn clock_set_forward_past_a_time() {
        let times = parse_times("09:00, 19:00");
        let when = at("2026-11-28", "09:00");
        let saved = Some((when, vec!["Léa".to_owned()]));
        let late = when + CATCH_UP_S / 2;
        assert_eq!(
            due_or_next(saved.clone(), &lea(11, 28), &times, late, None, &paris()),
            saved
        );
        assert_eq!(
            due_or_next(None, &lea(11, 28), &times, late, Some(when), &paris()).map(|(at_, _)| at_),
            Some(at("2026-11-28", "19:00"))
        );
        let too_late = when + CATCH_UP_S + 60;
        assert_eq!(
            due_or_next(saved, &lea(11, 28), &times, too_late, None, &paris()).map(|(at_, _)| at_),
            Some(at("2026-11-28", "19:00"))
        );
    }

    /// "Sing now!" after a performance: a new date, sung.
    #[test]
    fn sing_now_after_a_performance() {
        let when = at("2026-11-28", "09:00");
        let now = when + 600;
        let asked = Some((now - 1, vec!["Léa".to_owned()]));
        assert_eq!(
            due_or_next(
                asked.clone(),
                &lea(11, 28),
                &parse_times("09:00"),
                now,
                Some(when),
                &paris()
            ),
            asked
        );
    }

    #[test]
    fn no_birthday_no_performance() {
        assert_eq!(
            next_performance(&[], &parse_times("09:00"), 0, &paris()),
            None
        );
    }
}
