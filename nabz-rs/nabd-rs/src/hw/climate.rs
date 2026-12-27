//! The temperature and humidity sensor of the board (a Si7020 or a Si7021,
//! at 0x40 on the I2C bus): the room, as `gestalt` tells it
//! (`hardware.climate`, shape in [`nabclient::climate`]).
//!
//! Looked for at start (a chip soldered on the board does not appear
//! later): its electronic ID must answer, its checksums right, and name a
//! chip of the family (`SNB_3`: 0x0D, 0x14 or 0x15). Nothing answers at
//! 0x40 (the recent boards have no sensor), or another chip does (a HTU21D,
//! an INA219 of a board added): no thread, a line in the journal, and
//! `gestalt` says `climate: null`. Another bus error, or a wrong checksum,
//! is tried again ([`DETECT_TRIES`] in all, [`DETECT_AGAIN`] apart) before
//! that.
//!
//! Found, a thread of its own (the runtime of nabd-rs has one thread, busy
//! with the ears and the sound) measures once a minute: the humidity
//! without holding the bus (0xF5: the chip does not stretch the clock, which
//! the I2C controller of the BCM2835 handles badly, and the bus stays free
//! for the tag reader and the codec meanwhile), read 30 ms later (10 ms
//! more, once, while it is still busy), then the temperature it took for
//! that measure (0xE0, no new conversion). The checksum of the humidity is
//! checked; 0xE0 has none, its temperature must be one a board can have
//! ([`BOARD_TEMPERATURE`]); a humidity of exactly 0 is a frame of zeros (its
//! checksum, started from 0, is right). A wrong frame or a bus error loses
//! the measure, tried again the next minute; after [`FAILURES_TOLD`] in a
//! row, one error in the journal until a measure works.
//!
//! The heat of the rabbit itself is set aside ([`Steady`]): the thread
//! asks the sound at each measure whether it plays (a minute apart: a sound
//! shorter than that may go unseen, and warms the board too little to
//! matter), and the measure carries its steady temperature.
//!
//! The heater of the chip is never on: found on at start (left by someone
//! else: a reboot of the Pi does not power the chip off), it is switched
//! off. That is the only write.
//!
//! The simulated rabbit has a sensor that always reads 30 °C and 35 % on its
//! board, settled: the page and its tests have something to show.

use std::ops::RangeInclusive;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use i2cdev::core::I2CDevice;
use i2cdev::linux::LinuxI2CDevice;
use nabclient::climate::{Board, Climate, Correction, Reading, STALE_S, Steady, WARMUP_S};

use super::sound::Sound;
use super::{STACK, lock};

/// The address of the chip on the bus.
const ADDRESS: u16 = 0x40;
/// The two accesses of the electronic ID: its first 4 bytes (`SNA`), each
/// followed by the checksum of the bytes so far…
const ID_FIRST: [u8; 2] = [0xFA, 0x0F];
/// … then its last 4 (`SNB`), a checksum after each pair, of the bytes so
/// far again.
const ID_SECOND: [u8; 2] = [0xFC, 0xC9];
/// `SNB_3`, the first byte of the second access: the chip (datasheet).
const FAMILY: [(u8, &str); 3] = [(0x0D, "Si7013"), (0x14, "Si7020"), (0x15, "Si7021")];
const READ_USER_REGISTER: u8 = 0xE7;
const WRITE_USER_REGISTER: u8 = 0xE6;
/// In the user register: the heater on.
const HEATER: u8 = 0x04;
/// Measure the humidity, the bus not held.
const MEASURE_HUMIDITY: u8 = 0xF5;
/// The temperature taken during the last measure of the humidity.
const PREVIOUS_TEMPERATURE: u8 = 0xE0;
/// A measure of the humidity at 12 bits takes 12 ms, its temperature 11 ms
/// at 14 bits (datasheet, at most): read after 30 ms…
const CONVERSION: Duration = Duration::from_millis(30);
/// … and once more 10 ms later if the chip is still busy (it does not
/// answer its address meanwhile).
const BUSY_AGAIN: Duration = Duration::from_millis(10);
/// The temperatures of the board taken (°C): a room between 0 and 40 °C,
/// the board some 8 °C warmer, with a wide margin. Beyond, a frame gone
/// wrong (0xE0 has no checksum), such as 0xFFFC: 128.9 °C.
const BOARD_TEMPERATURE: RangeInclusive<f64> = -10.0..=70.0;
/// Looking for the chip: tries while unsure (a bus error other than no
/// answer, a wrong checksum)…
const DETECT_TRIES: u32 = 3;
/// … this far apart.
const DETECT_AGAIN: Duration = Duration::from_secs(1);
/// Nothing acknowledges the address (Linux errno: the driver of the BCM2835
/// says ENXIO, others EREMOTEIO): no chip there.
const ENXIO: i32 = 6;
const EREMOTEIO: i32 = 121;
/// A measure a minute.
const PERIOD: Duration = Duration::from_secs(60);
/// Failed measures in a row before an error in the journal.
const FAILURES_TOLD: u32 = 10;
/// The board of the simulated rabbit.
const SIMULATED: Board = Board::new(30.0, 35.0);

