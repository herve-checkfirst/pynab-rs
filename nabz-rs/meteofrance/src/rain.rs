//! The rain within the hour of Météo-France (`/rain`: metropolitan France
//! only), read and summed up the same way by nabz (the Weather service,
//! `/pluie` on Telegram) and nabweb-rs (the Weather card): [`forecast`]
//! gives the [`Hour`] to come, [`Kept`] keeps it a while.
//!
//! An answer has about nine slots: six of five minutes, then three of ten,
//! each with its start (`dt`) and its `rain`, from 1 (dry) to 4 (heavy).

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;

use crate::{Error, lenient};

/// How long the last slot lasts when there is no slot before it to tell.
const LONE_SLOT: SignedDuration = SignedDuration::from_mins(10);

/// The language of the summaries and of the phrases: French, else English.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    French,
    English,
}

impl Language {
    /// French when `french`, else English.
    pub fn french(french: bool) -> Language {
        if french {
            Language::French
        } else {
            Language::English
        }
    }
}

/// How hard it rains (`rain` of Météo-France above 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Intensity {
    Light,
    Moderate,
    Heavy,
}

impl Intensity {
    /// The intensity of a `rain` of Météo-France: None for dry (1) and for
    /// a value it does not give (0, a negative one); beyond 4, heavy.
    fn of(rain: i64) -> Option<Intensity> {
        match rain {
            2 => Some(Intensity::Light),
            3 => Some(Intensity::Moderate),
            4.. => Some(Intensity::Heavy),
            _ => None,
        }
    }

    /// « pluie faible », "light rain".
    pub fn words(self, language: Language) -> &'static str {
        match (self, language) {
            (Intensity::Light, Language::French) => "pluie faible",
            (Intensity::Moderate, Language::French) => "pluie modérée",
            (Intensity::Heavy, Language::French) => "pluie forte",
            (Intensity::Light, Language::English) => "light rain",
            (Intensity::Moderate, Language::English) => "moderate rain",
            (Intensity::Heavy, Language::English) => "heavy rain",
        }
    }

    /// [`Intensity::words`] at the start of a sentence: « Pluie faible ».
    pub fn capitalised(self, language: Language) -> &'static str {
        match (self, language) {
            (Intensity::Light, Language::French) => "Pluie faible",
            (Intensity::Moderate, Language::French) => "Pluie modérée",
            (Intensity::Heavy, Language::French) => "Pluie forte",
            (Intensity::Light, Language::English) => "Light rain",
            (Intensity::Moderate, Language::English) => "Moderate rain",
            (Intensity::Heavy, Language::English) => "Heavy rain",
        }
    }
}

/// A slot of the forecast: from `start` until the next slot, the rain it
/// has (None: dry).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Slot {
    start: Timestamp,
    rain: Option<Intensity>,
}

/// Where a forecast is, as Météo-France gives it (`position` of `/rain`
/// and of `/forecast`): whether it has the rain within the hour there.
#[derive(Debug, Default, Deserialize)]
pub struct Position {
    #[serde(default, deserialize_with = "lenient")]
    rain_product_available: Option<i64>,
}

/// Météo-France has the rain within the hour at the `position` of its
/// answer: its `rain_product_available` is 1 (null at La Réunion, absent…:
/// not here). The one test of « not here », with `/rain` answering 400
/// ([`forecast`]); the Weather service reads it in `/forecast`.
pub fn here(position: Option<&Position>) -> bool {
    position.and_then(|position| position.rain_product_available) == Some(1)
}

/// What is read of an answer of `/rain`; a field of another type than
/// expected is read as absent.
#[derive(Debug, Default, Deserialize)]
struct Answer {
    #[serde(default, deserialize_with = "lenient")]
    position: Option<Position>,
    #[serde(default, deserialize_with = "lenient")]
    forecast: Option<Vec<AnswerSlot>>,
}

#[derive(Debug, Deserialize)]
struct AnswerSlot {
    #[serde(default, deserialize_with = "lenient")]
    dt: Option<i64>,
    #[serde(default, deserialize_with = "lenient")]
    rain: Option<i64>,
}

