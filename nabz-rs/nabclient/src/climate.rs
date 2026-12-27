//! The temperature and the humidity of the room (nabz 1.12): the Si70xx of
//! the board (a Si7020 or a Si7021 at 0x40), read once a minute by nabd-rs
//! and told in `hardware.climate` of its `gestalt` answer. Shared by nabd-rs,
//! which writes it, nabz (history, alerts, /etat, the announcement) and
//! nabweb-rs (the Room section of the Rabbit page): one shape, one
//! correction, in one place.
//!
//! ```json
//! "climate": null                  // no sensor (pynab's nabd: no field)
//! "climate": {"reading": null}     // a sensor, no measure in the last 3 minutes
//! "climate": {"reading": {
//!   "temperature": 20.4, "humidity": 61.0,               // the room, corrected
//!   "board_temperature": 28.1, "board_humidity": 38.45,  // the board, raw
//!   "temperature_offset": -7.7, "humidity_offset": 0.0, "settled": true, "age": 23}}
//! ```
//!
//! The board is warmer than the room (the Pi, the amplifier): its
//! temperature is corrected by an offset, and its humidity recomputed at the
//! temperature of the room, the dew point kept ([`room`]). The database is
//! what counts: nabz and nabweb-rs correct the board themselves with the
//! correction of `nabd_climate`, whenever nabd-rs read it; the room of
//! `gestalt` is for the other clients of the protocol.

use std::ops::RangeInclusive;

use serde_json::Value;

use crate::command;

/// The offset of the temperature of a rabbit that nobody corrected (°C):
/// measured on one rabbit, beside a thermometer, after a week switched on.
pub const DEFAULT_TEMPERATURE_OFFSET: f64 = -7.7;
/// The offset of the raw humidity of the board that nobody corrected (points
/// of relative humidity): none until a second board shows the bias of the
/// first one.
pub const DEFAULT_HUMIDITY_OFFSET: f64 = 0.0;
/// The offsets the settings accept (°C, as the CHECK of `nabd_climate`).
pub const TEMPERATURE_OFFSET_RANGE: RangeInclusive<f64> = -25.0..=5.0;
/// The offsets of the humidity the settings accept (points).
pub const HUMIDITY_OFFSET_RANGE: RangeInclusive<f64> = -30.0..=30.0;
/// The humidity a thermometer of the room may show (%), to be taken.
pub const REFERENCE_HUMIDITY: RangeInclusive<f64> = 5.0..=95.0;
/// After the Pi starts, the board warms up for that long (s): the correction
/// is wrong meanwhile, the reading is not "settled" (nothing kept in the
/// history, no alert). The time since the system started, not nabd-rs: an
/// update does not cool the board down.
pub const WARMUP_S: u64 = 45 * 60;
/// A measure older than this is no reading (s): the sensor stopped answering.
pub const STALE_S: u64 = 3 * 60;
/// The thresholds of the air, by default (% of relative humidity).
pub const DEFAULT_TOO_DRY: i16 = 30;
pub const DEFAULT_TOO_HUMID: i16 = 70;
/// The thresholds the settings accept, and the gap they keep between them
/// (as the CHECK of `nabd_climate`).
pub const TOO_DRY_RANGE: RangeInclusive<i16> = 10..=60;
pub const TOO_HUMID_RANGE: RangeInclusive<i16> = 40..=90;
pub const THRESHOLD_GAP: i16 = 10;
/// `nabweatherd_config.unit` when the weather is in °F (pynab's
/// `Unit.FAHRENHEIT`; 1 is Celsius): the room too, in the pages and in the
/// voice.
pub const FAHRENHEIT: i32 = 2;
/// The intent of the asr_event of the action `climate` of a gesture (sent by
/// nabd-rs, answered by nabz).
pub const INTENT: &str = "nabz/climate";
/// What the rabbit says of the room (the announcement, the alerts) waits for
/// its turn this long at most (minutes).
pub const SAID_WITHIN_MINUTES: i64 = 10;
/// The temperatures the rabbit can say (the sounds of the weather,
/// `nabweatherd/temp/<n>.mp3`), in its unit.
pub const SPOKEN: RangeInclusive<i64> = -25..=115;

