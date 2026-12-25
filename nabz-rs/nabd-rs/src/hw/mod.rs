//! The rabbit's hardware: LEDs, ears, button, sound (and the tag reader,
//! in crate::nfc), opened together by [`Hardware::open`].

pub mod button;
pub mod ears;
pub mod leds;
pub mod sound;
pub mod supply;

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use crate::{config, nfc, resources, tone};
use ears::Ears;
use leds::Leds;
use sound::Sound;
use supply::SupplyWatch;

/// Everything the performances use; cheap to clone.
#[derive(Clone)]
pub struct Hardware {
    pub leds: Leds,
    pub ears: Ears,
    pub sound: Sound,
    /// Locale of the rabbit (fr_FR…), for the sounds and choreographies.
    pub locale: Arc<RwLock<String>>,
    /// Colour of the heartbeat: the bottom LED that pulses at rest.
    pub heartbeat: Arc<RwLock<leds::Rgb>>,
    /// Where the sounds and choreographies are looked for
    /// ([`crate::resources::DATA_DIR`] on the rabbit).
    pub data_dir: PathBuf,
    /// What a `shutdown` packet runs.
    pub power: Power,
    /// The supply voltage, watched (`gestalt`).
    pub supply: SupplyWatch,
}

/// The programs that halt and reboot the system (`shutdown` packet).
#[derive(Debug, Clone, Copy)]
pub struct Power {
    pub halt: &'static str,
    pub reboot: &'static str,
}

impl Power {
    /// Those of the rabbit.
    pub const SYSTEM: Power = Power {
        halt: "/sbin/halt",
        reboot: "/sbin/reboot",
    };
}

/// Hardware description of the gestalt packet.
pub struct Model {
    pub name: &'static str,
    pub sound_card: String,
}

impl Model {
    /// The 2022 card has the NFC reader; the 2019 cards are told apart by
    /// /dev/rfid0.
    pub fn detect() -> Model {
        let cards = std::fs::read_to_string("/proc/asound/cards").unwrap_or_default();
        if cards.contains("tagtagtagsound") {
            let name = if Path::new(nfc::DEVICE).exists() {
                "2022_NFC"
            } else if Path::new(nfc::RFID_DEVICE).exists() {
                "2019_TAGTAG"
            } else {
                "2019_TAG"
            };
            Model {
                name,
                sound_card: "tagtagtagsound".to_owned(),
            }
        } else if cards.contains("sndrpihifiberry") {
            Model {
                name: "2018",
                sound_card: "sndrpihifiberry".to_owned(),
            }
        } else {
            Model {
                name: "",
                sound_card: String::new(),
            }
        }
    }
}

/// What [`Hardware::open`] returns: the hardware, and what the daemon
/// holds apart from it (tag reader, model, device event receivers).
pub struct Opened {
    pub hw: Hardware,
    /// Releases the DMA and the VideoCore memory of the LEDs on every exit
    /// of the daemon (a failed bind too), not only after listen: bind it to
    /// a named variable, `_` would drop it at once.
    pub release_leds: leds::CloseOnDrop,
    pub reader: Option<nfc::Reader>,
    pub model: Model,
    pub ears_moved: UnboundedReceiver<usize>,
    pub button_events: UnboundedReceiver<&'static str>,
    pub tags: UnboundedReceiver<nfc::Detection>,
}

