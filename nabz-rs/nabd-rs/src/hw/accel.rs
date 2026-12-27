//! The accelerometer of the TagTagTag board (a LIS3DH on the I2C bus, at
//! 0x19, or 0x18 on some boards): the rabbit as an input device, which one
//! tilts or taps.
//!
//! A thread of its own (the runtime of nabd-rs has one thread, often busy
//! with the motors and the sound) runs the chip at 100 Hz, ±2 g, high
//! resolution (1 mg per step), with its FIFO: every 100 ms it reads the
//! samples gathered since, so that no tap is missed, and gives them to the
//! [`Detector`], which turns them into [`Gesture`]s sent to the daemon.
//!
//! Measured on a rabbit: standing, gravity is on y, negative (the board
//! stands upright, within 1°); the noise is 3 to 9 mg (standard deviation),
//! and stays under 160 mg while the ears turn and a sound plays. A tilt of
//! 20° is 340 mg: the thresholds below have a wide margin.
//!
//! How readily the gestures are recognised, the [`Tuning`] of the Rabbit
//! page (a sensitivity for the tilts, one for the taps, left and right
//! swapped), changes the thresholds below while the thread runs.
//!
//! A board without the chip, a Pi without I2C: no thread, and `gestalt`
//! says `accelerometer: null`; on the simulated rabbit, whose gestures the
//! `sim` packet makes, `{"gravity": null}`. A bus error while running stops
//! the reading, which starts again a minute later.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use i2cdev::core::I2CDevice;
use i2cdev::linux::LinuxI2CDevice;
use nabclient::gestures::{Sensitivity, Tuning};
use tokio::sync::mpsc::UnboundedSender;

use super::{STACK, lock};

/// The addresses of the chip on the bus: SDO high (the rabbit of the measures), then low.
const ADDRESSES: [u16; 2] = [0x19, 0x18];
const WHO_AM_I: u8 = 0x0F;
/// What WHO_AM_I answers on a LIS3DH.
const LIS3DH: u8 = 0x33;
const CTRL_REG1: u8 = 0x20;
const CTRL_REG4: u8 = 0x23;
const CTRL_REG5: u8 = 0x24;
const OUT_X_L: u8 = 0x28;
const FIFO_CTRL_REG: u8 = 0x2E;
const FIFO_SRC_REG: u8 = 0x2F;
/// In FIFO_SRC_REG: the count of unread samples…
const FIFO_COUNT: u8 = 0x1F;
/// …and the FIFO overran (full, some samples lost).
const FIFO_OVERRUN: u8 = 0x40;
/// The high bit of a register address: read several bytes in a row.
const AUTO_INCREMENT: u8 = 0x80;
/// 100 Hz, the three axes on.
const RUN_100_HZ: u8 = 0x57;
/// Block data update (both bytes of an axis from the same sample), ±2 g,
/// high resolution.
const BDU_2G_HR: u8 = 0x88;
const FIFO_ENABLE: u8 = 0x40;
/// FIFO in stream mode: the oldest samples go when it is full.
const FIFO_STREAM: u8 = 0x80;
/// One sample every 10 ms (100 Hz).
const SAMPLE_MS: u64 = 10;
/// The FIFO holds 32 samples (320 ms): read three times as often.
const READ_EVERY: Duration = Duration::from_millis(100);
/// After the chip starts, its filter needs a few samples (measured: the
/// first ones read −506, −892, −953 mg for −1014): they are dropped.
const SETTLE: Duration = Duration::from_secs(1);
/// A bus error stops the reading for this long.
const RETRY: Duration = Duration::from_secs(60);

/// What the rabbit was made to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gesture {
    TiltLeft,
    TiltRight,
    TiltForward,
    TiltBack,
    Tap,
    DoubleTap,
    /// Turned upside down, then put back up: kept inside nabd-rs (see
    /// [`crate::nabd::Nabd::gesture_event`]), never sent to the services.
    UpsideDown,
}

impl Gesture {
    /// The gestures sent to the services, in the order of PROTOCOL.md.
    pub const SENT: [Gesture; 6] = [
        Gesture::TiltLeft,
        Gesture::TiltRight,
        Gesture::TiltForward,
        Gesture::TiltBack,
        Gesture::Tap,
        Gesture::DoubleTap,
    ];

    /// Its name, that of `gesture_event` for those of [`Gesture::SENT`].
    pub fn name(self) -> &'static str {
        match self {
            Gesture::TiltLeft => "tilt_left",
            Gesture::TiltRight => "tilt_right",
            Gesture::TiltForward => "tilt_forward",
            Gesture::TiltBack => "tilt_back",
            Gesture::Tap => "tap",
            Gesture::DoubleTap => "double_tap",
            Gesture::UpsideDown => "upside_down",
        }
    }

    /// A gesture sent to the services, by its name (the `sim` packet).
    pub fn parse(name: &str) -> Option<Gesture> {
        Gesture::SENT
            .into_iter()
            .find(|gesture| gesture.name() == name)
    }
}

// ---- The detector: samples in, gestures out, no hardware.

