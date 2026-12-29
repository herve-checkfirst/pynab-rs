//! The sunset (1.17): the meadow time of the warren, when a rabbit sends its
//! evening meeting to each of its crushes (`crate::warren`). A pure
//! computation, the simplified formula of the NOAA (General Solar Position,
//! within a minute or two at the latitudes of the rabbits), for the city of
//! the Weather row (`services::info::weather::place`).

use jiff::Timestamp;
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;

use crate::birthdays::schedule::local_timestamp;

/// The meadow time is never before…
pub const EARLIEST: Time = Time::constant(17, 0, 0, 0);
/// … nor after this local time (the sun of June in the North, a city
/// beyond the polar circle).
pub const LATEST: Time = Time::constant(21, 30, 0, 0);
/// The meadow time without a city in the Weather row.
pub const WITHOUT_CITY: Time = Time::constant(19, 0, 0, 0);

/// The sunset at `(latitude, longitude)` (degrees, North and East
/// positive) on `date` (its civil day in UTC, as the formula counts):
/// minutes after midnight UTC, maybe below 0 or beyond 1440 far from
/// Greenwich. `Err(true)`: the sun does not set that day (midnight sun),
/// `Err(false)`: it does not rise (polar night).
fn sunset_minutes(date: Date, (latitude, longitude): (f64, f64)) -> Result<f64, bool> {
    let year_days = if date.in_leap_year() { 366.0 } else { 365.0 };
    // The fractional year at noon, in radians.
    let gamma = 2.0 * std::f64::consts::PI / year_days * (f64::from(date.day_of_year()) - 1.0);
    let equation_of_time = 229.18
        * (0.000_075 + 0.001_868 * gamma.cos()
            - 0.032_077 * gamma.sin()
            - 0.014_615 * (2.0 * gamma).cos()
            - 0.040_849 * (2.0 * gamma).sin());
    let declination = 0.006_918 - 0.399_912 * gamma.cos() + 0.070_257 * gamma.sin()
        - 0.006_758 * (2.0 * gamma).cos()
        + 0.000_907 * (2.0 * gamma).sin()
        - 0.002_697 * (3.0 * gamma).cos()
        + 0.001_48 * (3.0 * gamma).sin();
    let latitude = latitude.to_radians();
    // The sun 0.833° below the horizon: its radius and the refraction.
    let cos_hour_angle = 90.833_f64.to_radians().cos() / (latitude.cos() * declination.cos())
        - latitude.tan() * declination.tan();
    if cos_hour_angle < -1.0 {
        return Err(true);
    }
    if cos_hour_angle > 1.0 || cos_hour_angle.is_nan() {
        return Err(false);
    }
    let hour_angle = cos_hour_angle.acos().to_degrees();
    Ok(720.0 - 4.0 * (longitude - hour_angle) - equation_of_time)
}

/// The meadow time of `date` (local day in `zone`): the sunset at `place`
/// (the city of the Weather row), between [`EARLIEST`] and [`LATEST`];
/// [`WITHOUT_CITY`] without a place, or with a place that is none (a
/// longitude beyond ±180°, a latitude beyond ±90°, not a number). A time
/// skipped by the change of hour moves forward with it, as the birthdays.
pub fn meadow_time(date: Date, place: Option<(f64, f64)>, zone: &TimeZone) -> Option<Timestamp> {
    let place =
        place.filter(|(latitude, longitude)| latitude.abs() <= 90.0 && longitude.abs() <= 180.0);
    let time = match place.map(|place| sunset_minutes(date, place)) {
        None => WITHOUT_CITY,
        Some(Err(true)) => LATEST,
        Some(Err(false)) => EARLIEST,
        Some(Ok(minutes)) => {
            // At most a day and a half away from midnight UTC: within range.
            let seconds = (minutes * 60.0).round() as i64;
            let midnight = date.to_zoned(TimeZone::UTC).ok()?.timestamp();
            let sunset = midnight
                .checked_add(jiff::SignedDuration::from_secs(seconds))
                .ok()?;
            sunset.to_zoned(zone.clone()).time().clamp(EARLIEST, LATEST)
        }
    };
    local_timestamp(date, time, zone)
}

