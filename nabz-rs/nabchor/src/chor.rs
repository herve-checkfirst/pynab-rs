//! The model of a choreography made in the web page (nabweb-rs,
//! pages/choreographies.rs), its checks, and its encoding into the MTL
//! choreography format that nabd-rs plays (nabd-rs/src/choreography.rs).
//!
//! A choreography is a tempo and a list of steps. A step lasts a number of
//! ticks of the tempo and sets some of the five LEDs and the two ears; what
//! a step does not set stays as it was. Encoded, each action waits for the
//! end of the step before it, then a last empty action holds the final state
//! for the length of the last step. At the end, nabd brings the rabbit back
//! to its usual state (ears and LEDs of the services).

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};

/// Bounds of a choreography; the page shows the same.
pub const MAX_STEPS: usize = 500;
pub const TEMPO_MIN_MS: u16 = 10;
pub const TEMPO_MAX_MS: u16 = 2550;
/// Longest choreography, ms (5 minutes).
pub const MAX_DURATION_MS: u64 = 5 * 60 * 1000;
/// Last position of an ear (0 to 16, one turn).
pub const EAR_POSITION_MAX: u8 = 16;

/// MIME type of an MTL choreography in a `data:` URI (nabd-rs/src/choreography.rs).
const DATA_URI_PREFIX: &str = "data:application/x-nabaztag-mtl-choreography;base64,";

// Opcodes of the MTL format.
const NOTHING: u8 = 0;
const TEMPO: u8 = 1;
const SET_LED: u8 = 7;
const SET_EAR: u8 = 8;
const SET_ALL_LEDS: u8 = 9;
const LED_OFF: u8 = 10;
/// Jump (signed 16-bit, relative) unless the draw of the tai chi (0 to 29)
/// equals the first argument: 255 never does, the jump always happens.
const JUMP: u8 = 18;
const ALWAYS: u8 = 255;
/// Bytes of the tempo at the head: the loop goes back to just after it.
const HEAD: i16 = 3;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choreography {
    /// Length of a tick, ms: 10 to 2550, by 10 (the format counts tens of ms).
    pub tempo_ms: u16,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    /// Length of the step, in ticks (1 to 255).
    pub ticks: u8,
    #[serde(default)]
    pub leds: Leds,
    #[serde(default)]
    pub ears: Ears,
}

/// The LEDs a step sets (None: unchanged).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Leds {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nose: Option<Light>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<Light>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center: Option<Light>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right: Option<Light>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bottom: Option<Light>,
}

/// A LED: `"off"` or a colour `"#rrggbb"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Light {
    Off,
    Colour(u8, u8, u8),
}

impl From<Light> for String {
    fn from(light: Light) -> String {
        match light {
            Light::Off => "off".to_owned(),
            Light::Colour(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        }
    }
}

impl TryFrom<String> for Light {
    type Error = String;

    fn try_from(text: String) -> Result<Light, String> {
        if text == "off" {
            return Ok(Light::Off);
        }
        let invalid = || format!("LED: \"off\" or \"#rrggbb\", not {text:?}");
        // Six hexadecimal digits: from_str_radix alone would take a '+'.
        let hex = text
            .strip_prefix('#')
            .filter(|hex| hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .ok_or_else(invalid)?;
        let byte = |at: usize| {
            hex.get(at..at + 2)
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                .ok_or_else(invalid)
        };
        Ok(Light::Colour(byte(0)?, byte(2)?, byte(4)?))
    }
}

/// The ears a step moves (None: unchanged).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ears {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<Ear>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right: Option<Ear>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ear {
    /// 0 to 16 (0: upright).
    pub position: u8,
    /// Turns backward to get there (default: forward).
    #[serde(default)]
    pub backward: bool,
}

/// Why a choreography is refused; the message is a msgid of the catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChorError {
    Steps,
    Tempo,
    Ticks,
    EarPosition,
    TooLong,
}

