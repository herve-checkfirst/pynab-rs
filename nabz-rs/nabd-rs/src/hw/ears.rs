//! Ears: /dev/ear0 (left) and /dev/ear1 (right), tagtagtag-ears driver
//! (pynab: nabd/ears_dev.py).
//!
//! Commands, one byte and sometimes an argument: ">"/"<" + position (go
//! forward/backward), "+"/"-" + delta (move), "?" (position), "!" (detect),
//! "." (blocks until the motor stops), "#" (finds the position again, as
//! at start-up: driver 1.1 and later, see [`takes_home`]). The driver
//! answers asynchronously:
//! a position byte, 0xFF (unknown) or "m" (moved by hand). A reader thread
//! per ear takes these answers. An ear whose device fails is broken.
//!
//! The simulated hardware has a model of the ears instead, which takes the
//! commands and moves as the driver does, without a device; the `sim`
//! packet moves it by hand.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, TryLockError};
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::Instant;

use super::lock;

pub const LEFT: usize = 0;
pub const RIGHT: usize = 1;
pub const FORWARD: u8 = 0;
pub const BACKWARD: u8 = 1;
/// The highest position of an ear: notches 0 to 16.
pub const MAX_POSITION: u8 = NOTCHES - 1;
/// Longest wait for the answer to a position query.
const ANSWER_TIMEOUT: Duration = Duration::from_millis(200);
/// The version of the driver loaded (`MODULE_VERSION`), absent before 1.1.
const DRIVER_VERSION: &str = "/sys/module/tagtagtag_ears/version";

struct Inner {
    /// Writing side of each ear (None: broken); one operation at a time.
    files: Mutex<[Option<File>; 2]>,
    /// What is known of each ear, under one lock.
    ears: Mutex<[EarState; 2]>,
    /// Position answers received, per ear (a query waits for its own).
    answers: [AtomicU64; 2],
    /// Wakes the queries up: an answer came, or the ear broke.
    answered: [Notify; 2],
    broken: [AtomicBool; 2],
    /// The driver takes "#" ([`takes_home`]): an older one refuses it
    /// (EINVAL), so it is never sent.
    homes: bool,
}

/// Whether the driver of this version ([`DRIVER_VERSION`], "major.minor",
/// None if absent) takes "#": from 1.1 on.
fn takes_home(version: Option<&str>) -> bool {
    let Some(version) = version else {
        return false;
    };
    let mut numbers = version.trim().split('.').map(str::parse::<u32>);
    match (numbers.next(), numbers.next()) {
        (Some(Ok(major)), Some(Ok(minor))) => (major, minor) >= (1, 1),
        _ => false,
    }
}

/// What is known of an ear of the driver.
#[derive(Clone, Copy, Default)]
struct EarState {
    /// The driver's last answer (None: no answer yet, 0xFF, or the ear
    /// broken). An ear moved by hand keeps it until the next answer: only
    /// `motion` is forgotten.
    position: Option<u8>,
    /// The estimated move, for the observers only (`watch` packet): never
    /// fed back to the driver. None while the position is unknown.
    motion: Option<Motion>,
}

impl EarState {
    /// The driver answered a position (0xFF: unknown). The answer is
    /// kept as the position; the estimate is replaced only once the
    /// estimated move is over (an answer during a move may give a notch
    /// on the way), and not by the same position at rest (nothing changed
    /// for the observers).
    fn answered(&mut self, answer: u8, now: Instant) {
        self.position = (answer != 0xFF).then_some(answer);
        let at = self.position.filter(|&p| p <= MAX_POSITION);
        self.motion = match (self.motion, at) {
            (Some(motion), _) if motion.end > now => Some(motion),
            (Some(motion), Some(at)) if motion.target == at => Some(motion),
            (_, at) => at.map(Motion::rest),
        };
    }

    /// The driver accepted a command: the estimate follows it. "#" forgets
    /// the position and the estimate: the test of start-up turns, the
    /// position unknown until its next answer.
    fn commanded(&mut self, bytes: &[u8]) {
        if bytes == b"#" {
            *self = EarState::default();
            return;
        }
        self.motion = match self.motion {
            Some(motion) => Some(motion.command(bytes)),
            None => Motion::from_unknown(bytes),
        };
    }
}

#[derive(Clone)]
struct Driver {
    inner: Arc<Inner>,
}

impl Inner {
    /// A byte from the driver: "m" (moved by hand) or a position answer.
    fn received(&self, ear: usize, byte: u8, moved: &tokio::sync::mpsc::UnboundedSender<usize>) {
        if byte == b'm' {
            lock(&self.ears)[ear].motion = None;
            let _ = moved.send(ear);
            return;
        }
        lock(&self.ears)[ear].answered(byte, Instant::now());
        self.answers[ear].fetch_add(1, Ordering::SeqCst);
        self.answered[ear].notify_waiters();
    }

    /// The device of an ear failed: it is broken for good.
    fn broke(&self, ear: usize) {
        tracing::error!(ear, "ear declared broken");
        self.broken[ear].store(true, Ordering::SeqCst);
        lock(&self.files)[ear] = None;
        lock(&self.ears)[ear] = EarState::default();
        self.answered[ear].notify_waiters();
    }
}

impl Driver {
    /// Opens the ears; `moved` receives the ear moved by hand.
    pub fn open(moved: tokio::sync::mpsc::UnboundedSender<usize>) -> Driver {
        let inner = Arc::new(Inner {
            files: Mutex::new([None, None]),
            ears: Mutex::new([EarState::default(); 2]),
            answers: [AtomicU64::new(0), AtomicU64::new(0)],
            answered: [Notify::new(), Notify::new()],
            broken: [AtomicBool::new(true), AtomicBool::new(true)],
            homes: takes_home(std::fs::read_to_string(DRIVER_VERSION).ok().as_deref()),
        });
        for ear in [LEFT, RIGHT] {
            let path = format!("/dev/ear{ear}");
            let opened = OpenOptions::new()
                .read(true)
                .write(true)
                .open(&path)
                .and_then(|mut file| {
                    file.write_all(b"?")?;
                    let reader = file.try_clone()?;
                    Ok((file, reader))
                });
            match opened {
                Ok((file, mut reader)) => {
                    lock(&inner.files)[ear] = Some(file);
                    inner.broken[ear].store(false, Ordering::SeqCst);
                    let inner = Arc::clone(&inner);
                    let moved = moved.clone();
                    let _ =
                        std::thread::Builder::new()
                            .name(format!("ear{ear}"))
                            .spawn(move || {
                                let mut byte = [0u8; 1];
                                loop {
                                    match reader.read(&mut byte) {
                                        Ok(1) => inner.received(ear, byte[0], &moved),
                                        _ => {
                                            inner.broke(ear);
                                            return;
                                        }
                                    }
                                }
                            });
                }
                Err(error) => tracing::error!(ear, %error, "ear apparently broken"),
            }
        }
        Driver { inner }
    }

