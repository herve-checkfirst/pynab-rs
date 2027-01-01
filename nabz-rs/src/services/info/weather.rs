//! Weather (replaces the Python daemon nabweatherd): Météo-France forecast
//! of the card's city, shown on the LEDs (sky, rain within the hour) and
//! said on request, at random times or around wake-up and bedtime. The rain
//! within the hour announced (1.24): [`rain`].

pub mod rain;

use std::sync::Arc;

use anyhow::{Context, Result};
use jiff::{SignedDuration, Timestamp};
use meteofrance::rain::{Hour, Kept, Language};
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::watch;
use tokio_postgres::Client;

use super::{Info, message_packet};
use crate::happenings::{Happening, Happenings};
use crate::nabd::{Event, Nabd};

/// `nabweatherd_config.unit` for temperatures in Fahrenheit (2; 1 is
/// Celsius).
pub use nabclient::climate::FAHRENHEIT;

/// (latitude, longitude) of a city of the Weather row
/// (`nabweatherd_config.location`), shared with the cards.
pub use meteofrance::coordinates;

/// (latitude, longitude) of the city of the Weather row; None without one
/// (also the meadow time of the warren, `crate::sun`).
pub async fn place(db: &Client) -> Result<Option<(f64, f64)>> {
    let location: Option<Value> = db
        .query_opt("SELECT location FROM nabweatherd_config WHERE id = 1", &[])
        .await?
        .map(|row| row.try_get(0))
        .transpose()?
        .flatten();
    Ok(location.as_ref().and_then(coordinates))
}

/// LED animations of nabweatherd, unchanged.
const SUNNY: &str = r#"{"tempo":25,"colors":[{"left":"ffff00","center":"ffff00","right":"ffff00"},{"left":"ffff00","center":"ffff00","right":"ffff00"},{"left":"ffff00","center":"ffff00","right":"ffff00"},{"left":"ffff00","center":"ffff00","right":"ffff00"},{"left":"ffff00","center":"ffff00","right":"ffff00"},{"left":"000000","center":"000000","right":"000000"},{"left":"000000","center":"000000","right":"000000"},{"left":"000000","center":"000000","right":"000000"}]}"#;
const CLOUDY: &str = r#"{"tempo":125,"colors":[{"left":"000000","center":"ffff00","right":"000000"},{"left":"0000ff","center":"000000","right":"0000ff"}]}"#;
const FOGGY: &str = r#"{"tempo":25,"colors":[{"left":"0000ff","center":"0000ff","right":"0000ff"},{"left":"0000ff","center":"0000ff","right":"0000ff"},{"left":"0000ff","center":"0000ff","right":"0000ff"},{"left":"0000ff","center":"0000ff","right":"0000ff"},{"left":"0000ff","center":"0000ff","right":"0000ff"},{"left":"000000","center":"000000","right":"000000"}]}"#;
const RAINY: &str = r#"{"tempo":20,"colors":[{"left":"000000","center":"000000","right":"000000"},{"left":"000000","center":"0000ff","right":"000000"},{"left":"0000ff","center":"000000","right":"0000ff"},{"left":"000000","center":"000000","right":"000000"},{"left":"000000","center":"000000","right":"0000ff"},{"left":"0000ff","center":"000000","right":"000000"},{"left":"000000","center":"000000","right":"0000ff"},{"left":"000000","center":"0000ff","right":"000000"},{"left":"000000","center":"000000","right":"0000ff"}]}"#;
const SNOWY: &str = r#"{"tempo":40,"colors":[{"left":"0000ff","center":"000000","right":"000000"},{"left":"000000","center":"000000","right":"000000"},{"left":"000000","center":"000000","right":"0000ff"},{"left":"000000","center":"000000","right":"000000"},{"left":"000000","center":"0000ff","right":"000000"},{"left":"000000","center":"000000","right":"000000"},{"left":"000000","center":"000000","right":"0000ff"},{"left":"000000","center":"000000","right":"000000"},{"left":"000000","center":"0000ff","right":"000000"},{"left":"000000","center":"000000","right":"000000"},{"left":"0000ff","center":"000000","right":"000000"},{"left":"000000","center":"000000","right":"000000"}]}"#;
const STORMY: &str = r#"{"tempo":25,"colors":[{"left":"000000","center":"0000ff","right":"ffff00"},{"left":"000000","center":"000000","right":"000000"},{"left":"000000","center":"000000","right":"000000"},{"left":"000000","center":"000000","right":"000000"},{"left":"000000","center":"000000","right":"000000"},{"left":"0000ff","center":"ffff00","right":"000000"},{"left":"000000","center":"0000ff","right":"ffff00"},{"left":"000000","center":"000000","right":"000000"},{"left":"000000","center":"000000","right":"000000"},{"left":"000000","center":"ffff00","right":"0000ff"},{"left":"ffff00","center":"0000ff","right":"000000"}]}"#;
/// Rain within the hour (some colours have five digits in pynab: kept as is).
const RAIN_ONE_HOUR: &str = r#"{"tempo":16,"colors":[{"left":"00000","center":"003399","right":"000000"},{"left":"003399","center":"000000","right":"003399"},{"left":"00000","center":"00000","right":"000000"},{"left":"00000","center":"003399","right":"000000"},{"left":"003399","center":"000000","right":"003399"},{"left":"00000","center":"00000","right":"000000"},{"left":"00000","center":"00000","right":"000000"},{"left":"00000","center":"00000","right":"000000"},{"left":"00000","center":"00000","right":"000000"},{"left":"00000","center":"00000","right":"000000"},{"left":"00000","center":"00000","right":"000000"},{"left":"00000","center":"00000","right":"000000"},{"left":"00000","center":"003399","right":"000000"},{"left":"003399","center":"000000","right":"003399"},{"left":"00000","center":"00000","right":"000000"},{"left":"00000","center":"003399","right":"000000"},{"left":"003399","center":"000000","right":"003399"},{"left":"000000","center":"000000","right":"000000"}]}"#;
const RAIN_INFO: &str = "nabweatherd_rain";
/// The tempo of the rain within the hour once it is near (in 10 ms a step:
/// twice as fast as [`RAIN_ONE_HOUR`]).
const RAIN_NEAR_TEMPO: i64 = 8;
/// The rain is near within this many minutes as the rabbit says them
/// (rounded to 5, [`Hour::minutes`]), or once it rains: the glow pulses
/// faster.
const RAIN_NEAR_MINUTES: u8 = 15;
/// The phrase of the rain expires in nabd's queue after this many minutes
/// (the interval of the forecasts): said later, it would be wrong.
const RAIN_PHRASE_EXPIRY_MINUTES: i64 = 5;

