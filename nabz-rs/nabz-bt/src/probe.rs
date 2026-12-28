//! The questions to the chip: is this phone in range ([`probe`])? and hide
//! the rabbit from the devices around ([`hide`], the Bluetooth speaker).
//!
//! Each time, the controller is set again (cheap, without radio): neither
//! discoverable nor connectable (scan 0) while the speaker is off (with it
//! on, bluetoothd decides: the rabbit stays connectable for the phones
//! paired), call (page) timeout 2 s. Then a
//! Remote Name Request: the chip calls the phone; a phone in range answers
//! with its name (a classic address answers even without pairing), else
//! the call times out. Measured on the rabbit: 0.2 to 1.3 s for a phone at
//! home. While the chip calls, the Wi-Fi (same antenna) slows down: hence
//! the short call, and the spacing of [`crate::server`].

use std::io;
use std::time::{Duration, Instant};

use nabpresence::Address;
use nabpresence::protocol::{Answer, Failure, Outcome};

use crate::hci::{self, Command, Event};

/// 3200 slots of 0.625 ms: 2 s. The default, 5.12 s, hurt the Wi-Fi more
/// (pauses of 3.3 s instead of 1.9 s, measured). 4096 (2.56 s) would let a
/// phone in repetition mode R1 be called on both trains in full: a choice to
/// make on the rabbit if isolated misses are frequent (see
/// [`hci::PAGE_SCAN_REPETITION`]).
pub const PAGE_TIMEOUT_SLOTS: u16 = 3200;
/// The wait for the answer of a command.
pub const COMMAND_WAIT: Duration = Duration::from_secs(1);
/// The wait for the name, once the request is accepted: the call (2 s) and
/// the exchange of the name, with a margin. Past it, the request is
/// cancelled.
pub const NAME_WAIT: Duration = Duration::from_secs(6);

/// What the link received.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Received {
    /// An event, decoded (a name is never part of it).
    Event(Event),
    /// A packet that is not a valid event (skipped).
    Malformed,
    /// Nothing before the timeout.
    Nothing,
}

/// The link to the chip: one HCI socket (or a fake one, in tests).
pub trait Hci {
    fn send(&mut self, packet: &[u8]) -> io::Result<()>;
    /// The next packet received, decoded, or [`Received::Nothing`] once
    /// `timeout` is over.
    fn receive(&mut self, timeout: Duration) -> io::Result<Received>;
}

/// The failure of an error of the socket: no controller (Bluetooth missing,
/// controller gone or off) or another fault.
pub fn failure_of(error: &io::Error) -> Failure {
    let missing = [
        rustix::io::Errno::NODEV,
        rustix::io::Errno::NETDOWN,
        rustix::io::Errno::AFNOSUPPORT,
        rustix::io::Errno::NXIO,
    ];
    if missing
        .iter()
        .any(|errno| error.raw_os_error() == Some(errno.raw_os_error()))
    {
        Failure::NoController
    } else {
        Failure::Controller
    }
}

/// The result of a wait.
enum Waited<T> {
    Found(T),
    TimedOut,
}

/// The first event that `wanted` picks within `timeout`; the others, and
/// packets that are not valid events, are skipped.
fn wait_for<H: Hci, T>(
    hci: &mut H,
    timeout: Duration,
    mut wanted: impl FnMut(Event) -> Option<T>,
) -> Result<Waited<T>, Failure> {
    let deadline = Instant::now() + timeout;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match hci.receive(left).map_err(|error| failure_of(&error))? {
            Received::Nothing => return Ok(Waited::TimedOut),
            Received::Malformed => {}
            Received::Event(event) => {
                if let Some(found) = wanted(event) {
                    return Ok(Waited::Found(found));
                }
            }
        }
    }
}

fn send<H: Hci>(hci: &mut H, command: Command) -> Result<(), Failure> {
    hci.send(&command.encode())
        .map_err(|error| failure_of(&error))
}

