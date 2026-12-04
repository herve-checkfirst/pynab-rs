//! LEDs: a thread applies the colours and makes some LEDs pulse (fade in
//! and out), like LedsSoft of pynab (nabd/leds.py, 100 ms steps for the
//! NeoPixel strip).

use std::collections::BTreeMap;
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub type Rgb = (u8, u8, u8);
pub const BLACK: Rgb = (0, 0, 0);

/// LEDs of the rabbit (index on the strip).
pub const NOSE: usize = 0;
pub const LEFT: usize = 1;
pub const CENTER: usize = 2;
pub const RIGHT: usize = 3;
pub const BOTTOM: usize = 4;
pub const COUNT: usize = ws281x_sys::COUNT;

const PULSING_RATE: Duration = Duration::from_millis(100);
const PULSING_STEPS: f32 = 10.0;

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
    Set(usize, Rgb),
    Pulse(usize, Rgb),
    /// Releases the strip (DMA and PWM must not stay armed), then answers.
    Close(mpsc::Sender<()>),
}

/// One LED fading in and out to a colour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pulse {
    target: [f32; 3],
    current: [f32; 3],
    rising: bool,
}

impl Pulse {
    pub fn new((r, g, b): Rgb) -> Pulse {
        Pulse {
            target: [f32::from(r), f32::from(g), f32::from(b)],
            current: [0.0; 3],
            rising: true,
        }
    }

    /// Next step (same arithmetic as pynab); returns the colour to show.
    pub fn step(&mut self) -> Rgb {
        let reached = |values: [f32; 3], wanted: [f32; 3]| {
            values.iter().zip(wanted).all(|(v, w)| v.trunc() == w)
        };
        if self.rising && reached(self.current, self.target) {
            self.rising = false;
        } else if !self.rising && reached(self.current, [0.0; 3]) {
            self.rising = true;
        }
        for (current, target) in self.current.iter_mut().zip(self.target) {
            let increment = target / PULSING_STEPS;
            *current = if self.rising {
                (*current + increment).min(target)
            } else {
                (*current - increment).max(0.0)
            };
        }
        // 0-255 floats truncated, as int() in pynab.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let channel = |value: f32| value as u8;
        (
            channel(self.current[0]),
            channel(self.current[1]),
            channel(self.current[2]),
        )
    }
}

/// Handle to the LED thread (cheap to clone).
#[derive(Clone)]
pub struct Leds {
    commands: mpsc::Sender<Command>,
}

impl Leds {
    pub fn start(mut driver: impl Driver) -> Leds {
        let (commands, receiver) = mpsc::channel::<Command>();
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
                                    Command::Set(led, colour) => {
                                        pulsing.remove(&led);
                                        driver.set(led, colour);
                                    }
                                    Command::Pulse(led, colour) => {
                                        if pulsing.is_empty() {
                                            next_pulse = Instant::now() + PULSING_RATE;
                                        }
                                        pulsing.insert(led, Pulse::new(colour));
                                        driver.set(led, (0, 0, 0));
                                    }
                                    Command::Close(done) => {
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
            .ok();
        Leds { commands }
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
        let _ = self.commands.send(Command::Set(led, colour));
    }

    pub fn pulse(&self, led: usize, colour: Rgb) {
        let _ = self.commands.send(Command::Pulse(led, colour));
    }

    pub fn set_all(&self, colour: Rgb) {
        for led in 0..COUNT {
            self.set(led, colour);
        }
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

    #[test]
    fn pulse_rises_then_falls() {
        let mut pulse = Pulse::new((0, 255, 255));
        let colours: Vec<Rgb> = (0..22).map(|_| pulse.step()).collect();
        assert_eq!(colours[0], (0, 25, 25));
        assert_eq!(colours[9], (0, 255, 255));
        // Back down after reaching the colour.
        assert!(colours[10].1 < 255);
        assert_eq!(colours[19], (0, 0, 0));
        assert!(colours[20].1 > 0);
    }
}
