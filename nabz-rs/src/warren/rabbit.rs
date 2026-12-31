//! What the warren asks nabd: the packets of each effect. The sounds are
//! those of the Mastodon marriage (data of nabmastodond): the melody of
//! the wedding, the breath of the ears (and of « je pense à toi »), the
//! farewell. A wink, « je pense à toi » or a choreography sent waits a
//! minute at most: a rabbit asleep does not play it at its wakeup. The
//! greeting of the Rabbit Day waits until the end of the day: once a year,
//! it is played at the wakeup.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use nabchor::chor::{ChorError, Choreography, Ear, Ears, Leds, Light, Step};
use serde_json::{Value, json};

use super::family::Effect;
use crate::birthdays::schedule;
use crate::services::{expires_in, rfc3339};

/// Returned by nabd in its answers.
pub const REQUEST_ID: &str = "nabwarrend";
/// An effect waits at most this long for a rabbit asleep or busy.
const EXPIRATION_MINUTES: i64 = 1;
/// The wedding and the farewell wait a little longer.
const EVENT_EXPIRATION_MINUTES: i64 = 5;

const PINK: Light = Light::Colour(0xff, 0x4f, 0xa3);
/// The International Rabbit Day (1.20): a carrot (the nose and the center)
/// and its green tops (the sides), bright and soft.
const CARROT: Light = Light::Colour(0xff, 0x6a, 0x00);
const CARROT_TOP: Light = Light::Colour(0x2e, 0x8b, 0x2e);
const SOFT_CARROT: Light = Light::Colour(0x80, 0x35, 0x00);
const SOFT_TOP: Light = Light::Colour(0x17, 0x46, 0x17);
/// The colours of the carrot, bright then soft: (the carrot, its tops). Of
/// its dance, of its greeting, and of the glow of the day
/// (`birthdays::rabbit_day`).
pub(crate) const CARROT_COLOURS: [(Light, Light); 2] =
    [(CARROT, CARROT_TOP), (SOFT_CARROT, SOFT_TOP)];
const SOFT_PINK: Light = Light::Colour(0x80, 0x10, 0x40);
const PALE_PINK: Light = Light::Colour(0x40, 0x10, 0x20);
const PALE_LILAC: Light = Light::Colour(0x18, 0x0c, 0x20);
/// The lullaby of a birth: a soft breath, among the sounds of the rabbit.
const LULLABY: &str = "nabsurprised/respirations/Respiration10.mp3";

fn lights(light: Light) -> Leds {
    Leds {
        nose: Some(light),
        left: Some(light),
        center: Some(light),
        right: Some(light),
        ..Leds::default()
    }
}

fn both(position: u8) -> Ears {
    let ear = Some(Ear {
        position,
        backward: false,
    });
    Ears {
        left: ear,
        right: ear,
    }
}

/// The wink: the body blinks pink twice, 1.2 s, the ears untouched.
pub fn wink() -> Choreography {
    let step = |light| Step {
        ticks: 3,
        leds: lights(light),
        ears: Ears::default(),
    };
    Choreography {
        tempo_ms: 100,
        steps: vec![step(PINK), step(Light::Off), step(PINK), step(Light::Off)],
    }
}

/// The carrot on the body: the nose and the center `carrot`, the sides
/// `top`.
fn carrot_lights((carrot, top): (Light, Light)) -> Leds {
    Leds {
        nose: Some(carrot),
        left: Some(top),
        center: Some(carrot),
        right: Some(top),
        ..Leds::default()
    }
}

/// The body beats softly three times, `bright` and `soft`, 3 s, the ears
/// untouched.
fn beat(bright: Leds, soft: Leds) -> Choreography {
    let step = |ticks, leds| Step {
        ticks,
        leds,
        ears: Ears::default(),
    };
    let beat = [
        step(3, bright.clone()),
        step(2, soft),
        step(3, bright),
        step(2, lights(Light::Off)),
    ];
    Choreography {
        tempo_ms: 100,
        steps: beat.iter().cycle().take(3 * beat.len()).cloned().collect(),
    }
}

/// Both ears together, forward and back twice, then upright, the body
/// `bright` and `soft`, 3 s.
fn ears_dance(bright: Leds, soft: Leds) -> Choreography {
    let step = |ears: u8, leds| Step {
        ticks: 6,
        leds,
        ears: both(ears),
    };
    Choreography {
        tempo_ms: 100,
        steps: vec![
            step(5, bright.clone()),
            step(0, soft.clone()),
            step(5, bright),
            step(0, soft),
            step(0, lights(Light::Off)),
        ],
    }
}

/// « Je pense à toi »: the body beats softly in pink three times, 3 s,
/// the ears untouched.
pub fn thinking() -> Choreography {
    beat(lights(PINK), lights(SOFT_PINK))
}

/// The wedding: pink lights and both ears together, forward and back
/// twice, then upright: in phase on every rabbit of the family.
pub fn ceremony() -> Choreography {
    ears_dance(lights(PINK), lights(SOFT_PINK))
}