/// The bus, as the chip needs it: plain writes and reads at its address
/// (no SMBus register), and a pause. The tests give a chip of their own.
trait Bus {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<()>;
    fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<()>;
    fn pause(&mut self, length: Duration) {
        std::thread::sleep(length);
    }
}

/// The errno kept: [`detect`] tells no answer from the other errors.
impl Bus for LinuxI2CDevice {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        I2CDevice::write(self, bytes).map_err(std::io::Error::from)
    }

    fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<()> {
        I2CDevice::read(self, bytes).map_err(std::io::Error::from)
    }
}

/// The checksum of the chip: CRC-8, polynomial x⁸ + x⁵ + x⁴ + 1 (0x31),
/// starting from 0.
fn crc(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |crc, byte| {
        (0..8).fold(crc ^ byte, |crc, _| {
            if crc & 0x80 == 0 {
                crc << 1
            } else {
                (crc << 1) ^ 0x31
            }
        })
    })
}

/// What answers at the address.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Found {
    /// A chip of the family, by its name.
    Sensor(&'static str),
    /// Nothing acknowledges the address.
    Nothing,
    /// Another chip: its `SNB_3`.
    Other(u8),
    /// Its electronic ID cannot be read (another bus error, a wrong
    /// checksum): why.
    Unsure(String),
}

/// The chip at the address, from its electronic ID.
fn detect(bus: &mut impl Bus) -> Found {
    let mut first = [0; 8];
    let mut second = [0; 6];
    let read = bus
        .write(&ID_FIRST)
        .and_then(|()| bus.read(&mut first))
        .and_then(|()| bus.write(&ID_SECOND))
        .and_then(|()| bus.read(&mut second));
    if let Err(error) = read {
        return match error.raw_os_error() {
            Some(ENXIO | EREMOTEIO) => Found::Nothing,
            _ => Found::Unsure(error.to_string()),
        };
    }
    // SNA_3, CRC, SNA_2, CRC… each checksum of every SNA byte so far.
    let sna = [first[0], first[2], first[4], first[6]];
    let first_right = (0..4).all(|i| crc(&sna[..=i]) == first[2 * i + 1]);
    // SNB_3, SNB_2, CRC, SNB_1, SNB_0, CRC.
    let snb = [second[0], second[1], second[3], second[4]];
    let second_right = crc(&snb[..2]) == second[2] && crc(&snb) == second[5];
    if !(first_right && second_right) {
        return Found::Unsure("checksum of the electronic ID wrong".to_owned());
    }
    FAMILY
        .iter()
        .find(|(id, _)| *id == snb[0])
        .map_or(Found::Other(snb[0]), |&(_, name)| Found::Sensor(name))
}

/// [`detect`], tried again while unsure: [`DETECT_TRIES`] in all,
/// [`DETECT_AGAIN`] apart.
fn find(bus: &mut impl Bus) -> Found {
    let mut found = detect(bus);
    for _ in 1..DETECT_TRIES {
        if !matches!(found, Found::Unsure(_)) {
            break;
        }
        bus.pause(DETECT_AGAIN);
        found = detect(bus);
    }
    found
}

/// Switches the heater off if it is on.
fn clear_heater(bus: &mut impl Bus) -> Result<()> {
    let mut register = [0];
    bus.write(&[READ_USER_REGISTER])
        .and_then(|()| bus.read(&mut register))
        .context("reading the user register")?;
    if register[0] & HEATER != 0 {
        bus.write(&[WRITE_USER_REGISTER, register[0] & !HEATER])
            .context("switching the heater off")?;
        tracing::info!("temperature sensor: its heater was on, switched off");
    }
    Ok(())
}

