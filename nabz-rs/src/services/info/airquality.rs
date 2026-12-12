//! Air quality (replaces the Python daemon nabairqualityd): index of the
//! measuring station closest to the Weather city (aqicn.org), shown on the
//! LEDs and said on request.

use std::time::Duration;

use anyhow::Result;
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};
use tokio_postgres::Client;

use super::{Info, message_packet};
use crate::nabd::Event;

/// Token of the pynab project for aqicn.org (public in pynab's code).
const AQICN_TOKEN: &str = "adeaf91dbcaedc6c768e1a25156f982ee1ac5845";
/// Data is kept this long: the voice, a tag and the card answer at once.
const CACHE: SignedDuration = SignedDuration::from_hours(1);

/// Level of the index: 0 bad (> 100), 1 moderate (> 50), 2 good.
pub fn level(index: Option<f64>) -> usize {
    match index {
        Some(index) if index <= 50.0 => 2,
        Some(index) if index <= 100.0 => 1,
        _ => 0, // unknown index: assume the worst
    }
}

const MESSAGES: [&str; 3] = ["bad", "moderate", "good"];

fn frames(frames: &[&str]) -> Vec<Value> {
    frames
        .iter()
        .map(|frame| {
            let colour = |lit: char| if lit == '1' { "00ffff" } else { "000000" };
            let mut chars = frame.chars();
            let (left, center, right) = (
                chars.next().unwrap_or('0'),
                chars.next().unwrap_or('0'),
                chars.next().unwrap_or('0'),
            );
            json!({"left": colour(left), "center": colour(center), "right": colour(right)})
        })
        .collect()
}

