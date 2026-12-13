//! The day and the hour of `/programmer` (« demain 9h », « samedi 14
//! décembre à 21h30 », « 9h ») read at the start of its argument, and the
//! time of a scheduled message as the commands write it (the same as the
//! card Messages of nabweb-rs: « samedi 14 décembre, 09:00 »). No I/O.
//!
//! The day is read as `/meteo` reads it (`weather_query::find_day`: «
//! demain », « samedi », « le 14 », « 14/12 »…). The hour: « 9h », « 9 h »,
//! « 9h30 », « 9h 30 », « 9 h 30 », « 9:30 », « 21h », « midi »; « à »
//! before either is skipped. Both may come in any order, before the text.
//! An hour without day is its next occurrence (today, or tomorrow once
//! passed); so is a day of the week alone (« lundi 9h » said on a Monday
//! at 10:00 is next Monday), unlike a date written (« le 14 », « 14/12 »,
//! « aujourd'hui »: refused once passed). A day without hour is not read (the usage is answered): the rabbit would
//! not know when to speak. A time skipped by the change to summer time
//! (02:30) is moved forward by the gap; a time that comes twice in autumn
//! is the first one (as the card).

use jiff::Timestamp;
use jiff::civil::Time;
use jiff::tz::TimeZone;

use crate::birthdays::schedule::local_timestamp;
use crate::weather_query::{self, Lang, When, find_day, fold, weekday};

/// What the argument of `/programmer` says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Read<'a> {
    /// The instant, and the text after the day and the hour (trimmed, not
    /// empty).
    At(Timestamp, &'a str),
    /// A date that does not exist (« 31/04 »).
    Impossible,
    /// No hour, or no text: the usage.
    Usage,
}

/// The words of `text`: (byte where each starts, folded without the
/// punctuation around it).
fn words(text: &str) -> Vec<(usize, String)> {
    let mut words = Vec::new();
    let mut start = None;
    for (index, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (c.is_whitespace(), start) {
            (false, None) => start = Some(index),
            (true, Some(from)) => {
                let word = text.get(from..index).unwrap_or_default();
                let folded = fold(word.trim_matches([',', ';', '!', '?', '.']));
                let folded = match folded.as_str() {
                    "aujourd'hui" | "aujourd\u{2019}hui" => "aujourdhui".to_owned(),
                    _ => folded,
                };
                words.push((from, folded));
                start = None;
            }
            _ => {}
        }
    }
    words
}

/// An hour of 0 to 23 and minutes of two digits (empty: 0, if
/// `minutes_optional`).
fn time_of(hour: &str, minutes: &str, minutes_optional: bool) -> Option<Time> {
    let digits = |text: &str, most: usize| {
        (1..=most).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit())
    };
    if !digits(hour, 2) {
        return None;
    }
    let minute = match minutes {
        "" if minutes_optional => 0,
        minutes if minutes.len() == 2 && digits(minutes, 2) => minutes.parse().ok()?,
        _ => return None,
    };
    Time::new(hour.parse().ok()?, minute, 0, 0).ok()
}

/// The hour said by the first words, and how many words it takes.
fn hour(words: &[String]) -> Option<(Time, usize)> {
    let word = |index: usize| words.get(index).map_or("", String::as_str);
    let first = word(0);
    if first == "midi" {
        return Some((Time::constant(12, 0, 0, 0), 1));
    }
    // « 9 h » and « 9 h 30 ».
    if word(1) == "h" {
        let time = time_of(first, "", true)?;
        return Some(match time_of(first, word(2), false) {
            Some(with_minutes) => (with_minutes, 3),
            None => (time, 2),
        });
    }
    // « 9h », « 9h30 », « 9h 30 » (two digits after « 9h »: its minutes,
    // as in « 9 h 30 »), « 9:30 ».
    if let Some((hour, minutes)) = first.split_once('h') {
        let time = time_of(hour, minutes, true)?;
        return Some(
            match time_of(hour, word(1), false).filter(|_| minutes.is_empty()) {
                Some(with_minutes) => (with_minutes, 2),
                None => (time, 1),
            },
        );
    }
    let (hour, minutes) = first.split_once(':')?;
    time_of(hour, minutes, false).map(|time| (time, 1))
}

