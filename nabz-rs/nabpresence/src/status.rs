//! What nabz writes back for the card, and how long it may be kept.
//!
//! Privacy: the comings and goings of a household must not become a
//! history. The table keeps, for each phone, only its current state (with
//! the time it was last confirmed) and the time of its last answer, never
//! more than [`RETENTION`] old: nabz empties older ones every hour and at
//! its start, the card before reading them ([`PURGE`]); a backup of
//! nabzctl keeps none of them. There is no table of events, and nothing of
//! a person (first name, address, id) is ever logged.

use std::time::Duration;

/// The longest a state or a time of a phone stays in the database.
pub const RETENTION: Duration = Duration::from_secs(24 * 3600);

/// Empties what is older than [`RETENTION`]: a state not confirmed for 24
/// hours becomes unknown, a last answer older than 24 hours is forgotten;
/// so are times in the future (the clock of the rabbit went back, at its
/// first synchronization). One statement, without parameter; nabz and
/// nabweb-rs run the same one.
pub const PURGE: &str = "UPDATE nabpresenced_phone SET \
     state = CASE WHEN state_at BETWEEN now() - interval '24 hours' AND now() \
     THEN state ELSE 'unknown' END, \
     state_at = CASE WHEN state_at BETWEEN now() - interval '24 hours' AND now() \
     THEN state_at END, \
     last_seen = CASE WHEN last_seen BETWEEN now() - interval '24 hours' AND now() \
     THEN last_seen END \
     WHERE state_at NOT BETWEEN now() - interval '24 hours' AND now() \
     OR last_seen NOT BETWEEN now() - interval '24 hours' AND now() \
     OR (state <> 'unknown' AND state_at IS NULL)";

/// Forgets every state and time: the card turned off, a restoration.
pub const FORGET: &str =
    "UPDATE nabpresenced_phone SET state = 'unknown', state_at = NULL, last_seen = NULL";

/// The state of a phone (column `state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Not known since nabz started (or for more than [`RETENTION`]).
    Unknown,
    Present,
    Absent,
}

impl State {
    pub const ALL: [State; 3] = [State::Unknown, State::Present, State::Absent];

    pub fn key(self) -> &'static str {
        match self {
            State::Unknown => "unknown",
            State::Present => "present",
            State::Absent => "absent",
        }
    }

    pub fn from_key(key: &str) -> Option<State> {
        State::ALL.into_iter().find(|state| state.key() == key)
    }
}

/// The problem of Bluetooth as a whole (column `problem` of the
/// configuration), shown by the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    None,
    /// No socket: Bluetooth not set up (activer-bluetooth.sh).
    NotSetUp,
    /// The socket is there, but its service refuses (failed, stopped).
    ServiceDown,
    /// No right to the socket.
    NoAccess,
    /// Connected, but no valid answer in time.
    NoAnswer,
    /// No controller (hci0): not restarted since the setup, or off.
    NoController,
    /// The controller does not answer as it should.
    Controller,
}

impl Problem {
    pub const ALL: [Problem; 7] = [
        Problem::None,
        Problem::NotSetUp,
        Problem::ServiceDown,
        Problem::NoAccess,
        Problem::NoAnswer,
        Problem::NoController,
        Problem::Controller,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Problem::None => "none",
            Problem::NotSetUp => "not-set-up",
            Problem::ServiceDown => "service-down",
            Problem::NoAccess => "no-access",
            Problem::NoAnswer => "no-answer",
            Problem::NoController => "no-controller",
            Problem::Controller => "controller",
        }
    }

    pub fn from_key(key: &str) -> Option<Problem> {
        Problem::ALL
            .into_iter()
            .find(|problem| problem.key() == key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_both_ways() {
        for state in State::ALL {
            assert_eq!(State::from_key(state.key()), Some(state));
        }
        for problem in Problem::ALL {
            assert_eq!(Problem::from_key(problem.key()), Some(problem));
        }
        assert_eq!(State::from_key(""), None);
        assert_eq!(Problem::from_key(""), None);
    }

    /// The statements name the keys and the retention of this module.
    #[test]
    fn statements_agree() {
        assert_eq!(RETENTION.as_secs(), 24 * 3600);
        for statement in [PURGE, FORGET] {
            assert!(statement.contains(State::Unknown.key()));
        }
        assert_eq!(PURGE.matches("24 hours").count(), 5);
        assert_eq!(PURGE.matches("AND now()").count(), 5);
    }
}
