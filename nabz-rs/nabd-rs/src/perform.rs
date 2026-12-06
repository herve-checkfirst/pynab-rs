//! What the rabbit performs: command sequences, messages, info animations,
//! hardware tests and NFC feedback (pynab: nabd/nabio.py).
//!
//! A sequence is a list of items {"audio": [resources], "choreography":
//! reference}; a message is a signature item, the body (a sequence), then
//! the signature again, with streaming choreographies by default.

use std::time::Duration;

use serde_json::Value;
use tokio::sync::Notify;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::choreography::{Choreographer, STREAMING_URN};
use crate::hw::{Hardware, ears, leds};

const INFO_LOOP_LENGTH: Duration = Duration::from_secs(15);
/// Shortest step of an info animation (a tempo of 0 would spin).
const INFO_MIN_STEP: Duration = Duration::from_millis(10);
pub const RED: leds::Rgb = (255, 0, 0);

/// Resources of an "audio" slot: a list, or a single string (accepted by
/// pynab with a warning).
fn audio_resources(audio: &Value) -> Vec<&str> {
    match audio {
        Value::String(resource) => vec![resource.as_str()],
        Value::Array(resources) => resources.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    }
}

/// Plays items; false if one of their sounds was not played (not found,
/// not decodable, aplay failed), a stopped sound being no failure.
async fn play_items(
    hw: &Hardware,
    choreographer: &mut Choreographer,
    items: &[Value],
    default_choreography: Option<&str>,
    cancel: &CancellationToken,
) -> bool {
    let mut played = true;
    for item in items {
        if cancel.is_cancelled() {
            break;
        }
        let choreography = item
            .get("choreography")
            .and_then(Value::as_str)
            .or(default_choreography);
        match choreography {
            Some(reference) => choreographer.start(reference).await,
            None => choreographer.stop().await,
        }
        if let Some(audio) = item.get("audio") {
            let resources = audio_resources(audio);
            let locations: Vec<String> = resources
                .iter()
                .filter_map(|resource| hw.sound_location(resource))
                .collect();
            played &= locations.len() == resources.len();
            played &= hw.sound.play_list(&locations, Some(cancel)).await;
            if choreography.is_some() {
                choreographer.stop().await;
            }
        } else if item.get("choreography").is_some() {
            choreographer.wait(Some(cancel)).await;
        }
    }
    played
}

/// Plays a command's sequence; false if a sound was not played.
pub async fn play_sequence(hw: &Hardware, sequence: &[Value], cancel: &CancellationToken) -> bool {
    let mut choreographer = Choreographer::new(hw.clone());
    play_items(hw, &mut choreographer, sequence, None, cancel).await
}

/// Plays a message; false if a sound was not played.
pub async fn play_message(
    hw: &Hardware,
    signature: &Value,
    body: &[Value],
    cancel: &CancellationToken,
) -> bool {
    // LEDs red while the ears go to 0, 0.
    hw.move_ears_with_leds(RED, 0, 0).await;
    let mut choreographer = Choreographer::new(hw.clone());
    let signature = std::slice::from_ref(signature);
    let mut played = true;
    for items in [signature, body, signature] {
        played &= play_items(hw, &mut choreographer, items, Some(STREAMING_URN), cancel).await;
    }
    choreographer.stop().await;
    hw.leds.off();
    played
}

/// Colour of an info step: "rrggbb" (or "0xrrggbb"); off if absent.
fn info_colour(value: Option<&Value>) -> leds::Rgb {
    let parsed = value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .and_then(|text| u32::from_str_radix(text.trim_start_matches("0x"), 16).ok());
    match parsed {
        Some(rgb) => {
            let [_, r, g, b] = rgb.to_be_bytes();
            (r, g, b)
        }
        None => (0, 0, 0),
    }
}