/// A sky: its sound name and its animation.
pub type Sky = (&'static str, &'static str);

/// Sky of a Météo-France description, whatever its case: a French one
/// ([`french_sky`]), else an English one. Météo-France sometimes answers in
/// English although asked for French: those texts have the sky of their
/// French counterpart, as the fork of pynab by Wulfaz classes them
/// (Wulfaz/pynab, commit 1492035a). "Cloudy" and "Partly Cloudy" are left
/// to the picture: Météo-France gives them for "Eclaircies" (sunny) as well
/// as for cloudier skies.
pub fn sky(description: &str) -> Option<Sky> {
    let description = description.trim().to_lowercase();
    french_sky(&description).or_else(|| english_sky(&description))
}

/// Sky of a French description of Météo-France, whatever its case.
pub fn french_sky(description: &str) -> Option<Sky> {
    Some(match description.trim().to_lowercase().as_str() {
        "eclaircies" | "peu nuageux" | "ciel clair" | "ensoleillé" => ("sunny", SUNNY),
        "ciel voilé" | "ciel voilé nuit" | "très nuageux" | "couvert" | "variable" => {
            ("cloudy", CLOUDY)
        }
        "rares averses"
        | "averses faibles"
        | "averses"
        | "pluies éparses"
        | "pluie"
        | "pluie modérée"
        | "pluie faible"
        | "pluie forte"
        | "risque de grêle"
        | "risque de grèle"
        | "bruine / pluie faible"
        | "bruine"
        | "pluies éparses / rares averses"
        | "pluie / averses" => ("rainy", RAINY),
        "pluie et neige mêlées"
        | "neige / averses de neige"
        | "neige"
        | "averses de neige"
        | "averses de neige faible"
        | "neige faible"
        | "neige forte"
        | "quelques flocons"
        | "pluie et neige"
        | "pluie verglaçante"
        | "neige modérée"
        | "averses de pluie et neige" => ("snowy", SNOWY),
        "brume ou bancs de brouillard"
        | "bancs de brouillard"
        | "brouillard"
        | "brouillard dense"
        | "brouillard givrant"
        | "brume"
        | "brouillard dense givrant" => ("foggy", FOGGY),
        "pluies orageuses" | "pluie orageuses" | "orages" | "orages avec grêle"
        | "orage avec grêle" | "averses orageuses" | "risque d'orages" => ("stormy", STORMY),
        _ => return None,
    })
}

/// Sky of an English description of Météo-France, in lower case.
fn english_sky(description: &str) -> Option<Sky> {
    Some(match description {
        "sunny" | "clear sky" => ("sunny", SUNNY),
        "hazy sky" | "very cloudy" | "overcast sky" => ("cloudy", CLOUDY),
        "showers" | "slight showers" | "rain" | "slight rain" | "moderate rain" | "heavy rain"
        | "drizzle" => ("rainy", RAINY),
        "rain and snow"
        | "mixed rain and snow showers"
        | "snow"
        | "slight snow"
        | "moderate snow"
        | "snow showers"
        | "slight snow showers" => ("snowy", SNOWY),
        "mist" | "fog" | "fog patches" | "freezing fog" | "dense freezing fog" => ("foggy", FOGGY),
        "storms" => ("stormy", STORMY),
        _ => return None,
    })
}

/// Sky of a Météo-France picture code, e.g. "p14bisj": picture 14, variant
/// "bis", day ("n": night). The descriptions change (new texts, English
/// ones, pynab #371); the pictures do not depend on the language. Pictures
/// with the same number share a sky, except p2 (sunny) and p2bis
/// ("Variable", cloudy). Ranges as the fork of pynab by Wulfaz classes them.
pub fn sky_of_icon(icon: &str) -> Option<Sky> {
    let rest = icon.strip_prefix('p')?;
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let (number, rest) = rest.split_at(digits);
    let number: u8 = number.parse().ok()?;
    let rest = rest
        .strip_suffix('j')
        .or_else(|| rest.strip_suffix('n'))
        .unwrap_or(rest);
    if !matches!(rest, "" | "bis" | "ter" | "quater") {
        return None;
    }
    Some(match number {
        2 if rest == "bis" => ("cloudy", CLOUDY),
        1..=2 => ("sunny", SUNNY),
        3..=4 => ("cloudy", CLOUDY),
        5..=8 => ("foggy", FOGGY),
        9..=15 | 24..=25 => ("rainy", RAINY),
        16 | 26..=30 => ("stormy", STORMY),
        17..=23 => ("snowy", SNOWY),
        _ => return None,
    })
}

/// Sky of a day of the forecast, with a word in the logs when it is found
/// by its picture only, or not at all.
fn sky_of_day(day: &DayForecast) -> Option<Sky> {
    if let Some(found) = sky(&day.description) {
        return Some(found);
    }
    let found = sky_of_icon(&day.icon);
    let (description, icon) = (day.description.as_str(), day.icon.as_str());
    // Found by its picture: nothing to worry about. Found nowhere: said.
    match found {
        Some((name, _)) => tracing::debug!(description, icon, sky = name, "sky by its picture"),
        None => tracing::warn!(description, icon, "unknown sky description and picture"),
    }
    found
}

fn animation(text: &str) -> Option<Value> {
    serde_json::from_str(text).ok()
}

/// The glow of the rain within the hour: faster when it is `near`.
fn rain_animation(near: bool) -> Option<Value> {
    let mut glow = animation(RAIN_ONE_HOUR)?;
    if near {
        glow["tempo"] = RAIN_NEAR_TEMPO.into();
    }
    Some(glow)
}

/// What nabz reads of a forecast of Météo-France: whether the place has the
/// rain within the hour, and its days. The rest (the hours) is skipped, not
/// kept in memory; a field of another type than expected is read as absent.
#[derive(Debug, Default, Deserialize)]
pub struct ForecastAnswer {
    #[serde(default, deserialize_with = "meteofrance::lenient")]
    position: Option<meteofrance::rain::Position>,
    #[serde(default, deserialize_with = "meteofrance::lenient")]
    daily_forecast: Option<Vec<DailyForecast>>,
}