impl ChorError {
    pub fn msgid(self) -> &'static str {
        match self {
            ChorError::Steps => "A choreography has 1 to 500 steps.",
            ChorError::Tempo => "One tick lasts 10 to 2550 ms, by 10 ms.",
            ChorError::Ticks => "A step lasts 1 to 255 ticks.",
            ChorError::EarPosition => "An ear goes from position 0 to 16.",
            ChorError::TooLong => "A choreography lasts at most 5 minutes.",
        }
    }
}

impl std::fmt::Display for ChorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.msgid())
    }
}

impl std::error::Error for ChorError {}

impl Choreography {
    /// Length, ms.
    pub fn duration_ms(&self) -> u64 {
        let ticks: u64 = self.steps.iter().map(|step| u64::from(step.ticks)).sum();
        ticks * u64::from(self.tempo_ms)
    }

    pub fn check(&self) -> Result<(), ChorError> {
        if self.steps.is_empty() || self.steps.len() > MAX_STEPS {
            return Err(ChorError::Steps);
        }
        if !(TEMPO_MIN_MS..=TEMPO_MAX_MS).contains(&self.tempo_ms)
            || !self.tempo_ms.is_multiple_of(10)
        {
            return Err(ChorError::Tempo);
        }
        if self.steps.iter().any(|step| step.ticks == 0) {
            return Err(ChorError::Ticks);
        }
        let ear_beyond = |ear: &Option<Ear>| ear.is_some_and(|ear| ear.position > EAR_POSITION_MAX);
        if self
            .steps
            .iter()
            .any(|step| ear_beyond(&step.ears.left) || ear_beyond(&step.ears.right))
        {
            return Err(ChorError::EarPosition);
        }
        if self.duration_ms() > MAX_DURATION_MS {
            return Err(ChorError::TooLong);
        }
        Ok(())
    }

    /// The MTL bytes, after `check`.
    pub fn encode(&self) -> Result<Vec<u8>, ChorError> {
        self.check()?;
        // Tempo first: nabd starts with a timescale of 0 (every wait 0).
        let tempo = u8::try_from(self.tempo_ms / 10).map_err(|_| ChorError::Tempo)?;
        let mut bytes = vec![0, TEMPO, tempo];
        // Wait of the next action: the length of the step before it.
        let mut wait = 0;
        for step in &self.steps {
            let actions = step_actions(step);
            if actions.is_empty() {
                // Nothing to do: the step still lasts.
                bytes.extend([wait, NOTHING]);
            }
            for action in actions {
                bytes.push(wait);
                bytes.extend(action);
                wait = 0;
            }
            wait = step.ticks;
        }
        // Holds the last state for the length of the last step.
        bytes.extend([wait, NOTHING]);
        Ok(bytes)
    }

    /// The bytes played in a loop, for a sound longer than the choreography
    /// (nabd stops it at the end of the sound): a jump back to the first
    /// step after the last one.
    pub fn encode_looped(&self) -> Result<Vec<u8>, ChorError> {
        let mut bytes = self.encode()?;
        // nabd counts the jump from the end of the jump action (its 5 bytes).
        // At most 50 bytes a step: 500 steps stay far below i16::MAX, so the
        // error cannot happen within the bounds of `check`.
        let end = i16::try_from(bytes.len() + 5).map_err(|_| ChorError::TooLong)?;
        let back = HEAD - end;
        let [high, low] = back.to_be_bytes();
        bytes.extend([0, JUMP, ALWAYS, high, low]);
        Ok(bytes)
    }

    /// The choreography as nabd takes it in a command.
    pub fn data_uri(&self) -> Result<String, ChorError> {
        Ok(format!(
            "{DATA_URI_PREFIX}{}",
            STANDARD.encode(self.encode()?)
        ))
    }
}

