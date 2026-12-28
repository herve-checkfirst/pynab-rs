//! The questions of nabz, one at a time: the next connection waits in the
//! queue of the socket (`Backlog=4`) while the chip calls. Two calls are at
//! least [`MIN_GAP`] apart, whatever the client asks: a safeguard for the
//! Wi-Fi, which shares the antenna (nabz itself spaces its questions more).
//! With no question for [`IDLE_EXIT`], the daemon ends; systemd starts it
//! again on the next one. It ends too when the controller was found off,
//! so that systemd powers it on before starting the daemon again; but not
//! when it was off from the start (`nabz-bt up` failed: no chip yet), which
//! would start the daemon again at every question, beyond the start limit
//! of systemd: then it answers "no-controller", and ends for a new power on
//! after [`RETRY_POWER_ON`] at the earliest.

use std::io::{self, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::{Duration, Instant};

use nabpresence::protocol::{Answer, Failure, MAX_LINE, Outcome, Question, parse_question};
use rustix::event::{PollFd, PollFlags, Timespec, poll};

use crate::link::Link;
use crate::probe::{self, Hci};

/// The least time between the end of a call and the start of the next one.
pub const MIN_GAP: Duration = nabpresence::protocol::DAEMON_GAP;
/// Without a question for this long, the daemon ends (socket activation).
pub const IDLE_EXIT: Duration = Duration::from_secs(600);
/// A controller off since the start is powered on again (the daemon ends)
/// at most this often: within the start limit of systemd (5 in 300 s).
pub const RETRY_POWER_ON: Duration = Duration::from_secs(300);

/// The time a client has to send its whole question, and to read the
/// answer.
pub const CLIENT_WAIT: Duration = Duration::from_secs(2);

/// When the last call ended.
#[derive(Debug, Default)]
pub struct Spacing {
    last_call: Option<Instant>,
}

impl Spacing {
    /// How long to wait at `now` before the next call.
    pub fn wait(&self, now: Instant) -> Duration {
        self.last_call
            .map(|end| (end + MIN_GAP).saturating_duration_since(now))
            .unwrap_or_default()
    }

    pub fn called(&mut self, at: Instant) {
        self.last_call = Some(at);
    }
}

/// A chip that may be found off (the real [`Link`]; never the fake one).
pub trait Chip: Hci {
    fn powered_off(&self) -> bool;
}

impl Chip for Link {
    fn powered_off(&self) -> bool {
        Link::powered_off(self)
    }
}

/// What a client told of the controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// Nothing new (no call, or a call that failed otherwise).
    Continue,
    /// The controller answered.
    Worked,
    /// The controller is off: systemd can power it on (`nabz-bt up`).
    PoweredOff,
}

/// After a call that found the controller off: end (to be powered on
/// again) if it worked since the start, or if the daemon has run for
/// [`RETRY_POWER_ON`].
pub fn stop_for_power(worked: bool, running_for: Duration) -> bool {
    worked || running_for >= RETRY_POWER_ON
}

/// A connection of a client.
pub trait Client: Read + Write {
    /// Still there (it did not close its end)?
    fn present(&self) -> bool;
    /// How long the next read may wait.
    fn set_wait(&mut self, wait: Duration) -> io::Result<()>;
}

impl Client for UnixStream {
    fn present(&self) -> bool {
        let mut fds = [PollFd::new(self, PollFlags::empty())];
        // HUP only when the client closed both ways: a half-closed client
        // (nc -N) still waits for its answer.
        let zero = Timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        match poll(&mut fds, Some(&zero)) {
            Ok(_) => !fds[0].revents().contains(PollFlags::HUP),
            Err(_) => false,
        }
    }

    fn set_wait(&mut self, wait: Duration) -> io::Result<()> {
        self.set_read_timeout(Some(wait.max(Duration::from_millis(1))))
    }
}

/// The question of `client`: one line, read within [`CLIENT_WAIT`] in all.
fn read_question<C: Client>(client: &mut C) -> io::Result<Vec<u8>> {
    let deadline = Instant::now() + CLIENT_WAIT;
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    while line.len() < MAX_LINE && line.last() != Some(&b'\n') {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        client.set_wait(left)?;
        match client.read(&mut byte)? {
            0 => break,
            _ => line.push(byte[0]),
        }
    }
    Ok(line)
}

