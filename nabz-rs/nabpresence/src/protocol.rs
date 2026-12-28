//! The protocol of `/run/nabz-bt.sock` (nabz-bt.socket: owner root, group
//! nabz, mode 0660; only nabz asks). One connection per question, one line
//! each way, ASCII, ending with `\n`:
//!
//! - question: `probe 00:00:5E:00:53:01` (Welcome home); answer:
//!   `present`, `absent`, or `error <key>` (keys of [`Failure::key`], and
//!   `request` for a question not understood);
//! - question: `hide` (the Bluetooth speaker, new in 1.15): the chip is set
//!   invisible to the devices around (no inquiry scan), connectable only
//!   while the speaker is on ([`SPEAKER_ON`]), then read back; answer:
//!   `hidden`, `visible` (read back, it still answers inquiries), or
//!   `error <key>`.
//!
//! An `error` is never an absence: the client keeps what it knew.

use std::time::Duration;

use crate::address::Address;

/// The socket, made by systemd (nabz-bt.socket).
pub const SOCKET: &str = "/run/nabz-bt.sock";
/// The folder made by the unit of bluetoothd of the speaker
/// (`RuntimeDirectory=nabz-enceinte` of nabz-enceinte-bluetoothd.service),
/// only while it runs: then bluetoothd decides whether the rabbit is
/// connectable, and nabz-bt no longer makes it unreachable before a
/// question. Only root can make it in /run.
pub const SPEAKER_ON: &str = "/run/nabz-enceinte";
/// The pairing window of the speaker, in seconds: opened by the card of
/// nabweb-rs, closed by nabz (bluetoothd closes it by itself after 180 s,
/// `DiscoverableTimeout` of enceinte.conf, if nabz does not).
pub const SPEAKER_WINDOW_S: u64 = 120;
/// The phones paired with the speaker at most: a fifth one is refused (by
/// the agent of nabz; the card offers no window then).
pub const SPEAKER_PHONES: usize = 4;
/// The Bluetooth controller of the rabbit in BlueZ, and the prefix of its
/// phones (`/org/bluez/hci0/dev_XX_XX_XX_XX_XX_XX`): the speaker of nabz
/// and its card in nabweb-rs.
pub const SPEAKER_ADAPTER: &str = "/org/bluez/hci0";
pub const SPEAKER_DEVICE_PREFIX: &str = "/org/bluez/hci0/dev_";
/// The question that hides the rabbit (the speaker), `\n` included.
pub const HIDE: &str = "hide\n";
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

/// What nabz asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Question {
    /// Is this phone in range?
    Probe(Address),
    /// Invisible to the devices around (see the module).
    Hide,
}

/// The question of a line (without its `\n`).
pub fn parse_question(line: &str) -> Option<Question> {
    if line == HIDE.trim_end() {
        return Some(Question::Hide);
    }
    line.strip_prefix("probe ")?
        .parse()
        .ok()
        .map(Question::Probe)
}

/// An answer: an outcome, the end of `hide`, or a question not understood.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Outcome(Outcome),
    /// `hide` done and read back.
    Hidden,
    /// `hide` done, but the chip, read back, still answers inquiries.
    Visible,
    BadRequest,
}

impl Answer {
    /// Its line, `\n` included.
    pub fn line(self) -> String {
        match self {
            Answer::Outcome(Outcome::Present) => "present\n".to_owned(),
            Answer::Outcome(Outcome::Absent) => "absent\n".to_owned(),
            Answer::Outcome(Outcome::Failed(failure)) => format!("error {}\n", failure.key()),
            Answer::Hidden => "hidden\n".to_owned(),
            Answer::Visible => "visible\n".to_owned(),
            Answer::BadRequest => "error request\n".to_owned(),
        }
    }

    /// The answer of a line (without its `\n`).
    pub fn parse(line: &str) -> Option<Answer> {
        match line {
            "present" => Some(Answer::Outcome(Outcome::Present)),
            "absent" => Some(Answer::Outcome(Outcome::Absent)),
            "hidden" => Some(Answer::Hidden),
            "visible" => Some(Answer::Visible),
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
        let address = "00:00:5e:00:53:01".parse::<Address>().ok();
        let line = address.map(question);
        assert_eq!(line.as_deref(), Some("probe 00:00:5E:00:53:01\n"));
        assert_eq!(
            parse_question("probe 00:00:5E:00:53:01"),
            address.map(Question::Probe)
        );
        assert_eq!(parse_question("hide"), Some(Question::Hide));
        for refused in [
            "",
            "probe",
            "probe ",
            "PROBE 00:00:5E:00:53:01",
            "probe  00:00:5E:00:53:01",
            "probe 00:00:5E:00:53:01 ",
            "probe 00:00:5E:00:53:01;reboot",
            "probe 00:00:00:00:00:00",
            "hide ",
            "HIDE",
            "hide 00:00:5E:00:53:01",
        ] {
            assert_eq!(parse_question(refused), None, "{refused:?}");
        }
        assert!(question(Address::from_wire([1, 2, 3, 4, 5, 6])).len() <= MAX_LINE);
        assert!(HIDE.len() <= MAX_LINE);
    }

    #[test]
    fn answers_both_ways() {
        let mut answers = vec![
            Answer::Outcome(Outcome::Present),
            Answer::Outcome(Outcome::Absent),
            Answer::BadRequest,
            Answer::Hidden,
            Answer::Visible,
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