    pub fn is_broken(&self, ear: usize) -> bool {
        self.inner.broken[ear].load(Ordering::SeqCst)
    }

    /// Writes commands to ears (blocking, under the lock): (ear, bytes).
    fn write(inner: &Inner, commands: &[(usize, Vec<u8>)]) {
        let mut files = lock(&inner.files);
        for (ear, bytes) in commands {
            if let Some(file) = files[*ear].as_mut() {
                if let Err(error) = file.write_all(bytes) {
                    tracing::warn!(ear, %error, "ear command");
                } else {
                    // A write can wait for the previous move. Time this one
                    // only once the driver has accepted it.
                    lock(&inner.ears)[*ear].commanded(bytes);
                }
            }
        }
    }

    async fn run(&self, commands: Vec<(usize, Vec<u8>)>) {
        let inner = Arc::clone(&self.inner);
        let _ = tokio::task::spawn_blocking(move || Self::write(&inner, &commands)).await;
    }

    /// Goes to a position (0-16; beyond, by the difference with the current
    /// one, give or take a turn). Returns before the end.
    pub async fn go(&self, ear: usize, position: u8, direction: u8) {
        let command = if direction == BACKWARD { b'<' } else { b'>' };
        self.run(vec![(ear, vec![command, position])]).await;
    }

    /// Moves by a number of steps.
    pub async fn move_by(&self, ear: usize, delta: u8, direction: u8) {
        let command = if direction == BACKWARD { b'-' } else { b'+' };
        self.run(vec![(ear, vec![command, delta])]).await;
    }

    /// Waits until both motors stopped.
    pub async fn wait(&self) {
        self.run(vec![(LEFT, b".".to_vec()), (RIGHT, b".".to_vec())])
            .await;
    }

    /// Both ears find their position again ("#"), if the driver takes it.
    /// Returns before the end, as `go`.
    async fn home(&self) {
        if self.inner.homes {
            self.run(vec![(LEFT, b"#".to_vec()), (RIGHT, b"#".to_vec())])
                .await;
        }
    }

    /// Positions, without detection.
    pub async fn positions(&self) -> (Option<u8>, Option<u8>) {
        self.query(b'?').await
    }

    /// Positions for a status, without waiting for a move to end (up to
    /// about 6 s for a sleep or a wakeup): where the ears go
    /// ([`Driver::known_positions`]) while an estimated move lasts, while a
    /// command holds the ears (a "." blocks until the motors stop), or when
    /// the query does not answer at once (the driver takes it only once
    /// the motor stopped, which may be after the estimate); otherwise, the
    /// driver's answer.
    pub async fn positions_now(&self) -> (Option<u8>, Option<u8>) {
        let moving = {
            let now = Instant::now();
            lock(&self.inner.ears)
                .iter()
                .any(|ear| ear.motion.is_some_and(|motion| motion.end > now))
        };
        if moving || matches!(self.inner.files.try_lock(), Err(TryLockError::WouldBlock)) {
            return self.known_positions();
        }
        tokio::time::timeout(2 * ANSWER_TIMEOUT, self.positions())
            .await
            .unwrap_or_else(|_| self.known_positions())
    }

    /// The positions last answered by the driver.
    fn last_positions(&self) -> (Option<u8>, Option<u8>) {
        let ears = lock(&self.inner.ears);
        (ears[LEFT].position, ears[RIGHT].position)
    }

    /// The positions known without asking the driver: the target of the
    /// estimate, that is of the last command accepted (where the ear is, or
    /// will be at the end of the move under way), or the last answer at
    /// rest. Unknown without an estimate (moved by hand, found again by
    /// "#", broken): never an old answer, which a move made out of date.
    fn known_positions(&self) -> (Option<u8>, Option<u8>) {
        let ears = lock(&self.inner.ears);
        let target = |ear: usize| ears[ear].motion.map(|motion| motion.target);
        (target(LEFT), target(RIGHT))
    }

    /// Positions, running a detection if needed (after a move by hand).
    pub async fn detect_positions(&self) -> (Option<u8>, Option<u8>) {
        self.query(b'!').await
    }

    async fn query(&self, command: u8) -> (Option<u8>, Option<u8>) {
        let answers = |ear: usize| self.inner.answers[ear].load(Ordering::SeqCst);
        let before = [answers(LEFT), answers(RIGHT)];
        self.run(vec![
            (LEFT, vec![command]),
            (RIGHT, vec![command]),
            (LEFT, b".".to_vec()),
            (RIGHT, b".".to_vec()),
        ])
        .await;
        // The answers come through the reader threads: wait for them.
        let deadline = Instant::now() + ANSWER_TIMEOUT;
        for ear in [LEFT, RIGHT] {
            self.wait_answer(ear, before[ear], deadline).await;
        }
        self.last_positions()
    }

    /// Waits for an answer of the ear after the `before`-th, until the
    /// deadline or the ear breaks.
    async fn wait_answer(&self, ear: usize, before: u64, deadline: Instant) {
        loop {
            let answered = self.inner.answered[ear].notified();
            tokio::pin!(answered);
            // Registered before the check: an answer in between wakes it up.
            answered.as_mut().enable();
            if self.is_broken(ear) || self.inner.answers[ear].load(Ordering::SeqCst) != before {
                return;
            }
            if tokio::time::timeout_at(deadline, answered).await.is_err() {
                return;
            }
        }
    }
}

/// The ears: the driver's, or a model of them (simulated hardware).
#[derive(Clone)]
pub struct Ears {
    motors: Motors,
}

#[derive(Clone)]
enum Motors {
    Driver(Driver),
    Simulated(Arc<Simulated>),
}

impl Ears {
    /// Opens the ears; `moved` receives the ear moved by hand.
    pub fn open(moved: tokio::sync::mpsc::UnboundedSender<usize>) -> Ears {
        Ears {
            motors: Motors::Driver(Driver::open(moved)),
        }
    }

    /// A model of the ears, both at 0, for the simulated hardware; `moved`
    /// receives the ear moved by hand ([`Ears::move_by_hand`]).
    pub fn simulated(moved: tokio::sync::mpsc::UnboundedSender<usize>) -> Ears {
        Ears {
            motors: Motors::Simulated(Arc::new(Simulated {
                moves: Mutex::new([Move::rest(0); 2]),
                moved,
            })),
        }
    }

    /// Moves an ear of the model by hand to a position (0-16), as the
    /// driver sees it: the position is unknown until a detection, and
    /// `moved` receives the ear. The driver sees no hand during a move:
    /// the hand waits for the end of the move under way. Does nothing on
    /// the driver's ears: only real hands move them.
    pub async fn move_by_hand(&self, ear: usize, position: u8) {
        if let Motors::Simulated(model) = &self.motors {
            model.move_by_hand(ear, position).await;
        }
    }