/// The constants of the Magnus formula (over water, °C).
const MAGNUS_A: f64 = 17.62;
const MAGNUS_B: f64 = 243.12;

/// What the chip measures on the board.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Board {
    /// °C.
    pub temperature: f64,
    /// % of relative humidity.
    pub humidity: f64,
}

/// The room, corrected.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    /// °C.
    pub temperature: f64,
    /// % of relative humidity.
    pub humidity: f64,
}

/// The correction of a rabbit (table `nabd_climate`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Correction {
    /// Added to the temperature of the board (°C).
    pub temperature_offset: f64,
    /// Added to the raw humidity of the board (points), before the humidity
    /// of the room is worked out.
    pub humidity_offset: f64,
}

impl Default for Correction {
    fn default() -> Self {
        Correction {
            temperature_offset: DEFAULT_TEMPERATURE_OFFSET,
            humidity_offset: DEFAULT_HUMIDITY_OFFSET,
        }
    }
}

impl Correction {
    /// From the columns of `nabd_climate`: NULL is the default.
    pub fn of_columns(temperature_offset: Option<f32>, humidity_offset: Option<f32>) -> Correction {
        Correction {
            temperature_offset: temperature_offset.map_or(DEFAULT_TEMPERATURE_OFFSET, f64::from),
            humidity_offset: humidity_offset.map_or(DEFAULT_HUMIDITY_OFFSET, f64::from),
        }
    }
}

/// The pressure of saturated water vapour at `temperature` (°C), in hPa.
fn saturation(temperature: f64) -> f64 {
    6.112 * (MAGNUS_A * temperature / (MAGNUS_B + temperature)).exp()
}

/// The room from the board: the temperature plus the offset; the humidity
/// of the board (plus its offset) recomputed at that temperature with the
/// same dew point, that is the same pressure of water vapour. Every
/// humidity bounded to 0..100 (the chip may read a little outside).
pub fn room(board: Board, correction: Correction) -> Room {
    let temperature = board.temperature + correction.temperature_offset;
    let raw = (board.humidity + correction.humidity_offset).clamp(0.0, 100.0);
    let humidity = raw * saturation(board.temperature) / saturation(temperature);
    Room {
        temperature,
        humidity: humidity.clamp(0.0, 100.0),
    }
}

/// Why a correction typed on the Rabbit page is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// No temperature given.
    NoTemperature,
    /// The offset it makes is outside [`TEMPERATURE_OFFSET_RANGE`]: a typo, most likely.
    TemperatureTooFar,
    /// A humidity outside [`REFERENCE_HUMIDITY`].
    HumidityOutOfRange,
    /// The offset of the humidity it makes is outside
    /// [`HUMIDITY_OFFSET_RANGE`].
    HumidityTooFar,
    /// A humidity without the temperature: its offset needs both.
    HumidityWithoutTemperature,
}