/// Animations of nabairqualityd (cyan): bad, moderate, good.
fn animation(level: usize) -> Value {
    match level {
        2 => json!({"tempo": 42, "colors": frames(&["111", "111", "111", "000"])}),
        1 => json!({"tempo": 14, "colors": frames(&[
            "011", "110", "111", "111", "111", "111", "101", "001", "000", "010", "011", "111", "111",
            "111", "110", "101", "011",
        ])}),
        _ => json!({"tempo": 14, "colors": frames(&[
            "010", "011", "111", "100", "000", "010", "011", "000", "110", "111", "001", "100", "010",
            "000", "101", "010",
        ])}),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// aqi or pm25.
    index: String,
    /// always, alert (only when not good) or nothing.
    visual: String,
    /// (latitude, longitude) of the Weather city.
    place: Option<(f64, f64)>,
}

pub struct AirQuality {
    http: reqwest::Client,
    cache: Option<(Settings, Timestamp, usize)>,
}

impl AirQuality {
    pub fn new() -> Result<Self> {
        Ok(Self {
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .build()?,
            cache: None,
        })
    }

    /// (level, station name) from aqicn.org.
    async fn download(&self, settings: &Settings) -> Result<(usize, String)> {
        let place = settings.place.map_or_else(
            || "here".to_owned(),
            |(lat, lon)| format!("geo:{lat};{lon}"),
        );
        let answer: Value = self
            .http
            .get(format!("https://api.waqi.info/feed/{place}/"))
            .query(&[("token", AQICN_TOKEN)])
            .send()
            .await?
            .json()
            .await?;
        let data = &answer["data"];
        let aqi = data["aqi"].as_f64();
        let index = if settings.index == "pm25" {
            data["iaqi"]["pm25"]["v"].as_f64().or(aqi)
        } else {
            aqi
        };
        let city = data["city"]["name"].as_str().unwrap_or("-").to_owned();
        if answer["status"] != "ok" {
            anyhow::bail!("aqicn: {}", answer["data"]);
        }
        Ok((level(index), city))
    }
}

impl Info for AirQuality {
    const NAME: &'static str = "nabairqualityd";
    type Settings = Settings;
    type Data = usize;

    fn interval() -> SignedDuration {
        SignedDuration::from_hours(1)
    }

    async fn settings(
        &mut self,
        db: &Client,
    ) -> Result<(Option<Timestamp>, Option<String>, Settings)> {
        let row = db
            .query_opt(
                "SELECT a.next_performance_date, a.next_performance_type, a.index_airquality, \
                 a.visual_airquality, w.location \
                 FROM nabairqualityd_config a LEFT JOIN nabweatherd_config w ON w.id = 1 WHERE a.id = 1",
                &[],
            )
            .await?;
        let Some(row) = row else {
            return Ok((
                None,
                None,
                Settings {
                    index: "aqi".to_owned(),
                    visual: "always".to_owned(),
                    place: None,
                },
            ));
        };
        let location: Option<Value> = row.try_get(4)?;
        let place = location
            .and_then(|location| Some((location["lat"].as_f64()?, location["lon"].as_f64()?)));
        Ok((
            row.try_get(0)?,
            row.try_get(1)?,
            Settings {
                index: row
                    .try_get::<_, Option<String>>(2)?
                    .unwrap_or_else(|| "aqi".to_owned()),
                visual: row
                    .try_get::<_, Option<String>>(3)?
                    .unwrap_or_else(|| "always".to_owned()),
                place,
            },
        ))
    }

    async fn fetch(&mut self, db: &Client, settings: &Settings) -> Result<Option<usize>> {
        let now = Timestamp::now();
        if let Some((cached, until, level)) = &self.cache
            && cached == settings
            && *until > now
        {
            return Ok(Some(*level));
        }
        match self.download(settings).await {
            Ok((level, city)) => {
                self.cache = Some((settings.clone(), now + CACHE, level));
                // Station shown on the card.
                let result = db
                    .execute(
                        "UPDATE nabairqualityd_config SET localisation = $1 WHERE id = 1 \
                         AND localisation IS DISTINCT FROM $1",
                        &[&json!(city)],
                    )
                    .await;
                if let Err(error) = result {
                    tracing::warn!(%error, "saving the station");
                }
                Ok(Some(level))
            }
            Err(error) => Err(error.context("air quality")),
        }
    }

    fn animations(
        &self,
        data: Option<&usize>,
        settings: &Settings,
    ) -> Vec<(String, Option<Value>)> {
        let shown = match data {
            None => None,
            Some(_) if settings.visual == "nothing" => None,
            Some(2) if settings.visual == "alert" => None,
            Some(level) => Some(animation(*level)),
        };
        vec![(Self::NAME.to_owned(), shown)]
    }

    fn message(&self, kind: &str, data: Option<&usize>, _settings: &Settings) -> Option<Value> {
        match data {
            None => Some(message_packet(
                Self::NAME,
                &["nabairqualityd/no-data-error.mp3".to_owned()],
            )),
            Some(level) if kind == "today" => Some(message_packet(
                Self::NAME,
                &[format!(
                    "nabairqualityd/{}.mp3",
                    MESSAGES.get(*level).unwrap_or(&"bad")
                )],
            )),
            Some(_) => None,
        }
    }

    fn requested(&self, event: &Event) -> Option<String> {
        match event {
            Event::Asr { intent, .. } if intent == "nabairqualityd/forecast" => {
                Some("today".to_owned())
            }
            Event::Rfid { app, .. } if app == "nabairqualityd" => Some("today".to_owned()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The colours computed for the LEDs are those nabd-rs accepts
    /// (`nabclient::colours`, test `couleurs_de_nabz_acceptees` of
    /// nabd-rs for the literal ones).
    #[test]
    fn colours_accepted_by_nabd() {
        for level in 0..3 {
            let animation = animation(level);
            assert_eq!(
                nabclient::colours::check_info_colours(&animation["colors"]),
                Ok(()),
                "{animation}"
            );
        }
    }

    #[test]
    fn levels() {
        assert_eq!(level(Some(20.0)), 2);
        assert_eq!(level(Some(50.0)), 2);
        assert_eq!(level(Some(51.0)), 1);
        assert_eq!(level(Some(101.0)), 0);
        assert_eq!(level(None), 0);
    }

    #[test]
    fn animations_follow_the_visual_setting() {
        let Ok(service) = AirQuality::new() else {
            return;
        };
        let settings = |visual: &str| Settings {
            index: "aqi".to_owned(),
            visual: visual.to_owned(),
            place: None,
        };
        assert!(
            service.animations(Some(&2), &settings("always"))[0]
                .1
                .is_some()
        );
        assert!(
            service.animations(Some(&2), &settings("alert"))[0]
                .1
                .is_none()
        );
        assert!(
            service.animations(Some(&0), &settings("alert"))[0]
                .1
                .is_some()
        );
        assert!(
            service.animations(Some(&0), &settings("nothing"))[0]
                .1
                .is_none()
        );
        assert!(service.animations(None, &settings("always"))[0].1.is_none());
    }

    /// Asked offline (the download failed): the rabbit says so, not
    /// silence.
    #[test]
    fn no_data_said_when_asked() {
        let Ok(service) = AirQuality::new() else {
            return;
        };
        let settings = Settings {
            index: "aqi".to_owned(),
            visual: "always".to_owned(),
            place: None,
        };
        assert_eq!(
            service
                .message("today", None, &settings)
                .map(|message| message["body"][0]["audio"].clone()),
            Some(json!(["nabairqualityd/no-data-error.mp3"]))
        );
    }

    #[test]
    fn voice_and_tag_ask_for_today() {
        let Ok(service) = AirQuality::new() else {
            return;
        };
        let voice = |intent: &str| Event::Asr {
            intent: intent.to_owned(),
            date: None,
        };
        assert_eq!(
            service
                .requested(&voice("nabairqualityd/forecast"))
                .as_deref(),
            Some("today")
        );
        assert_eq!(service.requested(&voice("nabweatherd/forecast")), None);
    }

    #[test]
    fn same_animations_as_pynab() {
        // First frame of "moderate" in nabairqualityd: left off, center and right cyan.
        assert_eq!(
            animation(1)["colors"][0],
            json!({"left": "000000", "center": "00ffff", "right": "00ffff"})
        );
        assert_eq!(animation(1)["colors"].as_array().map(Vec::len), Some(17));
        assert_eq!(animation(0)["colors"].as_array().map(Vec::len), Some(16));
    }
}
