//! LEDs: a thread applies the colours and makes some LEDs pulse (fade in
//! and out), like LedsSoft of pynab (nabd/leds.py), along a cosine. It
//! keeps what each LED shows, for the `gestalt` packet.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

pub type Rgb = (u8, u8, u8);
pub const BLACK: Rgb = (0, 0, 0);
pub const MAGENTA: Rgb = (255, 0, 255);
const WHITE: Rgb = (255, 255, 255);

/// LEDs of the rabbit (index on the strip).
pub const NOSE: usize = 0;
pub const LEFT: usize = 1;
pub const CENTER: usize = 2;
pub const RIGHT: usize = 3;
pub const BOTTOM: usize = 4;
pub const COUNT: usize = ws281x_sys::COUNT;

/// A pulse: 2 s from black to the colour, 2 s back, in 50 ms steps. The
/// 10 linear steps of pynab showed visible jumps (pynab #458).
const PULSING_RATE: Duration = Duration::from_millis(50);
const PULSING_STEPS: u16 = 40;

/// What drives the strip (the hardware, or a recorder in tests).
pub trait Driver: Send + 'static {
    fn set(&mut self, led: usize, colour: Rgb);
    fn show(&mut self);
}

impl Driver for ws281x_sys::Leds {
    fn set(&mut self, led: usize, colour: Rgb) {
        let _ = ws281x_sys::Leds::set(self, led, colour);
    }
    fn show(&mut self) {
        if let Err(error) = ws281x_sys::Leds::show(self) {
            tracing::warn!(%error, "LEDs");
        }
    }
}

/// No LED (a rabbit without strip, or tests).
pub struct NoDriver;

impl Driver for NoDriver {
    fn set(&mut self, _led: usize, _colour: Rgb) {}
    fn show(&mut self) {}
}

enum Command {
    /// An LED (its index) to show a colour, steady or pulsing.
    Show(usize, Shown),
    /// Releases the strip (DMA and PWM must not stay armed), then answers.
    Close(mpsc::Sender<()>),
}

/// What an LED is asked to show: a colour, steady or pulsing (not the
/// colour of the moment, which changes every 50 ms while it pulses).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    Steady(Rgb),
    Pulsing(Rgb),
}

impl Shown {
    /// For `gestalt`: `{"color":"rrggbb","pulse":true|false}`, the colour
    /// as six lowercase hexadecimal digits.
    pub fn to_json(self) -> serde_json::Value {
        let ((r, g, b), pulse) = match self {
            Shown::Steady(colour) => (colour, false),
            Shown::Pulsing(colour) => (colour, true),
        };
        serde_json::json!({"color": format!("{r:02x}{g:02x}{b:02x}"), "pulse": pulse})
    }
}

/// One LED fading in and out to a colour, along a cosine: slow near black
/// and near the colour, like breathing (a linear ramp only touches the
/// colour for one short step, which looks dimmer).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pulse {
    target: Rgb,
    /// Step in the cycle: 0 (black) to PULSING_STEPS (the colour) and back.
    step: u16,
}

impl Pulse {
    pub fn new(target: Rgb) -> Pulse {
        Pulse { target, step: 0 }
    }

    /// Next step; returns the colour to show.
    pub fn step(&mut self) -> Rgb {
        self.step = (self.step + 1) % (2 * PULSING_STEPS);
        let angle = std::f32::consts::PI * f32::from(self.step) / f32::from(PULSING_STEPS);
        let brightness = (1.0 - angle.cos()) / 2.0;
        // 0.0 ≤ brightness ≤ 1.0: the product stays in 0-255.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let channel = |value: u8| (f32::from(value) * brightness).round() as u8;
        let (r, g, b) = self.target;
        (channel(r), channel(g), channel(b))
    }
}

/// What an LED is asked to show, and since when: an observer joins a
/// pulse in the same cycle as the LED (`watch` packet).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Display {
    shown: Shown,
    since: Instant,
}

impl Display {
    /// As [`Shown::to_json`], with `phase_ms` for a pulse: the time spent
    /// in its 4 s cycle, which starts black.
    pub fn to_json(self) -> serde_json::Value {
        let mut led = self.shown.to_json();
        if matches!(self.shown, Shown::Pulsing(_)) {
            let period = PULSING_RATE * (2 * u32::from(PULSING_STEPS));
            let phase = self.since.elapsed().as_millis() % period.as_millis();
            led["phase_ms"] = serde_json::json!(u64::try_from(phase).unwrap_or_default());
        }
        led
    }
}

/// Handle to the LED thread (cheap to clone).
#[derive(Clone)]
pub struct Leds {
    commands: mpsc::Sender<Command>,
    /// What each LED is asked to show, written by the thread on each
    /// command (in their order), not on each pulse step.
    state: Arc<Mutex<[Display; COUNT]>>,
}

