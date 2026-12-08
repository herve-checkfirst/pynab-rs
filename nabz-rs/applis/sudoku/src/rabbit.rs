//! What the rabbit does during a game, through nabd (`nabclient::Link`,
//! connected again if nabd restarts; the game works without it):
//! - progress: its three LEDs fill with green (an `info` packet, shown
//!   among the other infos while it is idle), removed at the end;
//! - mistake: a digit that repeats one of its row, column or block lowers
//!   the ears and lights the LEDs red for a second;
//! - victory: a jingle and a dance;
//! - hint: a click of its button reveals a cell, while a page of the game
//!   is open and the rabbit is idle (the page learns it from its event
//!   stream).
//!
//! Idle mode with the events of the button, not the interactive mode: a
//! game lasts long, and the interactive mode would hold the clock, the
//! messages and the sleep of the rabbit for as long (docs/sudoku.md).
//! Commands are only sent while the rabbit is idle: otherwise nabd would
//! queue them (asleep, another service in interactive mode) and play them
//! too late.

use std::time::Duration;

use nabchor::chor::{Choreography, Ear, Ears, Leds, Light, Step};
use nabclient::{Event, Link};
use serde_json::{Value, json};
use tokio::sync::{broadcast, watch};

/// The info of the progress (one per application: the name of its program).
pub const INFO_ID: &str = "nabz-sudoku";
/// A new connection after this long when nabd is away.
const RETRY_DELAY: Duration = Duration::from_secs(5);
const GREEN: (u8, u8, u8) = (0x34, 0xd3, 0x99);
const RED: Light = Light::Colour(0xff, 0x20, 0x20);
/// Ears lowered by a mistake (0: upright).
const LOWERED_EARS: u8 = 6;
/// Victory sounds: pynab sounds, in `nabd/sounds/choreographies/` of the
/// data directory.
const VICTORY_SOUNDS: [&str; 2] = [
    "choreographies/3notesE5A5C6.mp3",
    "choreographies/3notesF5C6G5.mp3",
];

/// A colour as nabd reads it in an info (`rrggbb`).
fn info_colour((red, green, blue): (u8, u8, u8)) -> String {
    format!("{red:02x}{green:02x}{blue:02x}")
}

/// The info of a progress (0 to 1): the left LED fills first, then the
/// centre, then the right, each one brighter as its third fills (its green
/// times the part filled; the page draws the same).
pub fn progress_info(progress: f64) -> Value {
    // NaN, or below 0: nothing filled.
    let filled = if progress > 0.0 {
        progress.min(1.0) * 3.0
    } else {
        0.0
    };
    let led = |index: f64| {
        let part = (filled - index).clamp(0.0, 1.0);
        let scale = |channel: u8| (f64::from(channel) * part).round() as u8;
        info_colour((scale(GREEN.0), scale(GREEN.1), scale(GREEN.2)))
    };
    json!({
        "type": "info",
        "info_id": INFO_ID,
        "animation": {
            "tempo": 100,
            "colors": [{"left": led(0.0), "center": led(1.0), "right": led(2.0)}],
        },
    })
}

/// Removes the info of the progress.
pub fn no_progress_info() -> Value {
    json!({"type": "info", "info_id": INFO_ID})
}

fn all_leds(light: Light) -> Leds {
    Leds {
        nose: Some(light),
        left: Some(light),
        center: Some(light),
        right: Some(light),
        bottom: Some(light),
    }
}

fn ears(position: u8) -> Ears {
    let ear = Some(Ear {
        position,
        backward: false,
    });
    Ears {
        left: ear,
        right: ear,
    }
}

/// Red LEDs and lowered ears for a second; nabd puts the ears back after.
pub fn mistake_choreography() -> Choreography {
    Choreography {
        tempo_ms: 100,
        steps: vec![
            Step {
                ticks: 10,
                leds: all_leds(RED),
                ears: ears(LOWERED_EARS),
            },
            Step {
                ticks: 1,
                leds: all_leds(Light::Off),
                ears: Ears::default(),
            },
        ],
    }
}

/// The LEDs in the colours of the nabz theme, the ears waving.
pub fn victory_choreography() -> Choreography {
    let colours = [
        (0x8b, 0x5c, 0xf6),
        (0x38, 0xbd, 0xf8),
        (0x34, 0xd3, 0x99),
        (0xfb, 0xbf, 0x24),
        (0xfb, 0x71, 0x85),
    ];
    let steps = (0..colours.len() * 3)
        .map(|index| {
            let colour = |shift: usize| {
                let (red, green, blue) = colours[(index + shift) % colours.len()];
                Some(Light::Colour(red, green, blue))
            };
            Step {
                ticks: 2,
                leds: Leds {
                    nose: colour(0),
                    left: colour(1),
                    center: colour(2),
                    right: colour(3),
                    bottom: colour(4),
                },
                ears: if index % 5 == 0 {
                    ears(if index % 10 == 0 { 3 } else { 0 })
                } else {
                    Ears::default()
                },
            }
        })
        .collect();
    Choreography {
        tempo_ms: 100,
        steps,
    }
}