/// Sends `command` and waits for its Command Complete; any status other
/// than success is a failure of the controller. The return parameter after
/// the status, if any.
fn command<H: Hci>(hci: &mut H, command: Command) -> Result<Option<u8>, Failure> {
    send(hci, command)?;
    let opcode = command.opcode();
    let status = wait_for(hci, COMMAND_WAIT, |event| match event {
        Event::CommandComplete {
            opcode: done,
            status: Some(status),
            value,
        } if done == opcode => Some((status, value)),
        // Refused before it ran.
        Event::CommandStatus {
            opcode: done,
            status,
        } if done == opcode => Some((status, None)),
        _ => None,
    })?;
    match status {
        Waited::Found((hci::SUCCESS, value)) => Ok(value),
        Waited::Found(_) | Waited::TimedOut => Err(Failure::Controller),
    }
}

/// What the chip should scan for outside a pairing window: nothing while
/// the speaker is off, page scan only (connectable, invisible) while it
/// is on.
pub fn scan_wanted(speaker_on: bool) -> u8 {
    if speaker_on {
        hci::PAGE_SCAN
    } else {
        hci::NO_SCAN
    }
}

/// Hides the rabbit from the devices around: Write_Scan_Enable with
/// [`scan_wanted`], then Read_Scan_Enable, so that a chip left visible
/// (inquiry scan) after a pairing window is seen, not assumed (measured on
/// the rabbit: bluetoothd said "not discoverable" while the chip still
/// answered the searches).
pub fn hide<H: Hci>(hci: &mut H, speaker_on: bool) -> Answer {
    let wanted = scan_wanted(speaker_on);
    let read = command(hci, Command::WriteScanEnable(wanted))
        .and_then(|_| command(hci, Command::ReadScanEnable));
    match read {
        Ok(Some(scan)) if scan == wanted => Answer::Hidden,
        Ok(Some(scan)) if scan & hci::INQUIRY_SCAN != 0 => Answer::Visible,
        Ok(_) => Answer::Outcome(Outcome::Failed(Failure::Controller)),
        Err(failure) => Answer::Outcome(Outcome::Failed(failure)),
    }
}

/// The status of the end of the request for `address`, if `event` is it.
fn end_of_request(address: Address, event: Event) -> Option<u8> {
    match event {
        Event::RemoteNameComplete {
            status,
            address: of,
        } if of == address => Some(status),
        _ => None,
    }
}

fn outcome(status: u8) -> Outcome {
    match status {
        hci::SUCCESS => Outcome::Present,
        hci::PAGE_TIMEOUT => Outcome::Absent,
        _ => Outcome::Failed(Failure::Remote),
    }
}

/// What came first after the request was sent.
enum Start {
    /// Command Status: accepted (0) or refused.
    Status(u8),
    /// Its end already (status).
    Ended(u8),
}

/// Is the phone at `address` in range? The controller is set first (scan
/// off unless the speaker is on, call timeout); after [`NAME_WAIT`]
/// without an answer, the request is cancelled.
pub fn probe<H: Hci>(hci: &mut H, address: Address, speaker_on: bool) -> Outcome {
    request_name(hci, address, speaker_on).unwrap_or_else(Outcome::Failed)
}

fn request_name<H: Hci>(
    hci: &mut H,
    address: Address,
    speaker_on: bool,
) -> Result<Outcome, Failure> {
    // With the speaker on, a scan 0 would cut the phones that come back
    // (and close a pairing window): bluetoothd owns the scan then.
    if !speaker_on {
        command(hci, Command::WriteScanEnable(hci::NO_SCAN))?;
    }
    command(hci, Command::WritePageTimeout(PAGE_TIMEOUT_SLOTS))?;
    let request = Command::RemoteNameRequest(address);
    send(hci, request)?;
    let start = wait_for(hci, COMMAND_WAIT, |event| match event {
        Event::CommandStatus { opcode, status } if opcode == request.opcode() => {
            Some(Start::Status(status))
        }
        other => end_of_request(address, other).map(Start::Ended),
    })?;
    match start {
        Waited::TimedOut | Waited::Found(Start::Status(1..)) => return Err(Failure::Controller),
        Waited::Found(Start::Ended(status)) => return Ok(outcome(status)),
        Waited::Found(Start::Status(hci::SUCCESS)) => {}
    }
    if let Waited::Found(status) = wait_for(hci, NAME_WAIT, |event| end_of_request(address, event))?
    {
        return Ok(outcome(status));
    }
    // Too long: cancelled, so that the chip calls no more. The end of the
    // request still comes (usually after the Command Complete of the
    // cancellation), and may say the phone answered just in time.
    send(hci, Command::RemoteNameRequestCancel(address))?;
    match wait_for(hci, COMMAND_WAIT, |event| end_of_request(address, event))? {
        Waited::Found(hci::SUCCESS) => Ok(Outcome::Present),
        Waited::Found(hci::PAGE_TIMEOUT) => Ok(Outcome::Absent),
        Waited::Found(_) | Waited::TimedOut => Err(Failure::Timeout),
    }
}

