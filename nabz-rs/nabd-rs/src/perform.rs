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

use nabclient::colours::{OFF, led_colour};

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

/// Colour of an info step; off if absent (the packet was checked by
/// `nabclient::colours::check_info_colours`).
fn info_colour(value: Option<&Value>) -> leds::Rgb {
    led_colour(value).unwrap_or(OFF)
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

/// The length of a step of an info, from its tempo (in 10 ms): between
/// INFO_MIN_STEP and INFO_LOOP_LENGTH, whatever the number (negative, NaN,
/// infinite or huge: one step, or the shortest one).
fn info_step(tempo: Option<f64>) -> Duration {
    let seconds = tempo.unwrap_or(0.0) / 100.0;
    if seconds.is_nan() {
        return INFO_MIN_STEP;
    }
    Duration::try_from_secs_f64(seconds.clamp(0.0, INFO_LOOP_LENGTH.as_secs_f64()))
        .unwrap_or(INFO_MIN_STEP)
        .clamp(INFO_MIN_STEP, INFO_LOOP_LENGTH)
}

/// Plays an info animation (tempo: in 10 ms) for 15 s, or until
/// `notify`; returns whether it was notified.
pub async fn play_info(hw: &Hardware, animation: &Value, notify: &Notify) -> bool {
    let steps = info_steps(animation.get("colors").unwrap_or(&Value::Null));
    let step_length = info_step(animation.get("tempo").and_then(Value::as_f64));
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
        let left = end.saturating_duration_since(Instant::now());
        let wait = if steps.is_empty() {
            left
        } else {
            step_length.min(left)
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
        let steps = info_steps(&json!([
            {"left": "ff0000", "center": "#00ff10", "right": null},
            {"left": "", "center": "0x00ff10", "right": "00000"}
        ]));
        assert_eq!(
            steps,
            vec![
                [(255, 0, 0), (0, 255, 16), (0, 0, 0)],
                [(0, 0, 0), (0, 255, 16), (0, 0, 0)]
            ]
        );
        assert!(info_steps(&json!("nope")).is_empty());
    }

    /// A step lasts between INFO_MIN_STEP and INFO_LOOP_LENGTH, whatever
    /// the tempo.
    #[test]
    fn pas_des_infos() {
        assert_eq!(info_step(Some(25.0)), Duration::from_millis(250));
        for tempo in [
            None,
            Some(0.0),
            Some(-5.0),
            Some(f64::NAN),
            Some(f64::NEG_INFINITY),
        ] {
            assert_eq!(info_step(tempo), INFO_MIN_STEP, "{tempo:?}");
        }
        for tempo in [
            Some(1e10),
            Some(f64::INFINITY),
            Some(f64::MAX),
            Some(2000.0),
        ] {
            assert_eq!(info_step(tempo), INFO_LOOP_LENGTH, "{tempo:?}");
        }
    }

    /// An info of a huge tempo gives the hand back after INFO_LOOP_LENGTH
    /// (it held the idle loop for ever).
    #[tokio::test(start_paused = true)]
    async fn info_au_tempo_enorme() -> anyhow::Result<()> {
        let base = tempfile::tempdir()?;
        let hw = Hardware::for_tests(base.path());
        let notify = Notify::new();
        let animation = json!({"tempo": 1e10, "colors": [{"left": "ff0000"}, {}]});
        let started = Instant::now();
        let played =
            tokio::time::timeout(INFO_LOOP_LENGTH * 2, play_info(&hw, &animation, &notify)).await;
        assert_eq!(played, Ok(false));
        assert!(started.elapsed() <= INFO_LOOP_LENGTH + INFO_MIN_STEP);
        Ok(())
    }

    /// The colours that nabz and the applications of this repository write
    /// in their infos (literals `"left": "…"`…) are accepted. Those they
    /// compute are checked where they are computed, against the same rule
    /// (`nabclient::colours`): `colours_acceptees_par_nabd` in nabz's air
    /// quality and in the Sudoku.
    #[test]
    fn couleurs_de_nabz_acceptees() -> std::io::Result<()> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut found = 0;
        for file in [
            "src/services/info/weather.rs",
            "src/services/info/airquality.rs",
            "src/podcasts/mod.rs",
        ] {
            let text = std::fs::read_to_string(root.join(file))?;
            for led in ["\"left\"", "\"center\"", "\"right\""] {
                for after in text.split(led).skip(1) {
                    let after = after.trim_start_matches([':', ' ']);
                    let Some(literal) = after.strip_prefix('"') else {
                        continue;
                    };
                    let colour = literal.split('"').next().unwrap_or_default();
                    assert!(
                        nabclient::colours::parse_info_colour(colour).is_some(),
                        "{file}: {colour:?}"
                    );
                    found += 1;
                }
            }
        }
        assert!(found > 100, "{found} colours");
        Ok(())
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
