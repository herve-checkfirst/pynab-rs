//! The rabbit's hardware: LEDs, ears, button, sound, accelerometer, sensor
//! of the room (and the tag reader, in crate::nfc), opened together by
//! [`Hardware::open`], or simulated by [`Hardware::simulated`] on a machine
//! without the card (Docker, qemu).

pub mod accel;
pub mod button;
pub mod cache;
pub mod climate;
pub mod ears;
pub mod fetch;
pub mod leds;
pub mod sound;
pub mod supply;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::{Duration, Instant};

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::{
    config, nfc,
    resources::{self, Provenance},
    tone,
};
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

/// A program that feeds another (curl reading a sound, bluealsa-cli the PCM
/// of a phone): stopped and reaped when dropped, whatever ends its use.
pub struct Feeder(pub std::process::Child);

impl Drop for Feeder {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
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
/// The list of the sound cards.
const CARDS: &str = "/proc/asound/cards";
/// The device tree.
const DEVICE_TREE: &str = "/proc/device-tree";
/// Seconds since the system booted (first number).
const UPTIME: &str = "/proc/uptime";
/// The properties of the device tree that name a rabbit's overlay.
const OVERLAY_PROPERTIES: [&str; 2] = ["compatible", "simple-audio-card,name"];
/// The drivers of the rabbit's overlays are waited for until the system
/// has been up this long ([`wait_for_drivers`]): on a Pi Zero W they are
/// all loaded about 36 s after power on. Later (nabd-rs restarted, after an
/// upgrade or a restore), a driver still missing never comes: no wait.
const DRIVERS_BOOT_WINDOW: Duration = Duration::from_secs(90);
/// How often [`wait_for_drivers`] looks again.
const DRIVERS_POLL: Duration = Duration::from_millis(100);

/// What the driver of a rabbit's overlay makes once loaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Made {
    /// Devices, made by the kernel module `module` when it finds its chip.
    /// The module's `initstate` turns `live` once its init is done, and its
    /// init probes the chip synchronously (i2c and platform drivers, no
    /// asynchronous probe): live without its devices, the chip is not there
    /// (the cr14 overlay of the image on a 2019 card without a reader).
    Devices {
        module: &'static str,
        devices: &'static [&'static str],
    },
    /// A sound card in [`CARDS`].
    Card(&'static str),
}

/// The overlays of a rabbit (`dtoverlay=` in config.txt), by a word of
/// their [`OVERLAY_PROPERTIES`] in the device tree, and what their driver
/// makes.
const RABBIT_OVERLAYS: [(&str, Made); 5] = [
    (
        "tagtagtag-ears",
        Made::Devices {
            module: "tagtagtag_ears",
            devices: &["/dev/ear0", "/dev/ear1"],
        },
    ),
    ("tagtagtag-sound", Made::Card(TAGTAGTAG_CARD)),
    (
        "stm,st25r391x",
        Made::Devices {
            module: "st25r391x",
            devices: &[nfc::DEVICE],
        },
    ),
    (
        "stm,cr14",
        Made::Devices {
            module: "cr14",
            devices: &[nfc::RFID_DEVICE],
        },
    ),
    // hifiberry-dac, of the 2018 rabbits.
    ("hifiberry", Made::Card(HIFIBERRY_CARD)),
];

/// `path`, absolute, under `root`.
fn under(root: &Path, path: &str) -> PathBuf {
    root.join(path.trim_start_matches('/'))
}

/// The sound cards under `root` (empty without sound).
fn sound_cards(root: &Path) -> String {
    std::fs::read_to_string(under(root, CARDS)).unwrap_or_default()
}

/// Time since the system under `root` booted; zero if unknown (the whole
/// window is then waited).
fn uptime(root: &Path) -> Duration {
    std::fs::read_to_string(under(root, UPTIME))
        .ok()
        .and_then(|text| text.split_whitespace().next()?.parse::<f64>().ok())
        .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok())
        .unwrap_or_default()
}

impl Made {
    /// Everything it makes is there, under `root`.
    fn made(self, root: &Path) -> bool {
        match self {
            Made::Devices { devices, .. } => {
                devices.iter().all(|device| under(root, device).exists())
            }
            Made::Card(card) => sound_cards(root).contains(card),
        }
    }

