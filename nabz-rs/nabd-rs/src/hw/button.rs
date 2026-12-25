//! Head button (GPIO 17 on the 2019 and 2022 cards, pressed = 0), read
//! every 5 ms: the edge events of the GPIO character device lose edges on
//! the Pi Zero (seen on rabbit n°1).
//!
//! Recognised gestures, same timings as pynab (nabd/button_gpio.py):
//!
//!   (0) -- down -> (1) -- 2 s -> hold
//!                   |
//!                   -- up -> (2) -- 0.15 s -> click
//!                             |
//!                             -- down -> (3) -- 2 s -> click_and_hold
//!                                         |
//!                                         -- up -> (4) -- 0.15 s -> double_click
//!                                                   |
//!                                                   -- down -> (5) -- 0.15 s -> click_and_hold
//!                                                               |
//!                                                               -- up -> triple_click

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const CHANNEL: u32 = 17;
const POLL: Duration = Duration::from_millis(5);
const HOLD: Duration = Duration::from_secs(2);
const CLICK_AND_HOLD: Duration = Duration::from_secs(2);
const DOUBLE_CLICK: Duration = Duration::from_millis(150);
const TRIPLE_CLICK: Duration = Duration::from_millis(150);
/// How long the simulated button stays pressed at least (`sim` packet): a
/// click, pressed then released, is as quick as one by hand. Real time:
/// the reading thread sleeps with std, out of reach of tokio's paused time.
pub const SIM_PRESS: Duration = Duration::from_millis(100);
/// How long it stays released at least: enough for the reading every 5 ms
/// to see it, short enough for the next click to come within
/// [`DOUBLE_CLICK`]. Real time, as [`SIM_PRESS`].
pub const SIM_RELEASE: Duration = POLL.saturating_mul(4);

/// Gesture recogniser (pure: fed with edges and time).
#[derive(Debug, Default)]
pub struct Gestures {
    pressed: bool,
    sequence: u8,
    timer: Option<(Instant, &'static str)>,
}

impl Gestures {
    /// A new state of the button; returns the events.
    pub fn edge(&mut self, pressed: bool, now: Instant) -> Vec<&'static str> {
        if pressed == self.pressed {
            return Vec::new();
        }
        self.pressed = pressed;
        self.timer = None;
        let mut events = Vec::new();
        if pressed {
            events.push("down");
            match self.sequence {
                0 => self.arm(1, now + HOLD, "hold"),
                2 => self.arm(3, now + CLICK_AND_HOLD, "click_and_hold"),
                4 => self.arm(5, now + TRIPLE_CLICK, "click_and_hold"),
                _ => {}
            }
        } else {
            events.push("up");
            match self.sequence {
                5 => {
                    self.sequence = 0;
                    events.push("triple_click");
                }
                3 => self.arm(4, now + TRIPLE_CLICK, "double_click"),
                1 => self.arm(2, now + DOUBLE_CLICK, "click"),
                _ => {}
            }
        }
        events
    }

    fn arm(&mut self, sequence: u8, deadline: Instant, event: &'static str) {
        self.sequence = sequence;
        self.timer = Some((deadline, event));
    }

    /// Time passes; returns the event of an expired timer, if any.
    pub fn tick(&mut self, now: Instant) -> Option<&'static str> {
        match self.timer {
            Some((deadline, event)) if now >= deadline => {
                self.timer = None;
                self.sequence = 0;
                Some(event)
            }
            _ => None,
        }
    }
}

/// Reads the button in a thread; sends the gesture events.
pub fn start(events: tokio::sync::mpsc::UnboundedSender<&'static str>) -> anyhow::Result<()> {
    use gpio_cdev::{Chip, LineRequestFlags};
    // pynab's RPi.GPIO leaves the line exported through sysfs: release it.
    if std::path::Path::new(&format!("/sys/class/gpio/gpio{CHANNEL}")).exists() {
        let _ = std::fs::write("/sys/class/gpio/unexport", CHANNEL.to_string());
    }
    let mut chip = Chip::new("/dev/gpiochip0")?;
    let line = chip
        .get_line(CHANNEL)?
        .request(LineRequestFlags::INPUT, 1, "nabd")?;
    poll(move || Ok(line.get_value()? == 0), events)?;
    Ok(())
}

/// The button of the simulated hardware, pressed while the flag returned
/// is true (`sim` packet): read every 5 ms as the real one, for the same
/// gestures.
pub fn simulated(
    events: tokio::sync::mpsc::UnboundedSender<&'static str>,
) -> std::io::Result<Arc<AtomicBool>> {
    let button = Arc::new(AtomicBool::new(false));
    let pressed = Arc::clone(&button);
    poll(move || Ok(pressed.load(Ordering::SeqCst)), events)?;
    Ok(button)
}

/// Reads `pressed` every 5 ms in a thread; sends the gesture events, until
/// nobody receives them (never on a rabbit: nabd-rs receives them as long
/// as it runs).
fn poll(
    mut pressed: impl FnMut() -> anyhow::Result<bool> + Send + 'static,
    events: tokio::sync::mpsc::UnboundedSender<&'static str>,
) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("button".to_owned())
        .spawn(move || {
            let mut gestures = Gestures::default();
            loop {
                std::thread::sleep(POLL);
                let now = Instant::now();
                let edges = match pressed() {
                    Ok(pressed) => gestures.edge(pressed, now),
                    Err(error) => {
                        tracing::warn!(%error, "button");
                        Vec::new()
                    }
                };
                let sent = edges
                    .into_iter()
                    .chain(gestures.tick(now))
                    .try_for_each(|event| events.send(event));
                if sent.is_err() {
                    break;
                }
            }
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays presses: (milliseconds since start, pressed); events in order.
    fn play(edges: &[(u64, bool)], until_ms: u64) -> Vec<&'static str> {
        let start = Instant::now();
        let mut gestures = Gestures::default();
        let mut events = Vec::new();
        let mut edges = edges.iter().peekable();
        for ms in 0..=until_ms {
            let now = start + Duration::from_millis(ms);
            while let Some((at, pressed)) = edges.peek() {
                if *at != ms {
                    break;
                }
                events.extend(gestures.edge(*pressed, now));
                edges.next();
            }
            events.extend(gestures.tick(now));
        }
        events.retain(|event| *event != "down" && *event != "up");
        events
    }

    #[test]
    fn click() {
        assert_eq!(play(&[(0, true), (100, false)], 1000), vec!["click"]);
    }

    #[test]
    fn double_click() {
        assert_eq!(
            play(&[(0, true), (100, false), (200, true), (300, false)], 1000),
            vec!["double_click"]
        );
    }

    #[test]
    fn triple_click() {
        let edges = [
            (0, true),
            (80, false),
            (160, true),
            (240, false),
            (320, true),
            (400, false),
        ];
        assert_eq!(play(&edges, 1000), vec!["triple_click"]);
    }

    #[test]
    fn hold() {
        assert_eq!(play(&[(0, true), (3000, false)], 4000), vec!["hold"]);
    }

    #[test]
    fn click_and_hold() {
        assert_eq!(
            play(&[(0, true), (100, false), (200, true), (3000, false)], 4000),
            vec!["click_and_hold"]
        );
    }

    #[test]
    fn slow_clicks_are_two_clicks() {
        assert_eq!(
            play(&[(0, true), (100, false), (600, true), (700, false)], 1500),
            vec!["click", "click"]
        );
    }
}