impl Answer {
    /// The slots, in the order of time. A slot without a date is left out;
    /// one without its rain is dry (nothing is announced on a guess).
    fn slots(self) -> Vec<Slot> {
        let mut slots: Vec<Slot> = self
            .forecast
            .unwrap_or_default()
            .into_iter()
            .filter_map(|slot| {
                Some(Slot {
                    start: Timestamp::from_second(slot.dt?).ok()?,
                    rain: slot.rain.and_then(Intensity::of),
                })
            })
            .collect();
        slots.sort_by_key(|slot| slot.start);
        slots
    }
}

/// The rain within the hour at `place` (latitude, longitude) at `now`, from
/// `api` ([`crate::API`], a fake one in the tests). Out of metropolitan
/// France ([`here`], or `/rain` answering 400): [`Error::NotHere`]; no slot
/// left in the answer: [`Error::Invalid`].
pub async fn forecast(
    http: &reqwest::Client,
    api: &str,
    place: (f64, f64),
    now: Timestamp,
) -> Result<Hour, Error> {
    let answer: Answer = match crate::get_at(http, api, "rain", place).await {
        Err(Error::Status(400)) => return Err(Error::NotHere),
        answer => answer?,
    };
    if !here(answer.position.as_ref()) {
        return Err(Error::NotHere);
    }
    Hour::of(&answer.slots(), now).ok_or(Error::Invalid)
}

/// The first shower of the hour to come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shower {
    /// When it starts (perhaps already past: it rains).
    pub start: Timestamp,
    /// How hard, at its start.
    pub intensity: Intensity,
    /// When it stops: the start of the first dry slot after it. None: not
    /// within the forecast.
    pub end: Option<Timestamp>,
    /// How hard at its heaviest.
    pub strongest: Intensity,
}

/// The hour to come, as a forecast tells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hour {
    /// None: dry all the hour.
    pub shower: Option<Shower>,
    /// The end of the forecast: the end of its last slot.
    pub last: Timestamp,
}

impl Hour {
    /// The hour of `slots` at `now`, the slots over left out: a slot ends
    /// where the next one starts, the last one lasts as long as the one
    /// before it (ten minutes when alone). None: no slot left (an empty
    /// forecast, an old one, or one dated beyond the calendar).
    fn of(slots: &[Slot], now: Timestamp) -> Option<Hour> {
        let last_length = match slots {
            [.., before, last] => last.start.duration_since(before.start),
            _ => LONE_SLOT,
        };
        let last = slots.last()?.start.checked_add(last_length).ok()?;
        let ends = slots.iter().skip(1).map(|slot| slot.start).chain([last]);
        let ahead: Vec<Slot> = slots
            .iter()
            .zip(ends)
            .filter(|(_, end)| *end > now)
            .map(|(slot, _)| *slot)
            .collect();
        if ahead.is_empty() {
            return None;
        }
        let shower = ahead
            .iter()
            .position(|slot| slot.rain.is_some())
            .and_then(|first| {
                let wet = &ahead[first..];
                let dry = wet.iter().position(|slot| slot.rain.is_none());
                let wet = dry.map_or(wet, |dry| &wet[..dry]);
                Some(Shower {
                    start: wet.first()?.start,
                    intensity: wet.first()?.rain?,
                    end: dry
                        .and_then(|dry| ahead.get(first + dry))
                        .map(|slot| slot.start),
                    strongest: wet.iter().filter_map(|slot| slot.rain).max()?,
                })
            });
        Some(Hour { shower, last })
    }

    /// The minutes until the rain at `now`, as the rabbit says them
    /// ([`Warning::minutes`]); None: dry all the hour.
    pub fn minutes(&self, now: Timestamp) -> Option<u8> {
        self.shower.map(|shower| minutes_until(shower.start, now))
    }

