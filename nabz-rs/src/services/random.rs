//! Tai chi and Surprises (moods): performances at random times (replace the
//! Python daemons nabtaichid and nabsurprised, NabRandomService).
//!
//! The frequency and the next time are in the tables of their Django cards;
//! "Now" on a card sets the next time to now and sends SIGUSR1.

use std::sync::Arc;

use anyhow::Result;
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio_postgres::Client;

use super::{clock, wait_or_reload};
use crate::choreographies::{self, Library, Usage};
use crate::nabd::{self, Event, Nabd};

/// One of the two services.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Taichi,
    Surprise,
}

impl Kind {
    fn app(self) -> &'static str {
        match self {
            Kind::Taichi => "nabtaichid",
            Kind::Surprise => "nabsurprised",
        }
    }

    /// (table, frequency column, next time column).
    fn columns(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Kind::Taichi => ("nabtaichid_config", "taichi_frequency", "next_taichi"),
            Kind::Surprise => ("nabsurprised_config", "surprise_frequency", "next_surprise"),
        }
    }

    /// Seconds before the next performance (`random`: uniform in 0..1).
    pub fn random_delay(self, frequency: i32, random: f64) -> f64 {
        match self {
            // Same formula as nabtaichid: the higher the frequency, the sooner.
            Kind::Taichi => f64::from(256 - frequency) * 60.0 * (random * 255.0 + 64.0) / 128.0,
            Kind::Surprise => {
                let (low, high) = match frequency {
                    250.. => (0.0, 1200.0),
                    125.. => (1200.0, 3600.0),
                    50.. => (3600.0, 7200.0),
                    _ => (7200.0, 10800.0),
                };
                low + random * (high - low)
            }
        }
    }
}

/// A surprise: language ("" : the rabbit's) and type (surprise, carrot…).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Surprise {
    pub lang: String,
    pub kind: String,
}

impl Surprise {
    /// Data of a Surprise tag: [language, type] (nabsurprised/rfid_data.py).
    pub fn from_tag(data: Option<&str>) -> Surprise {
        const KINDS: [&str; 5] = ["surprise", "carrot", "birthday", "autopromo", "02-14"];
        let bytes = data.unwrap_or_default().as_bytes();
        let (lang, kind) = if bytes.len() >= 2 {
            (
                super::TAG_LANGS
                    .get(usize::from(bytes[0]))
                    .copied()
                    .unwrap_or(""),
                KINDS
                    .get(usize::from(bytes[1]))
                    .copied()
                    .unwrap_or("surprise"),
            )
        } else {
            ("", "surprise")
        };
        Surprise {
            lang: lang.to_owned(),
            kind: kind.to_owned(),
        }
    }

    /// Sounds of the surprise; the scheduled one (`None`) also plays the
    /// sounds of the day (e.g. 02-14) when there are some.
    pub fn packet(surprise: Option<&Surprise>, today: &str, expiration: &str) -> Value {
        let path = match surprise {
            None => format!("nabsurprised/{today}/*.mp3;nabsurprised/*.mp3"),
            Some(surprise) => {
                let prefix = super::lang_prefix(&surprise.lang);
                let folder = if surprise.kind == "surprise" {
                    String::new()
                } else {
                    format!("{}/", surprise.kind)
                };
                format!("{prefix}nabsurprised/{folder}*.mp3")
            }
        };
        json!({
            "type": "message",
            "signature": {"audio": ["nabsurprised/respirations/*.mp3"]},
            "body": [{"audio": [path]}],
            "expiration": expiration,
        })
    }
}

/// The tai chi of pynab, unless another is chosen in the page Choreographies.
pub const TAICHI: &str = "nabtaichid/taichi.chor";

/// What to perform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Performance {
    Taichi,
    /// At the scheduled time: any surprise, or the sounds of the day (02-14…).
    ScheduledSurprise,
    /// Asked by a tag (its language and type) or by the voice.
    Surprise(Surprise),
}

/// Surprise types a voice command may ask for (`nabsurprised/<type>`).
const VOICE_INTENTS: [&str; 4] = ["surprise", "carrot", "autopromo", "birthday"];

impl Kind {
    fn scheduled(self) -> Performance {
        match self {
            Kind::Taichi => Performance::Taichi,
            Kind::Surprise => Performance::ScheduledSurprise,
        }
    }
}