/// The next meadow time after `now` (today's, or else tomorrow's).
pub fn next_meadow(
    now: Timestamp,
    place: Option<(f64, f64)>,
    zone: &TimeZone,
) -> Option<Timestamp> {
    let today = now.to_zoned(zone.clone()).date();
    meadow_time(today, place, zone)
        .filter(|at| *at > now)
        .or_else(|| meadow_time(today.tomorrow().ok()?, place, zone))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PARIS: (f64, f64) = (48.8566, 2.3522);
    const BREST: (f64, f64) = (48.3904, -4.4861);
    const STRASBOURG: (f64, f64) = (48.5734, 7.7521);
    /// Tromsø, beyond the polar circle.
    const TROMSO: (f64, f64) = (69.6492, 18.9553);

    fn paris_zone() -> TimeZone {
        TimeZone::get("Europe/Paris").unwrap_or(TimeZone::UTC)
    }

    fn day(text: &str) -> Date {
        text.parse().unwrap_or_default()
    }

    /// The meadow time of `date` at `place`, in Paris time ("HH:MM").
    fn meadow(date: &str, place: Option<(f64, f64)>) -> String {
        meadow_time(day(date), place, &paris_zone())
            .map(|at| {
                at.to_zoned(paris_zone())
                    .time()
                    .strftime("%H:%M")
                    .to_string()
            })
            .unwrap_or_default()
    }

    /// The sunset in minutes of local time (Paris), unbounded.
    fn sunset(date: &str, place: (f64, f64)) -> i64 {
        let minutes = sunset_minutes(day(date), place).unwrap_or_default();
        let offset = paris_zone()
            .to_offset(
                day(date)
                    .to_zoned(TimeZone::UTC)
                    .map(|zoned| zoned.timestamp())
                    .unwrap_or_default(),
            )
            .seconds();
        (minutes + f64::from(offset) / 60.0).round() as i64
    }

    /// Known sunsets (almanacs, to three minutes): Paris at the solstices
    /// (21:58, 16:56), at the equinox and in October, Brest and Strasbourg
    /// the same day (the West sets later, 28 and 21 minutes from Paris).
    #[test]
    fn known_sunsets() {
        let near = |got: i64, hour: i64, minute: i64| {
            assert!(
                (got - (hour * 60 + minute)).abs() <= 3,
                "{got} for {hour}:{minute}"
            );
        };
        near(sunset("2027-03-20", PARIS), 19, 2);
        near(sunset("2027-10-15", PARIS), 19, 3);
        near(sunset("2027-10-15", BREST), 19, 31);
        near(sunset("2027-10-15", STRASBOURG), 18, 42);
        near(sunset("2027-06-21", PARIS), 21, 58);
        near(sunset("2027-12-21", PARIS), 16, 56);
    }

    /// The bounds: Paris at the solstices, Tromsø in its midnight sun and
    /// its polar night, no city at all.
    #[test]
    fn bounded_between_five_and_half_past_nine() {
        assert_eq!(meadow("2027-06-21", Some(PARIS)), "21:30");
        assert_eq!(meadow("2027-12-21", Some(PARIS)), "17:00");
        assert_eq!(meadow("2027-03-20", Some(PARIS)), "19:01");
        assert_eq!(sunset_minutes(day("2027-06-21"), TROMSO), Err(true));
        assert_eq!(meadow("2027-06-21", Some(TROMSO)), "21:30");
        assert_eq!(sunset_minutes(day("2027-12-21"), TROMSO), Err(false));
        assert_eq!(meadow("2027-12-21", Some(TROMSO)), "17:00");
        assert_eq!(meadow("2027-03-20", None), "19:00");
        // The poles themselves; a place written by hand out of range, or
        // not a number: as without a city.
        assert_eq!(meadow("2027-06-21", Some((90.0, 0.0))), "21:30");
        assert_eq!(meadow("2027-06-21", Some((-90.0, 0.0))), "17:00");
        for absurd in [
            (f64::NAN, 0.0),
            (48.0, f64::NAN),
            (48.0, f64::INFINITY),
            (48.0, f64::NEG_INFINITY),
            (48.0, 540.0),
            (91.0, 2.0),
        ] {
            assert_eq!(meadow("2027-03-20", Some(absurd)), "19:00", "{absurd:?}");
        }
    }

    /// The change of hour: the meadow time follows the local clock, one
    /// day to the next (28 March 2027 in Paris: one hour later).
    #[test]
    fn change_of_hour() {
        let before = meadow("2027-03-27", Some(PARIS));
        let after = meadow("2027-03-28", Some(PARIS));
        assert!(
            before.starts_with("19:1") && after.starts_with("20:1"),
            "{before} {after}"
        );
    }

    /// The next one: today's while it is to come, tomorrow's after it.
    #[test]
    fn next_today_then_tomorrow() {
        let zone = paris_zone();
        let at = |text: &str| {
            jiff::civil::DateTime::strptime("%Y-%m-%d %H:%M", text)
                .ok()
                .and_then(|time| time.to_zoned(zone.clone()).ok())
                .map(|zoned| zoned.timestamp())
                .unwrap_or_default()
        };
        assert_eq!(
            next_meadow(at("2027-03-20 12:00"), None, &zone),
            Some(at("2027-03-20 19:00"))
        );
        assert_eq!(
            next_meadow(at("2027-03-20 19:00"), None, &zone),
            Some(at("2027-03-21 19:00"))
        );
    }
}