#[cfg(test)]
pub mod tests {
    use std::collections::VecDeque;

    use super::*;
    use crate::hci::tests::name_complete;

    /// A fake chip: answers each command with the packets the test gives,
    /// and notes what it was sent. `receive` gives [`Received::Nothing`]
    /// (the timeout) when nothing is left for now.
    #[derive(Default)]
    pub struct FakeChip {
        /// Answers to come, by command sent (in order).
        pub answers: VecDeque<Vec<Vec<u8>>>,
        pub pending: VecDeque<Vec<u8>>,
        pub sent: Vec<Vec<u8>>,
        /// The error of every send, if any.
        pub broken: Option<rustix::io::Errno>,
    }

    impl Hci for FakeChip {
        fn send(&mut self, packet: &[u8]) -> io::Result<()> {
            if let Some(errno) = self.broken {
                return Err(errno.into());
            }
            self.sent.push(packet.to_vec());
            self.pending
                .extend(self.answers.pop_front().unwrap_or_default());
            Ok(())
        }

        fn receive(&mut self, _timeout: Duration) -> io::Result<Received> {
            Ok(match self.pending.pop_front() {
                None => Received::Nothing,
                Some(packet) => match Event::decode(&packet) {
                    Ok(event) => Received::Event(event),
                    Err(_) => Received::Malformed,
                },
            })
        }
    }

    pub fn complete(opcode: u16, status: u8) -> Vec<u8> {
        let [low, high] = opcode.to_le_bytes();
        vec![0x04, 0x0e, 0x04, 0x01, low, high, status]
    }

    /// The Command Complete of Read_Scan_Enable.
    pub fn scan_read(scan: u8) -> Vec<u8> {
        vec![0x04, 0x0e, 0x05, 0x01, 0x19, 0x0c, 0x00, scan]
    }

    pub fn status(opcode: u16, status: u8) -> Vec<u8> {
        let [low, high] = opcode.to_le_bytes();
        vec![0x04, 0x0f, 0x04, status, 0x01, low, high]
    }

    pub fn alice() -> Address {
        Address::from_wire([0x01, 0xee, 0xdd, 0xcc, 0xbb, 0xaa])
    }

    /// A chip whose controller settings succeed, then `request` for the
    /// name request.
    pub fn chip(request: Vec<Vec<u8>>) -> FakeChip {
        FakeChip {
            answers: VecDeque::from([
                vec![complete(0x0c1a, 0)],
                vec![complete(0x0c18, 0)],
                request,
            ]),
            ..FakeChip::default()
        }
    }

    #[test]
    fn a_phone_that_answers() {
        let mut chip = chip(vec![
            status(0x0419, 0),
            name_complete(0, alice(), b"iPhone de Alice"),
        ]);
        assert_eq!(probe(&mut chip, alice(), false), Outcome::Present);
        // Scan off, call timeout 2 s, then the request; nothing else.
        assert_eq!(
            chip.sent,
            [
                Command::WriteScanEnable(0).encode(),
                Command::WritePageTimeout(3200).encode(),
                Command::RemoteNameRequest(alice()).encode(),
            ]
        );
    }