impl Hardware {
    /// Opens the rabbit's hardware. A missing device is logged, and the
    /// daemon runs without it.
    pub fn open() -> Opened {
        let leds = match ws281x_sys::Leds::open() {
            Ok(strip) => Leds::start(strip),
            Err(error) => {
                tracing::error!(%error, "LEDs unavailable, running without them");
                Leds::start(leds::NoDriver)
            }
        };
        let release_leds = leds.close_on_drop();
        leds.starting();
        let (moved, ears_moved) = unbounded_channel();
        let ears = Ears::open(moved);
        let (presses, button_events) = unbounded_channel();
        if let Err(error) = button::start(presses) {
            tracing::error!(%error, "button unavailable, running without it");
        }
        let (detections, tags) = unbounded_channel();
        let reader = if nfc::Reader::is_available() {
            nfc::Reader::start(detections)
                .inspect_err(
                    |error| tracing::error!(%error, "tag reader unavailable, running without it"),
                )
                .ok()
        } else {
            None
        };
        let model = Model::detect();
        let hw = Hardware {
            leds,
            ears,
            sound: Sound::with_tone(tone::ToneSetting::load(&tone::settings_file())),
            locale: Arc::new(RwLock::new(config::DEFAULT_LOCALE.to_owned())),
            heartbeat: Arc::new(RwLock::new(nabclient::colours::DEFAULT_HEARTBEAT_RGB)),
            data_dir: PathBuf::from(resources::DATA_DIR),
            power: Power::SYSTEM,
            supply: SupplyWatch::start(Path::new("/")),
        };
        Opened {
            hw,
            release_leds,
            reader,
            model,
            ears_moved,
            button_events,
            tags,
        }
    }

    /// Hardware of the tests: no LED strip, no ear device, resources in
    /// `data_dir`.
    #[cfg(test)]
    pub fn for_tests(data_dir: &std::path::Path) -> Hardware {
        let (moved, _) = tokio::sync::mpsc::unbounded_channel();
        Hardware {
            leds: Leds::start(leds::NoDriver),
            ears: Ears::open(moved),
            // Never the test binary as a decoder: every sound fails.
            sound: Sound::with_programs(&["false"], &["false"]),
            locale: Arc::new(RwLock::new(crate::config::DEFAULT_LOCALE.to_owned())),
            heartbeat: Arc::new(RwLock::new(nabclient::colours::DEFAULT_HEARTBEAT_RGB)),
            data_dir: data_dir.to_path_buf(),
            // Never the machine of the tests.
            power: Power {
                halt: "true",
                reboot: "true",
            },
            supply: SupplyWatch::none(),
        }
    }

    pub fn locale(&self) -> String {
        self.locale
            .read()
            .map(|locale| locale.clone())
            .unwrap_or_else(|_| crate::config::DEFAULT_LOCALE.to_owned())
    }

    pub fn heartbeat(&self) -> leds::Rgb {
        self.heartbeat
            .read()
            .map(|colour| *colour)
            .unwrap_or_else(|_| nabclient::colours::DEFAULT_HEARTBEAT_RGB)
    }

    /// A sound or a choreography of the services.
    pub fn find(&self, kind: &str, resource: &str) -> Option<PathBuf> {
        crate::resources::find(&self.data_dir, kind, &self.locale(), resource)
    }

    /// Location of a sound to play (URL as is), None if not found.
    pub fn sound_location(&self, resource: &str) -> Option<String> {
        // Settings typed by hand may keep spaces ("  http://…").
        let resource = resource.trim();
        if resource.starts_with("http://") || resource.starts_with("https://") {
            return Some(resource.to_owned());
        }
        let found = self
            .find("sounds", resource)
            .map(|path| path.to_string_lossy().into_owned());
        if found.is_none() {
            tracing::warn!(resource, "sound not found");
        }
        found
    }

    /// Plays sounds given as resources, one after the other (a sound not
    /// found is skipped).
    pub async fn play_resources(
        &self,
        resources: &[&str],
        cancel: Option<&tokio_util::sync::CancellationToken>,
    ) {
        let locations: Vec<String> = resources
            .iter()
            .filter_map(|r| self.sound_location(r))
            .collect();
        self.sound.play_list(&locations, cancel).await;
    }

    /// Ears to a position, LEDs in a colour during the move (if any), then
    /// LEDs off (pynab: move_ears_with_leds).
    pub async fn move_ears_with_leds(&self, colour: leds::Rgb, left: u8, right: u8) {
        let (current_left, current_right) = self.ears.positions().await;
        let move_left = current_left != Some(left) && !self.ears.is_broken(ears::LEFT);
        let move_right = current_right != Some(right) && !self.ears.is_broken(ears::RIGHT);
        if move_left || move_right {
            self.leds.set_all(colour);
            self.ears.move_both(left, right).await;
        }
        self.leds.off();
    }
}