    /// The estimated duration of a turn, in ms: [`DRIVER_TURN_MS`] for the
    /// driver's ears, [`SIMULATED_TURN_MS`] for the model's.
    pub fn turn_ms(&self) -> u64 {
        match self.motors {
            Motors::Driver(_) => DRIVER_TURN_MS,
            Motors::Simulated(_) => SIMULATED_TURN_MS,
        }
    }

    /// The estimated moves, for the observers: no device query, even
    /// while the driver is busy (the lock of the files is not taken).
    pub fn motion(&self) -> [Option<Motion>; 2] {
        match &self.motors {
            Motors::Driver(driver) => lock(&driver.inner.ears).map(|ear| ear.motion),
            Motors::Simulated(model) => {
                let now = Instant::now();
                lock(&model.moves)
                    .map(|movement| movement.known(now).then(|| movement.motion(SECTOR)))
            }
        }
    }

    /// Whether an ear's device failed; a simulated ear never breaks.
    pub fn is_broken(&self, ear: usize) -> bool {
        match &self.motors {
            Motors::Driver(driver) => driver.is_broken(ear),
            Motors::Simulated(_) => false,
        }
    }

    /// Goes to a position (0-16; beyond, by the difference with the current
    /// one, give or take a turn, as the driver counts). Waits for the move
    /// under way, returns before the end of its own.
    pub async fn go(&self, ear: usize, position: u8, direction: u8) {
        match &self.motors {
            Motors::Driver(driver) => driver.go(ear, position, direction).await,
            Motors::Simulated(model) => model.go(ear, position, direction).await,
        }
    }

    /// Moves by a number of notches. Waits for the move under way, returns
    /// before the end of its own.
    pub async fn move_by(&self, ear: usize, delta: u8, direction: u8) {
        match &self.motors {
            Motors::Driver(driver) => driver.move_by(ear, delta, direction).await,
            Motors::Simulated(model) => model.move_by(ear, delta, direction).await,
        }
    }

    /// Whether the ears can find their position again ([`Ears::home`]):
    /// always for the model, from version 1.1 for the driver.
    pub fn can_home(&self) -> bool {
        match &self.motors {
            Motors::Driver(driver) => driver.inner.homes,
            Motors::Simulated(_) => true,
        }
    }

    /// Both ears find their position again, as at start-up (a full turn,
    /// which measures the gap anew), if they can ([`Ears::can_home`]).
    /// Waits for the moves under way, returns before the end of the
    /// search: the next command waits for it.
    pub async fn home(&self) {
        match &self.motors {
            Motors::Driver(driver) => driver.home().await,
            Motors::Simulated(model) => model.home().await,
        }
    }

    /// Waits until both motors stopped.
    pub async fn wait(&self) {
        match &self.motors {
            Motors::Driver(driver) => driver.wait().await,
            Motors::Simulated(model) => model.wait().await,
        }
    }

    /// Positions, without detection, once the motors stopped.
    pub async fn positions(&self) -> (Option<u8>, Option<u8>) {
        match &self.motors {
            Motors::Driver(driver) => driver.positions().await,
            Motors::Simulated(model) => model.positions().await,
        }
    }

    /// Positions for a status, without waiting for a move to end: where
    /// the ears go while they move.
    pub async fn positions_now(&self) -> (Option<u8>, Option<u8>) {
        match &self.motors {
            Motors::Driver(driver) => driver.positions_now().await,
            Motors::Simulated(model) => model.positions_now(),
        }
    }

    /// Positions, running a detection if needed (after a move by hand).
    pub async fn detect_positions(&self) -> (Option<u8>, Option<u8>) {
        match &self.motors {
            Motors::Driver(driver) => driver.detect_positions().await,
            Motors::Simulated(model) => model.detect_positions().await,
        }
    }

    /// Both ears to a position, returning when they are there.
    pub async fn move_both(&self, left: u8, right: u8) {
        self.go(LEFT, left, FORWARD).await;
        self.go(RIGHT, right, FORWARD).await;
        self.wait().await;
    }

    pub fn status(&self, ear: usize, position: Option<u8>) -> String {
        match (self.is_broken(ear), position) {
            (true, _) => "broken".to_owned(),
            (false, None) => "ok (position unknown)".to_owned(),
            (false, Some(position)) => format!("ok (position={position})"),
        }
    }
}

// The model's ear, after the driver's measurements (tagtagtag-ears.c: a
// turn takes 4 s, the gap between 13 and 14 is as wide as 4 holes) and as
// the web preview draws it (nabweb-rs/static/nabweb/nabz/nabz.js,
// drawEar): a turn of 20 sectors, 17 notches (the driver's holes,
// positions 0-16) one sector apart, except the gap, 4 sectors wide.
/// Sectors of a turn.
const SECTORS: u64 = 20;
/// A turn of the model, in ms (tagtagtag-ears.c).
const SIMULATED_TURN_MS: u64 = 4000;
/// A turn of a real motor, in ms, for the observers' estimate: measured on
/// a TagTagTag, 3.83 s for 17 sectors and 2.25 s for 10, about 225 ms a
/// sector.
const DRIVER_TURN_MS: u64 = 4500;
/// One sector of the model: its turn over the sectors (200 ms).
const SECTOR: Duration = Duration::from_millis(SIMULATED_TURN_MS / SECTORS);
/// Notches of a turn, the driver's holes (NUM_HOLES).
const NOTCHES: u8 = 17;
/// The notch before the gap, going forward; where a detection going
/// backward finds the position.
const BEFORE_THE_GAP: u8 = 13;
/// The notch after it, where a detection going forward finds the position.
const AFTER_THE_GAP: u8 = BEFORE_THE_GAP + 1;
/// Sectors of the gap, from 13 to 14.
const GAP: u32 = 4;
/// The most notches a detection turns after the gap: beyond, the driver
/// goes the other way round (irq_handler_detecting, "Minimize movement").
const SHORTER_WAY: i16 = 9;

/// Sectors from a notch to the next one in a direction.
fn sectors(notch: u8, direction: u8) -> u32 {
    let into_the_gap = if direction == BACKWARD {
        AFTER_THE_GAP
    } else {
        BEFORE_THE_GAP
    };
    if notch == into_the_gap { GAP } else { 1 }
}

/// The next notch in a direction.
fn next(notch: u8, direction: u8) -> u8 {
    if direction == BACKWARD {
        (notch + NOTCHES - 1) % NOTCHES
    } else {
        (notch + 1) % NOTCHES
    }
}