/// The day and the hour at the start of `argument`, `now` in `zone`, and
/// the text after them.
pub fn read<'a>(argument: &'a str, now: Timestamp, zone: &TimeZone) -> Read<'a> {
    let words = words(argument);
    let folded: Vec<String> = words.iter().map(|(_, word)| word.clone()).collect();
    let today = now.to_zoned(zone.clone()).date();
    let (mut day, mut time) = (None, None);
    // The day is a day of the week alone (« lundi »): the next one.
    let mut weekday_alone = false;
    let mut next = 0;
    loop {
        // « à 9h », « demain à 9h »: the « à » goes with what follows it.
        let from = next + usize::from(folded.get(next).is_some_and(|word| word == "a"));
        let rest = folded.get(from..).unwrap_or_default();
        if time.is_none()
            && let Some((found, taken)) = hour(rest)
        {
            time = Some(found);
            next = from + taken;
            continue;
        }
        if day.is_none()
            && let Some((found, range)) = find_day(rest, today)
            && range.start == 0
        {
            day = Some(found);
            weekday_alone =
                range.len() == 1 && rest.first().and_then(|word| weekday(word)).is_some();
            next = from + range.end;
            continue;
        }
        break;
    }
    let text = words
        .get(next)
        .and_then(|(start, _)| argument.get(*start..))
        .unwrap_or_default()
        .trim();
    let Some(time) = time.filter(|_| !text.is_empty()) else {
        return Read::Usage;
    };
    let at = match day {
        Some(When::Impossible) => return Read::Impossible,
        // Said on that day, once passed: the same day next week.
        Some(When::On(date)) if weekday_alone => local_timestamp(date, time, zone)
            .filter(|at| *at > now)
            .or_else(|| {
                local_timestamp(
                    date.checked_add(jiff::Span::new().days(7)).ok()?,
                    time,
                    zone,
                )
            }),
        Some(When::On(date)) => local_timestamp(date, time, zone),
        // The next such time: today, or tomorrow once passed.
        None => local_timestamp(today, time, zone)
            .filter(|at| *at > now)
            .or_else(|| local_timestamp(today.tomorrow().ok()?, time, zone)),
    };
    at.map_or(Read::Impossible, |at| Read::At(at, text))
}

