//! The rabbit's hardware: LEDs, ears, button, sound, accelerometer, sensor
//! of the room (and the tag reader, in crate::nfc), opened together by
//! [`Hardware::open`], or simulated by [`Hardware::simulated`] on a machine
//! without the card (Docker, qemu).

pub mod accel;
pub mod button;
pub mod cache;
pub mod climate;
pub mod ears;
pub mod leds;
pub mod sound;
pub mod supply;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::{config, nfc, resources, tone};
use ears::Ears;
use leds::Leds;
use sound::Sound;
use supply::SupplyWatch;

/// The I2C bus of the board: the accelerometer, the sensor of the room, the
/// NFC reader.
pub const I2C_BUS: &str = "/dev/i2c-1";
/// The stack of the threads of the I2C chips: a few small buffers, no
/// recursion.
pub const STACK: usize = 64 * 1024;

/// `mutex` locked, even poisoned (a thread panicked holding it): what it
/// guards stays usable, the devices go on.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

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
    /// Pressed state of the simulated button ([`button::simulated`]),
    /// which the `sim` packet sets; None on a real rabbit, or if the
    /// simulated button could not start.
    pub button: Option<Arc<AtomicBool>>,
    /// The accelerometer: [`accel::Accel::None`] without one.
    pub accel: accel::Accel,
    /// The temperature and humidity sensor: none on the recent boards.
    pub climate: climate::ClimateSensor,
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
    /// Commands that never halt or reboot the machine (simulated hardware,
    /// tests).
    pub const NONE: Power = Power {
        halt: "true",
        reboot: "true",
    };
}

/// Hardware description of the gestalt packet; by default, no card.
#[derive(Default)]
pub struct Model {
    pub name: &'static str,
    pub sound_card: String,
    /// The rabbit has a microphone (the TagTagTag cards).
    pub sound_input: bool,
    /// The hardware is simulated ([`Hardware::simulated`]).
    pub simulated: bool,
}

/// Sound card of the TagTagTag boards (2019, 2022).
const TAGTAGTAG_CARD: &str = "tagtagtagsound";
/// Sound card of the 2018 rabbits.
const HIFIBERRY_CARD: &str = "sndrpihifiberry";
/// Devices of a real rabbit, made by its drivers.
const REAL_DEVICES: [&str; 4] = ["/dev/ear0", "/dev/ear1", nfc::DEVICE, nfc::RFID_DEVICE];
/// Words of the `compatible` properties of a rabbit's overlays
/// (`dtoverlay=` in config.txt): tagtagtag-ears, tagtagtag-sound, cr14,
/// st25r391x, the HiFiBerry of 2018.
const RABBIT_OVERLAYS: [&str; 4] = ["tagtagtag", "stm,cr14", "stm,st25r391x", "hifiberry"];

impl Model {
    /// The most complete model, minus its microphone (there is no recording
    /// to simulate), under a name pynab's clients know.
    const SIMULATED: Model = Model {
        name: "2022_NFC",
        sound_card: String::new(),
        sound_input: false,
        simulated: true,
    };

    /// The 2022 card has the NFC reader; the 2019 cards are told apart by
    /// /dev/rfid0.
    pub fn detect() -> Model {
        let cards = std::fs::read_to_string("/proc/asound/cards").unwrap_or_default();
        if cards.contains(TAGTAGTAG_CARD) {
            let name = if Path::new(nfc::DEVICE).exists() {
                "2022_NFC"
            } else if Path::new(nfc::RFID_DEVICE).exists() {
                "2019_TAGTAG"
            } else {
                "2019_TAG"
            };
            Model {
                name,
                sound_card: TAGTAGTAG_CARD.to_owned(),
                sound_input: true,
                simulated: false,
            }
        } else if cards.contains(HIFIBERRY_CARD) {
            Model {
                name: "2018",
                sound_card: HIFIBERRY_CARD.to_owned(),
                sound_input: false,
                simulated: false,
            }
        } else {
            Model::default()
        }
    }
}

/// Whether the daemon should run on simulated hardware: only if asked
/// (`--simulated`, `NABD_SIMULATED=1`) and nothing of a real rabbit is found
/// under `root` (normally `/`). A real rabbit asked by mistake keeps its
/// hardware and logs an error.
pub fn should_simulate(asked: bool, root: &Path) -> bool {
    if !asked {
        return false;
    }
    match real_rabbit(root) {
        Some(found) => {
            tracing::error!(%found, "simulated hardware refused on a real rabbit: running on the real hardware");
            false
        }
        None => {
            tracing::warn!("simulated hardware: no real device is driven");
            true
        }
    }
}

