//! nabz-clignote: the example of a third-party *service* of nabz
//! (docs/applications-tierces.md), installed from an address in the
//! interface and started from its card. It only speaks the protocol of
//! nabd (PROTOCOL.md) through `nabclient`:
//! - idle mode, subscribed to the button: it takes nothing from the other
//!   services (no interactive mode, no microphone, no ears, no tags);
//! - a double press on the head (`double_click`, which nabz takes only when
//!   « What's this song? » is on: the rabbit then listens too), while the
//!   rabbit is idle, sends a `command` whose choreography makes the
//!   LEDs blink yellow for 3 s, without sound. nabd plays it at once, between
//!   two infos, then shows the infos again. Not an `info`: nabd shows the
//!   infos in turn, 15 s each, in the order they came, so the info of a
//!   service, added after those of nabz, would show long after the press, if
//!   ever;
//! - nabd away or restarted: `Link` connects again. Stopped (SIGTERM from
//!   systemd), it has nothing to take back.
//!
//! It reaches nabd on its Unix socket for the third-party services
//! (`nabclient::APPLIS_SOCKET`): the unit of a service closes the loopback,
//! port 10543 included.
//!
//! Without argument: runs until stopped. Its state folder
//! (`STATE_DIRECTORY`) is not used.

use std::time::Duration;

use anyhow::Result;
use nabchor::chor::{ChorError, Choreography, Ears, Leds, Light, Step};
use nabclient::{APPLIS_SOCKET, Event, Link, next_event};
use serde_json::{Value, json};
use tokio::signal::unix::{SignalKind, signal};

/// The `request_id` of its commands (the name of its program), given back in
/// nabd's answer.
const REQUEST_ID: &str = "nabz-clignote";
/// The press that makes it blink.
const PRESS: &str = "double_click";
/// A new connection after this long when nabd is away.
const RETRY_DELAY: Duration = Duration::from_secs(5);
/// Yellow, as the LEDs show it.
const YELLOW: Light = Light::Colour(0xff, 0xcc, 0x00);
/// One tick of the blink: yellow for one tick, then off for one tick.
const TICK_MS: u16 = 250;
/// Flashes of a blink: 6 × 500 ms, 3 s.
const FLASHES: usize = 6;

/// The blink: the three LEDs of the body yellow, then off, [`FLASHES`] times.
/// It ends off; nabd then gives the LEDs back to the infos. The nose, the
/// bottom LED and the ears are left as they are.
fn blink() -> Choreography {
    let step = |light: Light| Step {
        ticks: 1,
        leds: Leds {
            left: Some(light),
            center: Some(light),
            right: Some(light),
            ..Leds::default()
        },
        ears: Ears::default(),
    };
    Choreography {
        tempo_ms: TICK_MS,
        steps: (0..FLASHES)
            .flat_map(|_| [step(YELLOW), step(Light::Off)])
            .collect(),
    }
}

/// The command that plays the blink: a choreography given inline (`data:`
/// URI of the MTL format, encoded by `nabchor`), alone, without sound.
/// Without `expiration`: it is only sent while the rabbit is idle, and nabd
/// then plays it at once. A click cancels it, as any command.
fn blink_command() -> Result<Value, ChorError> {
    Ok(json!({
        "type": "command",
        "request_id": REQUEST_ID,
        "sequence": [{"choreography": blink().data_uri()?}],
    }))
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    if std::env::args().len() > 1 {
        println!(
            "nabz-clignote {}: example of a third-party service of nabz; no argument.",
            env!("CARGO_PKG_VERSION")
        );
        return Ok(());
    }
    // Info and above, without date (the journal of systemd dates the lines); no filter from
    // the environment: its parser (regex) would double the size of the program.
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .without_time()
        .init();
    let command = blink_command()?;
    let link = Link::spawn(APPLIS_SOCKET, &["button"], RETRY_DELAY);
    let mut events = link.events();
    let mut terminate = signal(SignalKind::terminate())?;
    let state = link.state();
    tracing::info!("waiting for a double press on the head");
    loop {
        tokio::select! {
            event = next_event(&mut events) => match event {
                // While it blinks the rabbit is `playing`: these presses are ignored.
                Some(Event::Button(press)) if press == PRESS
                    && state.borrow().as_deref() == Some("idle") =>
                {
                    link.send(command.clone());
                }
                Some(_) => {}
                None => break,
            },
            _ = terminate.recv() => break,
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;

    /// The choreography of the command. The test `clignote_blinks` of nabd-rs
    /// (nabd-rs/src/choreography.rs) reads this literal from this file, plays
    /// it with nabd's player and checks the LEDs it sets.
    const BLINK_URI: &str = "data:application/x-nabaztag-mtl-choreography;base64,AAEZAAcB/8wAAAAABwL/zAAAAAAHA//MAAAAAQoBAAoCAAoDAQcB/8wAAAAABwL/zAAAAAAHA//MAAAAAQoBAAoCAAoDAQcB/8wAAAAABwL/zAAAAAAHA//MAAAAAQoBAAoCAAoDAQcB/8wAAAAABwL/zAAAAAAHA//MAAAAAQoBAAoCAAoDAQcB/8wAAAAABwL/zAAAAAAHA//MAAAAAQoBAAoCAAoDAQcB/8wAAAAABwL/zAAAAAAHA//MAAAAAQoBAAoCAAoDAQA=";

    #[test]
    fn the_command() -> anyhow::Result<()> {
        let command = blink_command()?;
        assert_eq!(
            command,
            json!({
                "type": "command",
                "request_id": "nabz-clignote",
                "sequence": [{"choreography": BLINK_URI}],
            })
        );
        Ok(())
    }

    #[test]
    fn three_seconds_of_yellow_flashes() -> anyhow::Result<()> {
        let chor = blink();
        chor.check()?;
        assert_eq!(chor.duration_ms(), 3000);
        assert_eq!(chor.steps.len(), 2 * FLASHES);
        let on = chor.steps.iter().step_by(2);
        let off = chor.steps.iter().skip(1).step_by(2);
        for (on, off) in on.zip(off) {
            for led in [on.leds.left, on.leds.center, on.leds.right] {
                assert_eq!(led, Some(YELLOW));
            }
            for led in [off.leds.left, off.leds.center, off.leds.right] {
                assert_eq!(led, Some(Light::Off));
            }
            for step in [on, off] {
                assert!(step.leds.nose.is_none() && step.leds.bottom.is_none());
                assert!(step.ears.left.is_none() && step.ears.right.is_none());
            }
        }
        Ok(())
    }

    #[test]
    fn the_mtl_bytes() -> anyhow::Result<()> {
        let encoded = BLINK_URI
            .strip_prefix("data:application/x-nabaztag-mtl-choreography;base64,")
            .ok_or_else(|| anyhow::anyhow!("not an MTL data URI"))?;
        let bytes = STANDARD.decode(encoded)?;
        // Tempo: 25 tens of ms.
        assert_eq!(bytes[..3], [0, 1, 25]);
        // At once, yellow on LED 1 (right; opcode 7, two unused bytes).
        assert_eq!(bytes[3..11], [0, 7, 1, 0xff, 0xcc, 0, 0, 0]);
        // Last, the off state held for one tick (opcode 0).
        assert_eq!(bytes[bytes.len() - 2..], [1, 0]);
        Ok(())
    }
}