/// Reads the question of `client`, probes (the chip opened by `open`, after
/// the spacing, unless the client left) or hides the rabbit (no call: no
/// spacing), and writes the answer. `speaker_on`: whether the speaker runs
/// now (see [`probe`]).
pub fn answer<C: Client, H: Chip>(
    client: &mut C,
    open: impl FnOnce() -> Result<H, Failure>,
    spacing: &mut Spacing,
    speaker_on: bool,
) -> io::Result<Next> {
    let line = read_question(client)?;
    let question = std::str::from_utf8(&line)
        .ok()
        .and_then(|line| line.strip_suffix('\n'))
        .and_then(parse_question);
    let address = match question {
        Some(Question::Probe(address)) => address,
        Some(Question::Hide) => {
            let (answer, next) = match open() {
                Ok(mut chip) => {
                    let answer = probe::hide(&mut chip, speaker_on);
                    let next = if chip.powered_off() {
                        Next::PoweredOff
                    } else {
                        Next::Continue
                    };
                    (answer, next)
                }
                Err(failure) => (Answer::Outcome(Outcome::Failed(failure)), Next::Continue),
            };
            if answer == Answer::Visible {
                // Nothing of a phone here: only the state of the chip.
                tracing::warn!("Bluetooth controller still visible after hiding it");
            }
            client.write_all(answer.line().as_bytes())?;
            return Ok(next);
        }
        None => {
            client.write_all(Answer::BadRequest.line().as_bytes())?;
            return Ok(Next::Continue);
        }
    };
    std::thread::sleep(spacing.wait(Instant::now()));
    if !client.present() {
        // Nobody to answer: no call.
        return Ok(Next::Continue);
    }
    let (outcome, next) = match open() {
        Ok(mut chip) => {
            let outcome = probe::probe(&mut chip, address, speaker_on);
            spacing.called(Instant::now());
            let next = if chip.powered_off() {
                Next::PoweredOff
            } else if matches!(outcome, Outcome::Present | Outcome::Absent) {
                Next::Worked
            } else {
                Next::Continue
            };
            (outcome, next)
        }
        Err(failure) => (Outcome::Failed(failure), Next::Continue),
    };
    client.write_all(Answer::Outcome(outcome).line().as_bytes())?;
    Ok(next)
}