/// A command playing `choreography` (and `sounds`), not canceled by the
/// button: its click is a hint.
fn command(choreography: &Choreography, sounds: &[&str]) -> Option<Value> {
    match choreography.data_uri() {
        Ok(uri) => {
            let mut item = json!({"choreography": uri});
            if !sounds.is_empty() {
                item["audio"] = json!(sounds);
            }
            Some(json!({"type": "command", "sequence": [item], "cancelable": false}))
        }
        Err(error) => {
            tracing::error!("choreography: {error}");
            None
        }
    }
}

pub fn mistake_command() -> Option<Value> {
    command(&mistake_choreography(), &[])
}

pub fn victory_command() -> Option<Value> {
    command(&victory_choreography(), &VICTORY_SOUNDS)
}

/// The rabbit, seen from the game.
pub struct Rabbit {
    link: Link,
}

impl Rabbit {
    /// Connects to nabd at `address`, subscribed to the button: the rabbit,
    /// and the receiver of its events, taken before any event can come.
    pub fn connect(address: &str) -> (Rabbit, broadcast::Receiver<Event>) {
        let link = Link::spawn(address, &["button"], RETRY_DELAY);
        let events = link.events();
        (Rabbit { link }, events)
    }

    pub fn connected(&self) -> watch::Receiver<bool> {
        self.link.connected()
    }

    /// Awake and showing its infos, not asleep nor held by a service in
    /// interactive mode (and nabd connected).
    pub fn is_idle(&self) -> bool {
        self.link.state().borrow().as_deref() == Some("idle")
    }

    /// The progress of a game in progress, or none.
    pub fn show_progress(&self, progress: Option<f64>) {
        self.link
            .send(progress.map_or_else(no_progress_info, progress_info));
    }

    /// A command, only while the rabbit is idle.
    fn perform(&self, command: Option<Value>) {
        if self.is_idle()
            && let Some(command) = command
        {
            self.link.send(command);
        }
    }

    pub fn mistake(&self) {
        self.perform(mistake_command());
    }

    pub fn victory(&self) {
        self.perform(victory_command());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leds(info: &Value) -> [String; 3] {
        let colours = &info["animation"]["colors"][0];
        ["left", "center", "right"].map(|led| colours[led].as_str().unwrap_or("?").to_owned())
    }

    /// The colours of the progress are those nabd-rs accepts
    /// (`nabclient::colours`), whatever the progress.
    #[test]
    fn couleurs_acceptees_par_nabd() {
        for progress in [f64::NAN, -1.0, 0.0, 0.33, 1.0, 2.0] {
            let info = progress_info(progress);
            assert_eq!(
                nabclient::colours::check_info_colours(&info["animation"]["colors"]),
                Ok(()),
                "{progress}: {info}"
            );
        }
        assert_eq!(
            nabclient::colours::parse_info_colour(&info_colour(GREEN)),
            Some(GREEN)
        );
    }

    #[test]
    fn progression() {
        assert_eq!(leds(&progress_info(0.0)), ["000000", "000000", "000000"]);
        assert_eq!(leds(&progress_info(1.0)), ["34d399", "34d399", "34d399"]);
        assert_eq!(leds(&progress_info(0.5)), ["34d399", "1a6a4d", "000000"]);
        // Out of bounds: clamped.
        assert_eq!(leds(&progress_info(-1.0)), leds(&progress_info(0.0)));
        assert_eq!(leds(&progress_info(7.0)), leds(&progress_info(1.0)));
        assert_eq!(leds(&progress_info(f64::NAN)), leds(&progress_info(0.0)));
        let info = progress_info(0.2);
        assert_eq!(info["info_id"], INFO_ID);
        assert_eq!(info["animation"]["tempo"], 100);
        assert_eq!(
            no_progress_info(),
            json!({"type": "info", "info_id": "nabz-sudoku"})
        );
    }

    #[test]
    fn choregraphies() {
        let mistake = mistake_choreography();
        assert!(mistake.check().is_ok());
        assert_eq!(mistake.duration_ms(), 1_100);
        let victory = victory_choreography();
        assert!(victory.check().is_ok());
        assert_eq!(victory.duration_ms(), 3_000);
        let command = mistake_command().unwrap_or_default();
        assert_eq!(command["type"], "command");
        assert_eq!(command["cancelable"], false);
        assert!(
            command["sequence"][0]["choreography"].as_str().is_some_and(
                |uri| uri.starts_with("data:application/x-nabaztag-mtl-choreography;base64,")
            )
        );
        assert!(command["sequence"][0].get("audio").is_none());
        let victory = victory_command().unwrap_or_default();
        assert_eq!(victory["sequence"][0]["audio"], json!(VICTORY_SOUNDS));
    }

    /// The sounds of the victory are in the repository (`donnees/nabd/sounds`,
    /// installed in /opt/nabz/donnees/nabd/sounds with the sounds of the
    /// rabbit).
    #[test]
    fn sons_de_la_victoire() {
        let sounds =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../donnees/nabd/sounds");
        for sound in VICTORY_SOUNDS {
            assert!(sounds.join(sound).is_file(), "{sound}");
        }
    }
}