    /// The hour in a sentence, the times in `zone` (that of the rabbit):
    /// « Pas de pluie prévue. », « Pluie modérée en ce moment, jusqu'à
    /// 18:30. », « Sec jusqu'à 18:10, puis pluie faible jusqu'à 19:00. »
    /// Shown after a title (« Pluie dans l'heure à Brest »).
    pub fn summary(&self, now: Timestamp, zone: &TimeZone, language: Language) -> String {
        let time = |at: Timestamp| at.to_zoned(zone.clone()).strftime("%H:%M").to_string();
        let french = language == Language::French;
        let Some(shower) = self.shower else {
            return if french {
                "Pas de pluie prévue."
            } else {
                "No rain expected."
            }
            .to_owned();
        };
        let (start, last) = (time(shower.start), time(self.last));
        let mut summary = match (shower.start <= now, shower.end.map(time), french) {
            (true, Some(end), true) => {
                format!(
                    "{} en ce moment, jusqu'à {end}.",
                    shower.intensity.capitalised(language)
                )
            }
            (true, Some(end), false) => {
                format!(
                    "{} now, until {end}.",
                    shower.intensity.capitalised(language)
                )
            }
            (true, None, true) => format!(
                "{} en ce moment, au moins jusqu'à {last}.",
                shower.intensity.capitalised(language)
            ),
            (true, None, false) => format!(
                "{} now, until at least {last}.",
                shower.intensity.capitalised(language)
            ),
            (false, Some(end), true) => format!(
                "Sec jusqu'à {start}, puis {} jusqu'à {end}.",
                shower.intensity.words(language)
            ),
            (false, Some(end), false) => format!(
                "Dry until {start}, then {} until {end}.",
                shower.intensity.words(language)
            ),
            (false, None, true) => format!(
                "Sec jusqu'à {start}, puis {}, au moins jusqu'à {last}.",
                shower.intensity.words(language)
            ),
            (false, None, false) => format!(
                "Dry until {start}, then {}, until at least {last}.",
                shower.intensity.words(language)
            ),
        };
        if shower.strongest > shower.intensity {
            let strongest = shower.strongest.words(language);
            summary.push_str(&if french {
                format!(" Au plus fort : {strongest}.")
            } else {
                format!(" At its heaviest: {strongest}.")
            });
        }
        summary
    }
}

/// What [`Kept`] keeps: the answer for a place, read at a time.
#[derive(Debug, Clone, Copy)]
struct KeptHour {
    place: (f64, f64),
    at: Timestamp,
    /// An hour, or [`Error::NotHere`] ([`worth_keeping`]).
    answer: Result<Hour, Error>,
}

/// An answer worth keeping: an hour, or « not here »; another error (down,
/// not understood) is asked again.
fn worth_keeping(answer: &Result<Hour, Error>) -> bool {
    matches!(answer, Ok(_) | Err(Error::NotHere))
}

/// The hour to come of a place, kept a while: the Weather service of nabz
/// shares the one it reads with `/pluie`, the Weather card keeps its own.
/// One request at a time: a second caller waits for the answer of the
/// first, then reads it. « Not here » is kept as long as the place.
#[derive(Debug, Default)]
pub struct Kept(tokio::sync::Mutex<Option<KeptHour>>);

impl Kept {
    /// Keeps `answer`, read at `at` for `place`, if [`worth_keeping`].
    pub async fn keep(&self, place: (f64, f64), at: Timestamp, answer: Result<Hour, Error>) {
        if worth_keeping(&answer) {
            *self.0.lock().await = Some(KeptHour { place, at, answer });
        }
    }

    /// What is kept for `place` at `now`: an hour read less than `max_age`
    /// ago, or « not here »; no request.
    pub async fn peek(
        &self,
        place: (f64, f64),
        max_age: SignedDuration,
        now: Timestamp,
    ) -> Option<Result<Hour, Error>> {
        let kept = (*self.0.lock().await)?;
        fresh(&kept, place, max_age, now).then_some(kept.answer)
    }

    /// The hour to come at `place` at `now`: the one kept ([`Kept::peek`]),
    /// else asked of `api` ([`forecast`]) and kept.
    pub async fn hour(
        &self,
        http: &reqwest::Client,
        api: &str,
        place: (f64, f64),
        max_age: SignedDuration,
        now: Timestamp,
    ) -> Result<Hour, Error> {
        let mut kept = self.0.lock().await;
        if let Some(hour) = (*kept).filter(|hour| fresh(hour, place, max_age, now)) {
            return hour.answer;
        }
        let answer = forecast(http, api, place, now).await;
        if worth_keeping(&answer) {
            *kept = Some(KeptHour {
                place,
                at: now,
                answer,
            });
        }
        answer
    }
}

