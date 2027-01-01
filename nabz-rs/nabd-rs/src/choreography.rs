//! Choreographies: LEDs and ears in rhythm (pynab: nabd/choreography.py).
//!
//! A binary choreography (MTL of the original Nabaztag) is a list of
//! (delay, opcode, arguments…). "urn:x-chor:streaming[:N]" plays random
//! streaming choreographies with a palette while a sound plays.

use std::time::Duration;

use base64::Engine;
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::hw::{Hardware, ears, leds};

pub const STREAMING_URN: &str = "urn:x-chor:streaming";
const DATA_MTL: &str = "data:application/x-nabaztag-mtl-choreography";
const STREAMING_CHOREOGRAPHIES: &str = "nabd/streaming/*.chor";
const MIDI_LIST: [&str; 24] = [
    "choreographies/1noteA4.mp3",
    "choreographies/1noteB5.mp3",
    "choreographies/1noteBb4.mp3",
    "choreographies/1noteC5.mp3",
    "choreographies/1noteE4.mp3",
    "choreographies/1noteF4.mp3",
    "choreographies/1noteF5.mp3",
    "choreographies/1noteG5.mp3",
    "choreographies/2notesC6C4.mp3",
    "choreographies/2notesC6F5.mp3",
    "choreographies/2notesD4A5.mp3",
    "choreographies/2notesD4G4.mp3",
    "choreographies/2notesD5G4.mp3",
    "choreographies/2notesE5A5.mp3",
    "choreographies/2notesE5C6.mp3",
    "choreographies/2notesE5E4.mp3",
    "choreographies/3notesA4G5G5.mp3",
    "choreographies/3notesB5A5F5.mp3",
    "choreographies/3notesB5D5C6.mp3",
    "choreographies/3notesD4E4G4.mp3",
    "choreographies/3notesE5A5C6.mp3",
    "choreographies/3notesE5C6D5.mp3",
    "choreographies/3notesE5D5A5.mp3",
    "choreographies/3notesF5C6G5.mp3",
];
/// Steps in a row without waiting, at most (a jump to itself would spin).
const MAX_STEPS_WITHOUT_WAIT: u32 = 1000;
type Palette = [leds::Rgb; 8];
const PALETTES: [Palette; 7] = [
    [
        (255, 12, 0),
        (0, 255, 31),
        (255, 242, 0),
        (0, 3, 255),
        (255, 242, 0),
        (0, 255, 31),
        (255, 12, 0),
        (0, 0, 0),
    ],
    [
        (95, 0, 255),
        (127, 0, 255),
        (146, 0, 255),
        (191, 0, 255),
        (223, 0, 255),
        (255, 0, 223),
        (255, 0, 146),
        (0, 0, 0),
    ],
    [
        (255, 255, 255),
        (255, 255, 255),
        (255, 255, 255),
        (255, 255, 255),
        (255, 255, 255),
        (255, 255, 255),
        (255, 255, 255),
        (0, 0, 0),
    ],
    [
        (254, 128, 2),
        (243, 68, 2),
        (216, 6, 7),
        (200, 4, 13),
        (170, 0, 24),
        (218, 5, 96),
        (207, 6, 138),
        (0, 0, 0),
    ],
    [
        (20, 155, 18),
        (255, 0, 0),
        (252, 243, 5),
        (20, 155, 18),
        (252, 243, 5),
        (255, 0, 0),
        (20, 155, 18),
        (0, 0, 0),
    ],
    [
        (252, 238, 71),
        (206, 59, 69),
        (85, 68, 212),
        (78, 167, 82),
        (243, 75, 153),
        (151, 71, 196),
        (255, 255, 255),
        (0, 0, 0),
    ],
    [
        (204, 255, 102),
        (204, 255, 0),
        (153, 255, 0),
        (51, 204, 0),
        (0, 153, 51),
        (0, 136, 0),
        (0, 102, 51),
        (0, 0, 0),
    ],
];

