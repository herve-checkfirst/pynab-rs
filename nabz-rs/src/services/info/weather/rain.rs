//! The rain within the hour announced (new in 1.24): said aloud if the
//! Weather row asks for it, written to the Telegram accounts that asked
//! for it with `/pluie`. Once a shower for each of the two, when its rain
//! is within the time set ahead (15, 30 or 45 minutes); again once the
//! forecast stayed dry, or its rain further than that, [`REARM`] in a row.
//! Only the start of a shower is told: one that started a while ago (the
//! rabbit started, woke up, its phrases just ready) is told without a word.
//! Nothing while the rabbit sleeps: not counted as told then, as the alerts
//! of the room (`crate::climate`).
//!
//! Each of the two has its own « told »: the voice may not be ready, or off,
//! when Telegram writes at once; one decision for both would lose the voice,
//! or hold Telegram back.

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use meteofrance::rain::{Hour, Language, Warning};

/// A shower is over once the forecast stayed dry this long in a row.
pub const REARM: SignedDuration = SignedDuration::from_mins(30);
/// A shower that started longer ago than this (the interval of the
/// forecasts) is not told: « it starts » would be wrong.
const STARTED_A_WHILE_AGO: SignedDuration = SignedDuration::from_mins(5);

/// The two ways the rain is told.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Channels {
    /// Said by the rabbit.
    pub aloud: bool,
    /// Written to the Telegram accounts that asked for it.
    pub written: bool,
}

impl Channels {
    const BOTH: Channels = Channels {
        aloud: true,
        written: true,
    };
}

/// The rain announced as it stands: kept in memory.
#[derive(Debug, Default)]
pub struct Alerts {
    /// The place of the forecasts: another one starts over.
    place: Option<(f64, f64)>,
    /// The forecast counted dry since then (each forecast since as well).
    dry_since: Option<Timestamp>,
    /// Told this shower.
    told: Channels,
}

impl Alerts {
    /// The forecast of `hour` at `place` and `now` (None: none could be
    /// read, which is not dry): the warning due and the channels that have
    /// not told it, when its shower is within `ahead`. Rain further than
    /// `ahead` counts as dry. A clock that goes back starts the dry count
    /// over. Each channel that tells it says so ([`Alerts::told`]).
    pub fn due(
        &mut self,
        now: Timestamp,
        place: Option<(f64, f64)>,
        hour: Option<&Hour>,
        ahead: SignedDuration,
    ) -> Option<(Warning, Channels)> {
        if self.place != place {
            *self = Alerts {
                place,
                ..Alerts::default()
            };
        }
        let Some(hour) = hour else {
            self.dry_since = None;
            return None;
        };
        let near = hour
            .shower
            .filter(|shower| now.duration_until(shower.start) <= ahead);
        let Some(shower) = near else {
            let since = match self.dry_since {
                Some(since) if since <= now => since,
                _ => now,
            };
            self.dry_since = Some(since);
            if now.duration_since(since) >= REARM {
                self.told = Channels::default();
            }
            return None;
        };
        self.dry_since = None;
        if shower.start.duration_until(now) > STARTED_A_WHILE_AGO {
            self.told = Channels::BOTH;
            return None;
        }
        let untold = Channels {
            aloud: !self.told.aloud,
            written: !self.told.written,
        };
        (untold != Channels::default()).then(|| (Warning::of(&shower, now), untold))
    }

    /// `channels` told the shower.
    pub fn told(&mut self, channels: Channels) {
        self.told.aloud |= channels.aloud;
        self.told.written |= channels.written;
    }
}