/// `kept` still answers for `place` at `now`: « not here », or an hour less
/// than `max_age` old (read later than `now`: the clock went back, old).
fn fresh(kept: &KeptHour, place: (f64, f64), max_age: SignedDuration, now: Timestamp) -> bool {
    kept.place == place
        && (kept.answer == Err(Error::NotHere)
            || (kept.at <= now && now.duration_since(kept.at) < max_age))
}

/// The phrases the rabbit says of the rain to come, the voices to prepare:
/// it starts now, then in 5, 10… 45 minutes ([`Warning::phrase`]).
const FRENCH_PHRASES: [&str; 10] = [
    "Il commence à pleuvoir.",
    "Il va pleuvoir dans 5 minutes.",
    "Il va pleuvoir dans 10 minutes.",
    "Il va pleuvoir dans 15 minutes.",
    "Il va pleuvoir dans 20 minutes.",
    "Il va pleuvoir dans 25 minutes.",
    "Il va pleuvoir dans 30 minutes.",
    "Il va pleuvoir dans 35 minutes.",
    "Il va pleuvoir dans 40 minutes.",
    "Il va pleuvoir dans 45 minutes.",
];
const ENGLISH_PHRASES: [&str; 10] = [
    "It is starting to rain.",
    "It will rain in 5 minutes.",
    "It will rain in 10 minutes.",
    "It will rain in 15 minutes.",
    "It will rain in 20 minutes.",
    "It will rain in 25 minutes.",
    "It will rain in 30 minutes.",
    "It will rain in 35 minutes.",
    "It will rain in 40 minutes.",
    "It will rain in 45 minutes.",
];

/// The phrases of the rain in `language`, the voices to prepare.
pub fn phrases(language: Language) -> [&'static str; 10] {
    match language {
        Language::French => FRENCH_PHRASES,
        Language::English => ENGLISH_PHRASES,
    }
}

/// Within this long, the rain is said to start now.
const STARTING: SignedDuration = SignedDuration::from_mins(2);
/// The furthest rain announced (minutes).
pub const FURTHEST_MINUTES: u8 = 45;

/// The minutes until `start` at `now`, as the rabbit says them: rounded to
/// the nearest multiple of 5, from 5 to [`FURTHEST_MINUTES`]; 0 within
/// [`STARTING`], or once it rains.
fn minutes_until(start: Timestamp, now: Timestamp) -> u8 {
    let wait = now.duration_until(start);
    if wait <= STARTING {
        return 0;
    }
    let fives = (wait.as_secs() + 150) / 300;
    u8::try_from(fives * 5)
        .unwrap_or(FURTHEST_MINUTES)
        .clamp(5, FURTHEST_MINUTES)
}

/// What the rabbit announces of the rain to come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Warning {
    /// In how many minutes it rains: 0 (it starts), or 5 to 45, a multiple
    /// of 5.
    pub minutes: u8,
    /// How hard, at its start.
    pub intensity: Intensity,
    /// When it stops, if the forecast tells.
    pub end: Option<Timestamp>,
}

impl Warning {
    /// The warning of `shower` at `now`.
    pub fn of(shower: &Shower, now: Timestamp) -> Warning {
        Warning {
            minutes: minutes_until(shower.start, now),
            intensity: shower.intensity,
            end: shower.end,
        }
    }