/// Samples averaged for the tilts (200 ms).
const AVERAGE: usize = 20;
/// Standing, as the chip sits on the board: y down. Lying and upside down
/// are measured from it.
const NOMINAL_UP: [f32; 3] = [0.0, -1.0, 0.0];
/// The rest position is learned once the rabbit stays still this long
/// (ms): the tilts are measured from it, so that a rabbit put down askew
/// still tilts and taps.
const LEARN_MS: u64 = 2000;
/// Still: the average near 1 g (mg)…
const STILL_NORM_MIN: f32 = 900.0;
const STILL_NORM_MAX: f32 = 1100.0;
/// …moving less than this meanwhile (degrees; a slow tilt is no rest)…
const STILL_DRIFT: f32 = 3.0;
/// …and less than this from the nominal vertical (degrees): further, the
/// rabbit lies, or is being tilted.
const REST_MAX: f32 = 25.0;
/// Beyond it the rabbit is lying (on its side, its back: 101° measured), not
/// tilted: nothing until it stands again.
const LYING: f32 = 60.0;
/// Upside down beyond this angle (165° measured, lying is 101°).
const UPSIDE_DOWN: f32 = 134.0;
/// How long upside down to count (ms).
const UPSIDE_DOWN_MIN_MS: u64 = 700;
const UPSIDE_DOWN_MAX_MS: u64 = 15_000;
/// Back up after upside down below this angle.
const UP_AGAIN: f32 = 30.0;
/// The average must be near 1 g for a pose to count (carried, shaken:
/// not a pose).
const NORM_MIN: f32 = 750.0;
const NORM_MAX: f32 = 1250.0;
/// Nothing after a gesture for this long (ms); longer after upside down.
const PAUSE_MS: u64 = 1000;
const UPSIDE_DOWN_PAUSE_MS: u64 = 3000;
/// The rabbit stood still (jumps under this, root mean square over 200 ms)
/// before a first tap.
const TAP_QUIET: f32 = 60.0;
/// And stood up for this long (ms): setting the rabbit down, or grabbing it,
/// jolts it too.
const TAP_STANDING_MS: u64 = 1000;
/// After the jump, five jumps in a row under this (mg) end the tap…
const TAP_CALM: f32 = 120.0;
const TAP_CALM_COUNT: u32 = 5;
/// …within this (ms); longer is a shake, not a tap.
const TAP_SETTLE_MS: u64 = 150;
/// A second tap starting within this (ms) of the first makes a double tap.
const DOUBLE_TAP_MS: u64 = 600;
/// A press on the head shakes the board like a tap: no tap this close to
/// a button event (ms).
const BUTTON_MS: u64 = 800;
/// The taps are told this long after the first one (ms), once a second one
/// could have started and a press that came with the first one is known.
const DECIDE_MS: u64 = if DOUBLE_TAP_MS > BUTTON_MS {
    DOUBLE_TAP_MS
} else {
    BUTTON_MS
};

/// The thresholds of a tilt.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Tilt {
    /// It starts above this angle from the rest position (degrees)…
    start: f32,
    /// …ends, back up, below this one (hysteresis)…
    end: f32,
    /// …and counts if it lasted this long (ms): neither a jolt nor a rabbit
    /// put down askew.
    min_ms: u64,
    max_ms: u64,
}

impl Tilt {
    /// Normal, as measured: someone says "it leans" at about 30°, and the
    /// tilts recorded went to 29° to 42°. Low: 25°, still under the gentle
    /// tilts (31° to 34°), held 0.6 s, for a rabbit often bumped. High: 15°
    /// (260 mg across, when the noise of the motors and of a sound, averaged
    /// over 200 ms, stays under 60 mg), held 0.3 s; started sooner and
    /// ended later, the same tilt lasts longer: up to 7 s (a tilt held 5 s
    /// lasts 5.9 s at normal, 6.1 s at high).
    fn of(level: Sensitivity) -> Tilt {
        let (start, end, min_ms, max_ms) = match level {
            Sensitivity::Low => (25.0, 12.0, 600, 6000),
            Sensitivity::Normal => (20.0, 10.0, 400, 6000),
            Sensitivity::High => (15.0, 8.0, 300, 7000),
        };
        Tilt {
            start,
            end,
            min_ms,
            max_ms,
        }
    }
}

