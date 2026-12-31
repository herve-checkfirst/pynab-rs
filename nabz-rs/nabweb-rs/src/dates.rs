//! Django's `date` filter, for the formats of the cards (`j F`, `m-d`,
//! `l j F, H:i`, `j F, H:i`, `j F Y`), with the names of Django's catalogs
//! (French in lower case). Dates saved with a time zone are shown in UTC,
//! as Django does with `TIME_ZONE = "UTC"`.

use jiff::civil::{DateTime, Weekday};
use jiff::tz::TimeZone;

use crate::i18n::Lang;

const MONTHS_EN: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const MONTHS_FR: [&str; 12] = [
    "janvier",
    "février",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
];

fn weekday(lang: Lang, day: Weekday, short: bool) -> &'static str {
    let (english, english_short, french, french_short) = match day {
        Weekday::Monday => ("Monday", "Mon", "lundi", "lun."),
        Weekday::Tuesday => ("Tuesday", "Tue", "mardi", "mar."),
        Weekday::Wednesday => ("Wednesday", "Wed", "mercredi", "mer."),
        Weekday::Thursday => ("Thursday", "Thu", "jeudi", "jeu."),
        Weekday::Friday => ("Friday", "Fri", "vendredi", "ven."),
        Weekday::Saturday => ("Saturday", "Sat", "samedi", "sam."),
        Weekday::Sunday => ("Sunday", "Sun", "dimanche", "dim."),
    };
    match (lang, short) {
        (Lang::English, false) => english,
        (Lang::English, true) => english_short,
        (Lang::French, false) => french,
        (Lang::French, true) => french_short,
    }
}

/// `date:"<format>"`: `j` day, `d` day on 2 digits, `m` month on 2
/// digits, `F` month name, `l` day name, `D` day name short, `Y` year, `H`
/// hour, `i` minutes;
/// any other character as it is.
pub fn format(lang: Lang, date: DateTime, format: &str) -> String {
    let months = match lang {
        Lang::English => &MONTHS_EN,
        Lang::French => &MONTHS_FR,
    };
    let mut text = String::new();
    for c in format.chars() {
        match c {
            'j' => text.push_str(&date.day().to_string()),
            'd' => text.push_str(&format!("{:02}", date.day())),
            'm' => text.push_str(&format!("{:02}", date.month())),
            'F' => {
                let index = usize::try_from(date.month() - 1).unwrap_or_default();
                text.push_str(months.get(index).copied().unwrap_or_default());
            }
            'l' => text.push_str(weekday(lang, date.weekday(), false)),
            'D' => text.push_str(weekday(lang, date.weekday(), true)),
            'Y' => text.push_str(&date.year().to_string()),
            'H' => text.push_str(&format!("{:02}", date.hour())),
            'i' => text.push_str(&format!("{:02}", date.minute())),
            c => text.push(c),
        }
    }
    text
}

/// An instant saved in the database, shown as Django does (UTC).
pub fn format_utc(lang: Lang, instant: jiff::Timestamp, pattern: &str) -> String {
    format(lang, instant.to_zoned(TimeZone::UTC).datetime(), pattern)
}

/// The time zone of the rabbit (`nabweb_settings::rabbit_zone`, the same
/// as nabz's).
pub use nabweb_settings::rabbit_zone;

/// The `duration` filter of nabweb (pynab: nabweb/templatetags/duration_filter.py):
/// hours and minutes of a number of seconds.
pub fn duration(lang: Lang, seconds: i64) -> String {
    let (hours, minutes) = (seconds / 3600, seconds % 3600 / 60);
    let message = match (hours, minutes) {
        (0, 0) => "less than one minute",
        (0, 1) => "1 minute",
        (0, _) => "{} minutes",
        (1, 0) => "1 hour",
        (1, 1) => "1 hour and 1 minute",
        (1, _) => "1 hour and {} minutes",
        (_, 0) => "{} hours",
        (_, 1) => "{} hours and 1 minute",
        _ => "{} hours and {} minutes",
    };
    // Python's str.format with "{}": the values in order.
    let values = if hours > 1 {
        vec![hours, minutes]
    } else {
        vec![minutes]
    };
    let mut values = values.into_iter();
    let mut text = String::new();
    for (index, part) in lang.t(message).split("{}").enumerate() {
        if index > 0 {
            text.push_str(
                &values
                    .next()
                    .map(|value| value.to_string())
                    .unwrap_or_default(),
            );
        }
        text.push_str(part);
    }
    text
}