    #[test]
    fn a_phone_away() {
        let mut chip = chip(vec![
            status(0x0419, 0),
            name_complete(hci::PAGE_TIMEOUT, alice(), b""),
        ]);
        assert_eq!(probe(&mut chip, alice(), false), Outcome::Absent);
    }

    #[test]
    fn events_of_others_are_skipped() {
        let bruno = Address::from_wire([0x02, 0xee, 0xdd, 0xcc, 0xbb, 0xaa]);
        let mut chip = chip(vec![
            vec![0x04, 0x0e],
            complete(0x0c1a, 0),
            status(0x0419, 0),
            vec![0x04, 0x13, 0x00],
            name_complete(0, bruno, b"Bruno"),
            name_complete(hci::PAGE_TIMEOUT, alice(), b""),
        ]);
        assert_eq!(probe(&mut chip, alice(), false), Outcome::Absent);
    }

    #[test]
    fn failures_are_never_absent() {
        // The request refused (command disallowed: the chip is busy).
        let mut refused = chip(vec![status(0x0419, 0x0c)]);
        assert_eq!(
            probe(&mut refused, alice(), false),
            Outcome::Failed(Failure::Controller)
        );
        // A setting refused: no request sent.
        let mut setting = FakeChip {
            answers: VecDeque::from([vec![complete(0x0c1a, 0x01)]]),
            ..FakeChip::default()
        };
        assert_eq!(
            probe(&mut setting, alice(), false),
            Outcome::Failed(Failure::Controller)
        );
        assert_eq!(setting.sent.len(), 1);
        // The chip does not answer a command.
        let mut silent = FakeChip::default();
        assert_eq!(
            probe(&mut silent, alice(), false),
            Outcome::Failed(Failure::Controller)
        );
        // The socket breaks; the controller is off or gone.
        for (errno, failure) in [
            (rustix::io::Errno::PIPE, Failure::Controller),
            (rustix::io::Errno::NETDOWN, Failure::NoController),
            (rustix::io::Errno::NODEV, Failure::NoController),
        ] {
            let mut broken = FakeChip {
                broken: Some(errno),
                ..FakeChip::default()
            };
            assert_eq!(probe(&mut broken, alice(), false), Outcome::Failed(failure));
        }
        // The call answered, the name exchange failed (LMP response timeout).
        let mut remote = chip(vec![status(0x0419, 0), name_complete(0x22, alice(), b"")]);
        assert_eq!(
            probe(&mut remote, alice(), false),
            Outcome::Failed(Failure::Remote)
        );
    }

    /// Accepted, then nothing: the request is cancelled; the chip answers the
    /// cancellation first, then the end of the request.
    #[test]
    fn too_long_cancelled() {
        let cancelled = |end: Option<Vec<u8>>| {
            let mut chip = chip(vec![status(0x0419, 0)]);
            let mut after = vec![complete(0x041a, 0)];
            after.extend(end);
            chip.answers.push_back(after);
            let outcome = probe(&mut chip, alice(), false);
            assert_eq!(
                chip.sent.last(),
                Some(&Command::RemoteNameRequestCancel(alice()).encode())
            );
            outcome
        };
        // The usual end of a cancelled request (unknown connection, 0x02).
        assert_eq!(
            cancelled(Some(name_complete(0x02, alice(), b""))),
            Outcome::Failed(Failure::Timeout)
        );
        assert_eq!(cancelled(None), Outcome::Failed(Failure::Timeout));
        // The phone answered just in time, or the call had just timed out.
        assert_eq!(
            cancelled(Some(name_complete(0, alice(), b"Alice"))),
            Outcome::Present
        );
        assert_eq!(
            cancelled(Some(name_complete(hci::PAGE_TIMEOUT, alice(), b""))),
            Outcome::Absent
        );
    }

    /// An ordinary question (settings, call, name) fits in what nabz counts
    /// for it (nabpresence::protocol::ORDINARY_CALL).
    #[test]
    fn an_ordinary_call_fits() {
        let call = Duration::from_micros(u64::from(PAGE_TIMEOUT_SLOTS) * 625);
        assert!(call + Duration::from_millis(400) <= nabpresence::protocol::ORDINARY_CALL);
    }