    /// Nothing more to wait for: everything made, or its module live
    /// without it.
    fn settled(self, root: &Path) -> bool {
        self.made(root)
            || match self {
                Made::Devices { module, .. } => std::fs::read_to_string(
                    under(root, "/sys/module").join(module).join("initstate"),
                )
                .is_ok_and(|state| state.trim() == "live"),
                Made::Card(_) => false,
            }
    }
}

impl Model {
    /// The most complete model, minus its microphone (there is no recording
    /// to simulate), under a name pynab's clients know.
    const SIMULATED: Model = Model {
        name: "2022_NFC",
        sound_card: String::new(),
        sound_input: false,
        simulated: true,
    };

    /// The model under `root` (normally `/`), once [`wait_for_drivers`]
    /// is done. The 2022 card has the NFC reader; the 2019 cards are told
    /// apart by /dev/rfid0.
    fn detect(root: &Path) -> Model {
        let cards = sound_cards(root);
        if cards.contains(TAGTAGTAG_CARD) {
            let name = if under(root, nfc::DEVICE).exists() {
                "2022_NFC"
            } else if under(root, nfc::RFID_DEVICE).exists() {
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

/// Waits for what the drivers of the rabbit's overlays make under `root`,
/// until the system has been up for `window`: the firmware puts the
/// overlays in the device tree at boot, and their drivers load a few
/// seconds later, after nabd-rs has started (it does not wait for
/// PostgreSQL). The model, the ears and the tag reader are read once,
/// after it. Without overlays (qemu, a machine that is not a rabbit), or
/// after the window, nothing is waited for. Blocks the thread: only while
/// nothing else of the daemon runs. Returns what is still missing, logged.
fn wait_for_drivers(root: &Path, window: Duration) -> Vec<Made> {
    let start = Instant::now();
    let mut missing: Vec<Made> = rabbit_overlays(root)
        .into_iter()
        .map(|(_, made)| made)
        .filter(|made| !made.settled(root))
        .collect();
    if missing.is_empty() {
        return missing;
    }
    let timeout = window.saturating_sub(uptime(root));
    if !timeout.is_zero() {
        tracing::info!(?missing, ?timeout, "waiting for the drivers of the rabbit");
    }
    while !timeout.is_zero() {
        std::thread::sleep(DRIVERS_POLL);
        missing.retain(|made| !made.settled(root));
        if missing.is_empty() {
            tracing::info!(waited = ?start.elapsed(), "drivers of the rabbit ready");
            return missing;
        }
        if start.elapsed() >= timeout {
            break;
        }
    }
    tracing::warn!(
        ?missing,
        "drivers of the rabbit missing: running without them"
    );
    missing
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

/// What shows a real rabbit under `root`: what one of its drivers makes,
/// or one of its overlays in the device tree. The firmware applies the
/// overlays at boot, even when a driver fails to load or starts after
/// nabd; the device tree of qemu has none.
fn real_rabbit(root: &Path) -> Option<String> {
    RABBIT_OVERLAYS
        .into_iter()
        .find(|(_, made)| made.made(root))
        .map(|(_, made)| format!("{made:?}"))
        .or_else(|| {
            rabbit_overlays(root)
                .into_iter()
                .next()
                .map(|(path, _)| path.display().to_string())
        })
}

/// The rabbit's overlays in the device tree under `root`, each once, with
/// the first property that names it, in the order of [`RABBIT_OVERLAYS`].
fn rabbit_overlays(root: &Path) -> Vec<(PathBuf, Made)> {
    let tree = under(root, DEVICE_TREE);
    let mut found = Vec::new();
    match std::fs::read_dir(&tree) {
        Ok(entries) => find_overlays(entries, &mut found),
        Err(error) => tracing::debug!(%error, tree = %tree.display(), "no device tree"),
    }
    RABBIT_OVERLAYS
        .into_iter()
        .filter_map(|(word, made)| {
            found
                .iter()
                .find(|(_, value)| value.contains(word))
                .map(|(path, _)| (path.clone(), made))
        })
        .collect()
}

/// Adds to `found` the [`OVERLAY_PROPERTIES`] under `entries` (and below)
/// that hold a word of [`RABBIT_OVERLAYS`], with their values.
fn find_overlays(entries: std::fs::ReadDir, found: &mut Vec<(PathBuf, String)>) {
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&path) {
                find_overlays(entries, found);
            }
        } else if OVERLAY_PROPERTIES
            .iter()
            .any(|name| entry.file_name() == *name)
            && let Ok(value) = std::fs::read(&path)
        {
            let value = String::from_utf8_lossy(&value).into_owned();
            if RABBIT_OVERLAYS.iter().any(|(word, _)| value.contains(word)) {
                found.push((path, value));
            }
        }
    }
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
    /// Opens the rabbit's hardware: the LEDs at once, in the colours of
    /// nabd starting (they need none of the drivers), the rest once its
    /// drivers are loaded ([`wait_for_drivers`]). A missing device is
    /// logged, and the daemon runs without it. Blocks the thread while it
    /// waits: called before anything else of the daemon runs.
    pub fn open() -> Opened {
        let root = Path::new("/");
        let leds = match ws281x_sys::Leds::open() {
            Ok(strip) => Leds::start(strip),
            Err(error) => {
                tracing::error!(%error, "LEDs unavailable, running without them");
                Leds::start(leds::NoDriver)
            }
        };
        leds.starting();
        wait_for_drivers(root, DRIVERS_BOOT_WINDOW);
        let opened = Opened::new(
            leds,
            Ears::open,
            Model::detect(root),
            Power::SYSTEM,
            SupplyWatch::start(root),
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

    /// Location of a sound to play (URL as is: what it may reach is judged
    /// when it is read, `sound::Options::reach`), None if not found.
    /// `provenance`: who asks; `file:<path>` is looked for only in the
    /// folder of the third-party service that asks
    /// (`crate::resources::peer_sounds`), otherwise not found.
    pub fn sound_location(&self, resource: &str, provenance: &Provenance) -> Option<String> {
        // Settings typed by hand may keep spaces ("  http://…").
        let resource = resource.trim();
        if resource.starts_with("http://") || resource.starts_with("https://") {
            return Some(resource.to_owned());
        }
        // The music of a phone: nabz only (never a third-party service),
        // its path checked strictly (it goes to bluealsa-cli).
        if resource.starts_with(nabclient::phone::PREFIX) {
            let phone = matches!(provenance, Provenance::Nabz)
                && nabclient::phone::Phone::parse(resource).is_some();
            if !phone {
                tracing::warn!("music of a phone refused");
            }
            return phone.then(|| resource.to_owned());
        }
        let found = match resource.strip_prefix(nabclient::SERVICE_SOUND) {
            Some(path) => provenance
                .sounds()
                .and_then(|sounds| crate::resources::service_sound(sounds, path)),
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
            .filter_map(|r| self.sound_location(r, &Provenance::Nabz))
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

    /// The music of a phone: played for nabz, refused to any program of
    /// the socket of the third-party services (recognised or not), and
    /// refused malformed (its path goes on a command line).
    #[tokio::test]
    async fn musique_d_un_telephone_pour_nabz_seulement() -> anyhow::Result<()> {
        let data = tempfile::tempdir()?;
        let hw = Hardware::for_tests(data.path());
        let phone = "bluetooth:44100:2:/org/bluealsa/hci0/dev_00_00_5E_00_53_01/a2dpsnk/source";
        let nabz = Provenance::Nabz;
        assert_eq!(hw.sound_location(phone, &nabz).as_deref(), Some(phone));
        assert_eq!(
            hw.sound_location(&format!("  {phone}"), &nabz).as_deref(),
            Some(phone)
        );
        let recognised = Provenance::Appli {
            sounds: Some(data.path().to_owned()),
        };
        let unknown = Provenance::Appli { sounds: None };
        assert_eq!(hw.sound_location(phone, &recognised), None);
        assert_eq!(hw.sound_location(phone, &unknown), None);
        assert_eq!(hw.sound_location("bluetooth:44100:2:/tmp/x", &nabz), None);
        Ok(())
    }

    /// Writes `text` in `path` (absolute) under the fake root `root`.
    fn write(root: &Path, path: &str, text: &str) -> anyhow::Result<PathBuf> {
        let path = under(root, path);
        std::fs::create_dir_all(path.parent().unwrap_or(root))?;
        std::fs::write(&path, text)?;
        Ok(path)
    }

    /// The device tree of a Raspberry Pi, with these words in `compatible`
    /// properties of its nodes, as the firmware puts the overlays there.
    fn device_tree(root: &Path, overlays: &[&str]) -> anyhow::Result<()> {
        write(
            root,
            "/proc/device-tree/compatible",
            "raspberrypi,model-zero-w\0brcm,bcm2835\0",
        )?;
        for (index, overlay) in overlays.iter().enumerate() {
            write(
                root,
                &format!("/proc/device-tree/soc/node{index}/compatible"),
                &format!("{overlay}\0"),
            )?;
        }
        Ok(())
    }

    /// /proc/asound/cards with this card.
    fn sound_card(root: &Path, card: &str) -> anyhow::Result<PathBuf> {
        write(
            root,
            "/proc/asound/cards",
            &format!(" 0 [{card}  ]: simple-card\n"),
        )
    }

    /// Simulated only when asked, and never over a device, a sound card or
    /// an overlay of a real rabbit.
    #[test]
    fn a_real_rabbit_is_never_simulated() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let root = root.path();
        let simulated = || should_simulate(true, root);
        assert!(!should_simulate(false, root));
        assert!(simulated());
        // qemu: a Raspberry Pi, no overlay of the rabbit.
        device_tree(root, &[])?;
        write(
            root,
            "/proc/asound/cards",
            " 0 [vc4hdmi        ]: vc4-hdmi\n",
        )?;
        assert!(simulated());
        for card in [TAGTAGTAG_CARD, HIFIBERRY_CARD] {
            sound_card(root, card)?;
            assert!(!simulated(), "{card}");
        }
        write(root, "/proc/asound/cards", "")?;
        for (_, made) in RABBIT_OVERLAYS {
            if let Made::Devices { devices, .. } = made {
                for device in devices {
                    write(root, device, "")?;
                }
                assert!(!simulated(), "{made:?}");
                for device in devices {
                    std::fs::remove_file(under(root, device))?;
                }
            }
        }
        for compatible in [
            "linux,tagtagtag-ears",
            "stm,cr14",
            "stm,st25r391x",
            "hifiberry,hifiberry-dac",
        ] {
            let node = write(root, "/proc/device-tree/soc/ears/compatible", compatible)?;
            assert!(!simulated(), "{compatible}");
            std::fs::remove_file(node)?;
        }
        // tagtagtag-sound: the name of its card, not a compatible.
        let node = write(
            root,
            "/proc/device-tree/soc/sound/simple-audio-card,name",
            "tagtagtag-sound\0",
        )?;
        assert!(!simulated());
        std::fs::remove_file(node)?;
        assert!(simulated());
        Ok(())
    }

    /// The overlays of a 2022 rabbit (ears, sound, NFC reader).
    const RABBIT_2022: [&str; 3] = ["linux,tagtagtag-ears", "simple-audio-card", "stm,st25r391x"];

    /// A 2022 rabbit's device tree: its sound card is named by the overlay.
    fn device_tree_2022(root: &Path) -> anyhow::Result<()> {
        device_tree(root, &RABBIT_2022)?;
        write(
            root,
            "/proc/device-tree/soc/node1/simple-audio-card,name",
            "tagtagtag-sound\0",
        )?;
        Ok(())
    }

    /// Without the rabbit's overlays (qemu, a machine that is not a
    /// rabbit, no device tree at all), nothing is waited for.
    #[test]
    fn nothing_waited_for_without_overlays() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let root = root.path();
        let start = Instant::now();
        assert_eq!(wait_for_drivers(root, DRIVERS_BOOT_WINDOW), []);
        device_tree(root, &[])?;
        assert_eq!(wait_for_drivers(root, DRIVERS_BOOT_WINDOW), []);
        assert!(start.elapsed() < Duration::from_secs(1));
        assert_eq!(Model::detect(root).name, "");
        Ok(())
    }

    /// Everything there already: no wait, the complete model.
    #[test]
    fn drivers_already_there() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let root = root.path();
        device_tree_2022(root)?;
        sound_card(root, TAGTAGTAG_CARD)?;
        for device in ["/dev/ear0", "/dev/ear1", nfc::DEVICE] {
            write(root, device, "")?;
        }
        let start = Instant::now();
        assert_eq!(wait_for_drivers(root, DRIVERS_BOOT_WINDOW), []);
        assert!(start.elapsed() < Duration::from_secs(1));
        let model = Model::detect(root);
        assert_eq!(
            (model.name, model.sound_card.as_str(), model.sound_input),
            ("2022_NFC", TAGTAGTAG_CARD, true)
        );
        Ok(())
    }

    /// The sound card and the NFC reader come 2 s after nabd-rs (the
    /// rabbit of 1.17.0): waited for, and the model is complete.
    #[test]
    fn drivers_coming_later_are_waited_for() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().to_owned();
        device_tree_2022(&path)?;
        write(&path, "/dev/ear0", "")?;
        write(&path, "/dev/ear1", "")?;
        let later = std::thread::spawn(move || -> anyhow::Result<()> {
            std::thread::sleep(Duration::from_secs(2));
            sound_card(&path, TAGTAGTAG_CARD)?;
            write(&path, nfc::DEVICE, "")?;
            Ok(())
        });
        let start = Instant::now();
        assert_eq!(wait_for_drivers(root.path(), DRIVERS_BOOT_WINDOW), []);
        let waited = start.elapsed();
        later
            .join()
            .map_err(|_| anyhow::anyhow!("writer panicked"))??;
        assert!(waited >= Duration::from_secs(2), "{waited:?}");
        assert!(waited < Duration::from_secs(10), "{waited:?}");
        assert_eq!(Model::detect(root.path()).name, "2022_NFC");
        Ok(())
    }

    /// A sound card that never comes: given up at the bound, the rest of
    /// the hardware opened all the same.
    #[test]
    fn a_driver_that_never_comes_is_given_up() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let root = root.path();
        device_tree_2022(root)?;
        for device in ["/dev/ear0", "/dev/ear1", nfc::DEVICE] {
            write(root, device, "")?;
        }
        let timeout = Duration::from_millis(500);
        let start = Instant::now();
        assert_eq!(
            wait_for_drivers(root, timeout),
            [Made::Card(TAGTAGTAG_CARD)]
        );
        let waited = start.elapsed();
        assert!(waited >= timeout, "{waited:?}");
        assert!(waited < timeout * 4, "{waited:?}");
        assert_eq!(Model::detect(root).name, "");
        Ok(())
    }

    /// The cr14 overlay of the image on a 2019 card without a reader: its
    /// module is loaded without /dev/rfid0, which is no longer waited for.
    #[test]
    fn a_module_loaded_without_its_chip_is_not_waited_for() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let root = root.path();
        device_tree(root, &["linux,tagtagtag-ears", "stm,cr14"])?;
        write(
            root,
            "/proc/device-tree/soc/sound/simple-audio-card,name",
            "tagtagtag-sound\0",
        )?;
        sound_card(root, TAGTAGTAG_CARD)?;
        write(root, "/dev/ear0", "")?;
        write(root, "/dev/ear1", "")?;
        // Still initialising: waited for.
        let initstate = write(root, "/sys/module/cr14/initstate", "coming\n")?;
        let cr14 = Made::Devices {
            module: "cr14",
            devices: &[nfc::RFID_DEVICE],
        };
        assert_eq!(wait_for_drivers(root, Duration::ZERO), [cr14]);
        std::fs::write(initstate, "live\n")?;
        let start = Instant::now();
        assert_eq!(wait_for_drivers(root, DRIVERS_BOOT_WINDOW), []);
        assert!(start.elapsed() < Duration::from_secs(1));
        assert_eq!(Model::detect(root).name, "2019_TAG");
        write(root, nfc::RFID_DEVICE, "")?;
        assert_eq!(Model::detect(root).name, "2019_TAGTAG");
        Ok(())
    }