/// One measure: the humidity, then the temperature it was taken at.
fn measure(bus: &mut impl Bus) -> Result<Board> {
    bus.write(&[MEASURE_HUMIDITY]).context("measuring")?;
    bus.pause(CONVERSION);
    let mut humidity = [0; 3];
    if bus.read(&mut humidity).is_err() {
        bus.pause(BUSY_AGAIN);
        bus.read(&mut humidity).context("reading the humidity")?;
    }
    if crc(&humidity[..2]) != humidity[2] {
        bail!("checksum of the humidity wrong");
    }
    if humidity == [0; 3] {
        bail!("a frame of zeros");
    }
    let mut temperature = [0; 2];
    bus.write(&[PREVIOUS_TEMPERATURE])
        .and_then(|()| bus.read(&mut temperature))
        .context("reading the temperature")?;
    // The two lowest bits are status bits (datasheet).
    let code = |bytes: [u8; 2]| f64::from(u16::from_be_bytes(bytes) & 0xFFFC) / 65536.0;
    let board = 175.72 * code(temperature) - 46.85;
    if !BOARD_TEMPERATURE.contains(&board) {
        bail!("temperature of the board out of range: {board:.1} °C");
    }
    // The humidity bounded: the chip may read a little below 0 or above 100.
    Ok(Board::new(
        board,
        (125.0 * code([humidity[0], humidity[1]]) - 6.0).clamp(0.0, 100.0),
    ))
}

/// What the thread and `gestalt` share.
#[derive(Debug)]
struct Shared {
    /// The last measure, and when.
    measured: Mutex<Option<(Instant, Board)>>,
    /// The correction of the Rabbit page (table `nabd_climate`).
    correction: Mutex<Correction>,
    /// The steady temperature of the board, measure after measure.
    steady: Mutex<Steady>,
    /// Always settled, a measure always new: the simulated rabbit.
    simulated: bool,
}

impl Shared {
    /// No measure yet, the default correction.
    fn new(simulated: bool) -> Shared {
        Shared {
            measured: Mutex::new(None),
            correction: Mutex::new(Correction::default()),
            steady: Mutex::new(Steady::default()),
            simulated,
        }
    }
}

/// The sensor; cheap to clone. `None` inside: no sensor.
#[derive(Debug, Clone, Default)]
pub struct ClimateSensor(Option<Arc<Shared>>);

impl ClimateSensor {
    /// No sensor (a board without the chip, the tests).
    pub fn none() -> ClimateSensor {
        ClimateSensor(None)
    }

    /// That of the simulated rabbit.
    pub fn simulated() -> ClimateSensor {
        ClimateSensor::with(true)
    }

    fn with(simulated: bool) -> ClimateSensor {
        ClimateSensor(Some(Arc::new(Shared::new(simulated))))
    }

    /// Looks for the chip at start and, if found, measures on a thread of
    /// its own for as long as nabd-rs runs, `sound` asked whether it plays.
    pub fn start(sound: Sound) -> ClimateSensor {
        let mut device = match LinuxI2CDevice::new(Path::new(super::I2C_BUS), ADDRESS) {
            Ok(device) => device,
            Err(error) => {
                tracing::info!(
                    %error,
                    "no temperature sensor: no I2C bus, or a kernel driver holds 0x40"
                );
                return ClimateSensor::none();
            }
        };
        let name = match find(&mut device) {
            Found::Sensor(name) => name,
            Found::Nothing => {
                tracing::info!("no temperature sensor on this board: the room is not measured");
                return ClimateSensor::none();
            }
            Found::Other(id) => {
                tracing::info!(
                    id = format!("{id:#04x}"),
                    "no temperature sensor: another chip answers at 0x40"
                );
                return ClimateSensor::none();
            }
            Found::Unsure(error) => {
                tracing::warn!(
                    error,
                    "temperature sensor: its electronic ID cannot be read, the room is not measured"
                );
                return ClimateSensor::none();
            }
        };
        tracing::info!(chip = name, "temperature sensor");
        if let Err(error) = clear_heater(&mut device) {
            tracing::warn!(error = format!("{error:#}"), "temperature sensor");
        }
        let shared = Arc::new(Shared::new(false));
        let measured = Arc::clone(&shared);
        let started = std::thread::Builder::new()
            .name("climate".to_owned())
            .stack_size(STACK)
            .spawn(move || measure_forever(&mut device, &measured, &sound));
        match started {
            Ok(_) => ClimateSensor(Some(shared)),
            Err(error) => {
                tracing::error!(%error, "temperature sensor thread");
                ClimateSensor::none()
            }
        }
    }