    /// The speaker on: the scan is left to bluetoothd (a scan 0 would make
    /// the rabbit unreachable for the phones paired, and close a pairing
    /// window); the call timeout is still set.
    #[test]
    fn the_speaker_on_keeps_the_scan() {
        let mut chip = FakeChip {
            answers: VecDeque::from([
                vec![complete(0x0c18, 0)],
                vec![status(0x0419, 0), name_complete(0, alice(), b"Alice")],
            ]),
            ..FakeChip::default()
        };
        assert_eq!(probe(&mut chip, alice(), true), Outcome::Present);
        assert_eq!(
            chip.sent,
            [
                Command::WritePageTimeout(3200).encode(),
                Command::RemoteNameRequest(alice()).encode(),
            ]
        );
        assert!(
            !chip
                .sent
                .iter()
                .any(|packet| packet.starts_with(&[0x01, 0x1a, 0x0c]))
        );
    }

    /// A chip that takes Write_Scan_Enable, then reads back `scan`.
    fn reads_back(scan: u8) -> FakeChip {
        FakeChip {
            answers: VecDeque::from([vec![complete(0x0c1a, 0)], vec![scan_read(scan)]]),
            ..FakeChip::default()
        }
    }

    /// Hidden after a pairing window: connectable only (page scan) with the
    /// speaker on, nothing with it off; read back every time.
    #[test]
    fn hidden_and_read_back() {
        let mut on = reads_back(hci::PAGE_SCAN);
        assert_eq!(hide(&mut on, true), Answer::Hidden);
        assert_eq!(
            on.sent,
            [
                Command::WriteScanEnable(hci::PAGE_SCAN).encode(),
                Command::ReadScanEnable.encode(),
            ]
        );
        let mut off = reads_back(hci::NO_SCAN);
        assert_eq!(hide(&mut off, false), Answer::Hidden);
        assert_eq!(off.sent[0], Command::WriteScanEnable(hci::NO_SCAN).encode());
    }

    /// The fault measured on the rabbit: the chip still answers the
    /// searches (inquiry scan) once written: never taken for hidden.
    #[test]
    fn still_visible_is_said() {
        for scan in [hci::INQUIRY_SCAN | hci::PAGE_SCAN, hci::INQUIRY_SCAN] {
            assert_eq!(hide(&mut reads_back(scan), true), Answer::Visible, "{scan}");
            assert_eq!(
                hide(&mut reads_back(scan), false),
                Answer::Visible,
                "{scan}"
            );
        }
        // Unreachable when it should be connectable: not visible, still a
        // fault; connectable when the speaker is off: the same.
        assert_eq!(
            hide(&mut reads_back(hci::NO_SCAN), true),
            Answer::Outcome(Outcome::Failed(Failure::Controller))
        );
        assert_eq!(
            hide(&mut reads_back(hci::PAGE_SCAN), false),
            Answer::Outcome(Outcome::Failed(Failure::Controller))
        );
        // No value read, the write refused, no answer: faults.
        let mut empty = FakeChip {
            answers: VecDeque::from([vec![complete(0x0c1a, 0)], vec![complete(0x0c19, 0)]]),
            ..FakeChip::default()
        };
        assert_eq!(
            hide(&mut empty, true),
            Answer::Outcome(Outcome::Failed(Failure::Controller))
        );
        let mut refused = FakeChip {
            answers: VecDeque::from([vec![complete(0x0c1a, 0x0c)]]),
            ..FakeChip::default()
        };
        assert_eq!(
            hide(&mut refused, true),
            Answer::Outcome(Outcome::Failed(Failure::Controller))
        );
        assert_eq!(refused.sent.len(), 1, "no read after a refused write");
        assert_eq!(
            hide(&mut FakeChip::default(), true),
            Answer::Outcome(Outcome::Failed(Failure::Controller))
        );
    }

    #[test]
    fn the_end_before_its_status() {
        let mut chip = chip(vec![name_complete(0, alice(), b"Alice")]);
        assert_eq!(probe(&mut chip, alice(), false), Outcome::Present);
    }
}