/// The International Rabbit Day (1.20), at the singing times: the dance of
/// the wedding, in the colours of the carrot.
pub fn carrot() -> Choreography {
    let [bright, soft] = CARROT_COLOURS.map(carrot_lights);
    ears_dance(bright, soft)
}

/// The greeting of the Rabbit Day from the family (1.20): the beat of « je
/// pense à toi », in the colours of the carrot.
pub fn carrot_beat() -> Choreography {
    let [bright, soft] = CARROT_COLOURS.map(carrot_lights);
    beat(bright, soft)
}

/// The ceremony of a birth (1.17): pale pink, both ears forward and back
/// once, softly, then upright.
pub fn lullaby() -> Choreography {
    let step = |ears: u8, light| Step {
        ticks: 10,
        leds: lights(light),
        ears: both(ears),
    };
    Choreography {
        tempo_ms: 100,
        steps: vec![step(3, PALE_PINK), step(0, PALE_PINK), step(0, Light::Off)],
    }
}

/// The meeting of a crush (1.17): from the last ears `(left, right)`, the
/// left ear one notch forward and back, twice, and a pale lilac glow at
/// the nose; 2 s. Positioned from the last ears of the family: nabchor
/// knows absolute positions only.
pub fn frisson(left: u8, right: u8) -> Choreography {
    let ear = |position| {
        Some(Ear {
            position,
            backward: false,
        })
    };
    let step = |position, nose| Step {
        ticks: 5,
        leds: Leds {
            nose: Some(nose),
            ..Leds::default()
        },
        ears: Ears {
            left: ear(position),
            right: ear(right),
        },
    };
    let quiver = (left + 1).min(super::protocol::MAX_EAR);
    Choreography {
        tempo_ms: 100,
        steps: vec![
            step(quiver, PALE_LILAC),
            step(left, PALE_LILAC),
            step(quiver, PALE_LILAC),
            step(left, Light::Off),
        ],
    }
}

fn command(item: Value, minutes: i64) -> Value {
    command_until(item, expires_in(minutes))
}

/// A command of `item` that nabd drops past `expiration` (RFC 3339).
fn command_until(item: Value, expiration: String) -> Value {
    json!({
        "type": "command",
        "request_id": REQUEST_ID,
        "sequence": [item],
        "expiration": expiration,
    })
}

/// The beat `choreography` with the breath of the ears: « je pense à toi »,
/// the greeting of the Rabbit Day.
fn breath(choreography: &Choreography) -> Result<Value, ChorError> {
    Ok(json!({
        "audio": ["nabmastodond/communion.wav"],
        "choreography": choreography.data_uri()?,
    }))
}

/// The expiration of the greeting of the Rabbit Day received at `now`: the
/// end of that day in `zone`, the zone of this rabbit. Asleep, it plays it
/// at its wakeup, that day; never the next day.
fn rabbit_day_expiration(now: Timestamp, zone: &TimeZone) -> String {
    rfc3339(schedule::end_of_day(now, zone))
}

