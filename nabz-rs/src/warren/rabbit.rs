//! What the warren asks nabd: the packets of each effect. The sounds are
//! those of the Mastodon marriage (data of nabmastodond): the melody of
//! the wedding, the breath of the ears (and of « je pense à toi »), the
//! farewell. A wink, « je pense à toi » or a choreography sent waits a
//! minute at most: a rabbit asleep does not play it at its wakeup.

use nabchor::chor::{ChorError, Choreography, Ear, Ears, Leds, Light, Step};
use serde_json::{Value, json};

use super::family::Effect;
use crate::services::expires_in;

/// Returned by nabd in its answers.
pub const REQUEST_ID: &str = "nabwarrend";
/// An effect waits at most this long for a rabbit asleep or busy.
const EXPIRATION_MINUTES: i64 = 1;
/// The wedding and the farewell wait a little longer.
const EVENT_EXPIRATION_MINUTES: i64 = 5;

const PINK: Light = Light::Colour(0xff, 0x4f, 0xa3);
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

/// « Je pense à toi »: the body beats softly in pink three times, 3 s,
/// the ears untouched.
pub fn thinking() -> Choreography {
    let step = |ticks, light| Step {
        ticks,
        leds: lights(light),
        ears: Ears::default(),
    };
    let beat = [
        step(3, PINK),
        step(2, SOFT_PINK),
        step(3, PINK),
        step(2, Light::Off),
    ];
    Choreography {
        tempo_ms: 100,
        steps: beat.iter().cycle().take(3 * beat.len()).cloned().collect(),
    }
}

/// The wedding: pink lights and both ears together, forward and back
/// twice, then upright: in phase on every rabbit of the family.
pub fn ceremony() -> Choreography {
    let step = |ears: u8, light| Step {
        ticks: 6,
        leds: lights(light),
        ears: both(ears),
    };
    Choreography {
        tempo_ms: 100,
        steps: vec![
            step(5, PINK),
            step(0, SOFT_PINK),
            step(5, PINK),
            step(0, SOFT_PINK),
            step(0, Light::Off),
        ],
    }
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
    json!({
        "type": "command",
        "request_id": REQUEST_ID,
        "sequence": [item],
        "expiration": expires_in(minutes),
    })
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
        Effect::Thinking => vec![command(
            json!({
                "audio": ["nabmastodond/communion.wav"],
                "choreography": thinking().data_uri()?,
            }),
            EXPIRATION_MINUTES,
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
}
