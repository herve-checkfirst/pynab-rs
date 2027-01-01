//! Scheduling of the birthdays (no database, no I/O).
//!
//! A feast is sung for the name of its wish ([`Wish`]: its name, its
//! [`Feast`] with its date). Times are "HH:MM" in the
//! rabbit's time zone. February 29 birthdays are celebrated on February 28
//! in non-leap years. Instants are Unix timestamps (seconds).

use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use nabweb_settings::calendar;

use super::wishes::Wish;

/// Look one year and a day ahead: enough to reach every birthday.
const SEARCH_DAYS: usize = 367;
/// A performance missed by at most this delay (reboot, "Sing now!") is
/// still played.
pub const CATCH_UP_S: i64 = 3600;

/// What is celebrated, with its date: the one rule of its days
/// ([`Feast::on`], [`Feast::next`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feast {
    /// A birthday of the card, on its month and day, each year.
    Birth { month: i8, day: i8 },
    /// The anniversary of a wedding on this date (1.17), the years after
    /// it only (none the day of the wedding).
    Wedding(Date),
    /// The International Rabbit Day of `year` (1.20), the fourth Saturday
    /// of September ([`calendar::rabbit_day`]): that day only, as its
    /// phrase is that of its year.
    RabbitDay { year: i16 },
}

impl Feast {
    /// Is it celebrated on `date`?
    pub fn on(self, date: Date) -> bool {
        match self {
            Feast::Birth { month, day } => calendar::celebrated_on(month, day, date),
            Feast::Wedding(wedding) => {
                calendar::celebrated_on(wedding.month(), wedding.day(), date)
                    && date.year() > wedding.year()
            }
            Feast::RabbitDay { year } => calendar::rabbit_day(year) == Some(date),
        }
    }