/// « samedi 14 décembre, 09:00 »: the time of a scheduled message in
/// `zone`, as the card Messages of nabweb-rs writes it in French (its
/// format `l j F, H:i`).
pub fn written(at: Timestamp, zone: &TimeZone) -> String {
    let local = at.to_zoned(zone.clone());
    format!(
        "{} {} {}, {:02}:{:02}",
        weather_query::weekday_name(Lang::French, local.date()),
        local.day(),
        weather_query::month_name(Lang::French, local.date()),
        local.hour(),
        local.minute()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::desk::tests::{paris, paris_time as local};

    /// Read on Sunday 13 December 2026 at 10:00, Paris.
    fn read_now(argument: &str) -> Read<'_> {
        read(argument, local("2026-12-13T10:00"), &paris())
    }

    #[test]
    fn day_hour_and_text() {
        let tomorrow_nine = local("2026-12-14T09:00");
        for argument in [
            "demain 9h Bonjour mamie",
            "demain à 9h Bonjour mamie",
            "Demain 9 h Bonjour mamie",
            "demain 9h00 Bonjour mamie",
            "demain 9:00 Bonjour mamie",
            "9h demain Bonjour mamie",
            "à 9h demain, Bonjour mamie",
            "lundi 09h Bonjour mamie",
            "le 14 à 9 h Bonjour mamie",
            "14/12 9h Bonjour mamie",
            "lundi 14 décembre 9h Bonjour mamie",
        ] {
            assert_eq!(
                read_now(argument),
                Read::At(tomorrow_nine, "Bonjour mamie"),
                "{argument}"
            );
        }
        assert_eq!(
            read_now("samedi 21h30 Bonne nuit\net à demain"),
            Read::At(local("2026-12-19T21:30"), "Bonne nuit\net à demain")
        );
        assert_eq!(
            read_now("demain 9 h 30 Coucou"),
            Read::At(local("2026-12-14T09:30"), "Coucou")
        );
        assert_eq!(
            read_now("aujourd'hui midi À table !"),
            Read::At(local("2026-12-13T12:00"), "À table !")
        );
    }

    /// The text keeps what looks like a day or an hour once both are read.
    #[test]
    fn the_text_is_what_follows() {
        assert_eq!(
            read_now("demain 9h 2 bisous à 10h"),
            Read::At(local("2026-12-14T09:00"), "2 bisous à 10h")
        );
        assert_eq!(
            read_now("demain 9h à demain !"),
            Read::At(local("2026-12-14T09:00"), "à demain !")
        );
        // A day in the text is not the day of the message.
        assert_eq!(
            read_now("9h Bonne fête lundi"),
            Read::At(local("2026-12-14T09:00"), "Bonne fête lundi")
        );
    }

    #[test]
    fn hour_then_minutes_as_a_word() {
        assert_eq!(
            read_now("demain 9h 30 Coucou"),
            Read::At(local("2026-12-14T09:30"), "Coucou")
        );
        // One digit is the text, not minutes; so is a number after « 9h30 ».
        assert_eq!(
            read_now("demain 9h 2 bisous"),
            Read::At(local("2026-12-14T09:00"), "2 bisous")
        );
        assert_eq!(
            read_now("demain 9h30 45 bisous"),
            Read::At(local("2026-12-14T09:30"), "45 bisous")
        );
        // Not minutes: the hour alone, the text after.
        assert_eq!(
            read_now("demain 9h 75 ans"),
            Read::At(local("2026-12-14T09:00"), "75 ans")
        );
    }

    /// « lundi 9h » said on a Monday after 9:00 is next Monday; before,
    /// today. A date written stays refused once passed (`Past`, by
    /// nabvoices::schedulable).
    #[test]
    fn weekday_today_already_passed_is_next_week() {
        let monday_ten = local("2026-12-14T10:00");
        assert_eq!(
            read("lundi 9h Coucou", monday_ten, &paris()),
            Read::At(local("2026-12-21T09:00"), "Coucou")
        );
        assert_eq!(
            read("lundi 11h Coucou", monday_ten, &paris()),
            Read::At(local("2026-12-14T11:00"), "Coucou")
        );
        assert_eq!(
            read("9h lundi Coucou", monday_ten, &paris()),
            Read::At(local("2026-12-21T09:00"), "Coucou")
        );
        for written in [
            "le 14 9h Coucou",
            "14/12 9h Coucou",
            "lundi 14 décembre 9h Coucou",
        ] {
            assert_eq!(
                read(written, monday_ten, &paris()),
                Read::At(local("2026-12-14T09:00"), "Coucou"),
                "{written}"
            );
        }
    }

    #[test]
    fn hour_without_day_is_the_next_one() {
        // 10:00 now: 11h is today, 9h tomorrow, 10h (now) tomorrow too.
        assert_eq!(
            read_now("11h Coucou"),
            Read::At(local("2026-12-13T11:00"), "Coucou")
        );
        assert_eq!(
            read_now("9h Coucou"),
            Read::At(local("2026-12-14T09:00"), "Coucou")
        );
        assert_eq!(
            read_now("10h Coucou"),
            Read::At(local("2026-12-14T10:00"), "Coucou")
        );
    }

    #[test]
    fn usage_without_hour_or_text() {
        for argument in [
            "",
            "demain",
            "demain Bonjour",
            "demain 9h",
            "demain à 9h  ",
            "Bonjour 9h",
            "9 Bonjour",
            "demain 24h Bonjour",
            "demain 9h7 Bonjour",
            "demain 9:5 Bonjour",
            "demain 9: Bonjour",
            "demain h30 Bonjour",
        ] {
            assert_eq!(read_now(argument), Read::Usage, "{argument}");
        }
    }

    #[test]
    fn impossible_and_past_days() {
        assert_eq!(read_now("31/04 9h Coucou"), Read::Impossible);
        // A day past is read: `nabvoices::schedulable` refuses it.
        assert_eq!(
            read_now("aujourd'hui 9h Coucou"),
            Read::At(local("2026-12-13T09:00"), "Coucou")
        );
    }

    #[test]
    fn schedule_on_summer_time_night() {
        let night: Timestamp = local("2027-03-27T12:00");
        // 02:30 does not exist on 28 March 2027: 03:30.
        assert_eq!(
            read("28/03 2h30 Coucou", night, &paris()),
            Read::At("2027-03-28T01:30:00Z".parse().unwrap_or_default(), "Coucou")
        );
        // 02:30 comes twice on 31 October 2027: the first one (summer time).
        assert_eq!(
            read("31 octobre 2027 2h30 Coucou", night, &paris()),
            Read::At("2027-10-31T00:30:00Z".parse().unwrap_or_default(), "Coucou")
        );
    }

    #[test]
    fn written_as_the_card() {
        assert_eq!(
            written(local("2026-12-19T09:00"), &paris()),
            "samedi 19 décembre, 09:00"
        );
        assert_eq!(
            written(local("2027-02-01T21:05"), &paris()),
            "lundi 1 février, 21:05"
        );
    }
}
