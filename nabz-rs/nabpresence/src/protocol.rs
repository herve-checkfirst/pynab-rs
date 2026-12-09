//! The protocol of `/run/nabz-bt.sock` (nabz-bt.socket: owner root, group
//! nabz, mode 0660; only nabz asks). One connection per question, one line
//! each way, ASCII, ending with `\n`:
//!
//! - question: `probe AA:BB:CC:DD:EE:01`
//! - answer: `present`, `absent`, or `error <key>` (keys of
//!   [`Failure::key`], and `request` for a question not understood).
//!
//! An `error` is never an absence: the client keeps what it knew.

use std::time::Duration;

use crate::address::Address;

/// The socket, made by systemd (nabz-bt.socket).
pub const SOCKET: &str = "/run/nabz-bt.sock";
/// Longest line read, `\n` included (a question is 24 bytes).
pub const MAX_LINE: usize = 64;
/// The least time nabz-bt keeps between the end of a call and the start of
/// the next one, whatever it is asked (a safeguard for the Wi-Fi).
pub const DAEMON_GAP: Duration = Duration::from_secs(5);
/// The longest an ordinary question keeps the chip busy: the settings of the
/// controller, a call of 2 s, the exchange of a name. A question cancelled
/// after 6 s (rare) lasts longer.
pub const ORDINARY_CALL: Duration = Duration::from_millis(2500);

/// The longest a client may wait for its answer: the spacing of the
/// daemon, the settings, the request and its cancellation, with a margin.
pub const ANSWER_WAIT: Duration = Duration::from_secs(30);

/// Why nabz-bt has no answer: never "absent", so that a fault of the chip
/// is never taken for a departure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// No controller (Bluetooth not set up, hci0 missing or off).
    NoController,
    /// The controller refused a command, or did not answer it.
    Controller,
    /// The phone answered the call but the exchange of its name failed (a
    /// status other than success and page timeout).
    Remote,
    /// No end of the request in time; it was cancelled.
    Timeout,
}

impl Failure {
    pub const ALL: [Failure; 4] = [
        Failure::NoController,
        Failure::Controller,
        Failure::Remote,
        Failure::Timeout,
    ];

    /// Its word in the protocol.
    pub fn key(self) -> &'static str {
        match self {
            Failure::NoController => "no-controller",
            Failure::Controller => "controller",
            Failure::Remote => "remote",
            Failure::Timeout => "timeout",
        }
    }

    pub fn from_key(key: &str) -> Option<Failure> {
        Failure::ALL
            .into_iter()
            .find(|failure| failure.key() == key)
    }
}

/// What a question gave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Present,
    /// Nobody answered the call.
    Absent,
    Failed(Failure),
}

/// The question for `address`, `\n` included.
pub fn question(address: Address) -> String {
    format!("probe {address}\n")
}

/// The address of a question (the line without its `\n`).
pub fn parse_question(line: &str) -> Option<Address> {
    line.strip_prefix("probe ")?.parse().ok()
}

/// An answer: an outcome, or a question not understood.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Outcome(Outcome),
    BadRequest,
}

impl Answer {
    /// Its line, `\n` included.
    pub fn line(self) -> String {
        match self {
            Answer::Outcome(Outcome::Present) => "present\n".to_owned(),
            Answer::Outcome(Outcome::Absent) => "absent\n".to_owned(),
            Answer::Outcome(Outcome::Failed(failure)) => format!("error {}\n", failure.key()),
            Answer::BadRequest => "error request\n".to_owned(),
        }
    }

    /// The answer of a line (without its `\n`).
    pub fn parse(line: &str) -> Option<Answer> {
        match line {
            "present" => Some(Answer::Outcome(Outcome::Present)),
            "absent" => Some(Answer::Outcome(Outcome::Absent)),
            "error request" => Some(Answer::BadRequest),
            _ => line
                .strip_prefix("error ")
                .and_then(Failure::from_key)
                .map(|failure| Answer::Outcome(Outcome::Failed(failure))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn questions() {
        let address = "aa:bb:cc:dd:ee:01".parse::<Address>().ok();
        let line = address.map(question);
        assert_eq!(line.as_deref(), Some("probe AA:BB:CC:DD:EE:01\n"));
        assert_eq!(parse_question("probe AA:BB:CC:DD:EE:01"), address);
        for refused in [
            "",
            "probe",
            "probe ",
            "PROBE AA:BB:CC:DD:EE:01",
            "probe  AA:BB:CC:DD:EE:01",
            "probe AA:BB:CC:DD:EE:01 ",
            "probe AA:BB:CC:DD:EE:01;reboot",
            "probe 00:00:00:00:00:00",
        ] {
            assert_eq!(parse_question(refused), None, "{refused:?}");
        }
        assert!(question(Address::from_wire([1, 2, 3, 4, 5, 6])).len() <= MAX_LINE);
    }

    #[test]
    fn answers_both_ways() {
        let mut answers = vec![
            Answer::Outcome(Outcome::Present),
            Answer::Outcome(Outcome::Absent),
            Answer::BadRequest,
        ];
        answers.extend(Failure::ALL.map(|failure| Answer::Outcome(Outcome::Failed(failure))));
        for answer in answers {
            let line = answer.line();
            assert_eq!(Answer::parse(line.trim_end_matches('\n')), Some(answer));
        }
        assert_eq!(Answer::parse("error inconnue"), None);
        assert_eq!(Answer::parse("present "), None);
    }
}
