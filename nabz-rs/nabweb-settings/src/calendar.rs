//! The days of the birthdays and of the anniversaries of a wedding: one
//! rule for nabz (which sings them) and nabweb-rs (which shows them).
//! February 29 is celebrated on the 28th in a common year.

use jiff::civil::Date;

/// The day a birthday of `month`/`day` is celebrated in `year`; None for a
/// day that is in no year (April 31).
pub fn celebration_date(month: i8, day: i8, year: i16) -> Option<Date> {
    let leap = Date::new(year, 1, 1).is_ok_and(|date| date.in_leap_year());
    if month == 2 && day == 29 && !leap {
        return Date::new(year, 2, 28).ok();
    }
    Date::new(year, month, day).ok()
}

/// Is a birthday of `month`/`day` celebrated on `date`?
pub fn celebrated_on(month: i8, day: i8, date: Date) -> bool {
    celebration_date(month, day, date.year()) == Some(date)
}

/// The next day a birthday of `month`/`day` is celebrated, `today`
/// included.
pub fn next_celebration(month: i8, day: i8, today: Date) -> Option<Date> {
    let this_year = celebration_date(month, day, today.year())?;
    if this_year >= today {
        return Some(this_year);
    }
    celebration_date(month, day, today.year().checked_add(1)?)
}

/// The next anniversary of a wedding on `wedding`, `today` included, and
/// the years of marriage it makes: never the wedding day itself (nor
/// before it), the first one is a year after.
pub fn next_anniversary(wedding: Date, today: Date) -> Option<(Date, u32)> {
    let (month, day) = (wedding.month(), wedding.day());
    let next = match next_celebration(month, day, today)? {
        next if next.year() > wedding.year() => next,
        _ => celebration_date(month, day, wedding.year().checked_add(1)?)?,
    };
    let years = u32::try_from(next.year() - wedding.year()).ok()?;
    Some((next, years))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(text: &str) -> Date {
        text.parse().unwrap_or_else(|_| unreachable!("{text}"))
    }

    #[test]
    fn february_29() {
        assert_eq!(celebration_date(2, 29, 2027), Some(date("2027-02-28")));
        assert_eq!(celebration_date(2, 29, 2028), Some(date("2028-02-29")));
        assert_eq!(celebration_date(4, 31, 2028), None);
        assert!(celebrated_on(2, 29, date("2027-02-28")));
        assert!(!celebrated_on(2, 29, date("2028-02-28")));
        assert_eq!(
            next_celebration(5, 3, date("2027-05-04")),
            Some(date("2028-05-03"))
        );
        assert_eq!(
            next_celebration(5, 3, date("2027-05-03")),
            Some(date("2027-05-03"))
        );
    }

    #[test]
    fn anniversaries_of_a_wedding() {
        let may = date("2027-05-03");
        // Never the wedding day: a year after.
        assert_eq!(next_anniversary(may, may), Some((date("2028-05-03"), 1)));
        assert_eq!(
            next_anniversary(may, date("2028-05-03")),
            Some((date("2028-05-03"), 1))
        );
        assert_eq!(
            next_anniversary(may, date("2028-05-04")),
            Some((date("2029-05-03"), 2))
        );
        // Before the wedding (a date typed by hand): the first one.
        assert_eq!(
            next_anniversary(may, date("2026-01-01")),
            Some((date("2028-05-03"), 1))
        );
        let leap = date("2028-02-29");
        assert_eq!(next_anniversary(leap, leap), Some((date("2029-02-28"), 1)));
        assert_eq!(
            next_anniversary(leap, date("2031-03-01")),
            Some((date("2032-02-29"), 4))
        );
    }
}