/// The notches of a detection from `from`, as the driver's
/// (transition_to_detecting, irq_handler_detecting): in `direction` until
/// the gap is passed, where the position is found, then to `target` (0-16;
/// beyond, modulo a turn) the same way, or the other way if that takes
/// more than [`SHORTER_WAY`] notches.
///
/// Going backward, the ear crosses the gap from 14 to 13, but the driver
/// takes the position as 14 either way (`transition_to_running(priv,
/// NUM_HOLES - EARS_OFFZERO, …)`), which would leave the ear a notch away
/// from `target`: the model counts from 13, where the ear is, and ends at
/// `target`. The driver's backward count is to be checked on a real rabbit.
fn detection(from: u8, target: u8, direction: u8) -> [i16; 2] {
    let turn = i16::from(NOTCHES);
    let (from, target) = (i16::from(from), i16::from(target));
    let (to_the_gap, to_the_target) = if direction == BACKWARD {
        (
            -((from - i16::from(AFTER_THE_GAP)).rem_euclid(turn) + 1),
            (target - i16::from(BEFORE_THE_GAP)).rem_euclid(turn) - turn,
        )
    } else {
        (
            (i16::from(BEFORE_THE_GAP) - from).rem_euclid(turn) + 1,
            (target - i16::from(AFTER_THE_GAP)).rem_euclid(turn),
        )
    };
    let to_the_target = match to_the_target {
        delta if delta > SHORTER_WAY => delta - turn,
        delta if delta < -SHORTER_WAY => delta + turn,
        delta => delta,
    };
    [to_the_gap, to_the_target]
}

/// The estimated move of an ear, for the observers: where it stops (its
/// target, 0-16), when, and which way it turns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Motion {
    target: u8,
    end: Instant,
    backward: bool,
}

impl Motion {
    fn rest(target: u8) -> Self {
        Self {
            target,
            end: Instant::now(),
            backward: false,
        }
    }

    /// The estimate after a command the driver accepted, from this one.
    /// It starts from the previous target, as the driver takes a command
    /// once the move under way is over (to be checked on a real rabbit).
    /// "?" changes nothing (its answer may); nor does "!", which only
    /// turns an ear whose position is unknown (no estimate then).
    fn command(self, bytes: &[u8]) -> Self {
        let start = Move::rest(self.target);
        match bytes {
            [b'>', target] => start.go(*target, FORWARD).driver_motion(),
            [b'<', target] => start.go(*target, BACKWARD).driver_motion(),
            [b'+', steps] => start.by(*steps, FORWARD).driver_motion(),
            [b'-', steps] => start.by(*steps, BACKWARD).driver_motion(),
            [b'.'] => Self::rest(self.target),
            _ => self,
        }
    }

    /// The estimate after a command from an unknown position (moved by
    /// hand): the driver detects the position first, then goes to the
    /// target, so a ">" or "<" to 0-16 is estimated as a turn ending
    /// there. Moves by notches, or beyond 16, stay unknown.
    fn from_unknown(bytes: &[u8]) -> Option<Self> {
        let (target, backward) = match bytes {
            [b'>', target] => (*target, false),
            [b'<', target] => (*target, true),
            _ => return None,
        };
        (target <= MAX_POSITION).then(|| Self {
            target,
            end: Instant::now() + Duration::from_millis(DRIVER_TURN_MS),
            backward,
        })
    }

    /// `{"target": 0-16, "remaining_ms": ms}`: the time left, negative
    /// going backward, so that an observer joining during a move catches
    /// up, the right way round.
    pub fn to_json(self) -> serde_json::Value {
        let remaining = self.end.saturating_duration_since(Instant::now());
        let ms = i64::try_from(remaining.as_millis()).unwrap_or_default();
        serde_json::json!({"target": self.target, "remaining_ms": if self.backward { -ms } else { ms }})
    }
}

/// A move of a simulated ear from `from`, begun at `began`: the notches of
/// each leg, forward if positive (a detection has two, other moves one; at
/// rest, none).
#[derive(Clone, Copy)]
struct Move {
    from: u8,
    legs: [i16; 2],
    began: Instant,
    /// From when the driver knows the position: None from a move by hand
    /// until a detection, then the instant it passes the gap.
    known_from: Option<Instant>,
}

impl Move {
    fn rest(position: u8) -> Move {
        Move {
            from: position,
            legs: [0, 0],
            began: Instant::now(),
            known_from: Some(Instant::now()),
        }
    }

    fn driver_motion(self) -> Motion {
        self.motion(Duration::from_millis(DRIVER_TURN_MS / SECTORS))
    }

    fn motion(self, sector: Duration) -> Motion {
        let (target, end) = self
            .notches(sector)
            .last()
            .unwrap_or((self.from, self.began));
        let [first, second] = self.legs;
        Motion {
            target,
            end,
            backward: if second == 0 { first < 0 } else { second < 0 },
        }
    }

    fn go(self, position: u8, direction: u8) -> Self {
        if self.known_from.is_none() {
            return self.detecting(position, direction);
        }
        let delta = i16::from(position) - i16::from(self.from);
        let turn = i16::from(NOTCHES);
        let delta = match direction {
            BACKWARD if delta > 0 => delta - turn,
            BACKWARD => delta,
            _ if delta < 0 => delta + turn,
            _ => delta,
        };
        Self {
            legs: [delta, 0],
            ..self
        }
    }

    fn by(self, delta: u8, direction: u8) -> Self {
        let delta = i16::from(delta);
        let delta = if direction == BACKWARD { -delta } else { delta };
        Self {
            legs: [delta, 0],
            ..self
        }
    }

    /// Whether the driver knows the position at `now`.
    fn known(self, now: Instant) -> bool {
        self.known_from.is_some_and(|from| from <= now)
    }

    /// A detection from where the ear is to `target`, in `direction`: the
    /// position is known at the end of the first leg, past the gap.
    fn detecting(self, target: u8, direction: u8) -> Move {
        let detection = Move {
            legs: detection(self.from, target, direction),
            ..self
        };
        let past_the_gap = detection
            .notches(SECTOR)
            .nth(usize::from(detection.legs[0].unsigned_abs()))
            .map(|(_, at)| at);
        Move {
            known_from: past_the_gap,
            ..detection
        }
    }

    /// The notches of the move, from the first, with when each is reached.
    fn notches(self, sector: Duration) -> impl Iterator<Item = (u8, Instant)> {
        let steps = self.legs.into_iter().flat_map(|leg| {
            let direction = if leg < 0 { BACKWARD } else { FORWARD };
            std::iter::repeat_n(direction, usize::from(leg.unsigned_abs()))
        });
        let start = (self.from, self.began);
        std::iter::once(start).chain(steps.scan(start, move |(notch, at), direction| {
            *at += sector * sectors(*notch, direction);
            *notch = next(*notch, direction);
            Some((*notch, *at))
        }))
    }

    /// The last notch passed at `now`.
    fn position(self, now: Instant) -> u8 {
        self.notches(SECTOR)
            .take_while(|&(_, at)| at <= now)
            .last()
            .map_or(self.from, |(notch, _)| notch)
    }

    /// Where and when the ear arrives.
    fn arrival(self) -> (u8, Instant) {
        self.notches(SECTOR)
            .last()
            .unwrap_or((self.from, self.began))
    }
}