    /// The correction to apply from now on.
    pub fn set_correction(&self, correction: Correction) {
        if let Some(shared) = &self.0 {
            *lock(&shared.correction) = correction;
        }
    }

    /// What `gestalt` says now.
    pub fn climate(&self) -> Climate {
        let Some(shared) = &self.0 else {
            return Climate::NoSensor;
        };
        let correction = *lock(&shared.correction);
        if shared.simulated {
            return Climate::Reading(Reading::new(SIMULATED, correction, true, 0));
        }
        let measured = *lock(&shared.measured);
        report(
            measured,
            correction,
            Instant::now(),
            nabclient::system_uptime(),
        )
    }

    /// For `hardware.climate` of `gestalt`.
    pub fn to_json(&self) -> serde_json::Value {
        self.climate().to_json()
    }

    /// A sensor that measured `board` at `at` (the tests of `gestalt`).
    #[cfg(test)]
    pub fn measured(board: Board, at: Instant) -> ClimateSensor {
        let sensor = ClimateSensor::with(false);
        if let Some(shared) = &sensor.0 {
            *lock(&shared.measured) = Some((at, board));
        }
        sensor
    }
}

/// The reading of the last measure (`measured`), at `now`, the system up
/// for `uptime` (unknown: settled, rather than never kept).
fn report(
    measured: Option<(Instant, Board)>,
    correction: Correction,
    now: Instant,
    uptime: Option<Duration>,
) -> Climate {
    let Some((at, board)) = measured else {
        return Climate::NoReading;
    };
    let age_s = now.saturating_duration_since(at).as_secs();
    if age_s > STALE_S {
        return Climate::NoReading;
    }
    let settled = uptime.is_none_or(|uptime| uptime.as_secs() >= WARMUP_S);
    Climate::Reading(Reading::new(board, correction, settled, age_s))
}

/// The thread: a measure a minute, forever.
fn measure_forever(bus: &mut impl Bus, shared: &Shared, sound: &Sound) {
    let mut failures = 0;
    loop {
        let warming_up =
            nabclient::system_uptime().is_some_and(|uptime| uptime.as_secs() < WARMUP_S);
        failures = measure_once(bus, shared, failures, sound.is_playing(), warming_up);
        bus.pause(PERIOD);
    }
}