/// What shows a real rabbit under `root`: one of its devices, its sound
/// card, or one of its overlays in the device tree. The firmware applies
/// the overlays at boot, even when a driver fails to load or starts after
/// nabd; the device tree of qemu has none.
fn real_rabbit(root: &Path) -> Option<String> {
    if let Some(device) = REAL_DEVICES
        .into_iter()
        .map(|device| root.join(device.trim_start_matches('/')))
        .find(|device| device.exists())
    {
        return Some(device.display().to_string());
    }
    let cards = std::fs::read_to_string(root.join("proc/asound/cards")).unwrap_or_default();
    if let Some(card) = [TAGTAGTAG_CARD, HIFIBERRY_CARD]
        .into_iter()
        .find(|card| cards.contains(card))
    {
        return Some(format!("sound card {card}"));
    }
    rabbit_overlay(&root.join("proc/device-tree")).map(|path| path.display().to_string())
}

/// A `compatible` property of a rabbit's overlay, under `dir`.
fn rabbit_overlay(dir: &Path) -> Option<PathBuf> {
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            if let Some(found) = rabbit_overlay(&path) {
                return Some(found);
            }
        } else if entry.file_name() == "compatible"
            && std::fs::read(&path).is_ok_and(|value| {
                let value = String::from_utf8_lossy(&value);
                RABBIT_OVERLAYS.iter().any(|word| value.contains(word))
            })
        {
            return Some(path);
        }
    }
    None
}

/// What [`Hardware::open`] and [`Hardware::simulated`] return: the
/// hardware, and what the daemon holds apart from it (tag reader, model,
/// device event receivers).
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
    pub gestures: UnboundedReceiver<accel::Gesture>,
}