/// The model of the ears: the last move of each, their positions computed
/// when asked (no thread, no timer).
struct Simulated {
    moves: Mutex<[Move; 2]>,
    /// Receives the ear moved by hand.
    moved: tokio::sync::mpsc::UnboundedSender<usize>,
}

impl Simulated {
    /// Replaces the move of an ear by `then(rest)` once its move under way
    /// has ended (the driver takes no command before): `rest` is the ear
    /// at rest where it arrived, from now.
    async fn start(&self, ear: usize, then: impl FnOnce(Move) -> Move) {
        loop {
            let end = {
                let mut moves = lock(&self.moves);
                let (from, end) = moves[ear].arrival();
                let now = Instant::now();
                if end <= now {
                    moves[ear] = then(Move {
                        from,
                        legs: [0, 0],
                        began: now,
                        known_from: moves[ear].known_from,
                    });
                    return;
                }
                end
            };
            tokio::time::sleep_until(end).await;
        }
    }

    /// As the driver counts (goto_forward, goto_backward): the difference,
    /// give or take a turn to go the way asked, but only once, so that
    /// backward beyond 16 may go forward. From an unknown position, a
    /// detection first, the way asked.
    async fn go(&self, ear: usize, position: u8, direction: u8) {
        self.start(ear, |rest| rest.go(position, direction)).await;
    }

    /// Notches counted from the position, known or not (it stays so).
    async fn move_by(&self, ear: usize, delta: u8, direction: u8) {
        self.start(ear, |rest| rest.by(delta, direction)).await;
    }

    async fn move_by_hand(&self, ear: usize, position: u8) {
        self.start(ear, |rest| Move {
            from: position,
            known_from: None,
            ..rest
        })
        .await;
        let _ = self.moved.send(ear);
    }

    /// As the driver's "!": a detection forward of each ear whose position
    /// is unknown, back to where it was, then the positions.
    async fn detect_positions(&self) -> (Option<u8>, Option<u8>) {
        for ear in [LEFT, RIGHT] {
            self.start(ear, |rest| {
                if rest.known_from.is_some() {
                    return rest;
                }
                rest.detecting(rest.from, FORWARD)
            })
            .await;
        }
        self.positions().await
    }

    /// As the driver's "#": both ears forget their position, which the
    /// next "<" or ">" finds again by a detection (the model does not turn
    /// for the test itself).
    async fn home(&self) {
        for ear in [LEFT, RIGHT] {
            self.start(ear, |rest| Move {
                known_from: None,
                ..rest
            })
            .await;
        }
    }

    async fn wait(&self) {
        let end = {
            let moves = lock(&self.moves);
            moves[LEFT].arrival().1.max(moves[RIGHT].arrival().1)
        };
        tokio::time::sleep_until(end).await;
    }

    /// As the driver's: once the motors stopped.
    async fn positions(&self) -> (Option<u8>, Option<u8>) {
        self.wait().await;
        self.positions_now()
    }

    /// The notch each ear is passing, where the driver would give its last
    /// answer, from before the move: the model knows better. None while
    /// the position is unknown, during a detection until the gap too.
    fn positions_now(&self) -> (Option<u8>, Option<u8>) {
        let now = Instant::now();
        let moves = lock(&self.moves);
        let position = |ear: usize| moves[ear].known(now).then(|| moves[ear].position(now));
        (position(LEFT), position(RIGHT))
    }
}

#[cfg(test)]
impl Ears {
    /// The driver's ears on the given files (None: a broken ear), at the
    /// given positions, without reader threads.
    pub fn driver_for_tests(files: [Option<File>; 2], positions: [Option<u8>; 2]) -> Ears {
        Ears {
            motors: Motors::Driver(tests::driver(files, positions)),
        }
    }