    /// A 2018 rabbit: its HiFiBerry card waited for, not the TagTagTag
    /// one; then the 2018 model.
    #[test]
    fn a_2018_rabbit() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let root = root.path();
        device_tree(root, &["linux,tagtagtag-ears", "hifiberry,hifiberry-dac"])?;
        write(root, "/dev/ear0", "")?;
        write(root, "/dev/ear1", "")?;
        assert_eq!(
            wait_for_drivers(root, Duration::ZERO),
            [Made::Card(HIFIBERRY_CARD)]
        );
        sound_card(root, HIFIBERRY_CARD)?;
        assert_eq!(wait_for_drivers(root, DRIVERS_BOOT_WINDOW), []);
        let model = Model::detect(root);
        assert_eq!(
            (model.name, model.sound_card.as_str(), model.sound_input),
            ("2018", HIFIBERRY_CARD, false)
        );
        Ok(())
    }

    /// The ears with /dev/ear0 only and their module live (one ear failed
    /// in the driver): nothing more to wait for.
    #[test]
    fn ears_with_one_device_and_their_module_live() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let root = root.path();
        device_tree(root, &["linux,tagtagtag-ears"])?;
        write(root, "/dev/ear0", "")?;
        let ears = Made::Devices {
            module: "tagtagtag_ears",
            devices: &["/dev/ear0", "/dev/ear1"],
        };
        assert_eq!(wait_for_drivers(root, Duration::ZERO), [ears]);
        write(root, "/sys/module/tagtagtag_ears/initstate", "live\n")?;
        let start = Instant::now();
        assert_eq!(wait_for_drivers(root, DRIVERS_BOOT_WINDOW), []);
        assert!(start.elapsed() < Duration::from_secs(1));
        Ok(())
    }

    /// A device tree that cannot be read (here a file): no overlay, no
    /// wait, not a real rabbit.
    #[test]
    fn an_unreadable_device_tree() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let root = root.path();
        write(root, DEVICE_TREE, "tagtagtag-ears stm,st25r391x")?;
        assert_eq!(rabbit_overlays(root), []);
        assert_eq!(wait_for_drivers(root, DRIVERS_BOOT_WINDOW), []);
        assert!(should_simulate(true, root));
        Ok(())
    }

    /// The TagTagTag card renamed (`alsaname=` of the overlay): never the
    /// expected card, given up at the end of the window.
    #[test]
    fn a_renamed_card_is_given_up_at_the_bound() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let root = root.path();
        device_tree_2022(root)?;
        for device in ["/dev/ear0", "/dev/ear1", nfc::DEVICE] {
            write(root, device, "")?;
        }
        sound_card(root, "lapin")?;
        // 0.5 s left in the window.
        write(root, UPTIME, "89.50 70.00\n")?;
        let start = Instant::now();
        assert_eq!(
            wait_for_drivers(root, DRIVERS_BOOT_WINDOW),
            [Made::Card(TAGTAGTAG_CARD)]
        );
        let waited = start.elapsed();
        assert!(waited >= Duration::from_millis(500), "{waited:?}");
        assert!(waited < Duration::from_secs(2), "{waited:?}");
        assert_eq!(Model::detect(root).name, "");
        Ok(())
    }

    /// nabd-rs restarted after the window (Restart=always, an upgrade, a
    /// restore): a driver still missing is not waited for.
    #[test]
    fn no_wait_when_restarted_after_the_window() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let root = root.path();
        device_tree_2022(root)?;
        write(root, UPTIME, "120.00 100.00\n")?;
        let start = Instant::now();
        assert_eq!(wait_for_drivers(root, DRIVERS_BOOT_WINDOW).len(), 3);
        assert!(start.elapsed() < Duration::from_millis(100));
        Ok(())
    }

    /// The uptime of /proc/uptime; zero without it or unreadable.
    #[test]
    fn uptime_read_from_proc() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let root = root.path();
        assert_eq!(uptime(root), Duration::ZERO);
        write(root, UPTIME, "31.52 20.10\n")?;
        assert!((uptime(root).as_secs_f64() - 31.52).abs() < 1e-6);
        write(root, UPTIME, "garbage\n")?;
        assert_eq!(uptime(root), Duration::ZERO);
        Ok(())
    }
}