async fn perform(nabd: &Nabd, performance: &Performance) -> Result<()> {
    let expiration = super::expires_in(1);
    let today = || super::local_now().strftime("%m-%d").to_string();
    let (mut packet, usage) = match performance {
        Performance::Taichi => (choreographies::command(TAICHI, &expiration), Usage::Taichi),
        Performance::ScheduledSurprise => (
            Surprise::packet(None, &today(), &expiration),
            Usage::Surprise,
        ),
        Performance::Surprise(surprise) => (
            Surprise::packet(Some(surprise), &today(), &expiration),
            Usage::Surprise,
        ),
    };
    Library::default().apply(usage, &mut packet).await;
    nabd.send(&packet).await
}

/// What a voice command or a tag asks this service to perform, if anything.
pub fn requested(kind: Kind, event: &Event) -> Option<Performance> {
    match (kind, event) {
        (Kind::Taichi, Event::Asr { intent, .. }) if intent == "nabtaichid/taichi" => {
            Some(Performance::Taichi)
        }
        (Kind::Surprise, Event::Asr { intent, .. }) => intent
            .strip_prefix("nabsurprised/")
            .filter(|kind| VOICE_INTENTS.contains(kind))
            .map(|kind| {
                Performance::Surprise(Surprise {
                    lang: String::new(),
                    kind: kind.to_owned(),
                })
            }),
        (_, Event::Rfid { app, data, .. }) if app == kind.app() => Some(match kind {
            Kind::Taichi => Performance::Taichi,
            Kind::Surprise => Performance::Surprise(Surprise::from_tag(data.as_deref())),
        }),
        _ => None,
    }
}

/// Frequencies of the cards: 0 (never) to 255 (most often).
const MAX_FREQUENCY: i32 = 255;

/// Next random time after `now` (`random`: uniform in 0..1); None when the
/// frequency is 0 (never).
pub fn next_time(kind: Kind, frequency: i32, now: Timestamp, random: f64) -> Option<Timestamp> {
    let frequency = frequency.clamp(0, MAX_FREQUENCY);
    if frequency == 0 {
        return None;
    }
    after(now, kind.random_delay(frequency, random))
}

/// `now` and `seconds` after (a delay drawn: a day at most, never
/// negative; NaN is none).
pub fn after(now: Timestamp, seconds: f64) -> Option<Timestamp> {
    #[allow(clippy::cast_possible_truncation)] // a day at most, in ms; NaN gives 0
    let delay = SignedDuration::from_millis((seconds.max(0.0) * 1000.0) as i64);
    now.checked_add(delay).ok()
}