impl Leds {
    pub fn start(mut driver: impl Driver) -> Leds {
        let (commands, receiver) = mpsc::channel::<Command>();
        let state = Arc::new(Mutex::new(
            [Display {
                shown: Shown::Steady(BLACK),
                since: Instant::now(),
            }; COUNT],
        ));
        let recorded = Arc::clone(&state);
        std::thread::Builder::new()
            .name("leds".to_owned())
            .spawn(move || {
                let mut pulsing: BTreeMap<usize, Pulse> = BTreeMap::new();
                let mut next_pulse = Instant::now();
                loop {
                    let timeout = if pulsing.is_empty() {
                        Duration::from_secs(3600)
                    } else {
                        next_pulse.saturating_duration_since(Instant::now())
                    };
                    let mut show = false;
                    match receiver.recv_timeout(timeout) {
                        Ok(command) => {
                            for command in std::iter::once(command).chain(receiver.try_iter()) {
                                match command {
                                    Command::Show(led, shown) => {
                                        match shown {
                                            Shown::Steady(colour) => {
                                                pulsing.remove(&led);
                                                driver.set(led, colour);
                                            }
                                            // The same pulse again goes on in
                                            // its cycle, without a jump to black.
                                            Shown::Pulsing(colour)
                                                if pulsing.get(&led).is_some_and(|pulse| {
                                                    pulse.target == colour
                                                }) => {}
                                            Shown::Pulsing(colour) => {
                                                if pulsing.is_empty() {
                                                    next_pulse = Instant::now() + PULSING_RATE;
                                                }
                                                pulsing.insert(led, Pulse::new(colour));
                                                driver.set(led, (0, 0, 0));
                                            }
                                        }
                                        record(&recorded, led, shown);
                                    }
                                    Command::Close(done) => {
                                        // The colours set just before (the
                                        // stopping magenta) are shown first.
                                        if show {
                                            driver.show();
                                        }
                                        drop(driver);
                                        let _ = done.send(());
                                        return;
                                    }
                                }
                                show = true;
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                    if !pulsing.is_empty() && Instant::now() >= next_pulse {
                        next_pulse += PULSING_RATE;
                        for (led, pulse) in &mut pulsing {
                            driver.set(*led, pulse.step());
                        }
                        show = true;
                    }
                    if show {
                        driver.show();
                    }
                }
            })
            .inspect_err(|error| tracing::error!(%error, "LED thread not started"))
            .ok();
        Leds { commands, state }
    }

    /// What the LEDs are asked to show: nose, left, center, right, bottom.
    pub fn state(&self) -> [Shown; COUNT] {
        self.display().map(|led| led.shown)
    }

    /// What the LEDs are asked to show, and since when.
    pub fn display(&self) -> [Display; COUNT] {
        *self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Releases the strip (at exit); the LEDs keep their colours.
    pub fn close(&self) {
        let (done, closed) = mpsc::channel();
        if self.commands.send(Command::Close(done)).is_ok() {
            let _ = closed.recv_timeout(Duration::from_secs(2));
        }
    }

    /// Releases the strip when the guard is dropped, whatever the exit.
    pub fn close_on_drop(&self) -> CloseOnDrop {
        CloseOnDrop(self.clone())
    }

    pub fn set(&self, led: usize, colour: Rgb) {
        let _ = self
            .commands
            .send(Command::Show(led, Shown::Steady(colour)));
    }

    pub fn pulse(&self, led: usize, colour: Rgb) {
        let _ = self
            .commands
            .send(Command::Show(led, Shown::Pulsing(colour)));
    }

    pub fn set_all(&self, colour: Rgb) {
        for led in 0..COUNT {
            self.set(led, colour);
        }
    }

    /// The colours of nabd starting: magenta, the left LED white.
    pub fn starting(&self) {
        self.set_five([MAGENTA, WHITE, MAGENTA, MAGENTA, MAGENTA]);
    }

    /// The colours of nabd stopping: magenta.
    pub fn stopping(&self) {
        self.set_all(MAGENTA);
    }

    /// Nose, left, center, right, bottom.
    pub fn set_five(&self, colours: [Rgb; COUNT]) {
        for (led, colour) in colours.into_iter().enumerate() {
            self.set(led, colour);
        }
    }

    /// Every LED off.
    pub fn off(&self) {
        self.set_all(BLACK);
    }
}

/// Notes what `led` is now asked to show; an index out of range is
/// ignored, as by the driver. The same again keeps its instant: a pulse
/// goes on in its cycle (see the thread), and nothing changed for the
/// observers.
fn record(state: &Mutex<[Display; COUNT]>, led: usize, shown: Shown) {
    if let Some(slot) = state
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_mut(led)
        .filter(|slot| slot.shown != shown)
    {
        *slot = Display {
            shown,
            since: Instant::now(),
        };
    }
}

/// Closes the LEDs when dropped (see `Leds::close_on_drop`).
pub struct CloseOnDrop(Leds);

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        self.0.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A driver that tells when it is released.
    struct Released(std::sync::Arc<std::sync::atomic::AtomicBool>);

    impl Driver for Released {
        fn set(&mut self, _led: usize, _colour: Rgb) {}
        fn show(&mut self) {}
    }

    impl Drop for Released {
        fn drop(&mut self) {
            self.0.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    #[test]
    fn le_garde_libere_les_led() {
        let released = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let leds = Leds::start(Released(std::sync::Arc::clone(&released)));
        let other = leds.clone();
        drop(leds.close_on_drop());
        // Released although handles remain.
        assert!(released.load(std::sync::atomic::Ordering::SeqCst));
        other.off();
    }

    /// The state follows the commands, in order (the thread has read them
    /// all once `close` answers).
    #[test]
    fn the_state_follows_set_pulse_and_off() {
        let leds = Leds::start(NoDriver);
        assert_eq!(leds.state(), [Shown::Steady(BLACK); COUNT]);
        leds.starting();
        leds.pulse(BOTTOM, (0, 255, 128));
        leds.set(NOSE, (1, 2, 3));
        leds.close();
        assert!(
            leds.display()[BOTTOM].to_json()["phase_ms"]
                .as_u64()
                .is_some_and(|ms| ms < 4000)
        );
        assert!(leds.display()[NOSE].to_json().get("phase_ms").is_none());
        assert_eq!(
            leds.state(),
            [
                Shown::Steady((1, 2, 3)),
                Shown::Steady(WHITE),
                Shown::Steady(MAGENTA),
                Shown::Steady(MAGENTA),
                Shown::Pulsing((0, 255, 128)),
            ]
        );
        let leds = Leds::start(NoDriver);
        leds.pulse(LEFT, MAGENTA);
        leds.off();
        leds.close();
        assert_eq!(leds.state(), [Shown::Steady(BLACK); COUNT]);
    }

    /// What the thread recorded once it has read the commands sent so far.
    fn settled(leds: &Leds, until: impl Fn(&[Display; COUNT]) -> bool) -> [Display; COUNT] {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let display = leds.display();
            if until(&display) || Instant::now() > deadline {
                return display;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// The same command again keeps its instant: a pulse goes on in its
    /// cycle, and the observers see no change; another one is recorded
    /// from now.
    #[test]
    fn the_same_command_again_keeps_its_instant() {
        let leds = Leds::start(NoDriver);
        leds.pulse(BOTTOM, (0, 255, 128));
        leds.set(NOSE, (1, 2, 3));
        let first = settled(&leds, |display| {
            display[NOSE].shown == Shown::Steady((1, 2, 3))
        });
        std::thread::sleep(Duration::from_millis(5));
        leds.pulse(BOTTOM, (0, 255, 128));
        leds.set(NOSE, (1, 2, 3));
        leds.pulse(LEFT, (9, 9, 9));
        leds.close();
        let after = leds.display();
        assert_eq!(after[BOTTOM], first[BOTTOM]);
        assert_eq!(after[NOSE], first[NOSE]);
        assert_eq!(after[LEFT].shown, Shown::Pulsing((9, 9, 9)));
        assert!(after[LEFT].since > first[BOTTOM].since);
    }

    #[test]
    fn an_led_in_json() {
        assert_eq!(
            Shown::Steady((255, 8, 0)).to_json(),
            serde_json::json!({"color": "ff0800", "pulse": false})
        );
        assert_eq!(
            Shown::Pulsing((0x80, 0, 0xff)).to_json(),
            serde_json::json!({"color": "8000ff", "pulse": true})
        );
    }

    #[test]
    fn pulse_rises_then_falls() {
        let mut pulse = Pulse::new((0, 255, 128));
        let colours: Vec<Rgb> = (0..2 * PULSING_STEPS + 2).map(|_| pulse.step()).collect();
        let half = usize::from(PULSING_STEPS);
        // The colour after 2 s, black after 4 s, then again.
        assert_eq!(colours[half - 1], (0, 255, 128));
        assert_eq!(colours[2 * half - 1], (0, 0, 0));
        assert!(colours[2 * half + 1].1 > 0);
        // Rising then falling, symmetrical, never jumping by more than a
        // tenth of the colour.
        for (step, pair) in colours[..2 * half].windows(2).enumerate() {
            let (before, after) = (pair[0].1, pair[1].1);
            assert!(
                before.abs_diff(after) <= 255 / 10,
                "step {step}: {before} -> {after}"
            );
            if step + 1 < half {
                assert!(after >= before, "step {step}");
            } else {
                assert!(after <= before, "step {step}");
            }
        }
        assert_eq!(colours[half / 2 - 1], colours[half + half / 2 - 1]);
        // Slow near black: the first step is tiny (cosine, not linear).
        assert!(colours[0].1 <= 2);
    }
}
