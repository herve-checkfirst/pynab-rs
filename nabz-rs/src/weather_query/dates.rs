//! Days in words, in French and in English: « demain », « dimanche »,
//! « le 14 », « 14/12 », « 14 décembre », "next sunday", "december 14th".
//!
//! Calendar days only (the rabbit's date): no hour, so a change of summer
//! time changes nothing. The words are folded first (lower case, without
//! accents: `super::parse::fold`).
//!
//! The choices:
//! - a day of the week is the next one, today included (« dimanche » said
//!   on a Sunday is today); with « prochain » or "next", the one after today;
//! - « le 14 » is the next 14th, today included (the 14th of next month
//!   after the 14th); « le 31 » the next month with a 31st;
//! - « 14 décembre » or « 14/12 » without year is the closest such date,
//!   last year's, this year's or next year's (« 2 janvier » said on 28
//!   December is next year's, « 30 décembre » said on 2 January last
//!   year's); so a day just past stays past;
//! - a number alone is not a day (« Paris 14 » is a place): it needs « le »,
//!   "the", a month or an ordinal (« 1er », "14th").

use std::ops::Range;

use jiff::Span;
use jiff::civil::{Date, Weekday};

/// The day asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    On(Date),
    /// A date that does not exist (« 31/04 », « 29 février » of 2027).
    Impossible,
}

/// The first day said in `words` (folded), and the words it takes.
pub fn find_day(words: &[String], today: Date) -> Option<(When, Range<usize>)> {
    (0..words.len()).find_map(|start| day_at(words, start, today))
}

fn word(words: &[String], index: usize) -> &str {
    words.get(index).map_or("", String::as_str)
}

/// A day said from `words[start]`.
fn day_at(words: &[String], start: usize, today: Date) -> Option<(When, Range<usize>)> {
    let first = word(words, start);
    let after = |days: i64, end: usize| Some((plus_days(today, days), start..end));
    match first {
        "aujourdhui" | "today" => return after(0, start + 1),
        "demain" | "tomorrow" => return after(1, start + 1),
        "apres-demain" => return after(2, start + 1),
        "apres" if word(words, start + 1) == "demain" => return after(2, start + 2),
        "day" if word(words, start + 1) == "after" && word(words, start + 2) == "tomorrow" => {
            return after(2, start + 3);
        }
        _ => {}
    }
    // « le 14 », "the 14th", « dimanche 14 décembre »: the article or the
    // day of the week before a date belongs to it.
    let leading =
        usize::from(matches!(first, "le" | "the") || weekday(first).is_some() || first == "on");
    if let Some((when, end)) = date_at(words, start + leading, leading > 0, today) {
        return Some((when, start..end));
    }
    let next = first == "next";
    let name = if next { word(words, start + 1) } else { first };
    let day = weekday(name)?;
    let mut end = start + 1 + usize::from(next);
    let mut strictly = next;
    if matches!(word(words, end), "prochain" | "prochaine") {
        end += 1;
        strictly = true;
    }
    let mut ahead = i64::from(
        (day.to_monday_zero_offset() - today.weekday().to_monday_zero_offset()).rem_euclid(7),
    );
    if ahead == 0 && strictly {
        ahead = 7;
    }
    Some((plus_days(today, ahead), start..end))
}

/// A date from `words[start]`: « 14/12 », « 14 décembre [2027] »,
/// "december 14", or a day alone when `introduced` (« le 14 ») or ordinal.
/// Returns it and the end of its words.
fn date_at(words: &[String], start: usize, introduced: bool, today: Date) -> Option<(When, usize)> {
    let first = word(words, start);
    if let Some(when) = numeric_date(first, today) {
        return Some((when, start + 1));
    }
    // "december 14[th] [2027]"
    if let Some(month) = month(first)
        && let Some((day, _)) = day_number(word(words, start + 1))
    {
        let (year, end) = year_at(words, start + 2);
        return Some((day_of_month(day, month, year, today), end));
    }
    let (day, ordinal) = day_number(first)?;
    if let Some(month) = month(word(words, start + 1)) {
        let (year, end) = year_at(words, start + 2);
        return Some((day_of_month(day, month, year, today), end));
    }
    (introduced || ordinal).then(|| (next_day_numbered(day, today), start + 1))
}

/// A year of four digits at `index`, and the end of the date.
fn year_at(words: &[String], index: usize) -> (Option<i16>, usize) {
    let text = word(words, index);
    match text.parse::<i16>() {
        Ok(year) if text.len() == 4 => (Some(year), index + 1),
        _ => (None, index),
    }
}