/// LED numbers of the choreographies (0 is the bottom one).
fn led(index: u8) -> Option<usize> {
    match index {
        0 => Some(leds::BOTTOM),
        1 => Some(leds::RIGHT),
        2 => Some(leds::CENTER),
        3 => Some(leds::LEFT),
        4 => Some(leds::NOSE),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opcodes {
    Mtl,
    Streaming,
}

/// The state of a playing choreography.
struct Player {
    hw: Hardware,
    timescale: u64,
    palette: Palette,
    streaming_colours: [usize; 3],
    taichi_random: u8,
    taichi_directions: [u8; 2],
}

impl Player {
    fn new(hw: Hardware) -> Player {
        Player {
            hw,
            timescale: 0,
            palette: [(0, 0, 0); 8],
            streaming_colours: [0; 3],
            // Same draw as pynab: random(0-255) * 30 >> 8.
            taichi_random: u8::try_from((u32::from(fastrand::u8(..)) * 30) >> 8).unwrap_or(0),
            taichi_directions: [0, 0],
        }
    }

    async fn play(&mut self, reference: &str) {
        if let Some(palette) = reference.strip_prefix(STREAMING_URN) {
            self.play_streaming(palette).await;
            return;
        }
        let chor = if let Some(data) = reference.strip_prefix(DATA_MTL) {
            let encoded = data
                .split_once("base64,")
                .map_or("", |(_, encoded)| encoded);
            base64::engine::general_purpose::STANDARD
                .decode(encoded)
                .ok()
        } else {
            self.read("choreographies", reference).await
        };
        match chor {
            Some(chor) => self.play_binary(&chor, Opcodes::Mtl, 0).await,
            None => tracing::warn!(reference, "choreography not found"),
        }
    }

    /// Finds and reads a resource off the runtime thread (directory
    /// listings and file reads block).
    async fn read(&self, kind: &'static str, reference: &str) -> Option<Vec<u8>> {
        let hw = self.hw.clone();
        let reference = reference.to_owned();
        tokio::task::spawn_blocking(move || {
            let path = hw.find(kind, &reference)?;
            read_bounded(&path)
        })
        .await
        .ok()
        .flatten()
    }

    async fn play_streaming(&mut self, palette: &str) {
        // ":N": palette N & 7; nothing (or 7, out of the list in pynab too):
        // a random one at each round.
        let fixed = palette
            .get(1..)
            .and_then(|n| n.parse::<usize>().ok())
            .and_then(|n| PALETTES.get(n & 7).copied());
        let mut ear_chance: Option<u32> = None;
        loop {
            match ear_chance {
                None => {
                    ear_chance = Some(0);
                    let (left, right) = if fastrand::bool() { (0, 10) } else { (10, 0) };
                    self.hw.ears.go(ears::LEFT, left, ears::FORWARD).await;
                    self.hw.ears.go(ears::RIGHT, right, ears::FORWARD).await;
                }
                Some(chance) => {
                    if fastrand::u32(0..=chance) == 0 {
                        let positions = [0, 5, 10, 14];
                        self.hw
                            .ears
                            .go(ears::LEFT, positions[fastrand::usize(..4)], ears::FORWARD)
                            .await;
                        self.hw
                            .ears
                            .go(ears::RIGHT, positions[fastrand::usize(..4)], ears::FORWARD)
                            .await;
                        ear_chance = Some((chance + 1) % 4);
                    }
                }
            }
            let Some(chor) = self.read("choreographies", STREAMING_CHOREOGRAPHIES).await else {
                tracing::warn!("no streaming choreography");
                return;
            };
            let tempo = 160 + u64::from(fastrand::u8(..91));
            let loops = 3 + fastrand::usize(..18);
            self.palette = fixed.unwrap_or_else(|| PALETTES[fastrand::usize(..PALETTES.len())]);
            self.streaming_colours = [
                fastrand::usize(..8),
                fastrand::usize(..8),
                fastrand::usize(..8),
            ];
            for _ in 0..loops {
                self.play_binary(&chor, Opcodes::Streaming, tempo).await;
            }
        }
    }

    /// Plays a binary choreography; returns at its end, an unknown opcode,
    /// or a loop that never waits.
    async fn play_binary(&mut self, chor: &[u8], opcodes: Opcodes, timescale: u64) {
        let mut index = if chor.starts_with(&[1, 1, 1, 1]) {
            4
        } else {
            0
        };
        self.timescale = timescale;
        let mut next = Instant::now();
        let mut without_wait = 0;
        while let Some(&wait) = chor.get(index) {
            let delay = Duration::from_millis(u64::from(wait) * self.timescale);
            if delay.is_zero() {
                without_wait += 1;
                if without_wait > MAX_STEPS_WITHOUT_WAIT {
                    tracing::warn!("choreography looping without waiting: stopped");
                    return;
                }
            } else {
                without_wait = 0;
            }
            next += delay;
            tokio::time::sleep_until(next).await;
            index += 2;
            let Some(&opcode) = chor.get(index - 1) else {
                return;
            };
            match self.execute(opcodes, opcode, index, chor).await {
                Some(next_index) => index = next_index,
                None => {
                    if opcode != 255 {
                        tracing::debug!(opcode, "unknown choreography opcode");
                    }
                    return;
                }
            }
        }
    }

    /// Runs an opcode whose arguments start at `index`; returns the index of
    /// the next step, None to stop (unknown opcode or truncated data).
    async fn execute(
        &mut self,
        opcodes: Opcodes,
        opcode: u8,
        index: usize,
        chor: &[u8],
    ) -> Option<usize> {
        let arg = |offset: usize| chor.get(index + offset).copied();
        match (opcodes, opcode) {
            (_, 0) => Some(index),
            (Opcodes::Mtl, 1) => {
                self.timescale = 10 * u64::from(arg(0)?);
                Some(index + 1)
            }
            (Opcodes::Streaming, 1) => Some(index + 1),
            (_, 7) => {
                self.hw.leds.set(led(arg(0)?)?, (arg(1)?, arg(2)?, arg(3)?));
                Some(index + 6)
            }
            (Opcodes::Mtl, 8) => {
                self.hw
                    .ears
                    .go(usize::from(arg(0)? & 1), arg(1)?, arg(2)?)
                    .await;
                Some(index + 3)
            }
            (Opcodes::Mtl, 9) => {
                self.hw.leds.set_all((arg(0)?, arg(1)?, arg(2)?));
                Some(index + 3)
            }
            (_, 10) => {
                self.hw.leds.set(led(arg(0)?)?, (0, 0, 0));
                Some(index + 1)
            }
            (Opcodes::Mtl, 14) => {
                self.hw
                    .leds
                    .set(led(arg(0)?)?, self.palette[usize::from(arg(1)? & 7)]);
                Some(index + 2)
            }
            (Opcodes::Streaming, 14) => {
                let colour = self.streaming_colours[usize::from(arg(1)? & 3).min(2)];
                self.hw.leds.set(led(arg(0)?)?, self.palette[colour]);
                Some(index + 2)
            }
            (Opcodes::Mtl, 16) => {
                if let Some(midi) = self.hw.sound_location(
                    MIDI_LIST[fastrand::usize(..MIDI_LIST.len())],
                    &crate::resources::Provenance::Nabz,
                ) {
                    self.hw.sound.start(&midi);
                }
                Some(index)
            }
            (Opcodes::Mtl, 17) => {
                let motor = usize::from(arg(0)? & 1);
                self.hw
                    .ears
                    .move_by(motor, arg(1)?, self.taichi_directions[motor])
                    .await;
                Some(index + 2)
            }
            (Opcodes::Mtl, 18) => {
                if self.taichi_random == arg(0)? {
                    return Some(index + 3);
                }
                // Signed 16-bit relative jump.
                let relative = i16::from_be_bytes([arg(1)?, arg(2)?]);
                usize::try_from(i64::try_from(index).ok()? + i64::from(relative) + 3).ok()
            }
            (Opcodes::Mtl, 19) => {
                self.hw.ears.wait().await;
                self.hw.sound.wait(None).await;
                Some(index)
            }
            (Opcodes::Mtl, 20) => {
                self.taichi_directions[usize::from(arg(0)? & 1)] = arg(1)?;
                Some(index + 2)
            }
            _ => None,
        }
    }
}

/// Largest choreography file read: those of pynab are below 14 KiB, those
/// of the page Choreographies below 26 KiB.
const MAX_FILE_BYTES: u64 = 64 * 1024;

/// A choreography file, if it is not larger than `MAX_FILE_BYTES`.
fn read_bounded(path: &std::path::Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > MAX_FILE_BYTES {
        tracing::warn!(path = %path.display(), "choreography too large: not played");
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// Plays one choreography at a time, in the background.
pub struct Choreographer {
    hw: Hardware,
    running: Option<(String, JoinHandle<()>)>,
}

impl Choreographer {
    pub fn new(hw: Hardware) -> Choreographer {
        Choreographer { hw, running: None }
    }

    /// Starts a choreography (nothing if it is already playing).
    pub async fn start(&mut self, reference: &str) {
        if self
            .running
            .as_ref()
            .is_some_and(|(playing, _)| playing == reference)
        {
            return;
        }
        self.stop().await;
        let hw = self.hw.clone();
        let owned = reference.to_owned();
        let task = tokio::spawn(async move { Player::new(hw).play(&owned).await });
        self.running = Some((reference.to_owned(), task));
    }

    pub async fn stop(&mut self) {
        if let Some((_, task)) = self.running.take() {
            task.abort();
            let _ = task.await;
        }
    }

    /// Waits for the end of the choreography, or `cancel` (then stops it).
    ///
    /// A finished `JoinHandle` must not be awaited again (tokio panics: "JoinHandle polled
    /// after completion"): the task is taken out of `running`, and only an interrupted one
    /// goes through `abort` and a last await.
    pub async fn wait(&mut self, cancel: Option<&CancellationToken>) {
        let Some((_, mut task)) = self.running.take() else {
            return;
        };
        let finished = match cancel {
            Some(cancel) => tokio::select! {
                _ = &mut task => true,
                () = cancel.cancelled() => false,
            },
            None => {
                let _ = (&mut task).await;
                true
            }
        };
        if !finished {
            task.abort();
            let _ = task.await;
        }
    }
}

impl Drop for Choreographer {
    fn drop(&mut self) {
        if let Some((_, task)) = self.running.take() {
            task.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn saut_sur_lui_meme_s_arrete() {
        let base = tempfile::tempdir().unwrap_or_else(|_| std::process::abort());
        let mut player = Player::new(Hardware::for_tests(base.path()));
        player.taichi_random = 0;
        // No wait, opcode 18 (random 1 != 0): jump back to the start.
        let chor = [0, 18, 1, 0xFF, 0xFB];
        let played = tokio::time::timeout(
            Duration::from_secs(5),
            player.play_binary(&chor, Opcodes::Mtl, 0),
        )
        .await;
        assert!(played.is_ok());
    }

    /// The end of a choreography awaited by `wait` (a `command` packet of the protocol, the
    /// nose of nabz-wifi): nabd-rs panicked on the second await of the finished task.
    #[tokio::test]
    async fn wait_after_the_end_of_a_choreography() {
        let base = tempfile::tempdir().unwrap_or_else(|_| std::process::abort());
        let hw = Hardware::for_tests(base.path());
        // A missing choreography ends at once.
        for cancel in [None, Some(CancellationToken::new())] {
            let mut choreographer = Choreographer::new(hw.clone());
            choreographer.start("nabd/absente.chor").await;
            tokio::time::sleep(Duration::from_millis(50)).await;
            let waited =
                tokio::time::timeout(Duration::from_secs(5), choreographer.wait(cancel.as_ref()))
                    .await;
            assert!(waited.is_ok());
            assert!(choreographer.running.is_none());
        }
    }

    /// Cancelled: the choreography still playing is stopped.
    #[tokio::test]
    async fn wait_cancelled() {
        let base = tempfile::tempdir().unwrap_or_else(|_| std::process::abort());
        let mut choreographer = Choreographer::new(Hardware::for_tests(base.path()));
        // No wait, opcode 18 (random 1 != 0 for most draws): a loop, until stopped.
        choreographer
            .start("data:application/x-nabaztag-mtl-choreography;base64,ABIB//s=")
            .await;
        let cancel = CancellationToken::new();
        cancel.cancel();
        let waited =
            tokio::time::timeout(Duration::from_secs(5), choreographer.wait(Some(&cancel))).await;
        assert!(waited.is_ok());
        assert!(choreographer.running.is_none());
    }

    #[test]
    fn leds_of_choreographies() {
        assert_eq!(led(0), Some(leds::BOTTOM));
        assert_eq!(led(4), Some(leds::NOSE));
        assert_eq!(led(5), None);
    }

    #[test]
    fn data_url_of_the_8_ball() {
        let data = "data:application/x-nabaztag-mtl-choreography;base64,AAcA/wD/AAAABwEAAAAAAAAHAgAAAAAAAAcDAAAAAAA=";
        let encoded = data.split_once("base64,").map_or("", |(_, e)| e);
        let chor = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .unwrap_or_default();
        // First step: no wait, set_led_color(0 = bottom, 255, 0, 255).
        assert_eq!(&chor[..6], &[0, 7, 0, 255, 0, 255]);
    }

    /// A LED strip that records the colours it is given.
    struct Recorder(std::sync::Arc<std::sync::Mutex<Vec<(usize, leds::Rgb)>>>);

    impl leds::Driver for Recorder {
        fn set(&mut self, led: usize, colour: leds::Rgb) {
            if let Ok(mut colours) = self.0.lock() {
                colours.push((led, colour));
            }
        }
        fn show(&mut self) {}
    }

    /// The command of the example service clignote (exemples/clignote: its
    /// literal `BLINK_URI`, which its tests compare to what it sends), played
    /// by nabd's player: the three LEDs of the body yellow then off, six
    /// times, in 3 s; neither the nose, nor the bottom LED, nor the ears.
    #[tokio::test(start_paused = true)]
    async fn clignote_blinks() -> anyhow::Result<()> {
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../exemples/clignote/src/main.rs");
        let source = std::fs::read_to_string(source)?;
        let uri = source
            .split_once("const BLINK_URI: &str = \"")
            .and_then(|(_, rest)| rest.split_once('"'))
            .map(|(uri, _)| uri)
            .ok_or_else(|| anyhow::anyhow!("no BLINK_URI in clignote"))?;
        assert!(uri.starts_with(DATA_MTL), "{uri}");
        let base = tempfile::tempdir()?;
        let mut hw = Hardware::for_tests(base.path());
        let colours = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        hw.leds = leds::Leds::start(Recorder(std::sync::Arc::clone(&colours)));
        let start = Instant::now();
        Player::new(hw.clone()).play(uri).await;
        assert_eq!(start.elapsed(), Duration::from_secs(3));
        // Every colour given to the strip before the end.
        hw.leds.close();
        let yellow = (0xff, 0xcc, 0x00);
        let flash = [yellow, (0, 0, 0)]
            .map(|colour| [leds::RIGHT, leds::CENTER, leds::LEFT].map(|led| (led, colour)));
        let expected: Vec<(usize, leds::Rgb)> =
            std::iter::repeat_n(flash, 6).flatten().flatten().collect();
        let played = colours
            .lock()
            .map_err(|_| anyhow::anyhow!("recorder poisoned"))?
            .clone();
        assert_eq!(played, expected);
        Ok(())
    }

    #[test]
    fn files_too_large_are_not_read() -> std::io::Result<()> {
        let folder = tempfile::tempdir()?;
        let small = folder.path().join("petite.chor");
        std::fs::write(&small, [0, 1, 10, 1, 0])?;
        assert_eq!(read_bounded(&small), Some(vec![0, 1, 10, 1, 0]));
        let large = folder.path().join("grosse.chor");
        std::fs::write(&large, vec![0; 64 * 1024 + 1])?;
        assert_eq!(read_bounded(&large), None);
        assert_eq!(read_bounded(&folder.path().join("absente.chor")), None);
        Ok(())
    }
}