/// A day of `daily_forecast`, as Météo-France writes it.
#[derive(Debug, Deserialize)]
struct DailyForecast {
    #[serde(default, deserialize_with = "meteofrance::lenient")]
    dt: Option<i64>,
    #[serde(default, rename = "T", deserialize_with = "meteofrance::lenient")]
    temperatures: Option<Temperatures>,
    #[serde(
        default,
        rename = "weather12H",
        deserialize_with = "meteofrance::lenient"
    )]
    weather: Option<HalfDay>,
}

#[derive(Debug, Deserialize)]
struct Temperatures {
    #[serde(default, deserialize_with = "meteofrance::lenient")]
    min: Option<f64>,
    #[serde(default, deserialize_with = "meteofrance::lenient")]
    max: Option<f64>,
}

/// The sky of the day (`weather12H`).
#[derive(Debug, Deserialize)]
struct HalfDay {
    #[serde(default, deserialize_with = "meteofrance::lenient")]
    desc: Option<String>,
    #[serde(default, deserialize_with = "meteofrance::lenient")]
    icon: Option<String>,
}

impl ForecastAnswer {
    /// The days, in their order. Each day is dated by its midnight UTC
    /// (`dt`), which is the date of the day over there: Tokyo and Los
    /// Angeles alike (December 2026). A day without date is left out; the
    /// last days often have neither sky nor temperatures (null).
    pub fn into_days(self) -> Vec<DayForecast> {
        self.daily_forecast
            .unwrap_or_default()
            .into_iter()
            .filter_map(|day| {
                let date = Timestamp::from_second(day.dt?)
                    .ok()?
                    .to_zoned(jiff::tz::TimeZone::UTC)
                    .date();
                let (min, max) = day.temperatures.map_or((None, None), |temperatures| {
                    (temperatures.min, temperatures.max)
                });
                let (description, icon) = day.weather.map_or_else(Default::default, |weather| {
                    (
                        weather.desc.unwrap_or_default(),
                        weather.icon.unwrap_or_default(),
                    )
                });
                Some(DayForecast {
                    date,
                    description,
                    icon,
                    min,
                    max,
                })
            })
            .collect()
    }
}

/// A day of a forecast of Météo-France.
#[derive(Debug, Clone, PartialEq)]
pub struct DayForecast {
    pub date: jiff::civil::Date,
    /// The sky in words, as Météo-France gives it ("Neige faible"), or empty.
    pub description: String,
    /// The sky's picture ("p18j"), or empty.
    pub icon: String,
    /// Lowest and highest temperatures, in °C.
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl DayForecast {
    /// The sky of the day: its description, else its picture.
    pub fn sky(&self) -> Option<Sky> {
        sky(&self.description).or_else(|| sky_of_icon(&self.icon))
    }
}

/// The forecast of a place, from `api` (meteofrance::API, a fake one in the
/// tests).
pub async fn forecast(
    http: &reqwest::Client,
    api: &str,
    place: (f64, f64),
) -> Result<ForecastAnswer, meteofrance::Error> {
    meteofrance::get_at(http, api, "forecast", place).await
}

/// The forecast of a place, day by day (about 15 days).
pub async fn forecast_days(
    http: &reqwest::Client,
    api: &str,
    place: (f64, f64),
) -> Result<Vec<DayForecast>, meteofrance::Error> {
    Ok(forecast(http, api, place).await?.into_days())
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    place: Option<(f64, f64)>,
    unit: i32,
    leds: Leds,
    /// 1: about every hour, 2: every two or three hours, 3: at wake-up and
    /// bedtime (spoken forecasts).
    frequency: i32,
    vocal_date: Option<Timestamp>,
    vocal_flag: bool,
    rain: RainSettings,
}

/// How the rain within the hour is announced.
#[derive(Debug, Clone, Copy, PartialEq)]
struct RainSettings {
    /// Said aloud (the switch of the Weather row).
    aloud: bool,
    /// This long before it rains, at most (15, 30 or 45 minutes).
    ahead: SignedDuration,
    /// Written to the Telegram accounts: one at least asked for it.
    written: bool,
}

impl RainSettings {
    /// Announced one way or the other.
    fn wanted(self) -> bool {
        self.aloud || self.written
    }
}

/// What the LEDs show of the forecast, read once from
/// `weather_animation_type`: weather_and_rain, weather_only, rain_only;
/// any other value (nothing, NULL) shows nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Leds {
    /// Today's sky.
    sky: bool,
    /// The rain within the hour.
    rain: bool,
}