impl Opened {
    /// The hardware around these LEDs and the ears `open_ears` opens, with
    /// no button, tag reader or accelerometer yet (their senders are
    /// dropped, so nothing ever arrives); [`Hardware::open`] adds the real
    /// ones, [`Hardware::simulated`] simulated ones. Also shows the starting
    /// colours.
    fn new(
        leds: Leds,
        open_ears: fn(UnboundedSender<usize>) -> Ears,
        model: Model,
        power: Power,
        supply: SupplyWatch,
    ) -> Opened {
        let release_leds = leds.close_on_drop();
        leds.starting();
        let (moved, ears_moved) = unbounded_channel();
        let ears = open_ears(moved);
        let hw = Hardware {
            leds,
            ears,
            sound: Sound::with_tone(tone::ToneSetting::load(&tone::settings_file())),
            locale: Arc::new(RwLock::new(config::DEFAULT_LOCALE.to_owned())),
            heartbeat: Arc::new(RwLock::new(nabclient::colours::DEFAULT_HEARTBEAT_RGB)),
            data_dir: PathBuf::from(resources::DATA_DIR),
            power,
            supply,
            button: None,
            accel: accel::Accel::None,
            climate: climate::ClimateSensor::none(),
        };
        Opened {
            hw,
            release_leds,
            reader: None,
            model,
            ears_moved,
            button_events: unbounded_channel().1,
            tags: unbounded_channel().1,
            gestures: unbounded_channel().1,
        }
    }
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
        let opened = Opened::new(
            leds,
            Ears::open,
            Model::detect(),
            Power::SYSTEM,
            SupplyWatch::start(Path::new("/")),
        );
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
        let (gestured, gestures) = unbounded_channel();
        let mut opened = Opened {
            reader,
            button_events,
            tags,
            gestures,
            ..opened
        };
        opened.hw.accel = accel::Accel::start(gestured);
        opened.hw.climate = climate::ClimateSensor::start(opened.hw.sound.clone());
        opened
    }

    /// Simulated hardware for a machine without the rabbit's card, used
    /// when [`should_simulate`] allows it: a 2022 rabbit without a
    /// microphone whose devices do nothing yet (no LED strip), except the
    /// ears, which are a model, the button, which the `sim` packet presses,
    /// the tag reader, on whose nose the `sim` packet puts tags, the
    /// accelerometer, whose gestures the `sim` packet makes, the sensor of
    /// the room, which always reads the same, and the sound, decoded and
    /// played silently at its pace; it never halts or reboots the machine
    /// and watches no supply.
    pub fn simulated() -> Opened {
        let mut opened = Opened::new(
            Leds::start(leds::NoDriver),
            Ears::simulated,
            Model::SIMULATED,
            Power::NONE,
            SupplyWatch::none(),
        );
        opened.hw.sound = opened.hw.sound.simulated();
        let (presses, button_events) = unbounded_channel();
        match button::simulated(presses) {
            Ok(button) => {
                opened.hw.button = Some(button);
                opened.button_events = button_events;
            }
            Err(error) => tracing::error!(%error, "button unavailable, running without it"),
        }
        let (detections, tags) = unbounded_channel();
        match nfc::Reader::simulated(detections) {
            Ok(reader) => {
                opened.reader = Some(reader);
                opened.tags = tags;
            }
            Err(error) => tracing::error!(%error, "tag reader unavailable, running without it"),
        }
        let (gestured, gestures) = unbounded_channel();
        opened.hw.accel = accel::Accel::Simulated(gestured);
        opened.gestures = gestures;
        opened.hw.climate = climate::ClimateSensor::simulated();
        opened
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
            power: Power::NONE,
            supply: SupplyWatch::none(),
            button: None,
            accel: accel::Accel::None,
            climate: climate::ClimateSensor::none(),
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

    /// Location of a sound to play (URL as is), None if not found. `sounds`:
    /// the folder of the third-party service that asks, the only one where
    /// `file:<path>` is looked for (`crate::resources::peer_sounds`); without
    /// it, such a sound is not found.
    pub fn sound_location(&self, resource: &str, sounds: Option<&Path>) -> Option<String> {
        // Settings typed by hand may keep spaces ("  http://…").
        let resource = resource.trim();
        if resource.starts_with("http://") || resource.starts_with("https://") {
            return Some(resource.to_owned());
        }
        // The music of a phone: nabz only (never a third-party service),
        // its path checked strictly (it goes to bluealsa-cli).
        if resource.starts_with(nabclient::phone::PREFIX) {
            let phone = sounds.is_none() && nabclient::phone::Phone::parse(resource).is_some();
            if !phone {
                tracing::warn!("music of a phone refused");
            }
            return phone.then(|| resource.to_owned());
        }
        let found = match resource.strip_prefix(nabclient::SERVICE_SOUND) {
            Some(path) => sounds.and_then(|sounds| crate::resources::service_sound(sounds, path)),
            None => self.find("sounds", resource),
        }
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
            .filter_map(|r| self.sound_location(r, None))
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The music of a phone: played for nabz, refused to a third-party
    /// service, and refused malformed (its path goes on a command line).
    #[tokio::test]
    async fn musique_d_un_telephone_pour_nabz_seulement() -> anyhow::Result<()> {
        let data = tempfile::tempdir()?;
        let hw = Hardware::for_tests(data.path());
        let phone = "bluetooth:44100:2:/org/bluealsa/hci0/dev_00_00_5E_00_53_01/a2dpsnk/source";
        assert_eq!(hw.sound_location(phone, None).as_deref(), Some(phone));
        assert_eq!(
            hw.sound_location(&format!("  {phone}"), None).as_deref(),
            Some(phone)
        );
        assert_eq!(hw.sound_location(phone, Some(data.path())), None);
        assert_eq!(hw.sound_location("bluetooth:44100:2:/tmp/x", None), None);
        Ok(())
    }

    /// Simulated only when asked, and never over a device, a sound card or
    /// an overlay of a real rabbit.
    #[test]
    fn a_real_rabbit_is_never_simulated() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let write = |path: &str, text: &str| -> anyhow::Result<PathBuf> {
            let path = root.path().join(path.trim_start_matches('/'));
            std::fs::create_dir_all(path.parent().unwrap_or(root.path()))?;
            std::fs::write(&path, text)?;
            Ok(path)
        };
        let simulated = || should_simulate(true, root.path());
        assert!(!should_simulate(false, root.path()));
        assert!(simulated());
        // qemu: a Raspberry Pi, no overlay of the rabbit.
        write(
            "proc/device-tree/compatible",
            "raspberrypi,model-zero-w\0brcm,bcm2835\0",
        )?;
        write("proc/asound/cards", " 0 [vc4hdmi        ]: vc4-hdmi\n")?;
        assert!(simulated());
        for card in [TAGTAGTAG_CARD, HIFIBERRY_CARD] {
            write(
                "proc/asound/cards",
                &format!(" 0 [{card}  ]: simple-card\n"),
            )?;
            assert!(!simulated(), "{card}");
        }
        write("proc/asound/cards", "")?;
        for device in REAL_DEVICES {
            let device = write(device, "")?;
            assert!(!simulated(), "{}", device.display());
            std::fs::remove_file(device)?;
        }
        for compatible in ["linux,tagtagtag-ears", "stm,cr14", "stm,st25r391x"] {
            let node = write("proc/device-tree/soc/ears/compatible", compatible)?;
            assert!(!simulated(), "{compatible}");
            std::fs::remove_file(node)?;
        }
        assert!(simulated());
        Ok(())
    }
}