/// Answers the connections of `listener` until none came for `idle`, or the
/// controller was found off. `speaker_on` is asked at each question.
pub fn serve<H: Chip>(
    listener: &UnixListener,
    mut open: impl FnMut() -> Result<H, Failure>,
    speaker_on: impl Fn() -> bool,
    idle: Duration,
) -> io::Result<()> {
    listener.set_nonblocking(true)?;
    let mut spacing = Spacing::default();
    let started = Instant::now();
    let mut worked = false;
    let idle = Timespec::try_from(idle).map_err(|_| io::ErrorKind::InvalidInput)?;
    loop {
        let mut fds = [PollFd::new(listener, PollFlags::IN)];
        match poll(&mut fds, Some(&idle)) {
            Ok(0) => return Ok(()),
            Ok(_) => {}
            Err(rustix::io::Errno::INTR) => continue,
            Err(errno) => return Err(errno.into()),
        }
        let mut stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => continue,
            // A client gone before its turn is no reason to stop.
            Err(error) => {
                tracing::warn!(%error, "connection of a client refused");
                continue;
            }
        };
        let served = stream
            .set_nonblocking(false)
            .and_then(|()| stream.set_write_timeout(Some(CLIENT_WAIT)))
            .and_then(|()| answer(&mut stream, &mut open, &mut spacing, speaker_on()));
        match served {
            Ok(Next::Continue) => {}
            Ok(Next::Worked) => worked = true,
            Ok(Next::PoweredOff) => {
                if stop_for_power(worked, started.elapsed()) {
                    tracing::warn!("Bluetooth controller off: stopping, to be powered on again");
                    return Ok(());
                }
            }
            Err(error) => tracing::debug!(%error, "client not answered"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;
    use crate::hci;
    use crate::hci::tests::name_complete;
    use crate::probe::tests::{FakeChip, alice, chip, complete, scan_read, status};

    impl Chip for FakeChip {
        fn powered_off(&self) -> bool {
            self.broken == Some(rustix::io::Errno::NETDOWN)
        }
    }

    /// A client: its question, the answer written to it, still there or not.
    struct FakeClient {
        question: Cursor<Vec<u8>>,
        answer: Vec<u8>,
        gone: bool,
    }

    impl Read for FakeClient {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            self.question.read(buffer)
        }
    }

    impl Write for FakeClient {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.answer.write(bytes)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Client for FakeClient {
        fn present(&self) -> bool {
            !self.gone
        }
        fn set_wait(&mut self, _wait: Duration) -> io::Result<()> {
            Ok(())
        }
    }

    fn ask(
        question: &[u8],
        gone: bool,
        open: impl FnOnce() -> Result<FakeChip, Failure>,
    ) -> (String, Next) {
        ask_with(question, gone, open, false)
    }

    fn ask_with(
        question: &[u8],
        gone: bool,
        open: impl FnOnce() -> Result<FakeChip, Failure>,
        speaker_on: bool,
    ) -> (String, Next) {
        let mut client = FakeClient {
            question: Cursor::new(question.to_vec()),
            answer: Vec::new(),
            gone,
        };
        let mut spacing = Spacing::default();
        let next = answer(&mut client, open, &mut spacing, speaker_on).unwrap_or(Next::Continue);
        (String::from_utf8(client.answer).unwrap_or_default(), next)
    }

    fn present() -> FakeChip {
        chip(vec![status(0x0419, 0), name_complete(0, alice(), b"Alice")])
    }

    const QUESTION: &[u8] = b"probe AA:BB:CC:DD:EE:01\n";

    #[test]
    fn answers() {
        assert_eq!(
            ask(QUESTION, false, || Ok(present())),
            ("present\n".to_owned(), Next::Worked)
        );
        assert_eq!(
            ask(QUESTION, false, || Err(Failure::NoController)).0,
            "error no-controller\n"
        );
        // Not understood: the chip is not even opened.
        for question in [
            &b"probe AA:BB:CC:DD:EE:01"[..],
            b"probe 00:00:00:00:00:00\n",
            b"probe AA:BB:CC:DD:EE:\xff1\n",
            b"\n",
            b"",
            &[b'a'; 200],
        ] {
            let (answer, _) = ask(question, false, || -> Result<FakeChip, Failure> {
                Err(Failure::Controller)
            });
            assert_eq!(answer, "error request\n", "{question:?}");
        }
    }

    /// `hide`: written, read back, answered; a chip still visible is said,
    /// never taken for hidden.
    #[test]
    fn hide_answers() {
        let reads = |scan: u8| {
            move || {
                Ok(FakeChip {
                    answers: std::collections::VecDeque::from([
                        vec![complete(0x0c1a, 0)],
                        vec![scan_read(scan)],
                    ]),
                    ..FakeChip::default()
                })
            }
        };
        assert_eq!(
            ask_with(b"hide\n", false, reads(hci::PAGE_SCAN), true),
            ("hidden\n".to_owned(), Next::Continue)
        );
        assert_eq!(
            ask_with(b"hide\n", false, reads(hci::NO_SCAN), false).0,
            "hidden\n"
        );
        assert_eq!(
            ask_with(
                b"hide\n",
                false,
                reads(hci::INQUIRY_SCAN | hci::PAGE_SCAN),
                true
            )
            .0,
            "visible\n"
        );
        assert_eq!(
            ask_with(b"hide\n", false, || Err(Failure::NoController), true).0,
            "error no-controller\n"
        );
        assert_eq!(
            ask_with(b"hide now\n", false, reads(hci::PAGE_SCAN), true).0,
            "error request\n"
        );
    }

    #[test]
    fn no_call_for_a_client_gone() {
        let (answer, _) = ask(QUESTION, true, || -> Result<FakeChip, Failure> {
            Err(Failure::Controller)
        });
        assert_eq!(answer, "");
    }

    #[test]
    fn stops_when_the_controller_is_off() {
        let off = || {
            Ok(FakeChip {
                broken: Some(rustix::io::Errno::NETDOWN),
                ..FakeChip::default()
            })
        };
        assert_eq!(
            ask(QUESTION, false, off),
            ("error no-controller\n".to_owned(), Next::PoweredOff)
        );
    }

    /// Off from the start (`nabz-bt up` failed): no end at every question,
    /// a new power on every five minutes at most; off after it worked: at
    /// once.
    #[test]
    fn powered_on_again_within_the_start_limit() {
        assert!(!stop_for_power(false, Duration::ZERO));
        assert!(!stop_for_power(
            false,
            RETRY_POWER_ON - Duration::from_secs(1)
        ));
        assert!(stop_for_power(false, RETRY_POWER_ON));
        assert!(stop_for_power(true, Duration::ZERO));
    }

    #[test]
    fn spaced_calls() {
        let start = Instant::now();
        let mut spacing = Spacing::default();
        assert_eq!(spacing.wait(start), Duration::ZERO);
        spacing.called(start);
        assert_eq!(spacing.wait(start), MIN_GAP);
        assert_eq!(
            spacing.wait(start + Duration::from_secs(2)),
            Duration::from_secs(3)
        );
        assert_eq!(spacing.wait(start + MIN_GAP * 2), Duration::ZERO);
    }

    /// The real loop on a Unix socket: two clients answered one after the
    /// other (one half-closed, as nc -N), then the end when no one asks.
    #[test]
    fn serves_then_ends_when_idle() -> io::Result<()> {
        let folder = std::env::temp_dir().join(format!("nabz-bt-{}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let path = folder.join("nabz-bt.sock");
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path)?;
        let client_path = path.clone();
        let clients = std::thread::spawn(move || -> io::Result<Vec<String>> {
            let mut answers = Vec::new();
            for (question, half_close) in
                [("probe AA:BB:CC:DD:EE:01\n", true), ("bonjour\n", false)]
            {
                let mut stream = UnixStream::connect(&client_path)?;
                stream.write_all(question.as_bytes())?;
                if half_close {
                    stream.shutdown(std::net::Shutdown::Write)?;
                }
                let mut answer = String::new();
                stream.read_to_string(&mut answer)?;
                answers.push(answer);
            }
            Ok(answers)
        });
        serve(
            &listener,
            || Ok(present()),
            || false,
            Duration::from_millis(500),
        )?;
        let answers = clients.join().map_err(|_| io::ErrorKind::Other)??;
        assert_eq!(answers, ["present\n", "error request\n"]);
        std::fs::remove_dir_all(&folder)
    }
}