impl Leds {
    fn of(animation_type: Option<&str>) -> Self {
        let (sky, rain) = match animation_type {
            Some("weather_and_rain") => (true, true),
            Some("weather_only") => (true, false),
            Some("rain_only") => (false, true),
            _ => (false, false),
        };
        Self { sky, rain }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Forecast {
    /// Sky today and tomorrow (None: unknown, the forecast is said without it).
    today: Option<Sky>,
    tomorrow: Option<Sky>,
    today_max: i64,
    tomorrow_max: i64,
    /// The rain within the hour: [`meteofrance::Error::NotHere`] out of
    /// metropolitan France, another error when it could not be read.
    rain: Result<Hour, meteofrance::Error>,
}

pub struct Weather {
    http: reqwest::Client,
    wakeup_done: bool,
    bedtime_done: bool,
    /// nabd's state: nothing is announced while the rabbit sleeps.
    state: watch::Receiver<Option<String>>,
    /// Where the rain is told to the Telegram accounts.
    happenings: Happenings,
    /// The rain within the hour read, shared with `/pluie`.
    kept: Arc<Kept>,
    /// The town of the last forecast when Météo-France had no rain within
    /// the hour there: nothing is downloaded for its alert.
    elsewhere: Option<(f64, f64)>,
    /// The rain announced as it stands: once a shower, by each channel.
    alerts: rain::Alerts,
}

impl Weather {
    /// The service; `state` (nabd's), `happenings` and `kept` for the rain
    /// announced.
    pub fn new(
        state: watch::Receiver<Option<String>>,
        happenings: Happenings,
        kept: Arc<Kept>,
    ) -> Result<Self> {
        Ok(Self {
            http: meteofrance::client()?,
            wakeup_done: false,
            bedtime_done: false,
            state,
            happenings,
            kept,
            elsewhere: None,
            alerts: rain::Alerts::default(),
        })
    }

    async fn download(&self, place: (f64, f64), now: Timestamp) -> Result<Forecast> {
        let forecast = forecast(&self.http, meteofrance::API, place).await?;
        let rain_here = meteofrance::rain::here(forecast.position.as_ref());
        let days = forecast.into_days();
        // Truncated like int() in pynab. (pynab said today's maximum for
        // tomorrow: fixed here.)
        #[allow(clippy::cast_possible_truncation)]
        let max = |index: usize| {
            days.get(index)
                .and_then(|day| day.max)
                .map(|max| max.trunc() as i64)
        };
        let (Some(today_max), Some(tomorrow_max)) = (max(0), max(1)) else {
            anyhow::bail!("no forecast");
        };
        // Rain within the hour: only where Météo-France has it
        // (metropolitan France): elsewhere /rain answers 400 (pynab #442).
        let rain = if rain_here {
            meteofrance::rain::forecast(&self.http, meteofrance::API, place, now)
                .await
                .inspect_err(|error| tracing::warn!(%error, "rain forecast"))
        } else {
            Err(meteofrance::Error::NotHere)
        };
        Ok(Forecast {
            today: days.first().and_then(sky_of_day),
            tomorrow: days.get(1).and_then(sky_of_day),
            today_max,
            tomorrow_max,
            rain,
        })
    }

    /// The rain of the forecast (`data`) announced, if it is due
    /// ([`rain`]): told to Telegram, said aloud if its voice is ready. Nothing
    /// before the time of the network (the hours of Météo-France would be
    /// compared with a wrong clock), nor while the rabbit sleeps. A problem
    /// is logged: the spoken forecasts go on.
    async fn announce_rain(
        &mut self,
        db: &Client,
        nabd: &Nabd,
        data: Option<&Forecast>,
        settings: &Settings,
    ) {
        if !settings.rain.wanted() || !crate::services::clock::synchronized_since_boot() {
            return;
        }
        let hour = data.and_then(|data| data.rain.as_ref().ok());
        let due = self
            .alerts
            .due(Timestamp::now(), settings.place, hour, settings.rain.ahead);
        let Some((warning, untold)) = due else {
            return;
        };
        if !crate::services::awake(&self.state) {
            return;
        }
        if untold.written && settings.rain.written {
            tracing::info!(minutes = warning.minutes, "rain written");
            self.happenings.tell(Happening::Rain(warning));
            self.alerts.told(rain::Channels {
                aloud: false,
                written: true,
            });
        }
        if !(untold.aloud && settings.rain.aloud) {
            return;
        }
        let language = match crate::db::french(db).await {
            Ok(french) => Language::french(french),
            Err(error) => {
                tracing::warn!(error = format!("{error:#}"), "rain: language unreadable");
                return;
            }
        };
        let phrase = warning.phrase(language);
        let folder = crate::climate::voices();
        match crate::services::say_prepared(nabd, &folder, phrase, RAIN_PHRASE_EXPIRY_MINUTES, None)
            .await
        {
            Ok(true) => {
                tracing::info!(minutes = warning.minutes, "rain said");
                self.alerts.told(rain::Channels {
                    aloud: true,
                    written: false,
                });
            }
            // Said once its voice is ready, if it is still due.
            Ok(false) => {}
            Err(error) => tracing::warn!(error = format!("{error:#}"), "rain: not said"),
        }
    }

    async fn say(
        &mut self,
        db: &Client,
        nabd: &Nabd,
        kind: &str,
        settings: &Settings,
    ) -> Result<()> {
        let data = self.fetch(db, settings).await.unwrap_or_else(|error| {
            tracing::warn!(error = format!("{error:#}"), "download");
            None
        });
        if let Some(message) = self.message(kind, data.as_ref(), settings) {
            nabd.send(&message).await?;
        }
        db.execute(
            "UPDATE nabweatherd_config SET next_performance_weather_vocal_flag = 0 WHERE id = 1",
            &[],
        )
        .await?;
        Ok(())
    }
}

impl Info for Weather {
    const NAME: &'static str = "nabweatherd";
    type Settings = Settings;
    type Data = Forecast;

    fn interval() -> SignedDuration {
        SignedDuration::from_mins(5)
    }

    async fn settings(
        &mut self,
        db: &Client,
    ) -> Result<(Option<Timestamp>, Option<String>, Settings)> {
        let row = db
            .query_opt(
                "SELECT next_performance_date, next_performance_type, location, unit, \
                 weather_animation_type, weather_frequency, next_performance_weather_vocal_date, \
                 next_performance_weather_vocal_flag, rain_aloud, rain_ahead, \
                 EXISTS (SELECT 1 FROM nabtelegramd_account WHERE rain_alerts) \
                 FROM nabweatherd_config WHERE id = 1",
                &[],
            )
            .await?;
        let Some(row) = row else {
            anyhow::bail!("no weather settings");
        };
        let location: Option<Value> = row.try_get(2)?;
        Ok((
            row.try_get(0)?,
            row.try_get(1)?,
            Settings {
                place: location.as_ref().and_then(coordinates),
                unit: row.try_get(3)?,
                leds: Leds::of(row.try_get::<_, Option<&str>>(4)?),
                frequency: row.try_get(5)?,
                vocal_date: row.try_get(6)?,
                vocal_flag: row.try_get::<_, Option<i32>>(7)?.unwrap_or(0) != 0,
                rain: RainSettings {
                    aloud: row.try_get(8)?,
                    ahead: SignedDuration::from_mins(row.try_get::<_, i32>(9)?.into()),
                    written: row.try_get(10)?,
                },
            },
        ))
    }

    /// The sky, the rain within the hour, or both.
    fn on_leds(&self, settings: &Settings) -> bool {
        settings.leds.sky || settings.leds.rain
    }

    /// The rain within the hour announced, at a town where Météo-France
    /// has it (as far as the last forecast told).
    fn watched(&self, settings: &Settings) -> bool {
        settings.rain.wanted() && settings.place.is_some() && settings.place != self.elsewhere
    }

    /// Nothing without a town: Météo-France is not asked. The rain within
    /// the hour read is kept for `/pluie`.
    async fn fetch(&mut self, _db: &Client, settings: &Settings) -> Result<Option<Forecast>> {
        let Some(place) = settings.place else {
            return Ok(None);
        };
        let now = Timestamp::now();
        let forecast = self
            .download(place, now)
            .await
            .context("weather forecast")?;
        self.elsewhere = (forecast.rain == Err(meteofrance::Error::NotHere)).then_some(place);
        self.kept.keep(place, now, forecast.rain).await;
        Ok(Some(forecast))
    }

    fn animations(
        &self,
        data: Option<&Forecast>,
        settings: &Settings,
    ) -> Vec<(String, Option<Value>)> {
        // No forecast (no town, LEDs showing nothing, download failed):
        // the rain taken away as well as the sky.
        let Some(data) = data else {
            return vec![(RAIN_INFO.to_owned(), None), (Self::NAME.to_owned(), None)];
        };
        let leds = settings.leds;
        // Rain within the hour; near, or raining: faster.
        let rain = data
            .rain
            .ok()
            .and_then(|hour| hour.minutes(Timestamp::now()))
            .filter(|_| leds.rain)
            .and_then(|minutes| rain_animation(minutes <= RAIN_NEAR_MINUTES));
        let weather = if leds.sky {
            data.today.and_then(|(_, sky)| animation(sky))
        } else {
            None
        };
        vec![
            (RAIN_INFO.to_owned(), rain),
            (Self::NAME.to_owned(), weather),
        ]
    }

    fn message(&self, kind: &str, data: Option<&Forecast>, settings: &Settings) -> Option<Value> {
        let error = |name: &str| {
            Some(message_packet(
                Self::NAME,
                &[format!("nabweatherd/{name}.mp3")],
            ))
        };
        if settings.place.is_none() {
            return error("no-location-error");
        }
        // The forecast could not be downloaded (pynab said nothing).
        let Some(data) = data else {
            return error("no-data-error");
        };
        let (sky, max) = match kind {
            "today" => (data.today, data.today_max),
            "tomorrow" => (data.tomorrow, data.tomorrow_max),
            _ => return None,
        };
        let (max, unit) = if settings.unit == FAHRENHEIT {
            #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
            ((max as f64 * 1.8 + 32.0).round() as i64, "degree_f")
        } else {
            (max, "degree")
        };
        // An unknown sky is left out: the day and its temperature are said.
        let sky = sky.map(|(sky, _)| format!("nabweatherd/sky/{sky}.mp3"));
        let audio: Vec<String> = [Some(format!("nabweatherd/{kind}.mp3")), sky]
            .into_iter()
            .flatten()
            .chain([
                format!("nabweatherd/temp/{max}.mp3"),
                format!("nabweatherd/{unit}.mp3"),
            ])
            .collect();
        Some(message_packet(Self::NAME, &audio))
    }

    fn requested(&self, event: &Event) -> Option<String> {
        match event {
            Event::Asr { intent, date } if intent == "nabweatherd/forecast" => {
                let today = crate::services::local_now().date().to_string();
                let tomorrow = date
                    .as_deref()
                    .is_some_and(|date| date.get(..10) != Some(today.as_str()));
                Some(if tomorrow { "tomorrow" } else { "today" }.to_owned())
            }
            // Data of a Weather tag: 2 = tomorrow.
            Event::Rfid { app, data, .. } if app == "nabweatherd" => {
                let tomorrow = data
                    .as_deref()
                    .is_some_and(|data| data.as_bytes().first() == Some(&2));
                Some(if tomorrow { "tomorrow" } else { "today" }.to_owned())
            }
            _ => None,
        }
    }

    /// The rain within the hour of the forecast (`data`) announced, and the
    /// spoken forecasts of the weather's own schedule.
    async fn after_perform(
        &mut self,
        db: &Client,
        nabd: &Nabd,
        data: Option<&Forecast>,
        settings: &Settings,
    ) -> Result<()> {
        self.announce_rain(db, nabd, data, settings).await;
        let now = crate::services::local_now();
        let due = settings.vocal_flag
            && settings
                .vocal_date
                .is_some_and(|date| date < now.timestamp());
        if due {
            let kind = if now.hour() > 18 { "tomorrow" } else { "today" };
            self.say(db, nabd, kind, settings).await?;
        }
        if settings.frequency != 3 {
            return Ok(());
        }
        // Around wake-up (5 min after) and bedtime (5 min before), from the
        // clock's every-day settings.
        let row = db
            .query_opt("SELECT wakeup_hour, wakeup_min, sleep_hour, sleep_min FROM nabclockd_config WHERE id = 1", &[])
            .await?;
        let Some(row) = row else { return Ok(()) };
        let time = |hour: Option<i32>, minute: Option<i32>| -> Option<jiff::Zoned> {
            let time = jiff::civil::Time::new(
                i8::try_from(hour?).ok()?,
                i8::try_from(minute?).ok()?,
                0,
                0,
            )
            .ok()?;
            now.date()
                .to_datetime(time)
                .to_zoned(now.time_zone().clone())
                .ok()
        };
        let five = jiff::SignedDuration::from_mins(5);
        if let Some(wakeup) = time(row.try_get(0)?, row.try_get(1)?) {
            let after = wakeup.checked_add(five).ok();
            if now > wakeup && after.is_some_and(|after| now < after) {
                if !self.wakeup_done {
                    self.say(db, nabd, "today", settings).await?;
                    self.wakeup_done = true;
                }
            } else {
                self.wakeup_done = false;
            }
        }
        if let Some(bedtime) = time(row.try_get(2)?, row.try_get(3)?) {
            let before = bedtime.checked_sub(five).ok();
            if now < bedtime && before.is_some_and(|before| now > before) {
                if !self.bedtime_done {
                    self.say(db, nabd, "tomorrow", settings).await?;
                    self.bedtime_done = true;
                }
            } else {
                self.bedtime_done = false;
            }
        }
        Ok(())
    }

    /// Next spoken forecast, if none is pending.
    async fn after_schedule(&mut self, db: &Client) -> Result<()> {
        let row = db
            .query_opt(
                "SELECT weather_frequency, next_performance_weather_vocal_flag FROM nabweatherd_config WHERE id = 1",
                &[],
            )
            .await?;
        let Some(row) = row else { return Ok(()) };
        let (frequency, flag): (i32, Option<i32>) = (row.try_get(0)?, row.try_get(1)?);
        if flag.unwrap_or(0) != 0 {
            return Ok(());
        }
        let (date, flag) = match frequency {
            1 => (
                Some(Timestamp::now() + SignedDuration::from_mins(fastrand::i64(40..=70))),
                1,
            ),
            2 => (
                Some(Timestamp::now() + SignedDuration::from_mins(fastrand::i64(100..=190))),
                1,
            ),
            3 => (None, 0),
            _ => return Ok(()),
        };
        db.execute(
            "UPDATE nabweatherd_config SET next_performance_weather_vocal_date = $1, \
             next_performance_weather_vocal_flag = $2 WHERE id = 1",
            &[&date, &flag],
        )
        .await?;
        Ok(())
    }
}

/// The requests of the voice commands "la météo" and "la météo de demain",
/// in that order (Telegram /meteo): no date is today, a date of
/// `YYYY-MM-DD` other than today is tomorrow (`requested`).
pub fn today_and_tomorrow(today: jiff::civil::Date) -> Vec<Event> {
    let request = |date| Event::Asr {
        intent: "nabweatherd/forecast".to_owned(),
        date,
    };
    let mut requests = vec![request(None)];
    // No tomorrow only on the last day of the calendar of jiff.
    if let Ok(tomorrow) = today.tomorrow() {
        requests.push(request(Some(tomorrow.to_string())));
    }
    requests
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(animation_type: &str) -> Settings {
        Settings {
            place: Some((48.88, 2.38)),
            unit: 1,
            leds: Leds::of(Some(animation_type)),
            frequency: 1,
            vocal_date: None,
            vocal_flag: false,
            rain: RainSettings {
                aloud: false,
                ahead: SignedDuration::from_mins(15),
                written: false,
            },
        }
    }

    /// The service, without nabd's state nor a listener.
    fn service() -> Result<Weather> {
        Weather::new(
            watch::channel(None).1,
            Happenings::default(),
            Arc::default(),
        )
    }

    /// Rain `minutes` from now (None: dry all the hour).
    fn rain_in(minutes: Option<i64>) -> Hour {
        let now = Timestamp::now();
        Hour {
            shower: minutes.map(|minutes| meteofrance::rain::Shower {
                start: now + SignedDuration::from_mins(minutes),
                intensity: meteofrance::rain::Intensity::Light,
                end: None,
                strongest: meteofrance::rain::Intensity::Light,
            }),
            last: now + SignedDuration::from_hours(1),
        }
    }

    fn forecast(rain: bool) -> Forecast {
        Forecast {
            today: sky("Eclaircies"),
            tomorrow: sky("Averses faibles"),
            today_max: 5,
            tomorrow_max: 8,
            rain: Ok(rain_in(rain.then_some(40))),
        }
    }

    #[test]
    fn every_animation_is_valid_json() {
        for text in [SUNNY, CLOUDY, FOGGY, RAINY, SNOWY, STORMY, RAIN_ONE_HOUR] {
            assert!(animation(text).is_some());
        }
    }

    /// The glow of the rain pulses faster within 15 minutes of the rain,
    /// rounded as the rabbit says them, or once it rains; none when dry, or
    /// without its forecast (out of France).
    #[test]
    fn rain_glow_faster_when_near() {
        let Ok(weather) = service() else { return };
        let glow = |rain: Result<Hour, meteofrance::Error>| {
            let mut data = forecast(false);
            data.rain = rain;
            weather
                .animations(Some(&data), &settings("rain_only"))
                .into_iter()
                .find(|(id, _)| id == RAIN_INFO)
                .and_then(|(_, animation)| animation)
                .map(|animation| animation["tempo"].clone())
        };
        let slow = Some(serde_json::json!(16));
        let fast = Some(serde_json::json!(8));
        assert_eq!(glow(Ok(rain_in(Some(40)))), slow);
        assert_eq!(glow(Ok(rain_in(Some(18)))), slow);
        // « Dans 15 minutes »: faster.
        assert_eq!(glow(Ok(rain_in(Some(17)))), fast);
        assert_eq!(glow(Ok(rain_in(Some(14)))), fast);
        assert_eq!(glow(Ok(rain_in(Some(-5)))), fast);
        assert_eq!(glow(Ok(rain_in(None))), None);
        assert_eq!(glow(Err(meteofrance::Error::NotHere)), None);
        assert_eq!(glow(Err(meteofrance::Error::Unreachable)), None);
    }

    /// The forecast is refreshed for the rain announced, the LEDs showing
    /// nothing; not when nothing is announced, nor without a town, nor where
    /// Météo-France has no rain within the hour.
    #[test]
    fn refreshed_for_the_rain_announced() {
        let Ok(mut weather) = service() else { return };
        let mut quiet = settings("nothing");
        assert!(!weather.watched(&quiet));
        quiet.rain.aloud = true;
        assert!(weather.watched(&quiet));
        quiet.rain.aloud = false;
        quiet.rain.written = true;
        assert!(weather.watched(&quiet));
        weather.elsewhere = quiet.place;
        assert!(!weather.watched(&quiet));
        // Another town: asked again.
        quiet.place = Some((46.2, 6.1));
        assert!(weather.watched(&quiet));
        quiet.place = None;
        assert!(!weather.watched(&quiet));
    }

    #[test]
    fn skies() {
        assert_eq!(sky("Averses faibles").map(|(name, _)| name), Some("rainy"));
        assert_eq!(sky("Risque d'orages").map(|(name, _)| name), Some("stormy"));
        assert_eq!(sky("Inconnu"), None);
    }

    #[test]
    fn english_skies() {
        let name = |text: &str| sky(text).map(|(name, _)| name);
        for (text, sky) in [
            ("Sunny", "sunny"),
            ("Clear sky", "sunny"),
            ("Hazy sky", "cloudy"),
            ("Very cloudy", "cloudy"),
            ("Overcast sky", "cloudy"),
            ("Showers", "rainy"),
            ("Slight showers", "rainy"),
            ("Rain", "rainy"),
            ("Slight rain", "rainy"),
            ("Moderate rain", "rainy"),
            ("Heavy rain", "rainy"),
            ("Drizzle", "rainy"),
            ("Rain and snow", "snowy"),
            ("Mixed rain and snow showers", "snowy"),
            ("Snow", "snowy"),
            ("Slight snow", "snowy"),
            ("Moderate snow", "snowy"),
            ("Snow showers", "snowy"),
            ("Slight snow showers", "snowy"),
            ("Mist", "foggy"),
            ("Fog", "foggy"),
            ("Fog patches", "foggy"),
            ("Freezing fog", "foggy"),
            ("Dense freezing fog", "foggy"),
            ("Storms", "stormy"),
            // French texts seen in the same answers.
            ("Neige modérée", "snowy"),
            ("Averses de pluie et neige", "snowy"),
            ("Brouillard dense givrant", "foggy"),
        ] {
            assert_eq!(name(text), Some(sky), "{text}");
        }
        // Whatever the case and the spaces around.
        assert_eq!(name("sunny "), Some("sunny"));
        assert_eq!(name("BRUME"), Some("foggy"));
        // Left to the picture: given for sunny and cloudy skies alike.
        assert_eq!(name("Cloudy"), None);
        assert_eq!(name("Partly Cloudy"), None);
    }

    #[test]
    fn hail_storm_spellings() {
        for text in [
            "Orages avec grêle",
            "Orage avec grêle",
            "Risque de grêle",
            "Risque de grèle",
        ] {
            let expected = if text.starts_with("Orage") {
                "stormy"
            } else {
                "rainy"
            };
            assert_eq!(sky(text).map(|(name, _)| name), Some(expected), "{text}");
        }
    }

    #[test]
    fn skies_of_icons() {
        let name = |icon: &str| sky_of_icon(icon).map(|(name, _)| name);
        for (icon, sky) in [
            ("p1j", "sunny"),
            ("p2n", "sunny"),
            ("p2bisn", "cloudy"),
            ("p3bisj", "cloudy"),
            ("p4n", "cloudy"),
            ("p7bisj", "foggy"),
            ("p13terj", "rainy"),
            ("p15n", "rainy"),
            ("p16j", "stormy"),
            ("p22tern", "snowy"),
            ("p24bisj", "rainy"),
            ("p28n", "stormy"),
            ("p30quater", "stormy"),
        ] {
            assert_eq!(name(icon), Some(sky), "{icon}");
        }
        for icon in [
            "",
            "p",
            "p31j",
            "p0j",
            "x14j",
            "p14jx",
            "p14bisbis",
            "p-1j",
            "pj",
        ] {
            assert_eq!(name(icon), None, "{icon}");
        }
    }

    /// A forecast as Météo-France writes it.
    fn answer(forecast: Value) -> ForecastAnswer {
        serde_json::from_value(forecast).unwrap_or_default()
    }

    #[test]
    fn sky_of_a_day() {
        let day = |weather: Value| {
            answer(
                serde_json::json!({"daily_forecast": [{"dt": 1797033600, "weather12H": weather}]}),
            )
            .into_days()
            .remove(0)
        };
        let name = |day: &DayForecast| sky_of_day(day).map(|(name, _)| name);
        // A known description wins over the picture.
        let variable = day(serde_json::json!({"desc": "Variable", "icon": "p1j"}));
        assert_eq!(name(&variable), Some("cloudy"));
        let english = day(serde_json::json!({"desc": "Light showers", "icon": "p12bisj"}));
        assert_eq!(name(&english), Some("rainy"));
        let slight_rain = day(serde_json::json!({"desc": "Slight rain", "icon": "p13j"}));
        assert_eq!(name(&slight_rain), Some("rainy"));
        // "Cloudy": the picture decides.
        let cloudy = day(serde_json::json!({"desc": "Cloudy", "icon": "p3j"}));
        assert_eq!(name(&cloudy), Some("cloudy"));
        let clearing = day(serde_json::json!({"desc": "Cloudy", "icon": "p2j"}));
        assert_eq!(name(&clearing), Some("sunny"));
        assert_eq!(name(&day(serde_json::json!({"desc": "Nouveau"}))), None);
        assert_eq!(name(&day(Value::Null)), None);
        assert_eq!(name(&day(serde_json::json!(3))), None);
    }

    /// French descriptions apart from English ones (the answers of the
    /// weather of elsewhere keep only the French ones).
    #[test]
    fn french_skies() {
        assert_eq!(
            french_sky("Neige faible").map(|(name, _)| name),
            Some("snowy")
        );
        assert_eq!(
            french_sky(" COUVERT ").map(|(name, _)| name),
            Some("cloudy")
        );
        for english in ["Slight rain", "Sunny", "Cloudy", "Storms"] {
            assert_eq!(french_sky(english), None, "{english}");
        }
    }

    #[test]
    fn days_of_a_forecast() {
        let forecast = answer(serde_json::json!({
            "position": {"name": "Moscow"},
            "forecast": [{"dt": 1797033600, "T": {"value": -5}}],
            "daily_forecast": [
                {"dt": 1797033600, "T": {"min": -8, "max": -4.2},
                 "weather12H": {"icon": "p18j", "desc": "Neige faible"}},
                {"dt": "not a date"},
                {"dt": 1797120000, "T": {"min": null, "max": null}, "weather12H": null},
                {"dt": 1797206400, "T": {"min": "cold", "max": 2}},
            ]
        }));
        let days = forecast.into_days();
        assert_eq!(days.len(), 3);
        assert_eq!(days[0].date, jiff::civil::date(2026, 12, 12));
        assert_eq!(days[0].description, "Neige faible");
        assert_eq!((days[0].min, days[0].max), (Some(-8.0), Some(-4.2)));
        assert_eq!(days[0].sky().map(|(name, _)| name), Some("snowy"));
        assert_eq!(days[1].date, jiff::civil::date(2026, 12, 13));
        assert_eq!(
            (days[1].min, days[1].max, days[1].sky()),
            (None, None, None)
        );
        // One odd field: that field only is lost.
        assert_eq!((days[2].min, days[2].max), (None, Some(2.0)));
        assert!(answer(serde_json::json!({})).into_days().is_empty());
        assert!(
            answer(serde_json::json!({"daily_forecast": "none"}))
                .into_days()
                .is_empty()
        );
    }

    /// A forecast too large is refused, not read into memory.
    #[tokio::test]
    async fn large_forecasts_are_refused() -> anyhow::Result<()> {
        let url =
            crate::http::tests::serve(vec![b' '; meteofrance::MAX_JSON_BYTES + 1], true).await?;
        let api = url.trim_end_matches('/');
        let refused = forecast_days(&reqwest::Client::new(), api, (55.75, 37.62)).await;
        assert_eq!(refused, Err(meteofrance::Error::TooLarge));
        Ok(())
    }

    /// The position of a forecast says where the rain within the hour is
    /// (the test itself: `meteofrance::rain::here`).
    #[test]
    fn rain_only_where_available() {
        let here = |forecast: Value| meteofrance::rain::here(answer(forecast).position.as_ref());
        assert!(here(
            serde_json::json!({"position": {"rain_product_available": 1}})
        ));
        // La Réunion: null, and /rain answers 400.
        assert!(!here(
            serde_json::json!({"position": {"rain_product_available": null}})
        ));
        assert!(!here(serde_json::json!({})));
    }

    #[test]
    fn animations_by_type() {
        let Ok(weather) = service() else { return };
        let shown = |kind: &str, rain: bool| {
            weather
                .animations(Some(&forecast(rain)), &settings(kind))
                .into_iter()
                .map(|(id, animation)| (id, animation.is_some()))
                .collect::<Vec<_>>()
        };
        let both = |rain: bool, sky: bool| {
            vec![
                (RAIN_INFO.to_owned(), rain),
                ("nabweatherd".to_owned(), sky),
            ]
        };
        assert_eq!(shown("weather_and_rain", true), both(true, true));
        assert_eq!(shown("weather_and_rain", false), both(false, true));
        assert_eq!(shown("weather_only", true), both(false, true));
        assert_eq!(shown("rain_only", true), both(true, false));
        assert_eq!(shown("nothing", true), both(false, false));
        // No forecast: both taken away, the rain shown before included.
        let cleared: Vec<(String, bool)> = weather
            .animations(None, &settings("weather_and_rain"))
            .into_iter()
            .map(|(id, animation)| (id, animation.is_some()))
            .collect();
        assert_eq!(cleared, both(false, false));
    }

    /// The LEDs need the forecast for the three animations only: not for
    /// "nothing", NULL or a value they cannot show.
    #[test]
    fn leds_need_the_forecast() {
        let Ok(weather) = service() else { return };
        for kind in ["weather_and_rain", "weather_only", "rain_only"] {
            assert!(weather.on_leds(&settings(kind)), "{kind}");
        }
        for kind in ["nothing", "", "rain"] {
            assert!(!weather.on_leds(&settings(kind)), "{kind:?}");
        }
        assert!(!weather.on_leds(&Settings {
            leds: Leds::of(None),
            ..settings("nothing")
        }));
    }

    #[test]
    fn messages() {
        let Ok(weather) = service() else { return };
        let audio = |kind: &str, settings: &Settings| {
            weather
                .message(kind, Some(&forecast(false)), settings)
                .map(|message| message["body"][0]["audio"].clone())
        };
        assert_eq!(
            audio("tomorrow", &settings("nothing")),
            Some(serde_json::json!([
                "nabweatherd/tomorrow.mp3",
                "nabweatherd/sky/rainy.mp3",
                "nabweatherd/temp/8.mp3",
                "nabweatherd/degree.mp3"
            ]))
        );
        let mut fahrenheit = settings("nothing");
        fahrenheit.unit = FAHRENHEIT;
        assert_eq!(
            audio("today", &fahrenheit).map(|audio| audio[2].clone()),
            Some(serde_json::json!("nabweatherd/temp/41.mp3"))
        );
        // No forecast: said so.
        assert_eq!(
            weather
                .message("today", None, &settings("nothing"))
                .map(|message| message["body"][0]["audio"].clone()),
            Some(serde_json::json!(["nabweatherd/no-data-error.mp3"]))
        );
        // An unknown sky: the day and its temperature, without the sky.
        let mut unknown = forecast(false);
        unknown.tomorrow = None;
        assert_eq!(
            weather
                .message("tomorrow", Some(&unknown), &settings("nothing"))
                .map(|message| message["body"][0]["audio"].clone()),
            Some(serde_json::json!([
                "nabweatherd/tomorrow.mp3",
                "nabweatherd/temp/8.mp3",
                "nabweatherd/degree.mp3"
            ]))
        );
        let mut nowhere = settings("nothing");
        nowhere.place = None;
        assert_eq!(
            audio("today", &nowhere).map(|audio| audio[0].clone()),
            Some(serde_json::json!("nabweatherd/no-location-error.mp3"))
        );
    }

    #[test]
    fn tags_today_or_tomorrow() {
        let Ok(weather) = service() else { return };
        let tag = |data: Option<&str>| Event::Rfid {
            app: "nabweatherd".to_owned(),
            uid: String::new(),
            data: data.map(str::to_owned),
        };
        assert_eq!(weather.requested(&tag(None)).as_deref(), Some("today"));
        assert_eq!(
            weather.requested(&tag(Some("\u{2}"))).as_deref(),
            Some("tomorrow")
        );
    }

    #[test]
    fn voice_today_or_tomorrow() {
        let Ok(weather) = service() else { return };
        let voice = |date: Option<String>| Event::Asr {
            intent: "nabweatherd/forecast".to_owned(),
            date,
        };
        let today = crate::services::local_now().date();
        let tomorrow = today.tomorrow().map(|day| day.to_string()).ok();
        assert_eq!(weather.requested(&voice(None)).as_deref(), Some("today"));
        assert_eq!(
            weather
                .requested(&voice(Some(format!("{today} 00:00:00 +01:00"))))
                .as_deref(),
            Some("today")
        );
        assert_eq!(
            weather
                .requested(&voice(tomorrow.map(|day| format!("{day} 00:00:00 +01:00"))))
                .as_deref(),
            Some("tomorrow")
        );
        // Telegram /meteo: today, then tomorrow.
        let asked: Vec<Option<String>> = today_and_tomorrow(today)
            .iter()
            .map(|request| weather.requested(request))
            .collect();
        assert_eq!(
            asked,
            [Some("today".to_owned()), Some("tomorrow".to_owned())]
        );
        let other = Event::Asr {
            intent: "nabairqualityd/forecast".to_owned(),
            date: None,
        };
        assert_eq!(weather.requested(&other), None);
    }
}