/// Rounded to a tenth.
fn tenth(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

/// The correction that makes the room read what a thermometer beside the
/// rabbit shows: `temperature` (°C), and, if it shows it, `humidity` (%),
/// with `board` measured now. The offset first, to a tenth of a degree; then
/// the offset of the humidity that gives back `humidity` at the corrected
/// temperature. Without `humidity`, the offset of the humidity of `current`
/// stays.
pub fn correction_from_reference(
    board: Board,
    temperature: Option<f64>,
    humidity: Option<f64>,
    current: Correction,
) -> Result<Correction, Refusal> {
    let Some(temperature) = temperature else {
        return Err(if humidity.is_some() {
            Refusal::HumidityWithoutTemperature
        } else {
            Refusal::NoTemperature
        });
    };
    let offset = tenth(temperature - board.temperature);
    if !TEMPERATURE_OFFSET_RANGE.contains(&offset) {
        return Err(Refusal::TemperatureTooFar);
    }
    let humidity_offset = match humidity {
        None => current.humidity_offset,
        Some(humidity) if !REFERENCE_HUMIDITY.contains(&humidity) => {
            return Err(Refusal::HumidityOutOfRange);
        }
        Some(humidity) => {
            let room = board.temperature + offset;
            let raw = humidity * saturation(room) / saturation(board.temperature);
            let humidity_offset = tenth(raw - board.humidity);
            if !HUMIDITY_OFFSET_RANGE.contains(&humidity_offset) {
                return Err(Refusal::HumidityTooFar);
            }
            humidity_offset
        }
    };
    Ok(Correction {
        temperature_offset: offset,
        humidity_offset,
    })
}

/// A reading of `hardware.climate`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub room: Room,
    pub board: Board,
    /// The correction applied.
    pub correction: Correction,
    /// The Pi runs for long enough ([`WARMUP_S`]): the correction holds.
    pub settled: bool,
    /// How old the measure is (s).
    pub age_s: u64,
}

impl Reading {
    /// The reading of `board`, corrected by `correction`.
    pub fn new(board: Board, correction: Correction, settled: bool, age_s: u64) -> Reading {
        Reading {
            room: room(board, correction),
            board,
            correction,
            settled,
            age_s,
        }
    }
}

/// Rounded to a hundredth: what the JSON says.
fn hundredth(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// What `hardware.climate` says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Climate {
    /// No sensor on the board (or pynab's nabd).
    NoSensor,
    /// A sensor, but no measure for [`STALE_S`].
    NoReading,
    Reading(Reading),
}

impl Climate {
    /// For `hardware.climate` of `gestalt`.
    pub fn to_json(&self) -> Value {
        match self {
            Climate::NoSensor => Value::Null,
            Climate::NoReading => serde_json::json!({ "reading": null }),
            Climate::Reading(reading) => serde_json::json!({ "reading": {
                "temperature": hundredth(reading.room.temperature),
                "humidity": hundredth(reading.room.humidity),
                "board_temperature": hundredth(reading.board.temperature),
                "board_humidity": hundredth(reading.board.humidity),
                "temperature_offset": hundredth(reading.correction.temperature_offset),
                "humidity_offset": hundredth(reading.correction.humidity_offset),
                "settled": reading.settled,
                "age": reading.age_s,
            }}),
        }
    }

    /// `hardware.climate` of a `gestalt` answer. A reading that does not
    /// hold together (a value missing or not a number) is none: odd values
    /// are not shown as the room.
    pub fn of_gestalt(gestalt: &Value) -> Climate {
        let climate = &gestalt["hardware"]["climate"];
        if !climate.is_object() {
            return Climate::NoSensor;
        }
        let reading = &climate["reading"];
        let number = |name: &str| reading[name].as_f64();
        let parsed = (|| {
            Some(Reading {
                room: Room {
                    temperature: number("temperature")?,
                    humidity: number("humidity")?,
                },
                board: Board {
                    temperature: number("board_temperature")?,
                    humidity: number("board_humidity")?,
                },
                correction: Correction {
                    temperature_offset: number("temperature_offset")?,
                    humidity_offset: number("humidity_offset")?,
                },
                settled: reading["settled"].as_bool()?,
                age_s: reading["age"].as_u64()?,
            })
        })();
        parsed.map_or(Climate::NoReading, Climate::Reading)
    }

    /// The reading, if any.
    pub fn reading(&self) -> Option<&Reading> {
        match self {
            Climate::Reading(reading) => Some(reading),
            _ => None,
        }
    }
}

/// The thresholds of the air (table `nabd_climate`), in % of relative
/// humidity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Thresholds {
    pub too_dry: i16,
    pub too_humid: i16,
}