    /// The next day it is celebrated, `today` included; None for a day of
    /// no year, or a Rabbit Day gone.
    pub fn next(self, today: Date) -> Option<Date> {
        match self {
            Feast::Birth { month, day } => calendar::next_celebration(month, day, today),
            Feast::Wedding(wedding) => {
                calendar::next_anniversary(wedding, today).map(|(next, _)| next)
            }
            Feast::RabbitDay { year } => calendar::rabbit_day(year).filter(|day| *day >= today),
        }
    }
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

/// The end of the day of `when` in `zone` (23:59:59), a minute after
/// `when` at least: a packet of nabd that expires then is played at the
/// wakeup of a rabbit asleep, that day only. The performances of the
/// birthdays, the greeting of the Rabbit Day.
pub fn end_of_day(when: jiff::Timestamp, zone: &TimeZone) -> jiff::Timestamp {
    let date = when.to_zoned(zone.clone()).date();
    let end = local_timestamp(date, Time::constant(23, 59, 59, 0), zone).unwrap_or(when);
    let soonest = when
        .checked_add(jiff::SignedDuration::from_mins(1))
        .unwrap_or(jiff::Timestamp::MAX);
    end.max(soonest)
}

/// The next midnight after `now` in `zone` (a day later without one: a
/// clock that jumps over it). The glow of the Rabbit Day, the next Day
/// read by the birthdays.
pub fn next_midnight(now: jiff::Timestamp, zone: &TimeZone) -> jiff::Timestamp {
    now.to_zoned(zone.clone())
        .date()
        .tomorrow()
        .ok()
        .and_then(|tomorrow| local_timestamp(tomorrow, Time::midnight(), zone))
        .filter(|midnight| *midnight > now)
        .unwrap_or_else(|| {
            now.checked_add(jiff::SignedDuration::from_hours(24))
                .unwrap_or(jiff::Timestamp::MAX)
        })
}

pub fn local_date(instant: i64, zone: &TimeZone) -> Option<Date> {
    jiff::Timestamp::from_second(instant)
        .ok()
        .map(|timestamp| timestamp.to_zoned(zone.clone()).date())
}

/// First (instant, names) strictly after `now`, or None without a feast.
pub fn next_performance(
    wishes: &[Wish],
    times: &[Time],
    now: i64,
    zone: &TimeZone,
) -> Option<(i64, Vec<String>)> {
    let mut date = local_date(now, zone)?;
    for _ in 0..SEARCH_DAYS {
        let mut names: Vec<String> = wishes
            .iter()
            .filter(|wish| wish.feast.on(date))
            .map(|wish| wish.name.clone())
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
    wishes: &[Wish],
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
            wishes,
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

    /// The wish of `name` for `feast` (its text: not read here).
    fn feast(name: &str, feast: Feast) -> Wish {
        Wish {
            name: name.to_owned(),
            wish: String::new(),
            default_wish: "",
            feast,
        }
    }

    fn lea(month: i8, day: i8) -> Vec<Wish> {
        vec![feast("Léa", Feast::Birth { month, day })]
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
            feast("Tom", Feast::Birth { month: 3, day: 4 }),
            feast("Léa", Feast::Birth { month: 3, day: 4 }),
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

    /// A wedding in the schedule: not sung the day of the wedding, sung a
    /// year after, with the birthdays of the same day.
    #[test]
    fn wedding_sung_from_its_first_year() {
        let couple = feast(
            "Pompon et Caramel",
            Feast::Wedding(Date::constant(2026, 11, 28)),
        );
        let times = parse_times("09:00");
        let mut birthdays = lea(11, 28);
        birthdays.push(couple);
        let now = at("2026-11-28", "08:00");
        assert_eq!(
            next_performance(&birthdays, &times, now, &paris()),
            Some((at("2026-11-28", "09:00"), vec!["Léa".to_owned()]))
        );
        assert_eq!(
            next_performance(&birthdays[1..], &times, now, &paris()),
            Some((
                at("2027-11-28", "09:00"),
                vec!["Pompon et Caramel".to_owned()]
            ))
        );
    }

    /// The International Rabbit Day: the fourth Saturday of September of
    /// its year only (the 25th of 2027; not the 25th of 2028, a Monday, nor
    /// the Day of 2028: that one is read again at midnight, with its
    /// phrase), with a birthday of the same day in one performance.
    #[test]
    fn rabbit_day_sung_on_its_saturday() {
        let times = parse_times("09:00, 19:00");
        let day = |year| feast("Journée internationale du lapin", Feast::RabbitDay { year });
        let next = |birthdays: &[Wish], now| next_performance(birthdays, &times, now, &paris());
        let rabbit = [day(2027)];
        let name = || vec![rabbit[0].name.clone()];
        assert_eq!(
            next(&rabbit, at("2027-01-01", "00:00")),
            Some((at("2027-09-25", "09:00"), name()))
        );
        assert_eq!(
            next(&rabbit, at("2027-09-25", "09:00")).map(|(when, _)| when),
            Some(at("2027-09-25", "19:00"))
        );
        assert_eq!(next(&rabbit, at("2027-09-25", "19:00")), None);
        assert_eq!(
            next(&[day(2028)], at("2027-09-25", "19:00")).map(|(when, _)| when),
            Some(at("2028-09-23", "09:00"))
        );
        for (shown, date) in [
            (false, "2027-09-24"),
            (true, "2027-09-25"),
            (false, "2027-09-26"),
            (false, "2028-09-25"),
            (false, "2028-09-23"),
        ] {
            let date: Date = date.parse().unwrap_or_default();
            assert_eq!(Feast::RabbitDay { year: 2027 }.on(date), shown, "{date}");
        }
        let mut both = lea(9, 25);
        both.extend(rabbit.clone());
        assert_eq!(
            next(&both, at("2027-09-24", "12:00")),
            Some((
                at("2027-09-25", "09:00"),
                vec![rabbit[0].name.clone(), "Léa".to_owned()]
            ))
        );
    }

    /// The next midnight in the zone of the rabbit: that of tomorrow, a
    /// second after the last one included; a day of 23 or 25 hours.
    #[test]
    fn next_midnight_in_the_zone() {
        let midnight = |date: &str| at(date, "00:00");
        let next = |now| {
            jiff::Timestamp::from_second(now).map(|now| next_midnight(now, &paris()).as_second())
        };
        assert_eq!(
            next(at("2027-09-25", "12:00")).ok(),
            Some(midnight("2027-09-26"))
        );
        assert_eq!(
            next(midnight("2027-09-26")).ok(),
            Some(midnight("2027-09-27"))
        );
        assert_eq!(
            next(midnight("2027-09-26") - 1).ok(),
            Some(midnight("2027-09-26"))
        );
        assert_eq!(
            next(at("2027-03-28", "01:00")).ok(),
            Some(midnight("2027-03-29"))
        );
    }
}