/// What Telegram writes of `warning` at `town` (the name of the town of the
/// Weather row), its end in `zone`: « 🌧️ Pluie faible dans 15 minutes à
/// Brest, jusqu'à 19:00. », « 🌧️ Il commence à pleuvoir à Brest (pluie
/// forte). »
pub fn written(warning: Warning, town: &str, zone: &TimeZone) -> String {
    let at = if town.is_empty() {
        String::new()
    } else {
        format!(" à {town}")
    };
    let until = warning
        .end
        .map(|end| {
            let end = end.to_zoned(zone.clone()).strftime("%H:%M");
            format!(", jusqu'à {end}")
        })
        .unwrap_or_default();
    if warning.minutes == 0 {
        let words = warning.intensity.words(Language::French);
        format!("🌧️ Il commence à pleuvoir{at} ({words}){until}.")
    } else {
        let words = warning.intensity.capitalised(Language::French);
        format!("🌧️ {words} dans {} minutes{at}{until}.", warning.minutes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use meteofrance::rain::{Intensity, Shower};

    const FIFTEEN: SignedDuration = SignedDuration::from_mins(15);
    const BREST: Option<(f64, f64)> = Some((48.39, -4.49));

    fn at(minutes: i64) -> Timestamp {
        Timestamp::from_second(1_798_822_800 + minutes * 60).unwrap_or_default()
    }

    /// Rain from `start` (minutes after 18:00), or dry.
    fn hour(start: Option<i64>) -> Hour {
        Hour {
            shower: start.map(|start| Shower {
                start: at(start),
                intensity: Intensity::Light,
                end: None,
                strongest: Intensity::Light,
            }),
            last: at(start.unwrap_or(0) + 60),
        }
    }

    /// The minutes told at `now` by the channels `open` (the others left
    /// untold, as asleep or without a voice), rain from `start`.
    fn told(
        alerts: &mut Alerts,
        now: i64,
        start: Option<i64>,
        ahead: SignedDuration,
        open: Channels,
    ) -> Option<(u8, Channels)> {
        let (warning, untold) = alerts.due(at(now), BREST, Some(&hour(start)), ahead)?;
        let tell = Channels {
            aloud: untold.aloud && open.aloud,
            written: untold.written && open.written,
        };
        alerts.told(tell);
        (tell != Channels::default()).then_some((warning.minutes, tell))
    }

    fn both(alerts: &mut Alerts, now: i64, start: Option<i64>) -> Option<u8> {
        told(alerts, now, start, FIFTEEN, Channels::BOTH).map(|(minutes, _)| minutes)
    }

    #[test]
    fn once_a_shower_within_the_time_ahead() {
        let mut alerts = Alerts::default();
        // 20 minutes ahead: not yet; 15: told; then not again.
        assert_eq!(both(&mut alerts, 0, Some(20)), None);
        assert_eq!(both(&mut alerts, 5, Some(20)), Some(15));
        assert_eq!(both(&mut alerts, 10, Some(20)), None);
        assert_eq!(both(&mut alerts, 20, Some(20)), None);
        // Dry for 25 minutes, rain again: the same shower.
        for now in (25..=50).step_by(5) {
            assert_eq!(both(&mut alerts, now, None), None);
        }
        assert_eq!(both(&mut alerts, 55, Some(60)), None);
        // Dry for 30 minutes in a row: a new shower is told.
        for now in (60..=90).step_by(5) {
            assert_eq!(both(&mut alerts, now, None), None);
        }
        assert_eq!(both(&mut alerts, 95, Some(95)), Some(0));
    }

    /// Shower A over at 18:10; shower B seen far away from 18:15, near at
    /// 19:05: dry meanwhile, B is told.
    #[test]
    fn a_second_shower_seen_from_afar() {
        let mut alerts = Alerts::default();
        assert_eq!(both(&mut alerts, 0, Some(0)), Some(0));
        assert_eq!(both(&mut alerts, 5, Some(0)), None);
        for now in (15..=45).step_by(5) {
            assert_eq!(both(&mut alerts, now, Some(65)), None, "{now}");
        }
        assert_eq!(both(&mut alerts, 50, Some(65)), Some(15));
    }

    /// No forecast is not dry: the count starts over.
    #[test]
    fn no_forecast_is_not_dry() {
        let mut alerts = Alerts::default();
        assert_eq!(both(&mut alerts, 0, Some(0)), Some(0));
        for now in (5..=25).step_by(5) {
            both(&mut alerts, now, None);
        }
        assert_eq!(alerts.due(at(30), BREST, None, FIFTEEN), None);
        for now in (35..=60).step_by(5) {
            both(&mut alerts, now, None);
        }
        assert_eq!(both(&mut alerts, 60, Some(60)), None);
        for now in (65..=95).step_by(5) {
            both(&mut alerts, now, None);
        }
        assert_eq!(both(&mut alerts, 100, Some(100)), Some(0));
    }

    /// Asleep, or the voice not ready: not counted as told, told later;
    /// each channel on its own.
    #[test]
    fn each_channel_told_once_when_open() {
        let mut alerts = Alerts::default();
        let written = Channels {
            aloud: false,
            written: true,
        };
        let aloud = Channels {
            aloud: true,
            written: false,
        };
        let nothing = Channels::default();
        assert_eq!(told(&mut alerts, 0, Some(10), FIFTEEN, nothing), None);
        assert_eq!(
            told(&mut alerts, 0, Some(10), FIFTEEN, written),
            Some((10, written))
        );
        // The voice ready later: said then, Telegram not written again.
        assert_eq!(
            told(&mut alerts, 5, Some(10), FIFTEEN, Channels::BOTH),
            Some((5, aloud))
        );
        assert_eq!(both(&mut alerts, 10, Some(10)), None);
    }

    /// Raining for a while when the rabbit starts (or wakes up, or has its
    /// phrases at last): told without a word, for the whole shower; a
    /// shower just started is told.
    #[test]
    fn started_long_ago_not_told() {
        let mut alerts = Alerts::default();
        assert_eq!(both(&mut alerts, 60, Some(0)), None);
        assert_eq!(both(&mut alerts, 65, Some(0)), None);
        let mut alerts = Alerts::default();
        assert_eq!(both(&mut alerts, 6, Some(0)), None);
        // Within five minutes of its start: it starts.
        let mut alerts = Alerts::default();
        assert_eq!(both(&mut alerts, 4, Some(0)), Some(0));
        // Asleep at its start, awake a while later: nothing.
        let mut alerts = Alerts::default();
        let nothing = Channels::default();
        assert_eq!(told(&mut alerts, 0, Some(0), FIFTEEN, nothing), None);
        assert_eq!(both(&mut alerts, 10, Some(0)), None);
        assert_eq!(both(&mut alerts, 15, Some(0)), None);
    }

    /// Another town: the shower told in the first one does not silence the
    /// second.
    #[test]
    fn another_town_starts_over() {
        let mut alerts = Alerts::default();
        assert_eq!(both(&mut alerts, 0, Some(5)), Some(5));
        let nantes = Some((47.22, -1.55));
        let due = alerts.due(at(5), nantes, Some(&hour(Some(10))), FIFTEEN);
        assert_eq!(due.map(|(warning, _)| warning.minutes), Some(5));
    }

    /// The time ahead set (45 minutes); a clock that goes back.
    #[test]
    fn time_ahead_and_clock_back() {
        let mut alerts = Alerts::default();
        let ahead = SignedDuration::from_mins(45);
        let step = |alerts: &mut Alerts, now: i64, start: Option<i64>| {
            told(alerts, now, start, ahead, Channels::BOTH).map(|(minutes, _)| minutes)
        };
        assert_eq!(step(&mut alerts, 0, Some(50)), None);
        assert_eq!(step(&mut alerts, 5, Some(50)), Some(45));
        // Dry from 100, then the clock back to 0 (set again by the network):
        // counted from 0, a new shower told at 35.
        for now in [100, 0, 10, 20, 30] {
            assert_eq!(step(&mut alerts, now, None), None);
        }
        assert_eq!(step(&mut alerts, 35, Some(35)), Some(0));
        // Dry for less than 30 minutes: the same shower.
        for now in [40, 50, 60] {
            step(&mut alerts, now, None);
        }
        assert_eq!(step(&mut alerts, 65, Some(65)), None);
    }

    #[test]
    fn written_to_telegram() {
        let paris = TimeZone::get("Europe/Paris").unwrap_or(TimeZone::UTC);
        let warning = |minutes, intensity, end| Warning {
            minutes,
            intensity,
            end,
        };
        assert_eq!(
            written(warning(15, Intensity::Light, Some(at(60))), "Brest", &paris),
            "🌧️ Pluie faible dans 15 minutes à Brest, jusqu'à 19:00."
        );
        assert_eq!(
            written(warning(0, Intensity::Heavy, Some(at(60))), "Brest", &paris),
            "🌧️ Il commence à pleuvoir à Brest (pluie forte), jusqu'à 19:00."
        );
        assert_eq!(
            written(warning(5, Intensity::Moderate, None), "", &paris),
            "🌧️ Pluie modérée dans 5 minutes."
        );
    }
}
