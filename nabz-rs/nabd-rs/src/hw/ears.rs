//! Ears: /dev/ear0 (left) and /dev/ear1 (right), tagtagtag-ears driver
//! (pynab: nabd/ears_dev.py).
//!
//! Commands, one byte and sometimes an argument: ">"/"<" + position (go
//! forward/backward), "+"/"-" + delta (move), "?" (position), "!" (detect),
//! "." (blocks until the motor stops). The driver answers asynchronously:
//! a position byte, 0xFF (unknown) or "m" (moved by hand). A reader thread
//! per ear takes these answers. An ear whose device fails is broken.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, TryLockError};
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::Instant;

pub const LEFT: usize = 0;
pub const RIGHT: usize = 1;
pub const FORWARD: u8 = 0;
pub const BACKWARD: u8 = 1;
/// Longest wait for the answer to a position query.
const ANSWER_TIMEOUT: Duration = Duration::from_millis(200);

struct Inner {
    /// Writing side of each ear (None: broken); one operation at a time.
    files: Mutex<[Option<File>; 2]>,
    positions: Mutex<[Option<u8>; 2]>,
    /// Position answers received, per ear (a query waits for its own).
    answers: [AtomicU64; 2],
    /// Wakes the queries up: an answer came, or the ear broke.
    answered: [Notify; 2],
    broken: [AtomicBool; 2],
}

#[derive(Clone)]
pub struct Ears {
    inner: Arc<Inner>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Ears {
    /// Opens the ears; `moved` receives the ear moved by hand.
    pub fn open(moved: tokio::sync::mpsc::UnboundedSender<usize>) -> Ears {
        let inner = Arc::new(Inner {
            files: Mutex::new([None, None]),
            positions: Mutex::new([None, None]),
            answers: [AtomicU64::new(0), AtomicU64::new(0)],
            answered: [Notify::new(), Notify::new()],
            broken: [AtomicBool::new(true), AtomicBool::new(true)],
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
                                        Ok(1) => match byte[0] {
                                            b'm' => {
                                                let _ = moved.send(ear);
                                            }
                                            answer => {
                                                lock(&inner.positions)[ear] =
                                                    (answer != 0xFF).then_some(answer);
                                                inner.answers[ear].fetch_add(1, Ordering::SeqCst);
                                                inner.answered[ear].notify_waiters();
                                            }
                                        },
                                        _ => {
                                            tracing::error!(ear, "ear declared broken");
                                            inner.broken[ear].store(true, Ordering::SeqCst);
                                            lock(&inner.files)[ear] = None;
                                            lock(&inner.positions)[ear] = None;
                                            inner.answered[ear].notify_waiters();
                                            return;
                                        }
                                    }
                                }
                            });
                }
                Err(error) => tracing::error!(ear, %error, "ear apparently broken"),
            }
        }
        Ears { inner }
    }

    pub fn is_broken(&self, ear: usize) -> bool {
        self.inner.broken[ear].load(Ordering::SeqCst)
    }

    /// Writes commands to ears (blocking, under the lock): (ear, bytes).
    fn write(inner: &Inner, commands: &[(usize, Vec<u8>)]) {
        let mut files = lock(&inner.files);
        for (ear, bytes) in commands {
            if let Some(file) = files[*ear].as_mut()
                && let Err(error) = file.write_all(bytes)
            {
                tracing::warn!(ear, %error, "ear command");
            }
        }
    }

    async fn run(&self, commands: Vec<(usize, Vec<u8>)>) {
        let inner = Arc::clone(&self.inner);
        let _ = tokio::task::spawn_blocking(move || Self::write(&inner, &commands)).await;
    }

    /// Goes to a position (0-16; more: extra turns). Returns before the end.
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

    /// Positions, without detection.
    pub async fn positions(&self) -> (Option<u8>, Option<u8>) {
        self.query(b'?').await
    }

    /// Positions for a status, without waiting for a move to end (up to
    /// about 6 s for a sleep or a wakeup): the last known positions while a
    /// command holds the ears (a "." blocks until the motors stop), or when
    /// the query does not answer at once (its own "." waits for a move
    /// started by `go`, which holds nothing).
    pub async fn positions_now(&self) -> (Option<u8>, Option<u8>) {
        if matches!(self.inner.files.try_lock(), Err(TryLockError::WouldBlock)) {
            return self.last_positions();
        }
        tokio::time::timeout(2 * ANSWER_TIMEOUT, self.positions())
            .await
            .unwrap_or_else(|_| self.last_positions())
    }

    /// The positions last answered by the driver.
    fn last_positions(&self) -> (Option<u8>, Option<u8>) {
        let positions = lock(&self.inner.positions);
        (positions[LEFT], positions[RIGHT])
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Ears without devices, with known positions.
    fn ears(left: u8, right: u8) -> Ears {
        Ears {
            inner: Arc::new(Inner {
                files: Mutex::new([None, None]),
                positions: Mutex::new([Some(left), Some(right)]),
                answers: [AtomicU64::new(0), AtomicU64::new(0)],
                answered: [Notify::new(), Notify::new()],
                broken: [AtomicBool::new(false), AtomicBool::new(false)],
            }),
        }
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
}