/// The packets of `effect`.
pub fn packets(effect: &Effect) -> Result<Vec<Value>, ChorError> {
    Ok(match effect {
        Effect::Ears { left, right, sound } => {
            let mut packets = vec![json!({
                "type": "ears", "request_id": REQUEST_ID, "left": left, "right": right,
            })];
            if *sound {
                packets.push(command(
                    json!({"audio": ["nabmastodond/communion.wav"]}),
                    EXPIRATION_MINUTES,
                ));
            }
            packets
        }
        Effect::Wink => vec![command(
            json!({"choreography": wink().data_uri()?}),
            EXPIRATION_MINUTES,
        )],
        Effect::Thinking => vec![command(breath(&thinking())?, EXPIRATION_MINUTES)],
        // As « je pense à toi », but played at the wakeup, that day.
        Effect::RabbitDay => vec![command_until(
            breath(&carrot_beat())?,
            rabbit_day_expiration(Timestamp::now(), &crate::services::rabbit_zone()),
        )],
        Effect::Dance(choreography) => vec![command(
            json!({"choreography": choreography.data_uri()?}),
            EXPIRATION_MINUTES,
        )],
        Effect::Ceremony => vec![command(
            json!({
                "audio": ["nabmastodond/proposal_accepted.mp3"],
                "choreography": ceremony().data_uri()?,
            }),
            EVENT_EXPIRATION_MINUTES,
        )],
        Effect::Farewell => vec![json!({
            "type": "message",
            "request_id": REQUEST_ID,
            "signature": {"audio": ["nabmastodond/respirations/*.mp3"]},
            "body": [{"audio": ["nabmastodond/pairing_cancelled.mp3"]}],
            "expiration": expires_in(EVENT_EXPIRATION_MINUTES),
        })],
        Effect::Lullaby => vec![command(
            json!({
                "audio": [LULLABY],
                "choreography": lullaby().data_uri()?,
            }),
            EVENT_EXPIRATION_MINUTES,
        )],
        // Silent: discreet; within a minute or never, as a wink.
        Effect::Frisson { left, right } => vec![command(
            json!({"choreography": frisson(*left, *right).data_uri()?}),
            EXPIRATION_MINUTES,
        )],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choreographies_are_valid() -> Result<(), ChorError> {
        wink().check()?;
        ceremony().check()?;
        thinking().check()?;
        assert_eq!(thinking().duration_ms(), 3000);
        assert_eq!(wink().duration_ms(), 1200);
        assert_eq!(ceremony().duration_ms(), 3000);
        lullaby().check()?;
        assert_eq!(lullaby().duration_ms(), 3000);
        carrot().check()?;
        carrot_beat().check()?;
        assert_eq!(carrot().duration_ms(), 3000);
        assert_eq!(carrot_beat().duration_ms(), 3000);
        // Pink kept by the colours made parameters; the carrot is not.
        assert_eq!(thinking().steps[0].leds, lights(PINK));
        assert_eq!(ceremony().steps[1].leds, lights(SOFT_PINK));
        assert_eq!(thinking().steps.len(), 12);
        assert_eq!(ceremony().steps.len(), 5);
        assert_eq!(carrot().steps[0].leds.left, Some(CARROT_TOP));
        assert_eq!(carrot_beat().steps[0].leds.nose, Some(CARROT));
        for (left, right) in [(0, 0), (16, 16), (4, 10)] {
            frisson(left, right).check()?;
            assert_eq!(frisson(left, right).duration_ms(), 2000);
        }
        Ok(())
    }

    #[test]
    fn packets_of_the_effects() -> Result<(), ChorError> {
        let ears = packets(&Effect::Ears {
            left: 3,
            right: 9,
            sound: true,
        })?;
        assert_eq!(ears[0]["type"], "ears");
        assert_eq!(
            (ears[0]["left"].as_u64(), ears[0]["right"].as_u64()),
            (Some(3), Some(9))
        );
        assert_eq!(
            ears[1]["sequence"][0]["audio"][0],
            "nabmastodond/communion.wav"
        );
        let silent = packets(&Effect::Ears {
            left: 3,
            right: 9,
            sound: false,
        })?;
        assert_eq!(silent.len(), 1);
        let wink = packets(&Effect::Wink)?;
        assert!(
            wink[0]["sequence"][0]["choreography"]
                .as_str()
                .is_some_and(|chor| chor.starts_with("data:"))
        );
        let ceremony = packets(&Effect::Ceremony)?;
        assert_eq!(
            ceremony[0]["sequence"][0]["audio"][0],
            "nabmastodond/proposal_accepted.mp3"
        );
        assert_eq!(packets(&Effect::Farewell)?[0]["type"], "message");
        assert_eq!(
            packets(&Effect::Lullaby)?[0]["sequence"][0]["audio"][0],
            LULLABY
        );
        let frisson = packets(&Effect::Frisson { left: 4, right: 4 })?;
        assert!(frisson[0]["sequence"][0].get("audio").is_none(), "silent");
        Ok(())
    }

    /// « Je pense à toi » and a choreography sent: played within a minute
    /// or never (a rabbit asleep does not keep them for its wakeup).
    #[test]
    fn gifts_not_kept_for_the_wakeup() -> Result<(), ChorError> {
        let latest = jiff::Timestamp::now() + jiff::SignedDuration::from_secs(61);
        for effect in [Effect::Thinking, Effect::Dance(thinking())] {
            let packet = packets(&effect)?.remove(0);
            assert!(
                packet["sequence"][0]["choreography"]
                    .as_str()
                    .is_some_and(|chor| chor.starts_with("data:"))
            );
            let expiration: jiff::Timestamp = packet["expiration"]
                .as_str()
                .and_then(|at| at.parse().ok())
                .unwrap_or(jiff::Timestamp::MAX);
            assert!(expiration <= latest, "{effect:?}");
        }
        Ok(())
    }

    /// The greeting of the Rabbit Day received by a rabbit asleep (at 6 h)
    /// waits for its wakeup until the end of its day, in its zone; received
    /// at the last second, a minute still. Its carrot and its breath.
    #[test]
    fn rabbit_day_greeting_kept_for_the_wakeup() -> anyhow::Result<()> {
        let zone = TimeZone::get("Pacific/Auckland")?;
        let at = |text: &str| -> anyhow::Result<Timestamp> {
            Ok(text
                .parse::<jiff::civil::DateTime>()?
                .to_zoned(zone.clone())?
                .timestamp())
        };
        let morning = at("2027-09-25T06:00")?;
        assert_eq!(
            rabbit_day_expiration(morning, &zone),
            rfc3339(at("2027-09-25T23:59:59")?)
        );
        let late = at("2027-09-25T23:59:30")?;
        assert_eq!(
            rabbit_day_expiration(late, &zone),
            rfc3339(late + jiff::SignedDuration::from_mins(1))
        );
        let packet = packets(&Effect::RabbitDay)?.remove(0);
        assert_eq!(
            packet["sequence"][0]["audio"][0],
            "nabmastodond/communion.wav"
        );
        assert_eq!(
            packet["sequence"][0]["choreography"],
            carrot_beat().data_uri()?
        );
        Ok(())
    }
}