/// Steps of an info animation: colours of the left, center, right LEDs.
pub fn info_steps(colors: &Value) -> Vec<[leds::Rgb; 3]> {
    colors
        .as_array()
        .map(|steps| {
            steps
                .iter()
                .map(|step| {
                    [
                        info_colour(step.get("left")),
                        info_colour(step.get("center")),
                        info_colour(step.get("right")),
                    ]
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Plays an info animation (tempo: in 10 ms) for 15 s, or until
/// `notify`; returns whether it was notified.
pub async fn play_info(hw: &Hardware, animation: &Value, notify: &Notify) -> bool {
    let steps = info_steps(animation.get("colors").unwrap_or(&Value::Null));
    let tempo = animation
        .get("tempo")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let step_length = Duration::try_from_secs_f64(tempo / 100.0)
        .unwrap_or(INFO_MIN_STEP)
        .max(INFO_MIN_STEP);
    let end = Instant::now() + INFO_LOOP_LENGTH;
    let mut index = 0;
    let mut notified = false;
    while Instant::now() < end {
        if let Some(colours) = steps.get(index) {
            for (led, colour) in [leds::LEFT, leds::CENTER, leds::RIGHT]
                .into_iter()
                .zip(colours)
            {
                hw.leds.set(led, *colour);
            }
        }
        let wait = if steps.is_empty() {
            end.saturating_duration_since(Instant::now())
        } else {
            step_length
        };
        tokio::select! {
            () = notify.notified() => {
                notified = true;
                break;
            }
            () = tokio::time::sleep(wait) => index = (index + 1) % steps.len().max(1),
        }
    }
    for led in [leds::LEFT, leds::CENTER, leds::RIGHT] {
        hw.leds.set(led, (0, 0, 0));
    }
    notified
}

/// Hardware tests of the test packet ("ears", "leds"); false: failed or
/// unknown test.
pub async fn test(hw: &Hardware, name: &str) -> bool {
    match name {
        "ears" => {
            let (left, right) = hw.ears.positions().await;
            hw.ears.go(ears::LEFT, 8, ears::BACKWARD).await;
            hw.ears.go(ears::RIGHT, 8, ears::BACKWARD).await;
            hw.ears.wait().await;
            for (left_direction, right_direction) in [
                (ears::FORWARD, ears::BACKWARD),
                (ears::BACKWARD, ears::FORWARD),
            ] {
                for _ in 0..17 {
                    hw.ears.move_by(ears::LEFT, 1, left_direction).await;
                    hw.ears.move_by(ears::RIGHT, 1, right_direction).await;
                    hw.ears.wait().await;
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
            }
            hw.ears.move_both(0, 0).await;
            if let Some(left) = left {
                hw.ears.go(ears::LEFT, left, ears::FORWARD).await;
            }
            if let Some(right) = right {
                hw.ears.go(ears::RIGHT, right, ears::FORWARD).await;
            }
            hw.ears.wait().await;
            !hw.ears.is_broken(ears::LEFT) && !hw.ears.is_broken(ears::RIGHT)
        }
        "leds" => {
            for colour in [
                (0, 0, 0),
                (255, 0, 0),
                (0, 255, 0),
                (0, 0, 255),
                (255, 255, 255),
                (127, 127, 127),
                (0, 0, 0),
            ] {
                for led in 0..leds::COUNT {
                    hw.leds.set(led, colour);
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            true
        }
        _ => false,
    }
}

/// A tag was put on the nose.
pub async fn rfid_detected_feedback(hw: &Hardware) {
    let mut choreographer = Choreographer::new(hw.clone());
    choreographer.start("nabd/rfid.chor").await;
    hw.play_resources(&["rfid/rfid.wav"], None).await;
    choreographer.stop().await;
    hw.leds.off();
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn info_colours() {
        let steps = info_steps(
            &json!([{"left": "ff0000", "center": "", "right": null}, {"center": "0x00ff10"}]),
        );
        assert_eq!(
            steps,
            vec![
                [(255, 0, 0), (0, 0, 0), (0, 0, 0)],
                [(0, 0, 0), (0, 255, 16), (0, 0, 0)]
            ]
        );
        assert!(info_steps(&json!("nope")).is_empty());
    }

    #[test]
    fn audio_slot() {
        assert_eq!(audio_resources(&json!("a.mp3")), vec!["a.mp3"]);
        assert_eq!(
            audio_resources(&json!(["a.mp3", 3, "b.mp3"])),
            vec!["a.mp3", "b.mp3"]
        );
        assert!(audio_resources(&json!({})).is_empty());
    }
}