pub async fn run(
    kind: Kind,
    db: Arc<Client>,
    nabd: Arc<Nabd>,
    mut reload: watch::Receiver<()>,
) -> Result<()> {
    let (table, frequency_column, next_column) = kind.columns();
    let mut events = nabd.events();
    // The next time is drawn from the clock: wait until it is right. Without
    // a battery, the Pi boots hours behind; a time drawn then is already past
    // once the clock is set, and the performance would start at once.
    while !clock::wait_synchronized(&mut reload, clock::synchronized_since_boot).await? {}
    // At boot, and after a voice command or a tag, the saved time is kept.
    let mut keep_saved = true;
    loop {
        let row = db
            .query_opt(
                &format!("SELECT {frequency_column}, {next_column} FROM {table} WHERE id = 1"),
                &[],
            )
            .await?;
        let (frequency, saved): (i32, Option<Timestamp>) = match row {
            Some(row) => (row.try_get(0)?, row.try_get(1)?),
            None => (30, None),
        };
        let now = Timestamp::now();
        let next = match saved {
            Some(saved) if saved <= now => {
                perform(&nabd, &kind.scheduled()).await?;
                None // played: compute the next one
            }
            Some(saved) if keep_saved => Some(saved),
            _ => next_time(kind, frequency, now, fastrand::f64()),
        };
        keep_saved = false;
        if next != saved {
            db.execute(
                &format!("UPDATE {table} SET {next_column} = $1 WHERE id = 1"),
                &[&next],
            )
            .await?;
        }
        // Nothing scheduled: wait for a change, a voice command or a tag.
        let wait = next.map(|next| super::time_until(next, Timestamp::now()));
        tokio::select! {
            waited = wait_or_reload(&mut reload, wait) => waited?,
            event = nabd::next_event(&mut events) => {
                let Some(event) = event else { return Ok(()) };
                if let Some(performance) = requested(kind, &event) {
                    perform(&nabd, &performance).await?;
                }
                keep_saved = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taichi_delays() {
        // Frequency 30 (default): between 1 h 46 and 9 h 10.
        assert!((Kind::Taichi.random_delay(30, 0.0) - 6780.0).abs() < 1.0);
        assert!((Kind::Taichi.random_delay(30, 1.0) - 33795.0).abs() < 1.0);
    }

    #[test]
    fn surprise_delays_by_frequency() {
        assert_eq!(Kind::Surprise.random_delay(250, 0.5), 600.0);
        assert_eq!(Kind::Surprise.random_delay(125, 0.0), 1200.0);
        assert_eq!(Kind::Surprise.random_delay(50, 1.0), 7200.0);
        assert_eq!(Kind::Surprise.random_delay(30, 0.0), 7200.0);
    }

    #[test]
    fn surprise_tags() {
        assert_eq!(
            Surprise::from_tag(None),
            Surprise {
                lang: String::new(),
                kind: "surprise".to_owned()
            }
        );
        assert_eq!(
            Surprise::from_tag(Some("\u{1}\u{1}")),
            Surprise {
                lang: "fr_FR".to_owned(),
                kind: "carrot".to_owned()
            }
        );
        assert_eq!(Surprise::from_tag(Some("\u{9}\u{9}")).kind, "surprise");
    }

    #[test]
    fn surprise_sounds() {
        let expiration = "2026-02-14T10:00:00+00:00";
        let scheduled = Surprise::packet(None, "02-14", expiration);
        assert_eq!(
            scheduled["body"][0]["audio"][0],
            "nabsurprised/02-14/*.mp3;nabsurprised/*.mp3"
        );
        let carrot = Surprise {
            lang: "fr_FR".to_owned(),
            kind: "carrot".to_owned(),
        };
        assert_eq!(
            Surprise::packet(Some(&carrot), "02-14", expiration)["body"][0]["audio"][0],
            "fr_FR/nabsurprised/carrot/*.mp3"
        );
    }

    #[test]
    fn requests() {
        let tag = |app: &str, data: Option<&str>| Event::Rfid {
            app: app.to_owned(),
            uid: String::new(),
            data: data.map(str::to_owned),
        };
        let taichi = tag("nabtaichid", None);
        assert_eq!(requested(Kind::Taichi, &taichi), Some(Performance::Taichi));
        assert_eq!(requested(Kind::Surprise, &taichi), None);
        assert_eq!(
            requested(Kind::Surprise, &tag("nabsurprised", Some("\u{1}\u{1}"))),
            Some(Performance::Surprise(Surprise {
                lang: "fr_FR".to_owned(),
                kind: "carrot".to_owned()
            }))
        );
        let asr = |intent: &str| Event::Asr {
            intent: intent.to_owned(),
            date: None,
        };
        assert_eq!(
            requested(Kind::Taichi, &asr("nabtaichid/taichi")),
            Some(Performance::Taichi)
        );
        assert_eq!(requested(Kind::Taichi, &asr("nabsurprised/carrot")), None);
        assert_eq!(
            requested(Kind::Surprise, &asr("nabsurprised/carrot")),
            Some(Performance::Surprise(Surprise {
                lang: String::new(),
                kind: "carrot".to_owned()
            }))
        );
        assert_eq!(requested(Kind::Surprise, &asr("nabsurprised/other")), None);
        assert_eq!(requested(Kind::Surprise, &asr("nabtaichid/taichi")), None);
    }

    #[test]
    fn next_times_bounded() {
        let now = Timestamp::now();
        assert_eq!(next_time(Kind::Taichi, 0, now, 0.5), None);
        assert_eq!(next_time(Kind::Surprise, -3, now, 0.5), None);
        // Out of range (the card allows 0-255): clamped, never panics.
        for frequency in [255, 256, 1000, i32::MAX] {
            for random in [0.0, 1.0, f64::NAN] {
                let next = next_time(Kind::Taichi, frequency, now, random);
                assert!(next.is_some_and(|next| next >= now), "{frequency} {random}");
            }
        }
        assert_eq!(
            next_time(Kind::Surprise, 250, now, 0.5),
            Some(now + SignedDuration::from_secs(600))
        );
    }
}