impl Default for Thresholds {
    fn default() -> Self {
        Thresholds {
            too_dry: DEFAULT_TOO_DRY,
            too_humid: DEFAULT_TOO_HUMID,
        }
    }
}

impl Thresholds {
    /// Each in its range, and [`THRESHOLD_GAP`] points apart at least.
    pub fn valid(self) -> bool {
        TOO_DRY_RANGE.contains(&self.too_dry)
            && TOO_HUMID_RANGE.contains(&self.too_humid)
            && self.too_dry + THRESHOLD_GAP <= self.too_humid
    }
}

/// The word of the air.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Air {
    Dry,
    Pleasant,
    Humid,
}

impl Air {
    /// The air at `humidity` (%): dry below the threshold, humid above.
    pub fn of(humidity: f64, thresholds: Thresholds) -> Air {
        if humidity < f64::from(thresholds.too_dry) {
            Air::Dry
        } else if humidity > f64::from(thresholds.too_humid) {
            Air::Humid
        } else {
            Air::Pleasant
        }
    }

    /// What the rabbit says after the temperature (a prepared voice).
    pub fn phrase(self, french: bool) -> &'static str {
        match (self, french) {
            (Air::Dry, true) => "L'air est sec.",
            (Air::Pleasant, true) => "L'air est agréable.",
            (Air::Humid, true) => "L'air est humide.",
            (Air::Dry, false) => "The air is dry.",
            (Air::Pleasant, false) => "The air is pleasant.",
            (Air::Humid, false) => "The air is humid.",
        }
    }

    /// What the rabbit says of an air too dry or too humid (a prepared
    /// voice); none for a pleasant air.
    pub fn alert(self, french: bool) -> Option<&'static str> {
        match (self, french) {
            (Air::Pleasant, _) => None,
            (Air::Dry, true) => Some("L'air est trop sec."),
            (Air::Humid, true) => Some("L'air est trop humide."),
            (Air::Dry, false) => Some("The air is too dry."),
            (Air::Humid, false) => Some("The air is too humid."),
        }
    }
}

/// The two alerts of the room in a language: too dry, too humid.
pub fn alerts(french: bool) -> [&'static str; 2] {
    [Air::Dry, Air::Humid].map(|air| air.alert(french).unwrap_or_default())
}

/// The five phrases of the room in a language (French or English), the
/// voices to prepare.
pub fn phrases(french: bool) -> [&'static str; 5] {
    let [too_dry, too_humid] = alerts(french);
    [
        Air::Dry.phrase(french),
        Air::Pleasant.phrase(french),
        Air::Humid.phrase(french),
        too_dry,
        too_humid,
    ]
}

/// `celsius` in the unit of the weather (°F when `fahrenheit`).
pub fn in_unit(celsius: f64, fahrenheit: bool) -> f64 {
    if fahrenheit {
        celsius * 1.8 + 32.0
    } else {
        celsius
    }
}

/// A temperature typed in the unit of the weather, in °C.
pub fn from_unit(value: f64, fahrenheit: bool) -> f64 {
    if fahrenheit {
        (value - 32.0) / 1.8
    } else {
        value
    }
}

/// The sounds that say a temperature (°C), to the degree, in the unit of
/// the weather: those of the weather, which every language has.
fn temperature_sounds(temperature: f64, fahrenheit: bool) -> [String; 2] {
    // Bounded to the sounds there are: the cast cannot truncate.
    #[allow(clippy::cast_possible_truncation)]
    let degrees =
        (in_unit(temperature, fahrenheit).round() as i64).clamp(*SPOKEN.start(), *SPOKEN.end());
    let unit = if fahrenheit { "degree_f" } else { "degree" };
    [
        format!("nabweatherd/temp/{degrees}.mp3"),
        format!("nabweatherd/{unit}.mp3"),
    ]
}

/// How the rabbit says the room: its language, the unit of the weather.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Speech {
    pub french: bool,
    pub fahrenheit: bool,
}