/// « 14/12 », « 14/12/2027 », « 14/12/27 » (or with dots).
fn numeric_date(text: &str, today: Date) -> Option<When> {
    let parts: Vec<&str> = text.split(['/', '.']).collect();
    if !(2..=3).contains(&parts.len())
        || !parts
            .iter()
            .all(|part| (1..=4).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let day: i8 = parts[0].parse().ok()?;
    let month: i8 = parts[1].parse().ok()?;
    let year = match parts.get(2) {
        None => None,
        Some(year) if year.len() == 2 => Some(2000 + year.parse::<i16>().ok()?),
        Some(year) if year.len() == 4 => Some(year.parse().ok()?),
        Some(_) => return None,
    };
    Some(day_of_month(day, month, year, today))
}

/// A day of the month: « 14 », « 1er », "14th"; and whether it is ordinal.
fn day_number(text: &str) -> Option<(i8, bool)> {
    let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if digits == 0 || digits > 2 {
        return None;
    }
    let (number, suffix) = text.split_at(digits);
    let ordinal = match suffix {
        "" => false,
        "er" | "re" | "e" | "eme" | "st" | "nd" | "rd" | "th" => true,
        _ => return None,
    };
    Some((number.parse().ok()?, ordinal))
}

/// The day `day` of `month`: of `year`, else the closest to today of last
/// year's, this year's and next year's (one that does not exist left out:
/// the 29th of February).
fn day_of_month(day: i8, month: i8, year: Option<i16>, today: Date) -> When {
    let years = match year {
        Some(year) => [year; 3],
        None => [today.year(), today.year() + 1, today.year() - 1],
    };
    years
        .into_iter()
        .filter_map(|year| Date::new(year, month, day).ok())
        .min_by_key(|date| (*date - today).get_days().abs())
        .map_or(When::Impossible, When::On)
}

/// The next day numbered `day` (today included): this month's, else the
/// next month that has one.
fn next_day_numbered(day: i8, today: Date) -> When {
    (0..13)
        .filter_map(|months| {
            today
                .first_of_month()
                .checked_add(Span::new().months(months))
                .ok()
        })
        .filter_map(|month| Date::new(month.year(), month.month(), day).ok())
        .find(|date| *date >= today)
        .map_or(When::Impossible, When::On)
}

fn plus_days(today: Date, days: i64) -> When {
    today
        .checked_add(Span::new().days(days))
        .map_or(When::Impossible, When::On)
}

/// The day of the week a folded word names (French or English).
pub fn weekday(text: &str) -> Option<Weekday> {
    Some(match text {
        "lundi" | "monday" => Weekday::Monday,
        "mardi" | "tuesday" => Weekday::Tuesday,
        "mercredi" | "wednesday" => Weekday::Wednesday,
        "jeudi" | "thursday" => Weekday::Thursday,
        "vendredi" | "friday" => Weekday::Friday,
        "samedi" | "saturday" => Weekday::Saturday,
        "dimanche" | "sunday" => Weekday::Sunday,
        _ => return None,
    })
}

fn month(text: &str) -> Option<i8> {
    Some(match text {
        "janvier" | "janv" | "january" | "jan" => 1,
        "fevrier" | "fevr" | "fev" | "february" | "feb" => 2,
        "mars" | "march" | "mar" => 3,
        "avril" | "avr" | "april" | "apr" => 4,
        "mai" | "may" => 5,
        "juin" | "june" | "jun" => 6,
        "juillet" | "juil" | "july" | "jul" => 7,
        "aout" | "august" | "aug" => 8,
        "septembre" | "sept" | "september" | "sep" => 9,
        "octobre" | "october" | "oct" => 10,
        "novembre" | "november" | "nov" => 11,
        "decembre" | "december" | "dec" => 12,
        _ => return None,
    })
}

/// Whether a folded word is said only for a day (« prochain », "next"),
/// to be left out of a place when no day uses it.
pub fn is_day_word(text: &str) -> bool {
    matches!(text, "prochain" | "prochaine" | "next")
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    fn day(text: &str, today: Date) -> Option<When> {
        find_day(&words(text), today).map(|(when, _)| when)
    }

    fn on(year: i16, month: i8, day: i8) -> Option<When> {
        Some(When::On(date(year, month, day)))
    }

    /// Saturday 12 December 2026.
    const TODAY: Date = date(2026, 12, 12);

    #[test]
    fn days_in_words() {
        for (text, expected) in [
            ("aujourdhui", on(2026, 12, 12)),
            ("today", on(2026, 12, 12)),
            ("demain", on(2026, 12, 13)),
            ("tomorrow", on(2026, 12, 13)),
            ("apres-demain", on(2026, 12, 14)),
            ("apres demain", on(2026, 12, 14)),
            ("the day after tomorrow", on(2026, 12, 14)),
            ("dimanche", on(2026, 12, 13)),
            ("lundi", on(2026, 12, 14)),
            ("vendredi", on(2026, 12, 18)),
            // Today is a Saturday: « samedi » is today, « samedi prochain »
            // and "next saturday" a week later.
            ("samedi", on(2026, 12, 12)),
            ("saturday", on(2026, 12, 12)),
            ("samedi prochain", on(2026, 12, 19)),
            ("next saturday", on(2026, 12, 19)),
            ("le samedi", on(2026, 12, 12)),
            ("le 14", on(2026, 12, 14)),
            ("the 14th", on(2026, 12, 14)),
            ("le 12", on(2026, 12, 12)),
            ("le 1er", on(2027, 1, 1)),
            ("1er", on(2027, 1, 1)),
            // The 11th is past: next month's.
            ("le 11", on(2027, 1, 11)),
            ("14/12", on(2026, 12, 14)),
            ("14.12", on(2026, 12, 14)),
            ("14/12/2026", on(2026, 12, 14)),
            ("14/12/27", on(2027, 12, 14)),
            ("14 decembre", on(2026, 12, 14)),
            ("14 decembre 2027", on(2027, 12, 14)),
            ("dimanche 14 decembre", on(2026, 12, 14)),
            ("december 14th", on(2026, 12, 14)),
            ("on december 14", on(2026, 12, 14)),
            // Just past: stays past (« c'est passé »).
            ("10 decembre", on(2026, 12, 10)),
            ("10/12", on(2026, 12, 10)),
            // Early next year.
            ("2 janvier", on(2027, 1, 2)),
            ("2/1", on(2027, 1, 2)),
            ("31/04", Some(When::Impossible)),
            ("le 32", Some(When::Impossible)),
            ("29 fevrier", Some(When::Impossible)),
        ] {
            assert_eq!(day(text, TODAY), expected, "{text}");
        }
    }

    #[test]
    fn not_days() {
        for text in [
            "moscou",
            "paris 14",
            "14",
            "",
            "le mans",
            "14/12/123",
            "1/2/3/4",
            "14x",
        ] {
            assert_eq!(day(text, TODAY), None, "{text}");
        }
    }

    /// The words of the day are found among others, and only them.
    #[test]
    fn words_taken() {
        let found = |text: &str| find_day(&words(text), TODAY).map(|(_, range)| range);
        assert_eq!(found("meteo a moscou dimanche"), Some(3..4));
        assert_eq!(found("new york le 14"), Some(2..4));
        assert_eq!(found("lyon samedi prochain"), Some(1..3));
        assert_eq!(found("paris 14 demain"), Some(2..3));
        assert_eq!(found("brest le 14 decembre 2026 svp"), Some(1..5));
    }

    /// The end of a month: « le 14 » after the 14th is next month's, « le
    /// 31 » the next month with a 31st, the 29th of February in a leap year.
    #[test]
    fn ends_of_months() {
        assert_eq!(day("le 14", date(2026, 1, 31)), on(2026, 2, 14));
        assert_eq!(day("le 14", date(2026, 12, 15)), on(2027, 1, 14));
        assert_eq!(day("le 31", date(2026, 11, 15)), on(2026, 12, 31));
        assert_eq!(day("le 31", date(2026, 4, 1)), on(2026, 5, 31));
        assert_eq!(day("le 30", date(2027, 2, 10)), on(2027, 3, 30));
        assert_eq!(day("le 29", date(2027, 2, 1)), on(2027, 3, 29));
        assert_eq!(day("le 29", date(2028, 2, 1)), on(2028, 2, 29));
        assert_eq!(day("29 fevrier", date(2028, 2, 1)), on(2028, 2, 29));
        assert_eq!(day("29/02/2028", TODAY), on(2028, 2, 29));
        assert_eq!(day("demain", date(2028, 2, 28)), on(2028, 2, 29));
        assert_eq!(day("demain", date(2027, 2, 28)), on(2027, 3, 1));
        assert_eq!(day("demain", date(2026, 12, 31)), on(2027, 1, 1));
        assert_eq!(day("lundi", date(2026, 12, 31)), on(2027, 1, 4));
    }

    /// A date without year is the closest: around the new year, last
    /// year's or next year's.
    #[test]
    fn day_without_year_at_new_year() {
        let new_year = date(2027, 1, 2);
        assert_eq!(day("30 decembre", new_year), on(2026, 12, 30));
        assert_eq!(day("30/12", new_year), on(2026, 12, 30));
        assert_eq!(day("5 janvier", new_year), on(2027, 1, 5));
        assert_eq!(day("2 janvier", date(2026, 12, 28)), on(2027, 1, 2));
        // Half a year away, either way: the closest, by a few days.
        assert_eq!(day("1er juillet", date(2027, 1, 2)), on(2027, 7, 1));
        assert_eq!(day("30 juin", date(2027, 12, 31)), on(2028, 6, 30));
        // The 29th of February: the closest year that has one.
        assert_eq!(day("29 fevrier", date(2027, 12, 20)), on(2028, 2, 29));
        assert_eq!(day("29 fevrier", date(2026, 6, 1)), Some(When::Impossible));
        // A year written is kept.
        assert_eq!(day("30/12/2027", new_year), on(2027, 12, 30));
    }

    /// The night of the change to summer time (Sunday 28 March 2027 in
    /// Paris): days are counted on the calendar, the missing hour changes
    /// nothing.
    #[test]
    fn summer_time() -> anyhow::Result<()> {
        let evening = jiff::civil::date(2027, 3, 27)
            .at(23, 30, 0, 0)
            .in_tz("Europe/Paris")?;
        let today = evening.date();
        assert_eq!(day("demain", today), on(2027, 3, 28));
        assert_eq!(day("dimanche", today), on(2027, 3, 28));
        assert_eq!(day("lundi", today), on(2027, 3, 29));
        assert_eq!(day("apres-demain", today), on(2027, 3, 29));
        Ok(())
    }
}