/// Opcodes and arguments of a step (without their waits).
fn step_actions(step: &Step) -> Vec<Vec<u8>> {
    let mut actions = Vec::new();
    // LED numbers of the format: 0 bottom, 1 right, 2 center, 3 left, 4 nose.
    let leds = [
        (0, step.leds.bottom),
        (1, step.leds.right),
        (2, step.leds.center),
        (3, step.leds.left),
        (4, step.leds.nose),
    ];
    match leds.map(|(_, light)| light) {
        // The five in the same colour: one action.
        [Some(Light::Colour(r, g, b)), rest @ ..]
            if rest
                .iter()
                .all(|light| *light == Some(Light::Colour(r, g, b))) =>
        {
            actions.push(vec![SET_ALL_LEDS, r, g, b]);
        }
        _ => {
            for (number, light) in leds {
                match light {
                    // Two bytes of the format are unused.
                    Some(Light::Colour(r, g, b)) => {
                        actions.push(vec![SET_LED, number, r, g, b, 0, 0])
                    }
                    Some(Light::Off) => actions.push(vec![LED_OFF, number]),
                    None => {}
                }
            }
        }
    }
    // Ears: 0 left, 1 right; direction 0 forward, 1 backward.
    for (number, ear) in [(0, step.ears.left), (1, step.ears.right)] {
        if let Some(ear) = ear {
            actions.push(vec![SET_EAR, number, ear.position, u8::from(ear.backward)]);
        }
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn parse(value: Value) -> serde_json::Result<Choreography> {
        serde_json::from_value(value)
    }

    /// Why a well-formed model is refused (None: accepted, or not a model).
    fn refused(value: Value) -> Option<ChorError> {
        parse(value).ok()?.check().err()
    }

    #[test]
    fn red_nose_then_ears() -> anyhow::Result<()> {
        let chor = parse(json!({"tempo_ms": 100, "steps": [
            {"ticks": 5, "leds": {"nose": "#ff0000"}},
            {"ticks": 3, "ears": {"left": {"position": 8}, "right": {"position": 4, "backward": true}}},
        ]}))?;
        assert_eq!(
            chor.encode(),
            Ok(vec![
                0, TEMPO, 10, // 100 ms
                0, SET_LED, 4, 255, 0, 0, 0, 0, // nose at once
                5, SET_EAR, 0, 8, 0, // after the 5 ticks of the first step
                0, SET_EAR, 1, 4, 1, // same time
                3, NOTHING, // holds for the 3 ticks of the last step
            ])
        );
        assert_eq!(chor.duration_ms(), 800);
        Ok(())
    }

    #[test]
    fn same_colour_everywhere_and_off() -> anyhow::Result<()> {
        let all = parse(json!({"tempo_ms": 10, "steps": [{"ticks": 1, "leds": {
            "nose": "#00ff00", "left": "#00ff00", "center": "#00ff00", "right": "#00ff00", "bottom": "#00ff00"}}]}))?;
        assert_eq!(
            all.encode(),
            Ok(vec![0, TEMPO, 1, 0, SET_ALL_LEDS, 0, 255, 0, 1, NOTHING])
        );
        // Four alike and one off: one action per LED.
        let mixed = parse(json!({"tempo_ms": 10, "steps": [{"ticks": 2, "leds": {
            "nose": "#00ff00", "left": "#00ff00", "center": "off", "right": "#00ff00", "bottom": "#00ff00"}}]}))?;
        let bytes = mixed.encode()?;
        assert!(!bytes.contains(&SET_ALL_LEDS));
        // Bottom (0) then right (1): wait, opcode, LED, r, g, b and two unused bytes.
        assert_eq!(
            bytes.get(3..19),
            Some(
                &[
                    0, SET_LED, 0, 0, 255, 0, 0, 0, 0, SET_LED, 1, 0, 255, 0, 0, 0
                ][..]
            )
        );
        assert_eq!(bytes.get(19..22), Some(&[0, LED_OFF, 2][..]));
        Ok(())
    }

    #[test]
    fn an_empty_step_still_lasts() -> anyhow::Result<()> {
        let chor = parse(json!({"tempo_ms": 50, "steps": [
            {"ticks": 4, "leds": {"bottom": "off"}}, {"ticks": 6}, {"ticks": 2, "leds": {"bottom": "#0000ff"}},
        ]}))?;
        assert_eq!(
            chor.encode(),
            Ok(vec![
                0, TEMPO, 5, 0, LED_OFF, 0, 4, NOTHING, 6, SET_LED, 0, 0, 0, 255, 0, 0, 2, NOTHING
            ])
        );
        Ok(())
    }

    #[test]
    fn looped() -> anyhow::Result<()> {
        let chor =
            parse(json!({"tempo_ms": 100, "steps": [{"ticks": 5, "leds": {"nose": "#ff0000"}}]}))?;
        let bytes = chor.encode_looped()?;
        // The choreography, then a jump of -15 from its end (byte 18) to byte 3,
        // as nabd counts: from the step after the jump.
        assert_eq!(
            bytes,
            [
                0, TEMPO, 10, 0, SET_LED, 4, 255, 0, 0, 0, 0, 5, NOTHING, 0, JUMP, ALWAYS, 0xff,
                0xf1
            ]
        );
        assert_eq!(
            bytes.len() as i64 + i64::from(i16::from_be_bytes([0xff, 0xf1])),
            i64::from(HEAD)
        );
        Ok(())
    }

    #[test]
    fn looped_worst_case_jump() -> anyhow::Result<()> {
        // 50 bytes a step: five different colours (8 bytes each) and two ears (5 each).
        let step = json!({"ticks": 1, "leds": {"nose": "#010203", "left": "#040506",
            "center": "#070809", "right": "#0a0b0c", "bottom": "#0d0e0f"},
            "ears": {"left": {"position": 1}, "right": {"position": 2}}});
        let longest = parse(json!({"tempo_ms": 10, "steps": vec![step; MAX_STEPS]}))?;
        let bytes = longest.encode_looped()?;
        // Tempo (3) + 500 × 50 + hold (2), then the jump (5).
        assert_eq!(bytes.len(), 25_010);
        assert_eq!(
            bytes.get(25_005..),
            Some(&[0, JUMP, ALWAYS, 0x9e, 0x51][..])
        );
        // As nabd counts: from the end of the jump, back to just after the tempo.
        assert_eq!(
            25_010 + i64::from(i16::from_be_bytes([0x9e, 0x51])),
            i64::from(HEAD)
        );
        Ok(())
    }

    #[test]
    fn five_off_and_tempo_bounds() -> anyhow::Result<()> {
        // Five LEDs off: five actions (SET_ALL_LEDS only for a colour).
        let off = parse(
            json!({"tempo_ms": 10, "steps": [{"ticks": 255, "leds": {"nose": "off",
            "left": "off", "center": "off", "right": "off", "bottom": "off"}}]}),
        )?;
        let bytes = off.encode()?;
        assert_eq!(bytes.iter().filter(|byte| **byte == LED_OFF).count(), 5);
        assert!(bytes.ends_with(&[255, NOTHING]));
        // The bounds of the tempo: one and 255 tens of ms.
        for (tempo_ms, byte) in [(10, 1), (2550, 255)] {
            let chor = parse(json!({"tempo_ms": tempo_ms, "steps": [{"ticks": 1}]}))?;
            assert_eq!(chor.encode()?.get(..3), Some(&[0, TEMPO, byte][..]));
        }
        Ok(())
    }

    #[test]
    fn data_uri() -> anyhow::Result<()> {
        let chor = parse(json!({"tempo_ms": 10, "steps": [{"ticks": 1}]}))?;
        // 0 1 1 0 0 1 0
        assert_eq!(
            chor.data_uri(),
            Ok("data:application/x-nabaztag-mtl-choreography;base64,AAEBAAABAA==".to_owned())
        );
        Ok(())
    }

    #[test]
    fn refusals() -> anyhow::Result<()> {
        assert_eq!(
            refused(json!({"tempo_ms": 100, "steps": []})),
            Some(ChorError::Steps)
        );
        let many: Vec<_> = (0..=MAX_STEPS).map(|_| json!({"ticks": 1})).collect();
        assert_eq!(
            refused(json!({"tempo_ms": 10, "steps": many})),
            Some(ChorError::Steps)
        );
        assert_eq!(
            refused(json!({"tempo_ms": 0, "steps": [{"ticks": 1}]})),
            Some(ChorError::Tempo)
        );
        assert_eq!(
            refused(json!({"tempo_ms": 105, "steps": [{"ticks": 1}]})),
            Some(ChorError::Tempo)
        );
        assert_eq!(
            refused(json!({"tempo_ms": 2560, "steps": [{"ticks": 1}]})),
            Some(ChorError::Tempo)
        );
        assert_eq!(
            refused(json!({"tempo_ms": 100, "steps": [{"ticks": 0}]})),
            Some(ChorError::Ticks)
        );
        assert_eq!(
            refused(
                json!({"tempo_ms": 100, "steps": [{"ticks": 1, "ears": {"right": {"position": 17}}}]})
            ),
            Some(ChorError::EarPosition)
        );
        // 2 × 255 ticks of 2.55 s: 21 min.
        assert_eq!(
            refused(json!({"tempo_ms": 2550, "steps": [{"ticks": 255}, {"ticks": 255}]})),
            Some(ChorError::TooLong)
        );
        // Exactly 5 minutes: accepted.
        let five_minutes = parse(json!({"tempo_ms": 2000, "steps": [{"ticks": 150}]}))?;
        assert_eq!(five_minutes.check(), Ok(()));
        assert_eq!(five_minutes.duration_ms(), MAX_DURATION_MS);
        Ok(())
    }

    #[test]
    fn serialized_as_read() -> anyhow::Result<()> {
        let model = json!({"tempo_ms": 100, "steps": [
            {"ticks": 5, "leds": {"nose": "#a0b1c2", "bottom": "off"}, "ears": {"left": {"position": 8, "backward": true}}},
            {"ticks": 1, "leds": {}, "ears": {}},
        ]});
        assert_eq!(serde_json::to_value(parse(model.clone())?)?, model);
        // Upper case colours come back in lower case.
        let upper =
            parse(json!({"tempo_ms": 10, "steps": [{"ticks": 1, "leds": {"nose": "#A0B1C2"}}]}))?;
        assert_eq!(
            serde_json::to_value(&upper)?["steps"][0]["leds"]["nose"],
            "#a0b1c2"
        );
        Ok(())
    }

    #[test]
    fn invalid_models() {
        let invalid = |value| parse(value).is_err();
        for light in [
            "red", "#ff00", "#ff00001", "#gg0000", "ff0000", "OFF", "#ff00é0", "#+f+f+f",
        ] {
            assert!(
                invalid(json!({"tempo_ms": 100, "steps": [{"ticks": 1, "leds": {"nose": light}}]})),
                "{light}"
            );
        }
        assert!(invalid(json!({"tempo_ms": 100, "steps": [{"ticks": 256}]})));
        assert!(invalid(
            json!({"tempo_ms": 100, "steps": [{"ticks": 1, "leds": {"tail": "off"}}]})
        ));
        assert!(invalid(
            json!({"tempo_ms": 100, "steps": [{"ticks": 1}], "loop": true})
        ));
        assert!(invalid(
            json!({"tempo_ms": 100, "steps": [{"ticks": 1, "ears": {"left": {"position": -1}}}]})
        ));
        assert!(!invalid(
            json!({"tempo_ms": 100, "steps": [{"ticks": 1, "leds": {"nose": "#A0b1C2"}}]})
        ));
    }
}