    /// The phrase the rabbit says (one of [`phrases`]).
    pub fn phrase(self, language: Language) -> &'static str {
        phrases(language)[usize::from(self.minutes.min(FURTHEST_MINUTES) / 5)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 18:00 in Paris, on 1 January 2027.
    const SIX_PM: i64 = 1_798_822_800;

    fn paris() -> TimeZone {
        TimeZone::get("Europe/Paris").unwrap_or(TimeZone::UTC)
    }

    fn at(minutes: i64) -> Timestamp {
        Timestamp::from_second(SIX_PM + minutes * 60).unwrap_or_default()
    }

    /// A light shower starting `seconds` after 18:00, seen at 18:00.
    fn warning_in(seconds: i64) -> Warning {
        let shower = Shower {
            start: Timestamp::from_second(SIX_PM + seconds).unwrap_or_default(),
            intensity: Intensity::Light,
            end: None,
            strongest: Intensity::Light,
        };
        Warning::of(&shower, at(0))
    }

    #[test]
    fn warnings_rounded_to_five_minutes() {
        let minutes = |seconds: i64| warning_in(seconds).minutes;
        assert_eq!(minutes(-600), 0);
        assert_eq!(minutes(0), 0);
        assert_eq!(minutes(120), 0);
        assert_eq!(minutes(121), 5);
        assert_eq!(minutes(7 * 60 + 29), 5);
        assert_eq!(minutes(7 * 60 + 30), 10);
        assert_eq!(minutes(14 * 60), 15);
        assert_eq!(minutes(17 * 60 + 29), 15);
        assert_eq!(minutes(44 * 60), 45);
        assert_eq!(minutes(58 * 60), 45);
    }

    #[test]
    fn a_phrase_for_each_warning() {
        let said = |seconds: i64, language| warning_in(seconds).phrase(language);
        assert_eq!(said(0, Language::French), "Il commence à pleuvoir.");
        assert_eq!(said(0, Language::English), "It is starting to rain.");
        assert_eq!(
            said(15 * 60, Language::French),
            "Il va pleuvoir dans 15 minutes."
        );
        assert_eq!(
            said(45 * 60, Language::English),
            "It will rain in 45 minutes."
        );
        // Every warning has its phrase, each phrase once; beyond 45
        // minutes (not made by `Warning::of`), the furthest.
        for language in [Language::French, Language::English] {
            let all = phrases(language);
            for (index, phrase) in all.iter().enumerate() {
                let warning = Warning {
                    minutes: u8::try_from(index * 5).unwrap_or_default(),
                    intensity: Intensity::Heavy,
                    end: None,
                };
                assert_eq!(warning.phrase(language), *phrase);
                assert_eq!(all.iter().filter(|other| *other == phrase).count(), 1);
            }
            let beyond = Warning {
                minutes: 200,
                intensity: Intensity::Heavy,
                end: None,
            };
            assert_eq!(beyond.phrase(language), all[9]);
        }
    }

    /// The slots of an answer as Météo-France writes it: six of five
    /// minutes from 18:00, then three of ten, with these `rain`s.
    fn slots(rains: [i64; 9]) -> Vec<Slot> {
        let starts = [0, 5, 10, 15, 20, 25, 30, 40, 50];
        let forecast: Vec<_> = starts
            .iter()
            .zip(rains)
            .map(|(minutes, rain)| json!({"dt": SIX_PM + minutes * 60, "rain": rain, "desc": "x"}))
            .collect();
        read(
            json!({"position": {"rain_product_available": 1}, "updated_on": SIX_PM,
                    "quality": 0, "forecast": forecast}),
        )
    }

    fn read(answer: serde_json::Value) -> Vec<Slot> {
        serde_json::from_value::<Answer>(answer)
            .unwrap_or_default()
            .slots()
    }

    fn summary(hour: Option<Hour>, now: Timestamp, language: Language) -> String {
        hour.map(|hour| hour.summary(now, &paris(), language))
            .unwrap_or_default()
    }

    fn french(hour: Option<Hour>, now: Timestamp) -> String {
        summary(hour, now, Language::French)
    }

    #[test]
    fn intensities() {
        assert_eq!(Intensity::of(1), None);
        assert_eq!(Intensity::of(0), None);
        assert_eq!(Intensity::of(-3), None);
        assert_eq!(Intensity::of(2), Some(Intensity::Light));
        assert_eq!(Intensity::of(3), Some(Intensity::Moderate));
        assert_eq!(Intensity::of(4), Some(Intensity::Heavy));
        assert_eq!(Intensity::of(9), Some(Intensity::Heavy));
        assert!(Intensity::Heavy > Intensity::Light);
        assert_eq!(
            Intensity::Moderate.words(Language::English),
            "moderate rain"
        );
        assert_eq!(
            Intensity::Moderate.capitalised(Language::French),
            "Pluie modérée"
        );
    }

    #[test]
    fn dry_all_the_hour() {
        let hour = Hour::of(&slots([1; 9]), at(0));
        assert_eq!(
            hour,
            Some(Hour {
                shower: None,
                last: at(60)
            })
        );
        assert_eq!(hour.and_then(|hour| hour.minutes(at(0))), None);
        assert_eq!(french(hour, at(0)), "Pas de pluie prévue.");
        assert_eq!(summary(hour, at(0), Language::English), "No rain expected.");
    }

    #[test]
    fn rain_from_the_first_slot() {
        let now = at(2);
        let hour = Hour::of(&slots([3, 3, 2, 2, 1, 1, 1, 1, 1]), now);
        assert_eq!(
            hour.and_then(|hour| hour.shower),
            Some(Shower {
                start: at(0),
                intensity: Intensity::Moderate,
                end: Some(at(20)),
                strongest: Intensity::Moderate,
            })
        );
        assert_eq!(hour.and_then(|hour| hour.minutes(now)), Some(0));
        assert_eq!(
            french(hour, now),
            "Pluie modérée en ce moment, jusqu'à 18:20."
        );
        assert_eq!(
            summary(hour, now, Language::English),
            "Moderate rain now, until 18:20."
        );
        // Raining until the end of the forecast: its last time.
        let hour = Hour::of(&slots([2; 9]), now);
        assert_eq!(hour.and_then(|hour| hour.shower?.end), None);
        assert_eq!(
            french(hour, now),
            "Pluie faible en ce moment, au moins jusqu'à 19:00."
        );
        assert_eq!(
            summary(hour, now, Language::English),
            "Light rain now, until at least 19:00."
        );
    }

    #[test]
    fn rain_later() {
        let hour = Hour::of(&slots([1, 1, 2, 2, 1, 1, 1, 1, 1]), at(0));
        assert_eq!(hour.and_then(|hour| hour.minutes(at(0))), Some(10));
        assert_eq!(
            french(hour, at(0)),
            "Sec jusqu'à 18:10, puis pluie faible jusqu'à 18:20."
        );
        assert_eq!(
            summary(hour, at(0), Language::English),
            "Dry until 18:10, then light rain until 18:20."
        );
        // Until the end of the forecast.
        let hour = Hour::of(&slots([1, 1, 1, 1, 1, 1, 1, 4, 4]), at(0));
        assert_eq!(
            french(hour, at(0)),
            "Sec jusqu'à 18:40, puis pluie forte, au moins jusqu'à 19:00."
        );
        assert_eq!(
            summary(hour, at(0), Language::English),
            "Dry until 18:40, then heavy rain, until at least 19:00."
        );
    }

    /// The first shower, its end and its heaviest; a heavier second
    /// shower is not said of the first.
    #[test]
    fn rain_that_stops_then_comes_again() {
        let hour = Hour::of(&slots([2, 1, 1, 4, 4, 1, 1, 1, 1]), at(0));
        assert_eq!(
            hour.and_then(|hour| hour.shower),
            Some(Shower {
                start: at(0),
                intensity: Intensity::Light,
                end: Some(at(5)),
                strongest: Intensity::Light,
            })
        );
        assert_eq!(
            french(hour, at(0)),
            "Pluie faible en ce moment, jusqu'à 18:05."
        );
        // A shower that grows heavier.
        let hour = Hour::of(&slots([1, 2, 4, 3, 1, 1, 1, 1, 1]), at(0));
        assert_eq!(
            french(hour, at(0)),
            "Sec jusqu'à 18:05, puis pluie faible jusqu'à 18:20. Au plus fort : pluie forte."
        );
        assert_eq!(
            summary(hour, at(0), Language::English),
            "Dry until 18:05, then light rain until 18:20. At its heaviest: heavy rain."
        );
    }

    /// The last three slots last ten minutes: the last one too.
    #[test]
    fn slots_of_ten_minutes() {
        let rains = [1, 1, 1, 1, 1, 1, 1, 1, 3];
        let hour = Hour::of(&slots(rains), at(59));
        assert_eq!(
            hour.and_then(|hour| hour.shower).map(|shower| shower.start),
            Some(at(50))
        );
        assert_eq!(hour.and_then(|hour| hour.minutes(at(59))), Some(0));
        // The last slot is over at 19:00.
        assert_eq!(Hour::of(&slots(rains), at(60)), None);
        // In the middle of a slot of ten minutes: still ahead.
        let hour = Hour::of(&slots([1, 1, 1, 1, 1, 1, 1, 2, 1]), at(45));
        assert_eq!(hour.and_then(|hour| hour.minutes(at(45))), Some(0));
        assert_eq!(
            french(hour, at(45)),
            "Pluie faible en ce moment, jusqu'à 18:50."
        );
    }

    /// Slots over are left out: the rain of 18:00 is gone at 18:07.
    #[test]
    fn slots_in_the_past() {
        let rains = [4, 1, 1, 1, 1, 1, 1, 1, 1];
        let hour = Hour::of(&slots(rains), at(7));
        assert_eq!(hour.map(|hour| hour.shower), Some(None));
        // Just before the end of the first slot: it rains still.
        let hour = Hour::of(&slots(rains), at(4));
        assert_eq!(hour.and_then(|hour| hour.minutes(at(4))), Some(0));
        // A forecast of yesterday: nothing left.
        assert_eq!(Hour::of(&slots(rains), at(24 * 60)), None);
    }

    #[test]
    fn empty_or_odd_answers() {
        assert!(read(json!({})).is_empty());
        assert!(read(json!({"forecast": null})).is_empty());
        assert!(read(json!({"forecast": "none"})).is_empty());
        assert!(read(json!({"forecast": []})).is_empty());
        assert_eq!(Hour::of(&[], at(0)), None);
        // A slot without a date is left out; without its rain, dry.
        let odd = read(json!({"forecast": [
            {"dt": SIX_PM + 600, "rain": 3},
            {"rain": 4},
            {"dt": "soon", "rain": 4},
            {"dt": SIX_PM, "rain": null},
            {"dt": SIX_PM + 300},
        ]}));
        assert_eq!(
            odd,
            [
                Slot {
                    start: at(0),
                    rain: None
                },
                Slot {
                    start: at(5),
                    rain: None
                },
                Slot {
                    start: at(10),
                    rain: Some(Intensity::Moderate)
                },
            ]
        );
        // A lone slot lasts ten minutes.
        let lone = read(json!({"forecast": [{"dt": SIX_PM, "rain": 2}]}));
        assert!(Hour::of(&lone, at(9)).is_some());
        assert_eq!(Hour::of(&lone, at(10)), None);
    }

    #[test]
    fn here_by_the_position() {
        let position = |value: serde_json::Value| {
            serde_json::from_value::<Answer>(json!({"position": value}))
                .unwrap_or_default()
                .position
        };
        assert!(here(
            position(json!({"rain_product_available": 1})).as_ref()
        ));
        // La Réunion: null (and /rain answers 400).
        for elsewhere in [
            json!({"rain_product_available": null}),
            json!({"rain_product_available": 0}),
            json!({"rain_product_available": "1"}),
            json!({}),
            json!(null),
        ] {
            assert!(!here(position(elsewhere.clone()).as_ref()), "{elsewhere}");
        }
        assert!(!here(None));
    }

    /// Serves `answers` in turn (status, then the body of a JSON), one a
    /// connection, and counts the requests.
    async fn serve(
        answers: Vec<(u16, String)>,
    ) -> anyhow::Result<(String, std::sync::Arc<std::sync::atomic::AtomicUsize>)> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let api = format!("http://{}", listener.local_addr()?);
        let asked = std::sync::Arc::new(AtomicUsize::new(0));
        let counted = std::sync::Arc::clone(&asked);
        tokio::spawn(async move {
            for (status, body) in answers {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                counted.fetch_add(1, Ordering::SeqCst);
                let mut request = Vec::new();
                let mut byte = [0; 1];
                while !request.ends_with(b"\r\n\r\n") {
                    match socket.read(&mut byte).await {
                        Ok(1) => request.push(byte[0]),
                        _ => break,
                    }
                }
                let answer = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(answer.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });
        Ok((api, asked))
    }

    /// Dry from 18:00 to 19:00, in slots of five minutes.
    fn dry_answer(available: i64) -> String {
        let forecast: Vec<_> = (0..12)
            .map(|slot| json!({"dt": SIX_PM + slot * 300, "rain": 1}))
            .collect();
        json!({"position": {"rain_product_available": available}, "forecast": forecast}).to_string()
    }

    const PLACE: (f64, f64) = (48.39, -4.49);

    #[tokio::test]
    async fn forecasts_here_and_elsewhere() -> anyhow::Result<()> {
        let http = reqwest::Client::new();
        let (api, _) = serve(vec![
            (200, dry_answer(1)),
            (400, String::new()),
            (200, dry_answer(0)),
            (
                200,
                json!({"position": {"rain_product_available": 1}}).to_string(),
            ),
            (503, String::new()),
        ])
        .await?;
        let hour = forecast(&http, &api, PLACE, at(1)).await;
        assert_eq!(hour.map(|hour| hour.shower), Ok(None));
        assert_eq!(
            forecast(&http, &api, PLACE, at(1)).await,
            Err(Error::NotHere)
        );
        assert_eq!(
            forecast(&http, &api, PLACE, at(1)).await,
            Err(Error::NotHere)
        );
        assert_eq!(
            forecast(&http, &api, PLACE, at(1)).await,
            Err(Error::Invalid)
        );
        assert_eq!(
            forecast(&http, &api, PLACE, at(1)).await,
            Err(Error::Status(503))
        );
        Ok(())
    }

    /// Kept: asked once while fresh; again once old, for another place, or
    /// after an error; « not here » kept as long as the place.
    #[tokio::test]
    async fn kept_a_while() -> anyhow::Result<()> {
        use std::sync::atomic::Ordering;
        let http = reqwest::Client::new();
        let (api, asked) = serve(vec![
            (200, dry_answer(1)),
            (200, dry_answer(1)),
            (503, String::new()),
            (200, dry_answer(1)),
            (400, String::new()),
        ])
        .await?;
        let kept = Kept::default();
        let ten = SignedDuration::from_mins(10);
        for _ in 0..20 {
            assert!(kept.hour(&http, &api, PLACE, ten, at(1)).await.is_ok());
        }
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        assert!(kept.peek(PLACE, ten, at(10)).await.is_some());
        assert!(kept.peek(PLACE, ten, at(11)).await.is_none());
        // The clock back: old.
        assert!(kept.peek(PLACE, ten, at(0)).await.is_none());
        assert!(kept.peek((0.0, 0.0), ten, at(1)).await.is_none());
        // Old: asked again.
        assert!(kept.hour(&http, &api, PLACE, ten, at(12)).await.is_ok());
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        // An error is not kept: the hour of 18:12 stays.
        kept.keep(PLACE, at(13), Err(Error::Unreachable)).await;
        assert!(kept.peek(PLACE, ten, at(13)).await.is_some());
        // Another place: asked, the error not kept, asked again.
        let brest = (48.0, -4.0);
        let down = kept.hour(&http, &api, brest, ten, at(13)).await;
        assert_eq!(down, Err(Error::Status(503)));
        assert!(kept.hour(&http, &api, brest, ten, at(13)).await.is_ok());
        assert_eq!(asked.load(Ordering::SeqCst), 4);
        // Not here: kept however old.
        let elsewhere = (46.2, 6.1);
        let refused = kept.hour(&http, &api, elsewhere, ten, at(14)).await;
        assert_eq!(refused, Err(Error::NotHere));
        assert_eq!(
            kept.peek(elsewhere, ten, at(24 * 60)).await,
            Some(Err(Error::NotHere))
        );
        assert_eq!(asked.load(Ordering::SeqCst), 5);
        Ok(())
    }
}