    /// The same, as a driver before 1.1 (no "#").
    pub fn old_driver_for_tests(files: [Option<File>; 2], positions: [Option<u8>; 2]) -> Ears {
        Ears {
            motors: Motors::Driver(tests::driver_of(files, positions, false)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The driver on these files (None: a broken ear), at these positions,
    /// without reader threads: the tests give the answers.
    pub(super) fn driver(files: [Option<File>; 2], positions: [Option<u8>; 2]) -> Driver {
        driver_of(files, positions, true)
    }

    /// The same, `homes` telling whether the driver takes "#".
    pub(super) fn driver_of(
        files: [Option<File>; 2],
        positions: [Option<u8>; 2],
        homes: bool,
    ) -> Driver {
        Driver {
            inner: Arc::new(Inner {
                broken: files.each_ref().map(|file| AtomicBool::new(file.is_none())),
                files: Mutex::new(files),
                ears: Mutex::new(positions.map(|position| EarState {
                    position,
                    motion: position.map(Motion::rest),
                })),
                answers: [AtomicU64::new(0), AtomicU64::new(0)],
                answered: [Notify::new(), Notify::new()],
                homes,
            }),
        }
    }

    /// A device that takes every command.
    fn sink() -> Option<File> {
        tempfile::tempfile().ok()
    }

    fn motion(driver: &Driver, ear: usize) -> Option<Motion> {
        lock(&driver.inner.ears)[ear].motion
    }

    fn hand() -> tokio::sync::mpsc::UnboundedSender<usize> {
        tokio::sync::mpsc::unbounded_channel().0
    }

    /// An answer during the estimated move gives the position, but keeps
    /// the target; once the move is over, the same position at rest
    /// changes nothing, another one becomes the rest.
    #[tokio::test(start_paused = true)]
    async fn driver_answer_during_move_keeps_destination() {
        let driver = driver([sink(), None], [Some(0), Some(0)]);
        Driver::write(&driver.inner, &[(LEFT, vec![b'>', 10])]);
        let moving = motion(&driver, LEFT);
        assert_eq!(
            moving.map(Motion::to_json),
            Some(serde_json::json!({"target": 10, "remaining_ms": 2250}))
        );
        tokio::time::advance(Duration::from_millis(1000)).await;
        driver.inner.received(LEFT, 5, &hand());
        assert_eq!(driver.last_positions(), (Some(5), Some(0)));
        assert_eq!(motion(&driver, LEFT), moving);
        tokio::time::advance(Duration::from_millis(1500)).await;
        driver.inner.received(LEFT, 10, &hand());
        assert_eq!(motion(&driver, LEFT), moving);
        assert_eq!(
            moving.map(|m| m.to_json()["remaining_ms"].clone()),
            Some(0.into())
        );
        driver.inner.received(LEFT, 9, &hand());
        assert_eq!(motion(&driver, LEFT).map(|m| m.target), Some(9));
        assert_eq!(driver.inner.answers[LEFT].load(Ordering::SeqCst), 3);
    }

    /// Moved by hand, an ear has no estimate; a move by notches keeps it
    /// so, a ">" or "<" to 0-16 estimates a turn to its target.
    #[test]
    fn driver_motion_revives_after_hand_move() {
        let (moved, mut ears_moved) = tokio::sync::mpsc::unbounded_channel();
        let driver = driver([sink(), sink()], [Some(3), Some(3)]);
        for ear in [LEFT, RIGHT] {
            driver.inner.received(ear, b'm', &moved);
            assert_eq!(ears_moved.try_recv().ok(), Some(ear));
            assert_eq!(motion(&driver, ear), None);
        }
        Driver::write(
            &driver.inner,
            &[(LEFT, vec![b'+', 2]), (RIGHT, vec![b'<', 20])],
        );
        assert_eq!(motion(&driver, LEFT), None);
        assert_eq!(motion(&driver, RIGHT), None);
        Driver::write(
            &driver.inner,
            &[(LEFT, vec![b'>', 8]), (RIGHT, vec![b'<', 2])],
        );
        let target = |ear| motion(&driver, ear).map(|m| (m.target, m.backward));
        assert_eq!(target(LEFT), Some((8, false)));
        assert_eq!(target(RIGHT), Some((2, true)));
        // An unknown answer (0xFF) leaves the estimate under way.
        driver.inner.received(LEFT, 0xFF, &moved);
        assert_eq!(target(LEFT), Some((8, false)));
        assert_eq!(driver.last_positions().0, None);
    }

    /// A refused command changes no estimate.
    #[test]
    fn driver_write_updates_motion_only_on_success() -> std::io::Result<()> {
        let file = tempfile::NamedTempFile::new()?;
        let read_only = File::open(file.path())?;
        let driver = driver([Some(read_only), None], [Some(3), None]);
        let before = motion(&driver, LEFT);
        Driver::write(&driver.inner, &[(LEFT, vec![b'>', 8])]);
        assert_eq!(motion(&driver, LEFT), before);
        Ok(())
    }

    /// "#" from 1.1 on: an absent version (before 1.1), an older one or
    /// one that does not read as "major.minor" never get it.
    #[test]
    fn home_from_driver_1_1() {
        for version in ["1.1", "1.1\n", "1.2", "1.10", "2.0", "1.1.3"] {
            assert!(takes_home(Some(version)), "{version}");
        }
        for version in ["1.0", "0.9", "1", "", "un.deux", "1.x", " \n"] {
            assert!(!takes_home(Some(version)), "{version}");
        }
        assert!(!takes_home(None));
    }

    /// "#" goes to both ears and forgets their estimates; an older driver
    /// gets nothing (it would refuse it), and no ear breaks.
    #[tokio::test]
    async fn home_only_to_a_driver_that_takes_it() -> std::io::Result<()> {
        for homes in [true, false] {
            let devices = [
                tempfile::NamedTempFile::new()?,
                tempfile::NamedTempFile::new()?,
            ];
            let driver = driver_of(
                [Some(devices[0].reopen()?), Some(devices[1].reopen()?)],
                [Some(3), Some(4)],
                homes,
            );
            driver.home().await;
            for (ear, device) in devices.iter().enumerate() {
                let written = std::fs::read(device.path())?;
                if homes {
                    assert_eq!(written, b"#", "{ear}");
                    assert_eq!(motion(&driver, ear), None, "{ear}");
                    assert_eq!(lock(&driver.inner.ears)[ear].position, None, "{ear}");
                } else {
                    assert!(written.is_empty(), "{ear}");
                    assert!(motion(&driver, ear).is_some(), "{ear}");
                }
                assert!(!driver.is_broken(ear), "{ear}");
            }
            // The answer that follows the search gives the estimate back.
            driver.inner.received(LEFT, 0, &hand());
            assert_eq!(motion(&driver, LEFT).map(|m| m.target), Some(0));
        }
        Ok(())
    }

    /// The model forgets the positions, then finds them again by the
    /// detection of the next move.
    #[tokio::test(start_paused = true)]
    async fn simulated_home_forgets_then_detects() {
        let ears = Ears::simulated(hand());
        assert!(ears.can_home());
        ears.home().await;
        assert_eq!(ears.positions_now().await, (None, None));
        ears.move_both(0, 0).await;
        assert_eq!(ears.positions().await, (Some(0), Some(0)));
    }

    /// A broken device: no position, no estimate, for good.
    #[test]
    fn a_broken_ear_has_no_estimate() {
        let driver = driver([sink(), sink()], [Some(3), Some(4)]);
        driver.inner.broke(LEFT);
        assert!(driver.is_broken(LEFT));
        assert_eq!(motion(&driver, LEFT), None);
        assert_eq!(driver.last_positions(), (None, Some(4)));
        Driver::write(&driver.inner, &[(LEFT, vec![b'>', 8])]);
        assert_eq!(motion(&driver, LEFT), None);
    }

    /// Ears without devices, with known positions.
    fn ears(left: u8, right: u8) -> Driver {
        driver([None, None], [Some(left), Some(right)])
    }

    /// While a command holds the ears, the status does not wait for it.
    #[tokio::test]
    #[expect(
        clippy::await_holding_lock,
        reason = "the lock held stands for a move in progress"
    )]
    async fn positions_now_during_a_move() {
        let ears = ears(3, 12);
        let held = lock(&ears.inner.files);
        let answer = tokio::time::timeout(Duration::from_millis(50), ears.positions_now()).await;
        drop(held);
        assert_eq!(answer.ok(), Some((Some(3), Some(12))));
    }

    /// Just after a command (an `ears` packet), the status gives where the
    /// ears go, at once and without asking the driver, even if it answered
    /// "unknown" on the way; after the move too while the ears are held,
    /// not the answer of before the move. Moved by hand: unknown.
    #[tokio::test(start_paused = true)]
    #[expect(
        clippy::await_holding_lock,
        reason = "the lock held stands for a command in progress"
    )]
    async fn positions_now_give_where_the_ears_go() -> std::io::Result<()> {
        let device = tempfile::NamedTempFile::new()?;
        let driver = driver([Some(device.reopen()?), sink()], [Some(0), Some(0)]);
        Driver::write(&driver.inner, &[(LEFT, vec![b'>', 10])]);
        let answer = tokio::time::timeout(Duration::from_millis(1), driver.positions_now()).await;
        assert_eq!(answer.ok(), Some((Some(10), Some(0))));
        assert_eq!(std::fs::read(device.path())?, [b'>', 10], "no query");
        driver.inner.received(LEFT, 0xFF, &hand());
        assert_eq!(driver.positions_now().await, (Some(10), Some(0)));
        tokio::time::advance(Duration::from_millis(3000)).await;
        let held = lock(&driver.inner.files);
        let answer = tokio::time::timeout(Duration::from_millis(1), driver.positions_now()).await;
        assert_eq!(answer.ok(), Some((Some(10), Some(0))));
        assert_eq!(driver.last_positions(), (None, Some(0)));
        driver.inner.received(LEFT, b'm', &hand());
        let answer = tokio::time::timeout(Duration::from_millis(1), driver.positions_now()).await;
        drop(held);
        assert_eq!(answer.ok(), Some((None, Some(0))));
        Ok(())
    }

    /// Without a move, and with a poisoned lock: the positions, at once.
    #[tokio::test]
    #[expect(clippy::panic, reason = "a panic poisons the lock")]
    async fn positions_now_without_a_move() {
        let ears = ears(3, 12);
        let answer = tokio::time::timeout(4 * ANSWER_TIMEOUT, ears.positions_now()).await;
        assert_eq!(answer.ok(), Some((Some(3), Some(12))));
        let poisoner = ears.clone();
        let _ = std::thread::spawn(move || {
            let _held = poisoner.inner.files.lock();
            panic!("poisons the lock");
        })
        .join();
        let answer = tokio::time::timeout(4 * ANSWER_TIMEOUT, ears.positions_now()).await;
        assert_eq!(answer.ok(), Some((Some(3), Some(12))));
    }

    /// The model, both ears at 0.
    fn model() -> Ears {
        let (moved, _) = tokio::sync::mpsc::unbounded_channel();
        Ears::simulated(moved)
    }

    /// Waits for the ears, returning the time taken.
    async fn waited(ears: &Ears) -> Duration {
        let began = Instant::now();
        ears.wait().await;
        began.elapsed()
    }

    /// A move takes a sector per notch, and is under way meanwhile; the
    /// model is never broken.
    #[tokio::test(start_paused = true)]
    async fn a_move_takes_a_sector_per_notch() {
        let ears = model();
        ears.go(LEFT, 5, FORWARD).await;
        tokio::time::advance(SECTOR * 5 / 2).await;
        assert_eq!(ears.positions_now().await, (Some(2), Some(0)));
        tokio::time::advance(SECTOR * 5 / 2).await;
        let (left, _) = ears.positions_now().await;
        assert_eq!(ears.status(LEFT, left), "ok (position=5)");
        assert_eq!(waited(&ears).await, Duration::ZERO);
    }

    #[tokio::test(start_paused = true)]
    async fn visual_motion_tracks_direction_gap_and_full_turns() {
        let motion = Motion::rest(13).command(&[b'>', 14]);
        assert_eq!(
            motion.to_json(),
            serde_json::json!({"target":14, "remaining_ms":900})
        );
        tokio::time::advance(SECTOR).await;
        assert_eq!(motion.to_json()["remaining_ms"], 700);
        let stopped = motion.command(b".");
        assert_eq!(stopped.to_json()["remaining_ms"], 0);
        let backward = stopped.command(&[b'-', 17]);
        assert_eq!(backward.to_json()["remaining_ms"], -4500);
        assert_eq!(backward.to_json()["target"], 14);
        // A turn forward, from 14 back to 14: 20 sectors of 225 ms.
        let forward = stopped.command(&[b'+', 17]);
        assert_eq!(
            forward.to_json(),
            serde_json::json!({"target":14, "remaining_ms":4500})
        );
        // "<" from 14 to 13, through the gap backward: its 4 sectors.
        let through = stopped.command(&[b'<', 13]);
        assert_eq!(
            through.to_json(),
            serde_json::json!({"target":13, "remaining_ms":-900})
        );
        // "?" and "!" leave the estimate as it is.
        assert_eq!(through.command(b"?"), through);
        assert_eq!(through.command(b"!"), through);
    }

    /// Waiting ends when both ears are there.
    #[tokio::test(start_paused = true)]
    async fn wait_ends_when_both_are_there() {
        let ears = model();
        ears.go(LEFT, 3, FORWARD).await;
        ears.go(RIGHT, 8, FORWARD).await;
        assert_eq!(waited(&ears).await, SECTOR * 8);
        assert_eq!(ears.positions_now().await, (Some(3), Some(8)));
    }

    /// The positions wait for the end of the move, as the driver's.
    #[tokio::test(start_paused = true)]
    async fn positions_wait_for_the_end_of_the_move() {
        let ears = model();
        ears.go(RIGHT, 4, BACKWARD).await;
        let began = Instant::now();
        assert_eq!(ears.positions().await, (Some(0), Some(4)));
        // 13 notches back, one of them across the gap.
        assert_eq!(began.elapsed(), SECTOR * (13 + 3));
        ears.move_both(2, 1).await;
        assert_eq!(ears.detect_positions().await, (Some(2), Some(1)));
    }

    /// A command waits for the move under way, as the driver takes none
    /// before, and starts where it arrives.
    #[tokio::test(start_paused = true)]
    async fn a_command_waits_for_the_move_under_way() {
        let ears = model();
        ears.move_by(LEFT, 5, FORWARD).await;
        tokio::time::advance(SECTOR * 2).await;
        let began = Instant::now();
        ears.move_by(LEFT, 5, FORWARD).await;
        assert_eq!(began.elapsed(), SECTOR * 3);
        assert_eq!(waited(&ears).await, SECTOR * 5);
        assert_eq!(ears.positions_now().await, (Some(10), Some(0)));
        ears.go(LEFT, 12, FORWARD).await;
        let began = Instant::now();
        ears.go(LEFT, 3, FORWARD).await;
        assert_eq!(began.elapsed(), SECTOR * 2);
        // 12 to 3: 8 notches, one of them across the gap.
        assert_eq!(waited(&ears).await, SECTOR * (8 + 3));
        assert_eq!(ears.positions_now().await, (Some(3), Some(0)));
    }

    /// Between 13 and 14, the gap: 4 sectors, a turn being 20 of them.
    #[tokio::test(start_paused = true)]
    async fn the_gap_between_13_and_14() {
        let ears = model();
        ears.go(LEFT, 13, FORWARD).await;
        assert_eq!(waited(&ears).await, SECTOR * 13);
        ears.go(LEFT, 14, FORWARD).await;
        tokio::time::advance(SECTOR * 3).await;
        assert_eq!(ears.positions_now().await, (Some(13), Some(0)));
        assert_eq!(waited(&ears).await, SECTOR);
        ears.go(LEFT, 13, BACKWARD).await;
        assert_eq!(waited(&ears).await, SECTOR * 4);
        ears.go(LEFT, 13, FORWARD).await;
        assert_eq!(waited(&ears).await, Duration::ZERO);
    }

    /// Beyond 16, as the driver counts: the difference with the current
    /// position, give or take a turn, only once.
    #[tokio::test(start_paused = true)]
    async fn beyond_16_as_the_driver_counts() {
        let ears = model();
        // From 0, 17 forward: a turn.
        ears.go(LEFT, 17, FORWARD).await;
        assert_eq!(waited(&ears).await, SECTOR * 20);
        // From 0, 36 backward: 36 less a turn, 19 notches forward.
        ears.go(LEFT, 36, BACKWARD).await;
        assert_eq!(waited(&ears).await, SECTOR * (20 + 2));
        assert_eq!(ears.positions_now().await, (Some(2), Some(0)));
        // From 5, 20 forward: 15 notches, not a turn more.
        ears.go(RIGHT, 5, FORWARD).await;
        ears.wait().await;
        ears.go(RIGHT, 20, FORWARD).await;
        assert_eq!(waited(&ears).await, SECTOR * (15 + 3));
        assert_eq!(ears.positions_now().await, (Some(2), Some(3)));
        // From 2, 17 backward: 2 notches back, to 0.
        ears.go(LEFT, 17, BACKWARD).await;
        assert_eq!(waited(&ears).await, SECTOR * 2);
        assert_eq!(ears.positions_now().await, (Some(0), Some(3)));
    }

    /// A move by notches, through 0 both ways.
    #[tokio::test(start_paused = true)]
    async fn move_by_notches() {
        let ears = model();
        ears.move_by(RIGHT, 2, BACKWARD).await;
        assert_eq!(waited(&ears).await, SECTOR * 2);
        assert_eq!(ears.positions_now().await, (Some(0), Some(15)));
        ears.move_by(RIGHT, 3, FORWARD).await;
        assert_eq!(waited(&ears).await, SECTOR * 3);
        assert_eq!(ears.positions_now().await, (Some(0), Some(1)));
    }

    /// Moved by hand, an ear is at an unknown position, as the driver's,
    /// and its move is told; a move by notches keeps it unknown, but moves
    /// the ear, which the detection then finds where it is.
    #[tokio::test(start_paused = true)]
    async fn a_hand_makes_the_position_unknown() {
        let (moved, mut ears_moved) = tokio::sync::mpsc::unbounded_channel();
        let ears = Ears::simulated(moved);
        ears.move_by_hand(LEFT, 5).await;
        assert_eq!(ears_moved.try_recv().ok(), Some(LEFT));
        let (left, _) = ears.positions_now().await;
        assert_eq!(ears.status(LEFT, left), "ok (position unknown)");
        ears.move_by(LEFT, 2, FORWARD).await;
        assert_eq!(waited(&ears).await, SECTOR * 2);
        assert_eq!(ears.positions().await, (None, Some(0)));
        let began = Instant::now();
        assert_eq!(ears.detect_positions().await, (Some(7), Some(0)));
        // From 7: 7 notches to 14 (the gap last), 7 back to 7 (the gap
        // first), a turn.
        assert_eq!(began.elapsed(), SECTOR * ((6 + 4) + (4 + 6)));
    }

    /// No hand during a move, as the driver sees none: it waits for the
    /// end of the move.
    #[tokio::test(start_paused = true)]
    async fn a_hand_waits_for_the_end_of_a_move() {
        let ears = model();
        ears.go(RIGHT, 5, FORWARD).await;
        let began = Instant::now();
        ears.move_by_hand(RIGHT, 9).await;
        assert_eq!(began.elapsed(), SECTOR * 5);
        assert_eq!(ears.positions_now().await, (Some(0), None));
    }

    /// A detection turns forward until the gap is passed, then to the
    /// position, forward if it is 9 notches away at most, else backward.
    #[tokio::test(start_paused = true)]
    async fn a_detection_passes_the_gap() {
        let ears = model();
        // From 13: the gap, then back across it.
        ears.move_by_hand(LEFT, 13).await;
        // From 10: 4 notches to 14, 4 back, the gap each way.
        ears.move_by_hand(RIGHT, 10).await;
        let began = Instant::now();
        assert_eq!(ears.detect_positions().await, (Some(13), Some(10)));
        assert_eq!(began.elapsed(), SECTOR * (3 + 4 + 4 + 3));
        // From 5: 9 notches to 14, 8 forward to 5, a turn.
        ears.move_by_hand(LEFT, 5).await;
        let began = Instant::now();
        assert_eq!(ears.detect_positions().await, (Some(5), Some(10)));
        assert_eq!(began.elapsed(), SECTOR * 20);
        // From 14: 17 notches to 14 again, a turn, and no more.
        ears.move_by_hand(RIGHT, 14).await;
        let began = Instant::now();
        assert_eq!(ears.detect_positions().await, (Some(5), Some(14)));
        assert_eq!(began.elapsed(), SECTOR * 20);
        // Known positions: no detection.
        assert_eq!(waited(&ears).await, Duration::ZERO);
        let began = Instant::now();
        ears.detect_positions().await;
        assert_eq!(began.elapsed(), Duration::ZERO);
    }

    /// From an unknown position, a "go" forward detects first, as "!",
    /// then goes to the position from the gap.
    #[tokio::test(start_paused = true)]
    async fn go_forward_from_an_unknown_position_detects() {
        let ears = model();
        ears.move_by_hand(LEFT, 2).await;
        ears.go(LEFT, 8, FORWARD).await;
        // 2 to 14 (12 notches, the gap last), then 8 is 11 forward, more
        // than 9: 6 back to 8 (the gap first).
        assert_eq!(waited(&ears).await, SECTOR * ((11 + 4) + (4 + 5)));
        assert_eq!(ears.positions_now().await, (Some(8), Some(0)));
    }

    /// From an unknown position, a "go" backward detects backward: until
    /// the gap is crossed, from 14 to 13, then to the position, backward if
    /// it is 9 notches away at most, else forward.
    #[tokio::test(start_paused = true)]
    async fn go_backward_from_an_unknown_position_detects_backward() {
        let ears = model();
        ears.move_by_hand(LEFT, 2).await;
        ears.go(LEFT, 8, BACKWARD).await;
        // 2 to 13 backward (6 notches, the gap last), then 5 back to 8.
        assert_eq!(waited(&ears).await, SECTOR * ((5 + 4) + 5));
        assert_eq!(ears.positions_now().await, (Some(8), Some(0)));
        ears.move_by_hand(RIGHT, 5).await;
        ears.go(RIGHT, 2, BACKWARD).await;
        // 5 to 13 backward (9 notches, the gap last), then 2 is 11 back,
        // more than 9: 6 forward to 2 (the gap first).
        assert_eq!(waited(&ears).await, SECTOR * ((8 + 4) + (4 + 5)));
        assert_eq!(ears.positions_now().await, (Some(8), Some(2)));
    }

    /// During a detection, the position is unknown until the gap is
    /// passed, at the end of the first leg, then known.
    #[tokio::test(start_paused = true)]
    async fn the_position_is_known_past_the_gap() {
        let ears = model();
        ears.move_by_hand(LEFT, 2).await;
        ears.go(LEFT, 8, FORWARD).await;
        // 2 to 14: 11 notches, then the gap, 4 sectors.
        tokio::time::advance(SECTOR * (11 + 3)).await;
        let (left, _) = ears.positions_now().await;
        assert_eq!(ears.status(LEFT, left), "ok (position unknown)");
        tokio::time::advance(SECTOR).await;
        assert_eq!(ears.positions_now().await, (Some(14), Some(0)));
        assert_eq!(ears.positions().await, (Some(8), Some(0)));
    }
}