/// A tap: a jump from one sample to the next above this (mg). Measured: taps
/// jump 400 to 1100 mg; the motors and a sound, at most 261 (99 % under
/// 129). Normal: 350. Low: 500, a firmer tap. High: 300, never down to the
/// motors and the sound.
fn tap_jump(level: Sensitivity) -> f32 {
    match level {
        Sensitivity::Low => 500.0,
        Sensitivity::Normal => 350.0,
        Sensitivity::High => 300.0,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pose {
    Standing,
    Tilted,
    Lying,
    UpsideDown,
}

/// Turns samples (mg, 100 Hz) into gestures. Pure: the time is given, in
/// ms on any monotonic clock.
pub struct Detector {
    /// The thresholds of [`Detector::tune`].
    tilt: Tilt,
    tap_jump: f32,
    swap_sides: bool,
    /// The rest position, as learned (a unit vector; [`NOMINAL_UP`] until
    /// then).
    resting_gravity: [f32; 3],
    /// Still since (ms), and where the gravity pointed then (a unit vector):
    /// the rest position is learned when it lasts.
    still: Option<(u64, [f32; 3])>,
    window: VecDeque<[i32; 3]>,
    previous: Option<[i32; 3]>,
    /// The last jumps from one sample to the next (mg).
    jumps: VecDeque<f32>,
    pose: Pose,
    /// When the pose started (ms).
    since: u64,
    /// The most tilted average of the current tilt, and its angle.
    peak: [f32; 3],
    peak_angle: f32,
    /// No gesture before this (ms).
    quiet_until: u64,
    /// Standing still since (ms).
    standing_since: u64,
    /// A tap being measured: its start, and the calm jumps since.
    tap: Option<(u64, u32)>,
    /// Taps over, waiting for a second one: the start of the first one, and
    /// how many.
    taps: Option<(u64, u32)>,
    /// The last button event (ms).
    last_button: Option<u64>,
}

impl Default for Detector {
    /// With the setting of origin.
    fn default() -> Self {
        let tuning = Tuning::default();
        Detector {
            tilt: Tilt::of(tuning.tilt),
            tap_jump: tap_jump(tuning.tap),
            swap_sides: tuning.swap_sides,
            resting_gravity: NOMINAL_UP,
            still: None,
            window: VecDeque::with_capacity(AVERAGE + 1),
            previous: None,
            jumps: VecDeque::with_capacity(AVERAGE + 3),
            pose: Pose::Standing,
            since: 0,
            peak: [0.0; 3],
            peak_angle: 0.0,
            quiet_until: 0,
            standing_since: 0,
            tap: None,
            taps: None,
            last_button: None,
        }
    }
}

fn norm(v: [f32; 3]) -> f32 {
    dot(v, v).sqrt()
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The angle between `v` and the unit vector `unit` (degrees).
fn angle(v: [f32; 3], unit: [f32; 3]) -> f32 {
    (dot(v, unit) / norm(v).max(1.0))
        .clamp(-1.0, 1.0)
        .acos()
        .to_degrees()
}

impl Detector {
    /// Recognises the gestures as `tuning` says, from the next sample on.
    pub fn tune(&mut self, tuning: Tuning) {
        self.tilt = Tilt::of(tuning.tilt);
        self.tap_jump = tap_jump(tuning.tap);
        self.swap_sides = tuning.swap_sides;
    }

    /// A button event at `t` (ms): no tap around it.
    ///
    /// Only the last one is kept. A press at `b` hides the taps that start
    /// after `b - BUTTON_MS`; there is no need for an upper bound, as the
    /// taps are told [`DECIDE_MS`] after they start: the presses known by
    /// then are at most that late (one read later in the thread, 100 ms,
    /// which errs on the side of no tap). The times only grow: if any of the
    /// presses hides a tap, so does the last one.
    pub fn button(&mut self, t: u64) {
        self.last_button = Some(t);
    }

    /// The average of the last 200 ms (mg), once there are samples.
    pub fn gravity(&self) -> Option<[i32; 3]> {
        // Rounded to the mg, a step of the chip.
        (!self.window.is_empty()).then(|| self.average().map(|c| c.round() as i32))
    }

    /// The average of the window (mg); zero while it is empty.
    fn average(&self) -> [f32; 3] {
        let mut sum = [0.0; 3];
        for sample in &self.window {
            for (s, c) in sum.iter_mut().zip(sample) {
                *s += *c as f32;
            }
        }
        let count = self.window.len().max(1) as f32;
        sum.map(|s| s / count)
    }

    /// One sample at `t` (ms); the gestures it ends go to `out`.
    pub fn feed(&mut self, t: u64, sample: [i32; 3], out: &mut Vec<Gesture>) {
        if self.window.len() == AVERAGE {
            self.window.pop_front();
        }
        self.window.push_back(sample);
        let average = self.average();
        let length = norm(average);
        let jump = self.jump(sample);
        self.learn_rest(t, average, length);
        let tilt = angle(average, self.resting_gravity);
        let nominal = angle(average, NOMINAL_UP);
        self.detect_taps(t, jump, out);
        self.track_pose(t, average, length, tilt, nominal, out);
    }

    /// The jump from the previous sample to this one (mg), kept.
    fn jump(&mut self, sample: [i32; 3]) -> f32 {
        let jump = self.previous.map_or(0.0, |previous| {
            norm([0, 1, 2].map(|i| (sample[i] - previous[i]) as f32))
        });
        self.previous = Some(sample);
        if self.jumps.len() == AVERAGE + 2 {
            self.jumps.pop_front();
        }
        self.jumps.push_back(jump);
        jump
    }

    /// The root mean square of the kept jumps, but the last `skip` ones.
    fn jumps_rms(&self, skip: usize) -> Option<f32> {
        let (sum, count) = self
            .jumps
            .iter()
            .rev()
            .skip(skip)
            .fold((0.0, 0u32), |(sum, count), jump| {
                (sum + jump * jump, count + 1)
            });
        (count > 0).then(|| (sum / count as f32).sqrt())
    }

    /// Whether the rabbit stood still in the 200 ms before the last two
    /// samples (the start of a tap).
    fn quiet_before(&self) -> bool {
        self.jumps_rms(2).is_some_and(|rms| rms < TAP_QUIET)
    }

    /// Learns the rest position: the average, once the rabbit has stayed
    /// still for [`LEARN_MS`], near 1 g and close to the nominal vertical.
    fn learn_rest(&mut self, t: u64, average: [f32; 3], length: f32) {
        let still = self.jumps_rms(0).is_some_and(|rms| rms < TAP_QUIET)
            && (STILL_NORM_MIN..STILL_NORM_MAX).contains(&length)
            && angle(average, NOMINAL_UP) < REST_MAX;
        let unit = average.map(|c| c / length.max(1.0));
        match self.still {
            Some((since, then)) if still && angle(average, then) < STILL_DRIFT => {
                if t.saturating_sub(since) >= LEARN_MS {
                    self.resting_gravity = unit;
                    self.still = Some((t, unit));
                    // Put down askew, or laid down then set up elsewhere:
                    // at rest now, without a gesture.
                    if matches!(self.pose, Pose::Tilted | Pose::Lying) {
                        self.pose = Pose::Standing;
                    }
                }
            }
            _ => self.still = still.then_some((t, unit)),
        }
    }

    fn detect_taps(&mut self, t: u64, jump: f32, out: &mut Vec<Gesture>) {
        if let Some((start, calm)) = self.tap {
            let calm = if jump < TAP_CALM { calm + 1 } else { 0 };
            if calm >= TAP_CALM_COUNT {
                self.tap = None;
                self.taps = Some(match self.taps {
                    Some((first, count)) => (first, count + 1),
                    None => (start, 1),
                });
            } else if t.saturating_sub(start) > TAP_SETTLE_MS {
                // Shaken for too long: not a tap.
                self.tap = None;
            } else {
                self.tap = Some((start, calm));
            }
        } else if jump > self.tap_jump
            && self.pose == Pose::Standing
            && t.saturating_sub(self.standing_since) >= TAP_STANDING_MS
        {
            // A second tap soon after the first, or a first one on a still
            // rabbit; a later one, before the first is told, is none.
            let starts = match self.taps {
                Some((first, _)) => t.saturating_sub(first) < DOUBLE_TAP_MS,
                None => self.quiet_before(),
            };
            if starts {
                self.tap = Some((t, 0));
            }
        }
        // Not while a second tap is being measured: it would be lost.
        if self.tap.is_none()
            && let Some((first, count)) = self.taps
            && t.saturating_sub(first) >= DECIDE_MS
        {
            self.taps = None;
            let pressed = self
                .last_button
                .is_some_and(|button| button.saturating_add(BUTTON_MS) > first);
            if !pressed && first >= self.quiet_until {
                out.push(if count >= 2 {
                    Gesture::DoubleTap
                } else {
                    Gesture::Tap
                });
                self.quiet_until = t.saturating_add(PAUSE_MS);
            }
        }
    }

    /// The pose, from the angles of the average to the rest position
    /// (`tilt`) and to the nominal vertical (`nominal`).
    fn track_pose(
        &mut self,
        t: u64,
        average: [f32; 3],
        length: f32,
        tilt: f32,
        nominal: f32,
        out: &mut Vec<Gesture>,
    ) {
        let steady = (NORM_MIN..NORM_MAX).contains(&length);
        if self.pose != Pose::Standing || tilt >= self.tilt.end {
            self.standing_since = t;
            // Taps followed by a move were the hand that took the rabbit.
            self.taps = None;
        }
        if self.pose == Pose::Standing && tilt > self.tilt.start && steady && t >= self.quiet_until
        {
            self.pose = Pose::Tilted;
            self.since = t;
            self.peak = average;
            self.peak_angle = tilt;
            self.tap = None;
        } else if self.pose == Pose::Tilted {
            if tilt > self.peak_angle && steady {
                self.peak = average;
                self.peak_angle = tilt;
            }
            if nominal > LYING {
                self.pose = Pose::Lying;
            } else if tilt < self.tilt.end {
                self.pose = Pose::Standing;
                let held = t.saturating_sub(self.since);
                if (self.tilt.min_ms..=self.tilt.max_ms).contains(&held)
                    && let Some(gesture) = self.direction()
                {
                    out.push(gesture);
                    self.quiet_until = t.saturating_add(PAUSE_MS);
                }
            }
        }
        if self.pose == Pose::Lying {
            if nominal > UPSIDE_DOWN && steady {
                self.pose = Pose::UpsideDown;
                self.since = t;
            } else if tilt < self.tilt.end {
                self.pose = Pose::Standing;
                self.quiet_until = t.saturating_add(PAUSE_MS);
            }
        } else if self.pose == Pose::UpsideDown {
            let held = t.saturating_sub(self.since);
            if nominal < UPSIDE_DOWN && held < UPSIDE_DOWN_MIN_MS {
                self.pose = Pose::Lying;
            } else if nominal < UP_AGAIN {
                self.pose = Pose::Standing;
                self.quiet_until = t.saturating_add(PAUSE_MS);
                if held <= UPSIDE_DOWN_MAX_MS {
                    out.push(Gesture::UpsideDown);
                    self.quiet_until = t.saturating_add(UPSIDE_DOWN_PAUSE_MS);
                }
            }
        }
    }

    /// Where the peak of the tilt leant, seen from the rest position: the
    /// horizontal axis that dominates (x: left negative, unless the sides
    /// are swapped; z: forward negative, as measured), or none.
    fn direction(&self) -> Option<Gesture> {
        let up = self.resting_gravity;
        let along = dot(self.peak, up);
        let horizontal = [0, 1, 2].map(|i| self.peak[i] - along * up[i]);
        let (x, z) = (horizontal[0], horizontal[2]);
        if x.abs() >= 1.5 * z.abs() {
            Some(if (x < 0.0) != self.swap_sides {
                Gesture::TiltLeft
            } else {
                Gesture::TiltRight
            })
        } else if z.abs() >= 1.5 * x.abs() {
            Some(if z < 0.0 {
                Gesture::TiltForward
            } else {
                Gesture::TiltBack
            })
        } else {
            None
        }
    }
}

// ---- The chip.

struct Lis3dh {
    device: LinuxI2CDevice,
    address: u16,
}

impl Lis3dh {
    /// The chip on the bus, if it answers at one of its addresses (another
    /// chip there, or none: None).
    fn find(bus: &Path) -> Option<Lis3dh> {
        ADDRESSES.into_iter().find_map(|address| {
            let mut device = LinuxI2CDevice::new(bus, address).ok()?;
            let id = device.smbus_read_byte_data(WHO_AM_I).ok()?;
            (id == LIS3DH).then_some(Lis3dh { device, address })
        })
    }

    fn set(&mut self, register: u8, value: u8) -> Result<()> {
        self.device
            .smbus_write_byte_data(register, value)
            .with_context(|| format!("LIS3DH register {register:#04x}"))
    }

    fn start(&mut self) -> Result<()> {
        self.set(CTRL_REG4, BDU_2G_HR)?;
        self.set(CTRL_REG1, RUN_100_HZ)?;
        self.set(CTRL_REG5, FIFO_ENABLE)?;
        self.set(FIFO_CTRL_REG, FIFO_STREAM)
    }

    /// Back to its power-on values: asleep.
    fn stop(&mut self) {
        for (register, value) in [
            (FIFO_CTRL_REG, 0),
            (CTRL_REG5, 0),
            (CTRL_REG4, 0),
            (CTRL_REG1, 0),
        ] {
            if let Err(error) = self.set(register, value) {
                tracing::debug!(
                    error = format!("{error:#}"),
                    "accelerometer not put to sleep"
                );
            }
        }
    }

    /// The samples in the FIFO, oldest first (mg).
    fn samples(&mut self, out: &mut Vec<[i32; 3]>) -> Result<()> {
        let source = self
            .device
            .smbus_read_byte_data(FIFO_SRC_REG)
            .context("LIS3DH FIFO")?;
        // Overrun: 32 samples, the count reads 31.
        let overrun = source & FIFO_OVERRUN != 0;
        if overrun {
            tracing::debug!("accelerometer FIFO overrun: samples lost");
        }
        let count = usize::from(source & FIFO_COUNT) + usize::from(overrun);
        out.clear();
        for _ in 0..count {
            let raw = self
                .device
                .smbus_read_i2c_block_data(OUT_X_L | AUTO_INCREMENT, 6)
                .context("LIS3DH sample")?;
            let &[xl, xh, yl, yh, zl, zh] = &raw[..] else {
                bail!("LIS3DH sample of {} bytes", raw.len());
            };
            // Left-justified 12 bits in high resolution: 1 mg per step at ±2 g.
            let axis = |low, high| i32::from(i16::from_le_bytes([low, high]) >> 4);
            out.push([axis(xl, xh), axis(yl, yh), axis(zl, zh)]);
        }
        Ok(())
    }
}

impl Drop for Lis3dh {
    fn drop(&mut self) {
        self.stop();
    }
}

// ---- The watch, shared with the daemon.

/// What the thread of the chip and the daemon share.
pub struct Shared {
    /// The clock of the detector and of the button events.
    start: Instant,
    /// The last button event (ms since `start`).
    button: Mutex<Option<u64>>,
    /// Gravity of the last 200 ms; None: not read now.
    gravity: Mutex<Option<[i32; 3]>>,
    /// How the gestures are recognised: given to the detector at each read.
    tuning: Mutex<Tuning>,
}

impl Shared {
    /// Now, in ms since `start`.
    fn now(&self) -> u64 {
        u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

/// The accelerometer; cheap to clone.
#[derive(Clone)]
pub enum Accel {
    /// None: a board without the chip, a Pi without I2C, the tests.
    None,
    /// That of the simulated rabbit: its gestures made by hand (the `sim`
    /// packet, [`Accel::make`]).
    Simulated(UnboundedSender<Gesture>),
    /// The chip, watched by its thread.
    Real(Arc<Shared>),
}

impl Accel {
    /// Looks for the chip and, if found, watches it on a thread that sends
    /// the gestures.
    pub fn start(gestures: UnboundedSender<Gesture>) -> Accel {
        let Some(chip) = Lis3dh::find(Path::new(super::I2C_BUS)) else {
            tracing::info!("no accelerometer: no gestures");
            return Accel::None;
        };
        tracing::info!(address = format!("{:#04x}", chip.address), "accelerometer");
        let shared = Arc::new(Shared {
            start: Instant::now(),
            button: Mutex::new(None),
            gravity: Mutex::new(None),
            tuning: Mutex::new(Tuning::default()),
        });
        let watched = Arc::clone(&shared);
        let started = std::thread::Builder::new()
            .name("accel".to_owned())
            .stack_size(STACK)
            .spawn(move || watch(chip, &watched, &gestures));
        match started {
            Ok(_) => Accel::Real(shared),
            Err(error) => {
                tracing::error!(%error, "accelerometer thread");
                Accel::None
            }
        }
    }

    /// A gesture made by hand on the simulated rabbit (nothing elsewhere).
    pub fn make(&self, gesture: Gesture) {
        if let Accel::Simulated(hand) = self {
            // The receiver goes only with the daemon.
            let _ = hand.send(gesture);
        }
    }

    /// A button event: no tap around it.
    pub fn button(&self) {
        if let Accel::Real(shared) = self {
            *lock(&shared.button) = Some(shared.now());
        }
    }

    /// Recognises the gestures as `tuning` says, from the next read on
    /// (nothing elsewhere: the gestures of the simulated rabbit are made by
    /// hand, as named).
    pub fn tune(&self, tuning: Tuning) {
        if let Accel::Real(shared) = self {
            *lock(&shared.tuning) = tuning;
        }
    }

    /// For `gestalt`: null without an accelerometer, else its gravity (mg),
    /// null while it cannot be read, and always on the simulated rabbit.
    pub fn to_json(&self) -> serde_json::Value {
        match self {
            Accel::None => serde_json::Value::Null,
            Accel::Simulated(_) => serde_json::json!({ "gravity": null }),
            Accel::Real(shared) => serde_json::json!({ "gravity": *lock(&shared.gravity) }),
        }
    }
}

/// The thread: reads, detects, sends, until the daemon goes (its receiver
/// closed); a bus error pauses it a minute (told once as a warning, then
/// at debug level: a dead bus would fill the log).
fn watch(mut chip: Lis3dh, shared: &Shared, gestures: &UnboundedSender<Gesture>) {
    let mut warned = false;
    loop {
        match follow(&mut chip, shared, gestures) {
            Ok(()) => return,
            Err(error) => {
                *lock(&shared.gravity) = None;
                let error = format!("{error:#}");
                if warned {
                    tracing::debug!(error, "accelerometer stopped, again in a minute");
                } else {
                    tracing::warn!(error, "accelerometer stopped, again in a minute");
                    warned = true;
                }
                chip.stop();
                std::thread::sleep(RETRY);
            }
        }
    }
}

/// Ok when the daemon no longer listens.
fn follow(chip: &mut Lis3dh, shared: &Shared, gestures: &UnboundedSender<Gesture>) -> Result<()> {
    chip.start()?;
    std::thread::sleep(SETTLE);
    let mut samples = Vec::with_capacity(32);
    chip.samples(&mut samples)?;
    let mut detector = Detector::default();
    let mut found = Vec::new();
    let mut last: Option<u64> = None;
    loop {
        std::thread::sleep(READ_EVERY);
        chip.samples(&mut samples)?;
        let now = shared.now();
        // Before the samples, which may end before it (see Detector::button).
        if let Some(pressed) = *lock(&shared.button) {
            detector.button(pressed);
        }
        detector.tune(*lock(&shared.tuning));
        let count = samples.len() as u64;
        for (i, sample) in samples.iter().enumerate() {
            // The newest sample is about now, the others 10 ms apart; never
            // before the previous one (a late read).
            let t = now.saturating_sub((count - 1 - i as u64) * SAMPLE_MS);
            let t = last.map_or(t, |last| t.max(last + SAMPLE_MS));
            last = Some(t);
            detector.feed(t, *sample, &mut found);
        }
        *lock(&shared.gravity) = detector.gravity();
        for gesture in found.drain(..) {
            if gestures.send(gesture).is_err() {
                return Ok(());
            }
        }
        if gestures.is_closed() {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The gestures of a recording of tests/accel (ms x y z), with button
    /// events at the given times (ms).
    fn gestures(recording: &str, buttons: &[u64]) -> Vec<Gesture> {
        gestures_tuned(recording, buttons, Tuning::default())
    }

    /// [`gestures`], recognised as `tuning` says.
    fn gestures_tuned(recording: &str, buttons: &[u64], tuning: Tuning) -> Vec<Gesture> {
        let mut detector = Detector::default();
        detector.tune(tuning);
        let mut out = Vec::new();
        let mut buttons = buttons.iter().peekable();
        for line in recording.lines().filter(|l| !l.starts_with('#')) {
            let v: Vec<i64> = line
                .split_whitespace()
                .filter_map(|n| n.parse().ok())
                .collect();
            let &[t, x, y, z] = &v[..] else { continue };
            let t = t as u64;
            while let Some(&&b) = buttons.peek() {
                if b > t {
                    break;
                }
                detector.button(b);
                buttons.next();
            }
            detector.feed(t, [x as i32, y as i32, z as i32], &mut out);
        }
        out
    }

    macro_rules! recording {
        ($name:literal) => {
            include_str!(concat!("../../tests/accel/", $name, ".txt"))
        };
    }

    use Gesture::*;

    #[test]
    fn standing_still_is_nothing() {
        assert_eq!(gestures(recording!("debout"), &[]), []);
    }

    /// While the ears turn and a sound plays: no gesture at all.
    #[test]
    fn motors_and_sound_are_nothing() {
        assert_eq!(gestures(recording!("bruit"), &[]), []);
    }

    #[test]
    fn each_tilt_its_direction() {
        assert_eq!(gestures(recording!("gauche"), &[]), [TiltLeft]);
        assert_eq!(gestures(recording!("droite"), &[]), [TiltRight]);
        assert_eq!(gestures(recording!("avant"), &[]), [TiltForward]);
        assert_eq!(gestures(recording!("arriere"), &[]), [TiltBack]);
    }

    /// Leant slowly to where one says "it leans" (about 30°).
    #[test]
    fn a_gentle_tilt_counts() {
        assert_eq!(gestures(recording!("doucement"), &[]), [TiltLeft]);
    }

    /// Nods of about 1.5 s are tilts, one each.
    #[test]
    fn nods_are_tilts() {
        assert_eq!(
            gestures(recording!("hochements"), &[]),
            [TiltForward, TiltForward, TiltBack, TiltBack]
        );
    }

    /// Lying on its side or its back (to carry it, to unplug it), or put
    /// down leaning far: never a gesture, never upside down.
    #[test]
    fn lying_is_nothing() {
        assert_eq!(gestures(recording!("couche"), &[]), []);
        assert_eq!(gestures(recording!("ventre"), &[]), []);
    }

    /// Upside down, then back up (then shaken): once.
    #[test]
    fn upside_down_and_back_once() {
        assert_eq!(gestures(recording!("envers"), &[]), [UpsideDown]);
    }

    /// The taps of the recording, as measured (single or double).
    #[test]
    fn taps() {
        assert_eq!(
            gestures(recording!("tapes"), &[]),
            [Tap, DoubleTap, DoubleTap, Tap, Tap, DoubleTap]
        );
    }

    /// A press on the head jolts like a tap: nothing near a button event.
    #[test]
    fn the_button_is_no_tap() {
        assert_eq!(
            gestures(recording!("bouton"), &[]),
            [DoubleTap],
            "without the events"
        );
        assert_eq!(gestures(recording!("bouton"), &[1500, 4450]), []);
    }

    // ---- Synthetic edge cases.

    fn feed_all(samples: impl IntoIterator<Item = (u64, [i32; 3])>) -> Vec<Gesture> {
        feed_tuned(samples, Tuning::default())
    }

    fn feed_tuned(
        samples: impl IntoIterator<Item = (u64, [i32; 3])>,
        tuning: Tuning,
    ) -> Vec<Gesture> {
        let mut detector = Detector::default();
        detector.tune(tuning);
        let mut out = Vec::new();
        for (t, sample) in samples {
            detector.feed(t, sample, &mut out);
        }
        out
    }

    const STANDING: [i32; 3] = [0, -1000, 0];
    /// 30° to the left.
    const LEFT: [i32; 3] = [-500, -866, 0];

    fn hold(from: u64, to: u64, sample: [i32; 3]) -> impl Iterator<Item = (u64, [i32; 3])> {
        (from..to).step_by(10).map(move |t| (t, sample))
    }

    /// One sample 500 mg off at `t0`, then standing still.
    fn spike(t0: u64, to: u64) -> impl Iterator<Item = (u64, [i32; 3])> {
        hold(t0, t0 + 10, [0, -1500, 0]).chain(hold(t0 + 10, to, STANDING))
    }

    #[test]
    fn too_short_or_too_long_a_tilt_is_nothing() {
        let short = hold(0, 1000, STANDING)
            .chain(hold(1000, 1250, LEFT))
            .chain(hold(1250, 3000, STANDING));
        assert_eq!(feed_all(short), []);
        let long = hold(0, 1000, STANDING)
            .chain(hold(1000, 9000, LEFT))
            .chain(hold(9000, 11_000, STANDING));
        assert_eq!(feed_all(long), []);
        let just_long_enough = hold(0, 1000, STANDING)
            .chain(hold(1000, 2500, LEFT))
            .chain(hold(2500, 4000, STANDING));
        assert_eq!(feed_all(just_long_enough), [TiltLeft]);
    }

    /// A rabbit put down askew (15°) stays there: nothing, neither then nor
    /// when it is set straight.
    #[test]
    fn askew_is_nothing() {
        let askew = [-259, -966, 0];
        let samples = hold(0, 1000, STANDING)
            .chain(hold(1000, 20_000, askew))
            .chain(hold(20_000, 22_000, STANDING));
        assert_eq!(feed_all(samples), []);
    }

    /// Put down askew (12° to the left), the rabbit is still tapped…
    #[test]
    fn a_rabbit_set_askew_still_taps() {
        let askew = [-208, -978, 0];
        let samples = hold(0, 3000, askew)
            .chain(hold(3000, 3010, [-208, -1478, 0]))
            .chain(hold(3010, 4500, askew));
        assert_eq!(feed_all(samples), [Tap]);
    }

    /// …and tilted, further to the left or back to the right, measured from
    /// where it rests.
    #[test]
    fn a_rabbit_set_askew_still_tilts() {
        let askew = [-208, -978, 0];
        // 42° and −18° from the vertical: 30° from where it rests.
        let further = [-669, -743, 0];
        let back = [309, -951, 0];
        for (tilted, expected) in [(further, TiltLeft), (back, TiltRight)] {
            let samples = hold(0, 20_000, askew)
                .chain(hold(20_000, 21_500, tilted))
                .chain(hold(21_500, 23_000, askew));
            assert_eq!(feed_all(samples), [expected]);
        }
    }

    /// Put down leaning far (22°): still no tilt, then at rest there.
    #[test]
    fn leaning_far_comes_to_rest() {
        let leaning = [-375, -927, 0];
        let samples = hold(0, 2000, STANDING)
            .chain(hold(2000, 12_000, leaning))
            .chain(hold(12_000, 12_010, [-375, -1427, 0]))
            .chain(hold(12_010, 14_000, leaning));
        assert_eq!(feed_all(samples), [Tap], "tapped at rest");
    }

    /// Between two axes (45° from both): no direction, nothing.
    #[test]
    fn a_diagonal_tilt_is_nothing() {
        let diagonal = [-354, -866, -354];
        let samples = hold(0, 1000, STANDING)
            .chain(hold(1000, 2500, diagonal))
            .chain(hold(2500, 4000, STANDING));
        assert_eq!(feed_all(samples), []);
    }

    /// Carried or shaken (the norm far from 1 g): no pose.
    #[test]
    fn far_from_one_g_is_no_tilt() {
        let carried = [-800, -1400, 0];
        let samples = hold(0, 1000, STANDING)
            .chain(hold(1000, 2500, carried))
            .chain(hold(2500, 4000, STANDING));
        assert_eq!(feed_all(samples), []);
    }

    /// Upside down for too short a time, or left upside down: nothing.
    #[test]
    fn upside_down_too_short_or_too_long() {
        let down = [0, 1000, 0];
        let side = [-1000, 0, 0];
        let short = hold(0, 1000, STANDING)
            .chain(hold(1000, 1500, side))
            .chain(hold(1500, 1900, down))
            .chain(hold(1900, 2400, side))
            .chain(hold(2400, 4000, STANDING));
        assert_eq!(feed_all(short), []);
        let long = hold(0, 1000, STANDING)
            .chain(hold(1000, 1500, side))
            .chain(hold(1500, 20_000, down))
            .chain(hold(20_000, 20_500, side))
            .chain(hold(20_500, 22_000, STANDING));
        assert_eq!(feed_all(long), []);
    }

    /// A single spike while standing still is a tap; the same spike right
    /// after the rabbit was set down is not.
    #[test]
    fn a_tap_needs_a_still_rabbit() {
        assert_eq!(
            feed_all(hold(0, 2000, STANDING).chain(spike(2000, 3500))),
            [Tap]
        );
        assert_eq!(feed_all(hold(0, 500, STANDING).chain(spike(500, 2000))), []);
    }

    /// A slow double tap (the second one 570 ms after the first, still
    /// settling when the first could be told): one double tap.
    #[test]
    fn a_slow_double_tap() {
        let samples = hold(0, 2000, STANDING)
            .chain(spike(2000, 2570))
            .chain(spike(2570, 4000));
        assert_eq!(feed_all(samples), [DoubleTap]);
    }

    /// A press just after the jolt hides it too.
    #[test]
    fn a_press_after_the_jolt_hides_it() {
        let mut detector = Detector::default();
        let mut out = Vec::new();
        for (t, sample) in hold(0, 2000, STANDING).chain(spike(2000, 3500)) {
            if t == 2700 {
                detector.button(2700);
            }
            detector.feed(t, sample, &mut out);
        }
        assert_eq!(out, []);
    }

    // ---- The tuning of the Rabbit page.

    fn tuning(tilt: Sensitivity, tap: Sensitivity) -> Tuning {
        Tuning {
            tilt,
            tap,
            swap_sides: false,
        }
    }

    /// The default is the normal level of both, sides not swapped.
    #[test]
    fn the_default_is_normal() {
        let mut tuned = Detector::default();
        tuned.tune(tuning(Sensitivity::Normal, Sensitivity::Normal));
        let default = Detector::default();
        assert_eq!(
            (tuned.tilt, tuned.tap_jump, tuned.swap_sides),
            (default.tilt, default.tap_jump, default.swap_sides)
        );
    }

    /// At every level, standing still, the motors and the sound are nothing,
    /// and the tilts of the recordings are told, each its direction.
    #[test]
    fn every_level_keeps_the_recordings() {
        for tilt in Sensitivity::ALL {
            for tap in Sensitivity::ALL {
                let tuning = tuning(tilt, tap);
                let recognised = |name| gestures_tuned(name, &[], tuning);
                assert_eq!(recognised(recording!("debout")), [], "{tuning:?}");
                assert_eq!(recognised(recording!("bruit")), [], "{tuning:?}");
                assert_eq!(recognised(recording!("gauche")), [TiltLeft], "{tuning:?}");
                assert_eq!(recognised(recording!("droite")), [TiltRight], "{tuning:?}");
                assert_eq!(recognised(recording!("avant")), [TiltForward], "{tuning:?}");
                assert_eq!(recognised(recording!("arriere")), [TiltBack], "{tuning:?}");
                assert_eq!(
                    recognised(recording!("doucement")),
                    [TiltLeft],
                    "{tuning:?}"
                );
                assert_eq!(recognised(recording!("couche")), [], "{tuning:?}");
                assert_eq!(recognised(recording!("ventre")), [], "{tuning:?}");
            }
        }
    }

    /// A tilt held 1.5 s at `degrees` to the left, at each level of the tilts.
    fn tilted_by(degrees: f32) -> [Vec<Gesture>; 3] {
        let radians = degrees.to_radians();
        let leant = [
            (-1000.0 * radians.sin()).round() as i32,
            (-1000.0 * radians.cos()).round() as i32,
            0,
        ];
        Sensitivity::ALL.map(|level| {
            let samples = hold(0, 1000, STANDING)
                .chain(hold(1000, 2500, leant))
                .chain(hold(2500, 4000, STANDING));
            feed_tuned(samples, tuning(level, Sensitivity::Normal))
        })
    }

    /// Low, normal, high: the tilt each one starts at.
    #[test]
    fn the_levels_of_the_tilts() {
        assert_eq!(tilted_by(13.0), [vec![], vec![], vec![]]);
        assert_eq!(tilted_by(17.0), [vec![], vec![], vec![TiltLeft]]);
        assert_eq!(tilted_by(23.0), [vec![], vec![TiltLeft], vec![TiltLeft]]);
        assert_eq!(
            tilted_by(28.0),
            [vec![TiltLeft], vec![TiltLeft], vec![TiltLeft]]
        );
    }

    /// Held 0.35 s: a quick tilt for high only; 0.5 s, not for low; 6.5 s,
    /// too long but for high.
    #[test]
    fn the_levels_of_the_tilts_how_long() {
        let held = |ms: u64| {
            Sensitivity::ALL.map(|level| {
                let samples = hold(0, 1000, STANDING)
                    .chain(hold(1000, 1000 + ms, LEFT))
                    .chain(hold(1000 + ms, 3000 + ms, STANDING));
                feed_tuned(samples, tuning(level, Sensitivity::Normal)) == [TiltLeft]
            })
        };
        assert_eq!(held(350), [false, false, true]);
        assert_eq!(held(500), [false, true, true]);
        assert_eq!(held(800), [true, true, true]);
        assert_eq!(held(6500), [false, false, true]);
        assert_eq!(held(7500), [false, false, false]);
    }

    /// Low, normal, high: the tap each one feels (a jump of `mg`).
    #[test]
    fn the_levels_of_the_taps() {
        let tapped = |mg: i32| {
            Sensitivity::ALL.map(|level| {
                let samples = hold(0, 2000, STANDING)
                    .chain(hold(2000, 2010, [0, -1000 - mg, 0]))
                    .chain(hold(2010, 3500, STANDING));
                feed_tuned(samples, tuning(Sensitivity::Normal, level)) == [Tap]
            })
        };
        assert_eq!(tapped(280), [false, false, false], "the motors, the sound");
        assert_eq!(tapped(320), [false, false, true]);
        assert_eq!(tapped(420), [false, true, true]);
        assert_eq!(tapped(520), [true, true, true]);
    }

    /// The taps of the recording: all of them at high, as at normal; some
    /// at low, never more.
    #[test]
    fn the_levels_of_the_recorded_taps() {
        let normal = gestures(recording!("tapes"), &[]);
        let at =
            |level| gestures_tuned(recording!("tapes"), &[], tuning(Sensitivity::Normal, level));
        assert_eq!(at(Sensitivity::High), normal);
        let low = at(Sensitivity::Low);
        assert!(!low.is_empty() && low.len() <= normal.len(), "{low:?}");
        // The presses are no taps at high either; the light jolt of 311 mg
        // at 6.65 s, 2 s after them, the hand perhaps, is one there.
        assert_eq!(
            gestures_tuned(
                recording!("bouton"),
                &[1500, 4450],
                tuning(Sensitivity::High, Sensitivity::High)
            ),
            [Tap]
        );
        assert_eq!(
            gestures_tuned(
                &recording!("bouton")
                    .lines()
                    .filter(|line| !line.starts_with("66"))
                    .collect::<Vec<_>>()
                    .join("\n"),
                &[1500, 4450],
                tuning(Sensitivity::High, Sensitivity::High)
            ),
            [],
            "without it"
        );
    }

    /// Sides swapped: left is right, and right left; forward and back stay.
    #[test]
    fn swapped_sides() {
        let swapped = Tuning {
            swap_sides: true,
            ..Tuning::default()
        };
        let recognised = |name| gestures_tuned(name, &[], swapped);
        assert_eq!(recognised(recording!("gauche")), [TiltRight]);
        assert_eq!(recognised(recording!("droite")), [TiltLeft]);
        assert_eq!(recognised(recording!("avant")), [TiltForward]);
        assert_eq!(recognised(recording!("arriere")), [TiltBack]);
        assert_eq!(recognised(recording!("envers")), [UpsideDown]);
    }

    /// A tuning given while the rabbit is tilted counts from then on.
    #[test]
    fn tuned_while_running() {
        let mut detector = Detector::default();
        let mut out = Vec::new();
        let leant = [-292, -956, 0]; // 17°
        for (t, sample) in hold(0, 1000, STANDING)
            .chain(hold(1000, 2500, leant))
            .chain(hold(2500, 4000, STANDING))
        {
            if t == 500 {
                detector.tune(tuning(Sensitivity::High, Sensitivity::Normal));
            }
            detector.feed(t, sample, &mut out);
        }
        assert_eq!(out, [TiltLeft]);
    }

    #[test]
    fn names() {
        for gesture in Gesture::SENT {
            assert_eq!(Gesture::parse(gesture.name()), Some(gesture));
        }
        // The same names, in the same order, as those the Rabbit page sets.
        assert_eq!(
            Gesture::SENT.map(Gesture::name),
            nabclient::gestures::GESTURES
        );
        assert!(!Gesture::SENT.contains(&UpsideDown));
        assert_eq!(Gesture::parse(UpsideDown.name()), None);
        assert_eq!(Gesture::parse("shake"), None);
    }

    #[test]
    fn no_chip_no_accelerometer() {
        assert!(Lis3dh::find(Path::new("/nonexistent/i2c-1")).is_none());
        assert_eq!(Accel::None.to_json(), serde_json::Value::Null);
        Accel::None.tune(Tuning::default());
        Accel::None.make(Tap);
        Accel::None.button();
    }

    #[test]
    fn the_simulated_accelerometer_sends_by_hand() {
        let (sender, mut gestures) = tokio::sync::mpsc::unbounded_channel();
        let accel = Accel::Simulated(sender);
        accel.make(TiltLeft);
        assert_eq!(gestures.try_recv().ok(), Some(TiltLeft));
        assert_eq!(accel.to_json(), serde_json::json!({ "gravity": null }));
        drop(gestures);
        // Nothing to tell once the daemon is gone.
        accel.make(TiltLeft);
    }
}