/// Units of Django's `timesince`: seconds, English singular and plural,
/// French singular and plural (Django's catalog).
const TIMESINCE: [(i64, &str, &str, &str, &str); 6] = [
    (365 * 86400, "year", "years", "année", "années"),
    (30 * 86400, "month", "months", "mois", "mois"),
    (7 * 86400, "week", "weeks", "semaine", "semaines"),
    (86400, "day", "days", "jour", "jours"),
    (3600, "hour", "hours", "heure", "heures"),
    (60, "minute", "minutes", "minute", "minutes"),
];

/// Django's `timesince`: at most two units (`2 hours, 5 minutes`), a
/// non-breaking space between number and unit.
pub fn timesince(lang: Lang, seconds: i64) -> String {
    let unit = |count: i64, (_, one, many, un, plusieurs): (i64, &str, &str, &str, &str)| {
        let name = match lang {
            Lang::English if count == 1 => one,
            Lang::English => many,
            Lang::French if count > 1 => plusieurs,
            Lang::French => un,
        };
        format!("{count}\u{a0}{name}")
    };
    let Some(first) = TIMESINCE.iter().position(|(length, ..)| seconds >= *length) else {
        return unit(0, TIMESINCE[5]);
    };
    let mut rest = seconds;
    let mut parts = Vec::new();
    for &chunk in TIMESINCE.iter().skip(first).take(2) {
        let count = rest / chunk.0;
        if count == 0 {
            break;
        }
        parts.push(unit(count, chunk));
        rest -= count * chunk.0;
    }
    parts.join(", ")
}

/// How long ago, from `timesince`: "just now" under a minute (never
/// "0 minutes ago").
pub fn ago(lang: Lang, seconds: i64) -> String {
    if seconds < 60 {
        return lang.t("just now").to_owned();
    }
    // The msgid of the System page of pynab (nabweb's catalog, « il y a
    // %(last_check_since)s »), taken again for every "ago" of the cards.
    crate::i18n::interpolate(
        lang.t("%(last_check_since)s ago"),
        &[("last_check_since", timesince(lang, seconds).as_str())],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn formats_of_the_cards() {
        let when = date(2026, 3, 5).at(9, 7, 0, 0);
        assert_eq!(format(Lang::French, when, "j F"), "5 mars");
        assert_eq!(format(Lang::English, when, "j F"), "5 March");
        assert_eq!(format(Lang::French, when, "m-d"), "03-05");
        assert_eq!(
            format(Lang::French, when, "l j F, H:i"),
            "jeudi 5 mars, 09:07"
        );
        assert_eq!(format(Lang::English, when, "j F Y"), "5 March 2026");
        assert_eq!(format(Lang::French, when, "D"), "jeu.");
        assert_eq!(format(Lang::English, when, "D"), "Thu");
    }

    #[test]
    fn durations() {
        assert_eq!(duration(Lang::English, 30), "less than one minute");
        assert_eq!(
            duration(Lang::English, 3 * 3600 + 7 * 60),
            "3 hours and 7 minutes"
        );
        assert_eq!(duration(Lang::English, 3600 + 60), "1 hour and 1 minute");
        assert_eq!(duration(Lang::English, 120), "2 minutes");
        assert_eq!(timesince(Lang::English, 30), "0\u{a0}minutes");
        assert_eq!(timesince(Lang::French, 30), "0\u{a0}minute");
        assert_eq!(
            timesince(Lang::English, 2 * 3600 + 300),
            "2\u{a0}hours, 5\u{a0}minutes"
        );
        assert_eq!(timesince(Lang::French, 86400 + 60), "1\u{a0}jour");
        // Never « 0 minutes ago »; a clock gone back: just now.
        assert_eq!(ago(Lang::English, 59), "just now");
        assert_eq!(ago(Lang::French, -5), "à l'instant");
        assert_eq!(ago(Lang::English, 180), "3\u{a0}minutes ago");
        assert_eq!(ago(Lang::French, 2 * 3600), "il y a 2\u{a0}heures");
    }

    #[test]
    fn utc() -> anyhow::Result<()> {
        let instant: jiff::Timestamp = "2026-08-01T23:30:00+02:00".parse()?;
        assert_eq!(
            format_utc(Lang::French, instant, "j F, H:i"),
            "1 août, 21:30"
        );
        Ok(())
    }
}