/// One measure, kept if it worked with its steady temperature (a sound
/// `playing` or not, the board `warming_up` or not: [`Steady::step`]); the
/// failures in a row after it, told in the journal once they reach
/// [`FAILURES_TOLD`].
fn measure_once(
    bus: &mut impl Bus,
    shared: &Shared,
    failures: u32,
    playing: bool,
    warming_up: bool,
) -> u32 {
    match measure(bus) {
        Ok(board) => {
            let now = Instant::now();
            let steady_temperature =
                lock(&shared.steady).step(board.temperature, now, playing, warming_up);
            *lock(&shared.measured) = Some((
                now,
                Board {
                    steady_temperature,
                    ..board
                },
            ));
            if failures >= FAILURES_TOLD {
                tracing::info!("temperature sensor measures again");
            }
            0
        }
        Err(error) => {
            let failures = failures.saturating_add(1);
            let error = format!("{error:#}");
            if failures == FAILURES_TOLD {
                tracing::error!(
                    error,
                    failures,
                    "temperature sensor: no measure, tried again every minute"
                );
            } else {
                tracing::debug!(error, "temperature sensor: measure lost");
            }
            failures
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// A chip on a bus: what it answers to each read, in turn (no
    /// acknowledgement for a busy chip, or none there), after `failing`
    /// reads that fail otherwise (EIO); what was written and the pauses,
    /// kept.
    #[derive(Default)]
    struct Chip {
        answers: VecDeque<Option<Vec<u8>>>,
        failing: u32,
        written: Vec<Vec<u8>>,
        paused: Vec<Duration>,
    }

    impl Chip {
        fn answering(answers: &[Option<&[u8]>]) -> Chip {
            Chip {
                answers: answers.iter().map(|a| a.map(<[u8]>::to_vec)).collect(),
                ..Chip::default()
            }
        }
    }

    impl Bus for Chip {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<()> {
            self.written.push(bytes.to_vec());
            Ok(())
        }

        fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<()> {
            if self.failing > 0 {
                self.failing -= 1;
                // EIO.
                return Err(std::io::Error::from_raw_os_error(5));
            }
            match self.answers.pop_front().flatten() {
                Some(answer) if answer.len() == bytes.len() => {
                    bytes.copy_from_slice(&answer);
                    Ok(())
                }
                _ => Err(std::io::Error::from_raw_os_error(ENXIO)),
            }
        }

        fn pause(&mut self, length: Duration) {
            self.paused.push(length);
        }
    }

    /// The electronic ID of the rabbit of the measures (a Si7020).
    const SNA: [u8; 8] = [0xa5, 0x09, 0x1e, 0xd4, 0x18, 0x3a, 0x6d, 0xe9];
    const SNB: [u8; 6] = [0x14, 0xff, 0x41, 0xff, 0xff, 0x50];
    /// A measure of that rabbit: 34.45 % (its checksum), 30.54 °C.
    const HUMIDITY: [u8; 3] = [0x52, 0xda, 0xe1];
    const TEMPERATURE: [u8; 2] = [0x70, 0xc0];

    #[test]
    fn checksums_of_the_datasheet() {
        // Datasheet example: 0xDC → 0x79; and the rabbit's.
        assert_eq!(crc(&[0xDC]), 0x79);
        assert_eq!(crc(&HUMIDITY[..2]), HUMIDITY[2]);
    }

    #[test]
    fn detect_accepts_si70xx() {
        let mut chip = Chip::answering(&[Some(&SNA), Some(&SNB)]);
        assert_eq!(detect(&mut chip), Found::Sensor("Si7020"));
        assert_eq!(chip.written, [ID_FIRST.to_vec(), ID_SECOND.to_vec()]);
        // A Si7021: its own SNB_3, its checksums worked out.
        let snb3 = 0x15;
        let si7021 = [
            snb3,
            0xff,
            crc(&[snb3, 0xff]),
            0xff,
            0xff,
            crc(&[snb3, 0xff, 0xff, 0xff]),
        ];
        let mut chip = Chip::answering(&[Some(&SNA), Some(&si7021)]);
        assert_eq!(detect(&mut chip), Found::Sensor("Si7021"));
    }

    #[test]
    fn detect_rejects_unknown_id() {
        // Nothing at the address.
        assert_eq!(detect(&mut Chip::default()), Found::Nothing);
        // Another chip of the family's size, its ID unknown (a HTU21D).
        let other = [
            0x32,
            0xff,
            crc(&[0x32, 0xff]),
            0xff,
            0xff,
            crc(&[0x32, 0xff, 0xff, 0xff]),
        ];
        assert_eq!(
            detect(&mut Chip::answering(&[Some(&SNA), Some(&other)])),
            Found::Other(0x32)
        );
        // A wrong checksum: no ID, unsure.
        let unsure = |found: Found| matches!(found, Found::Unsure(_));
        let mut wrong = SNB;
        wrong[5] ^= 1;
        assert!(unsure(detect(&mut Chip::answering(&[
            Some(&SNA),
            Some(&wrong)
        ]))));
        let mut wrong = SNA;
        wrong[3] ^= 1;
        assert!(unsure(detect(&mut Chip::answering(&[
            Some(&wrong),
            Some(&SNB)
        ]))));
        // The first access only.
        assert_eq!(detect(&mut Chip::answering(&[Some(&SNA)])), Found::Nothing);
    }

    /// Another bus error than no answer: tried again, a second apart, three
    /// times in all; no answer is not tried again.
    #[test]
    fn detect_tries_again_after_a_bus_error() {
        let mut chip = Chip {
            failing: 1,
            ..Chip::answering(&[Some(&SNA), Some(&SNB)])
        };
        assert_eq!(find(&mut chip), Found::Sensor("Si7020"));
        assert_eq!(chip.paused, [DETECT_AGAIN]);
        let mut chip = Chip {
            failing: 3,
            ..Chip::answering(&[Some(&SNA), Some(&SNB)])
        };
        assert!(matches!(find(&mut chip), Found::Unsure(_)));
        assert_eq!(chip.paused, [DETECT_AGAIN; 2]);
        let mut chip = Chip::default();
        assert_eq!(find(&mut chip), Found::Nothing);
        assert_eq!(chip.paused, []);
    }

    #[test]
    fn a_measure() -> Result<()> {
        let mut chip = Chip::answering(&[Some(&HUMIDITY), Some(&TEMPERATURE)]);
        let board = measure(&mut chip)?;
        assert!((board.humidity - 34.45).abs() < 0.01, "{board:?}");
        assert!((board.temperature - 30.54).abs() < 0.01, "{board:?}");
        assert_eq!(
            chip.written,
            [vec![MEASURE_HUMIDITY], vec![PREVIOUS_TEMPERATURE]]
        );
        assert_eq!(chip.paused, [CONVERSION]);
        Ok(())
    }

    /// A frame of zeros (its checksum is right), a temperature no board
    /// has (0xE0 has no checksum): no measure, nothing kept.
    #[test]
    fn void_or_absurd_frame_dropped() {
        let shared = Shared::new(false);
        for (humidity, temperature) in [([0; 3], [0; 2]), (HUMIDITY, [0xFF, 0xFC])] {
            let mut chip = Chip::answering(&[Some(&humidity), Some(&temperature)]);
            assert!(measure(&mut chip).is_err(), "{humidity:?} {temperature:?}");
            let mut chip = Chip::answering(&[Some(&humidity), Some(&temperature)]);
            assert_eq!(measure_once(&mut chip, &shared, 0, false, false), 1);
            assert_eq!(*lock(&shared.measured), None);
        }
        // 0.01 °C on the board (0x4444): taken.
        let mut chip = Chip::answering(&[Some(&HUMIDITY), Some(&[0x44, 0x44])]);
        assert!(measure(&mut chip).is_ok());
    }

    #[test]
    fn busy_retried_once() -> Result<()> {
        let mut chip = Chip::answering(&[None, Some(&HUMIDITY), Some(&TEMPERATURE)]);
        measure(&mut chip)?;
        assert_eq!(chip.paused, [CONVERSION, BUSY_AGAIN]);
        // Still busy the second time: the measure is lost, nothing more read.
        let mut chip = Chip::answering(&[None, None, Some(&HUMIDITY)]);
        assert!(measure(&mut chip).is_err());
        assert_eq!(chip.answers.len(), 1);
        Ok(())
    }

    #[test]
    fn crc_mismatch_dropped() {
        let mut wrong = HUMIDITY;
        wrong[2] ^= 0x01;
        let mut chip = Chip::answering(&[Some(&wrong), Some(&TEMPERATURE)]);
        assert!(measure(&mut chip).is_err());
        // Not tried again: the temperature is not even asked.
        assert_eq!(chip.written, [vec![MEASURE_HUMIDITY]]);
        let shared = Shared::new(false);
        let mut chip = Chip::answering(&[Some(&wrong)]);
        assert_eq!(measure_once(&mut chip, &shared, 0, false, false), 1);
        assert_eq!(*lock(&shared.measured), None);
    }

    #[test]
    fn failures_counted_until_a_measure() {
        let shared = Shared::new(false);
        let mut failures = 0;
        for _ in 0..12 {
            failures = measure_once(&mut Chip::default(), &shared, failures, false, false);
        }
        assert_eq!(failures, 12);
        let mut chip = Chip::answering(&[Some(&HUMIDITY), Some(&TEMPERATURE)]);
        assert_eq!(measure_once(&mut chip, &shared, failures, false, false), 0);
        assert!(lock(&shared.measured).is_some());
    }

    /// The measures of a sensor while a sound plays: the steady temperature
    /// stays that of the measure before (the steadiness itself is tested in
    /// nabclient).
    #[test]
    fn steady_while_playing() {
        let shared = Shared::new(false);
        let mut chip = Chip::answering(&[Some(&HUMIDITY), Some(&TEMPERATURE)]);
        assert_eq!(measure_once(&mut chip, &shared, 0, false, false), 0);
        let first = lock(&shared.measured).map(|(_, board)| board.temperature);
        // Warmer by 1.7 °C (a unit of the chip is 0.0027 °C).
        let warmer = (u16::from_be_bytes(TEMPERATURE) + 636).to_be_bytes();
        let mut chip = Chip::answering(&[Some(&HUMIDITY), Some(&warmer)]);
        assert_eq!(measure_once(&mut chip, &shared, 0, true, false), 0);
        let during = *lock(&shared.measured);
        let during = during.map(|(_, board)| board);
        assert!(
            during.is_some_and(|board| board.temperature > board.steady_temperature + 1.0),
            "{during:?}"
        );
        assert_eq!(during.map(|board| board.steady_temperature), first);
    }

    #[test]
    fn heater_cleared_at_start() -> Result<()> {
        // On (0x3E = 0x3A, the value at power on, with bit 2): written off.
        let mut chip = Chip::answering(&[Some(&[0x3E])]);
        clear_heater(&mut chip)?;
        assert_eq!(
            chip.written,
            [vec![READ_USER_REGISTER], vec![WRITE_USER_REGISTER, 0x3A]]
        );
        // Off: nothing written.
        let mut chip = Chip::answering(&[Some(&[0x3A])]);
        clear_heater(&mut chip)?;
        assert_eq!(chip.written, [vec![READ_USER_REGISTER]]);
        // Unreadable: an error, nothing written.
        let mut chip = Chip::default();
        assert!(clear_heater(&mut chip).is_err());
        assert_eq!(chip.written, [vec![READ_USER_REGISTER]]);
        Ok(())
    }

    const BOARD: Board = Board::new(30.4, 35.0);

    #[test]
    fn stale_reading_is_null() {
        let now = Instant::now();
        let ago = |seconds| now.checked_sub(Duration::from_secs(seconds));
        let up = Some(Duration::from_secs(WARMUP_S));
        let correction = Correction::default();
        assert_eq!(report(None, correction, now, up), Climate::NoReading);
        let Some(fresh) = ago(STALE_S) else { return };
        let climate = report(Some((fresh, BOARD)), correction, now, up);
        assert_eq!(climate.reading().map(|r| r.age_s), Some(STALE_S));
        let Some(stale) = ago(STALE_S + 1) else {
            return;
        };
        assert_eq!(
            report(Some((stale, BOARD)), correction, now, up),
            Climate::NoReading
        );
    }

    #[test]
    fn warmup_not_settled() {
        let now = Instant::now();
        let at = |uptime: Option<u64>| {
            report(
                Some((now, BOARD)),
                Correction::default(),
                now,
                uptime.map(Duration::from_secs),
            )
            .reading()
            .map(|reading| reading.settled)
        };
        assert_eq!(at(Some(WARMUP_S - 1)), Some(false));
        assert_eq!(at(Some(WARMUP_S)), Some(true));
        assert_eq!(at(None), Some(true));
    }

    #[test]
    fn climate_absent_gestalt_null() {
        let sensor = ClimateSensor::none();
        assert_eq!(sensor.to_json(), serde_json::Value::Null);
        // Nothing to correct.
        sensor.set_correction(Correction::default());
        assert_eq!(sensor.climate(), Climate::NoSensor);
    }

    #[test]
    fn the_correction_applies() {
        let sensor = ClimateSensor::simulated();
        let reading = sensor.climate();
        assert_eq!(reading.reading().map(|r| r.board), Some(SIMULATED));
        assert_eq!(
            reading.reading().map(|r| r.correction),
            Some(Correction::default())
        );
        let corrected = Correction {
            temperature_offset: -9.0,
            humidity_offset: -5.0,
        };
        sensor.set_correction(corrected);
        let reading = sensor.climate();
        assert_eq!(reading.reading().map(|r| r.room.temperature), Some(21.0));
        assert_eq!(reading.reading().map(|r| r.settled), Some(true));
        // A measure just found: never sent before it.
        let measured = ClimateSensor::measured(BOARD, Instant::now());
        assert!(measured.climate().reading().is_some());
        assert_eq!(ClimateSensor::with(false).climate(), Climate::NoReading);
    }
}