/// The command that tells the room of `board`, corrected by `correction`,
/// by `expiration` at the latest ([`SAID_WITHIN_MINUTES`] from now): the
/// temperature, then the word of the air (by `thresholds`) if `ready` gives
/// the resource of its prepared voice (`nabvoices::ready`). The action
/// `climate` (nabz) and the button of the Rabbit page (nabweb-rs).
pub fn announcement(
    board: Board,
    correction: Correction,
    thresholds: Thresholds,
    speech: Speech,
    ready: impl FnOnce(&str) -> Option<String>,
    expiration: &str,
) -> Value {
    let room = room(board, correction);
    let word = ready(Air::of(room.humidity, thresholds).phrase(speech.french));
    let audio = temperature_sounds(room.temperature, speech.fahrenheit)
        .into_iter()
        .chain(word)
        .collect();
    command(audio, expiration)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn close(a: f64, b: f64, by: f64) -> bool {
        (a - b).abs() <= by
    }

    /// The measure beside a thermometer (2026-12-26): the board at 30.67 °C
    /// and 34.45 %, the room at 23 °C. The dew point kept: 54.1 % at 23 °C.
    #[test]
    fn the_dew_point_is_kept() {
        let board = Board {
            temperature: 30.67,
            humidity: 34.45,
        };
        let correction = Correction {
            temperature_offset: -7.67,
            humidity_offset: 0.0,
        };
        let room = room(board, correction);
        assert!(close(room.temperature, 23.0, 1e-9), "{room:?}");
        assert!(close(room.humidity, 54.1, 0.05), "{room:?}");
        // No offset: the board as it is.
        let same = super::room(
            board,
            Correction {
                temperature_offset: 0.0,
                humidity_offset: 0.0,
            },
        );
        assert!(close(same.humidity, board.humidity, 1e-9), "{same:?}");
    }

    #[test]
    fn room_clamps_humidity() {
        let correction = Correction::default();
        // Raw below 0 or above 100 (the chip reads a little outside).
        let low = room(
            Board {
                temperature: 30.0,
                humidity: -2.0,
            },
            correction,
        );
        assert_eq!(low.humidity, 0.0);
        let high = room(
            Board {
                temperature: 30.0,
                humidity: 104.0,
            },
            correction,
        );
        assert_eq!(high.humidity, 100.0);
        // Corrected above 100: a cooler room than the board, nearly saturated.
        let saturated = room(
            Board {
                temperature: 30.0,
                humidity: 80.0,
            },
            correction,
        );
        assert_eq!(saturated.humidity, 100.0);
        // An offset of the humidity that would go below 0.
        let dried = room(
            Board {
                temperature: 30.0,
                humidity: 10.0,
            },
            Correction {
                temperature_offset: -7.7,
                humidity_offset: -30.0,
            },
        );
        assert_eq!(dried.humidity, 0.0);
    }

    #[test]
    fn default_correction() {
        assert_eq!(Correction::of_columns(None, None), Correction::default());
        assert_eq!(Correction::default().temperature_offset, -7.7);
        assert_eq!(Correction::default().humidity_offset, 0.0);
        let set = Correction::of_columns(Some(-5.5), Some(-10.0));
        assert!(
            close(set.temperature_offset, -5.5, 1e-6) && close(set.humidity_offset, -10.0, 1e-6)
        );
        assert!(TEMPERATURE_OFFSET_RANGE.contains(&DEFAULT_TEMPERATURE_OFFSET));
    }

    const BOARD: Board = Board {
        temperature: 30.67,
        humidity: 34.45,
    };

    #[test]
    fn offset_from_reference() {
        let corrected =
            correction_from_reference(BOARD, Some(23.0), None, Correction::default()).ok();
        assert_eq!(
            corrected,
            Some(Correction {
                temperature_offset: -7.7,
                humidity_offset: 0.0
            })
        );
        // The offset of the humidity set before stays.
        let kept = correction_from_reference(
            BOARD,
            Some(21.0),
            None,
            Correction {
                temperature_offset: -7.7,
                humidity_offset: -4.0,
            },
        );
        assert_eq!(kept.map(|c| c.humidity_offset), Ok(-4.0));
    }

    #[test]
    fn offset_out_of_range_refused() {
        let at = |temperature| {
            correction_from_reference(BOARD, Some(temperature), None, Correction::default())
        };
        // −25 and +5 are the limits, to the tenth.
        assert!(at(30.67 - 25.0).is_ok());
        assert!(at(30.67 + 5.0).is_ok());
        assert_eq!(at(5.0), Err(Refusal::TemperatureTooFar));
        assert_eq!(at(36.0), Err(Refusal::TemperatureTooFar));
        // 195 for 19.5: the comma forgotten.
        assert_eq!(at(195.0), Err(Refusal::TemperatureTooFar));
    }

    /// The thermometer beside the rabbit showed 23 °C and 38 %: the offset
    /// of the humidity (−10.3 points) gives back 38 % at the room.
    #[test]
    fn humidity_offset_from_reference() -> Result<(), String> {
        let corrected =
            correction_from_reference(BOARD, Some(23.0), Some(38.0), Correction::default())
                .map_err(|refusal| format!("{refusal:?}"))?;
        assert_eq!(corrected.temperature_offset, -7.7);
        assert!(
            close(corrected.humidity_offset, -10.3, 0.051),
            "{corrected:?}"
        );
        let room = room(BOARD, corrected);
        assert!(close(room.humidity, 38.0, 0.1), "{room:?}");
        Ok(())
    }

    #[test]
    fn humidity_offset_out_of_range_refused() {
        let with = |humidity| {
            correction_from_reference(BOARD, Some(23.0), Some(humidity), Correction::default())
        };
        assert_eq!(with(4.9), Err(Refusal::HumidityOutOfRange));
        assert_eq!(with(95.1), Err(Refusal::HumidityOutOfRange));
        // 5 % in the room is 3 % on the warmer board: 31 points less.
        assert_eq!(with(5.0), Err(Refusal::HumidityTooFar));
        // A dry board (15 %): 90 % in the room is 57 % on it, 42 points more.
        let dry = Board {
            humidity: 15.0,
            ..BOARD
        };
        assert_eq!(
            correction_from_reference(dry, Some(23.0), Some(90.0), Correction::default()),
            Err(Refusal::HumidityTooFar)
        );
        assert!(with(50.0).is_ok());
    }

    #[test]
    fn humidity_without_temperature_refused() {
        let current = Correction::default();
        assert_eq!(
            correction_from_reference(BOARD, None, Some(40.0), current),
            Err(Refusal::HumidityWithoutTemperature)
        );
        assert_eq!(
            correction_from_reference(BOARD, None, None, current),
            Err(Refusal::NoTemperature)
        );
    }

    #[test]
    fn there_and_back() -> Result<(), String> {
        let reading = Reading::new(
            Board {
                temperature: 30.413,
                humidity: 35.0,
            },
            Correction::default(),
            true,
            23,
        );
        let gestalt = json!({"hardware": {"climate": Climate::Reading(reading).to_json()}});
        let Climate::Reading(read) = Climate::of_gestalt(&gestalt) else {
            return Err(format!("no reading in {gestalt}"));
        };
        assert_eq!(read.board.temperature, 30.41);
        assert_eq!(read.correction, Correction::default());
        assert!(read.settled);
        assert_eq!(read.age_s, 23);
        assert!(close(read.room.temperature, 22.71, 1e-9), "{read:?}");
        assert_eq!(
            gestalt["hardware"]["climate"]["reading"]["temperature_offset"],
            -7.7
        );
        Ok(())
    }

    #[test]
    fn climate_absent_or_silent() {
        assert_eq!(Climate::NoSensor.to_json(), Value::Null);
        assert_eq!(Climate::NoReading.to_json(), json!({"reading": null}));
        let of = |climate: Value| Climate::of_gestalt(&json!({"hardware": {"climate": climate}}));
        assert_eq!(of(Value::Null), Climate::NoSensor);
        // Pynab's nabd: no field.
        assert_eq!(
            Climate::of_gestalt(&json!({"hardware": {}})),
            Climate::NoSensor
        );
        assert_eq!(of(json!({"reading": null})), Climate::NoReading);
        // Odd values: no reading.
        assert_eq!(
            of(json!({"reading": {"temperature": "chaud"}})),
            Climate::NoReading
        );
        assert_eq!(Climate::NoReading.reading(), None);
    }

    #[test]
    fn the_word_of_the_air() {
        let thresholds = Thresholds::default();
        assert_eq!(Air::of(29.9, thresholds), Air::Dry);
        assert_eq!(Air::of(30.0, thresholds), Air::Pleasant);
        assert_eq!(Air::of(70.0, thresholds), Air::Pleasant);
        assert_eq!(Air::of(70.1, thresholds), Air::Humid);
        assert_eq!(Air::Pleasant.alert(true), None);
        assert_eq!(Air::Humid.alert(true), Some("L'air est trop humide."));
        let french = phrases(true);
        let english = phrases(false);
        for phrase in french.iter().chain(&english) {
            assert!(!phrase.is_empty());
        }
        assert_ne!(french, english);
    }

    #[test]
    fn thresholds_need_a_gap() {
        let valid = |too_dry, too_humid| Thresholds { too_dry, too_humid }.valid();
        assert!(Thresholds::default().valid());
        assert!(valid(40, 50));
        assert!(!valid(41, 50));
        assert!(!valid(60, 40));
        assert!(!valid(9, 70));
        assert!(!valid(30, 91));
    }

    #[test]
    fn what_the_rabbit_says() {
        let voice = "nabbirthdayd/voices/0123456789abcdef.mp3";
        // No correction: the room is the board.
        let none = Correction {
            temperature_offset: 0.0,
            humidity_offset: 0.0,
        };
        let board = |temperature| Board {
            temperature,
            humidity: 50.0,
        };
        let said = |temperature, fahrenheit, ready: Option<&str>| {
            let mut asked = None;
            let packet = announcement(
                board(temperature),
                none,
                Thresholds::default(),
                Speech {
                    french: true,
                    fahrenheit,
                },
                |word| {
                    asked = Some(word.to_owned());
                    ready.map(str::to_owned)
                },
                "x",
            );
            (
                packet["sequence"][0]["audio"].clone(),
                asked,
                packet["expiration"].clone(),
            )
        };
        assert_eq!(
            said(20.4, false, Some(voice)),
            (
                json!(["nabweatherd/temp/20.mp3", "nabweatherd/degree.mp3", voice]),
                Some("L'air est agréable.".to_owned()),
                json!("x")
            )
        );
        assert_eq!(
            said(20.5, true, None).0,
            json!(["nabweatherd/temp/69.mp3", "nabweatherd/degree_f.mp3"])
        );
        // Bounded to the sounds there are.
        assert_eq!(said(-40.0, false, None).0[0], "nabweatherd/temp/-25.mp3");
        assert_eq!(said(60.0, true, None).0[0], "nabweatherd/temp/115.mp3");
        assert!(close(from_unit(in_unit(19.5, true), true), 19.5, 1e-9));
        // The correction given, not that of the reading: the database's.
        let packet = announcement(
            board(30.0),
            Correction::default(),
            Thresholds::default(),
            Speech {
                french: true,
                fahrenheit: false,
            },
            |_| None,
            "x",
        );
        assert_eq!(packet["sequence"][0]["audio"][0], "nabweatherd/temp/22.mp3");
        assert_eq!(
            alerts(false),
            ["The air is too dry.", "The air is too humid."]
        );
    }
}
