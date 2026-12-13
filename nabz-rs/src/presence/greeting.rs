//! The greeting played when someone comes back: a `command` of nabd, played
//! at once if the rabbit is free (not an `info`, which nabd shows in turn,
//! 15 s each). It expires after [`EXPIRATION_MINUTES`]: a rabbit asleep or
//! busy for longer does not greet late.

use nabchor::chor::{ChorError, Choreography, Ear, Ears, Leds, Light, Step};
use nabpresence::settings::Greeting;
use serde_json::{Value, json};

use crate::choreographies::{self, Library};
use crate::services::random::TAICHI;

/// Returned by nabd in its answer.
pub const REQUEST_ID: &str = "nabpresenced";
pub const EXPIRATION_MINUTES: i64 = 2;

const GREEN: Light = Light::Colour(0x00, 0xcc, 0x44);
const YELLOW: Light = Light::Colour(0xff, 0xcc, 0x00);
const ORANGE: Light = Light::Colour(0xff, 0x77, 0x00);
/// Ears a little forward, then upright.
const FORWARD: u8 = 4;
const UPRIGHT: u8 = 0;

/// The greeting "ears and lights": the ears wave twice while the body lights
/// up in warm colours, 2.5 s, without sound; it ends with the ears upright
/// and the lights off.
pub fn ears_and_lights() -> Choreography {
    let step = |ears: u8, light: Light| Step {
        ticks: 5,
        leds: Leds {
            left: Some(light),
            center: Some(light),
            right: Some(light),
            ..Leds::default()
        },
        ears: Ears {
            left: Some(Ear {
                position: ears,
                backward: false,
            }),
            right: Some(Ear {
                position: ears,
                backward: false,
            }),
        },
    };
    Choreography {
        tempo_ms: 100,
        steps: vec![
            step(FORWARD, GREEN),
            step(UPRIGHT, YELLOW),
            step(FORWARD, ORANGE),
            step(UPRIGHT, GREEN),
            step(UPRIGHT, Light::Off),
        ],
    }
}

/// The command of `greeting` (a saved choreography deleted since it was
/// chosen: ears and lights), then of `phrase` if there is one (the resource
/// of its prepared voice, [`super::phrases`]), expiring at `expiration`.
pub async fn command(
    greeting: &Greeting,
    library: &Library,
    expiration: &str,
    phrase: Option<&str>,
) -> Result<Value, ChorError> {
    let ears_and_lights = ears_and_lights().data_uri()?;
    let item = match greeting {
        Greeting::EarsAndLights => json!({"choreography": ears_and_lights}),
        Greeting::Taichi => json!({"choreography": TAICHI}),
        // With a sound, the choreography stops when the sound ends.
        Greeting::Surprise => {
            json!({"audio": ["nabsurprised/*.mp3"], "choreography": ears_and_lights})
        }
        Greeting::Wakeup => json!({"audio": ["wakeup/*.mp3"], "choreography": ears_and_lights}),
        Greeting::Choreography(name) => match library.named(name).await {
            Some(resource) => json!({"choreography": resource}),
            None => json!({"choreography": ears_and_lights}),
        },
    };
    let mut packet = choreographies::command("", expiration);
    packet["sequence"] = match phrase {
        Some(phrase) => json!([item, {"audio": [phrase]}]),
        None => json!([item]),
    };
    packet["request_id"] = json!(REQUEST_ID);
    Ok(packet)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ears_and_lights_is_valid() -> Result<(), ChorError> {
        let chor = ears_and_lights();
        chor.check()?;
        assert_eq!(chor.duration_ms(), 2500);
        assert!(
            chor.data_uri()?
                .starts_with("data:application/x-nabaztag-mtl-choreography;base64,")
        );
        Ok(())
    }

    #[tokio::test]
    async fn commands() -> anyhow::Result<()> {
        let data = tempfile::tempdir()?;
        let library = Library::at(data.path());
        let expiration = "2026-12-08T18:02:00+00:00";
        let default = command(&Greeting::EarsAndLights, &library, expiration, None).await?;
        assert_eq!(default["type"], "command");
        assert_eq!(default["request_id"], REQUEST_ID);
        assert_eq!(default["expiration"], expiration);
        assert_eq!(
            default["sequence"][0]["choreography"],
            ears_and_lights().data_uri()?
        );
        assert!(default["sequence"][0].get("audio").is_none());
        let taichi = command(&Greeting::Taichi, &library, expiration, None).await?;
        assert_eq!(taichi["sequence"][0]["choreography"], TAICHI);
        let wakeup = command(&Greeting::Wakeup, &library, expiration, None).await?;
        assert_eq!(wakeup["sequence"][0]["audio"][0], "wakeup/*.mp3");
        let surprise = command(&Greeting::Surprise, &library, expiration, None).await?;
        assert_eq!(surprise["sequence"][0]["audio"][0], "nabsurprised/*.mp3");
        // A choreography no longer saved: the default one.
        let gone = Greeting::Choreography("disparue".to_owned());
        let gone = command(&gone, &library, expiration, None).await?;
        assert_eq!(gone["sequence"], default["sequence"]);
        // A saved one: its resource.
        let folder = data.path().join(nabchor::LIBRARY);
        std::fs::create_dir_all(&folder)?;
        std::fs::write(folder.join("danse.chor"), b"")?;
        std::fs::write(folder.join("danse.json"), b"{}")?;
        let saved = Greeting::Choreography("danse".to_owned());
        let saved = command(&saved, &library, expiration, None).await?;
        assert_eq!(saved["sequence"][0]["choreography"], "nabchor/danse.chor");
        // A phrase: said after the gesture, alone in its item.
        let phrase = "nabbirthdayd/voices/0123456789abcdef.mp3";
        let spoken = command(&Greeting::Surprise, &library, expiration, Some(phrase)).await?;
        assert_eq!(spoken["sequence"][0], surprise["sequence"][0]);
        assert_eq!(spoken["sequence"][1], json!({"audio": [phrase]}));
        assert_eq!(spoken["sequence"].as_array().map(Vec::len), Some(2));
        assert_eq!(default["sequence"].as_array().map(Vec::len), Some(1));
        Ok(())
    }
}
