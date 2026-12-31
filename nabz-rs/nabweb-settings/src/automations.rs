//! The last send of the automations (1.19): what became of an event sent
//! to the webhook, as nabz writes it in `nabautomationsd_config` (migration
//! 0024: `sent_outcome` for the last send, `test_outcome` for the last test
//! asked by the card) and as the card of nabweb-rs reads it.

use std::time::Duration;

/// An event is sent within this, or never (nabz); the card of nabweb-rs
/// waits as long for its test, once nabz has read the request.
pub const SEND_WITHIN: Duration = Duration::from_secs(5);

/// The word of `sent_outcome` while nothing was sent.
pub const NOTHING_SENT: &str = "none";

/// What became of a send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sent {
    /// The automation answered 2xx.
    Received,
    /// The automation answered with an error.
    Refused,
    /// No connection to the address.
    Unreachable,
    /// No answer within [`SEND_WITHIN`].
    Late,
}

impl Sent {
    pub const ALL: [Sent; 4] = [Sent::Received, Sent::Refused, Sent::Unreachable, Sent::Late];

    /// Its word in the row.
    pub fn word(self) -> &'static str {
        match self {
            Sent::Received => "received",
            Sent::Refused => "refused",
            Sent::Unreachable => "unreachable",
            Sent::Late => "late",
        }
    }

    /// The send of a word of the row; None for [`NOTHING_SENT`] (and a
    /// word unknown).
    pub fn from_word(word: &str) -> Option<Sent> {
        Sent::ALL.into_iter().find(|sent| sent.word() == word)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        for sent in Sent::ALL {
            assert_eq!(Sent::from_word(sent.word()), Some(sent));
        }
        assert_eq!(Sent::from_word(NOTHING_SENT), None);
        assert_eq!(Sent::from_word("sent"), None);
    }

    /// The same words as the CHECKs of the row.
    #[test]
    fn words_of_the_migration() {
        let migration = include_str!("../../nabweb-rs/migrations/0024_automations_sent.sql");
        let words: Vec<&str> = Sent::ALL.iter().map(|sent| sent.word()).collect();
        let words = words.join("|");
        assert!(migration.contains(&format!("'^({NOTHING_SENT}|{words})$'")));
        assert!(migration.contains(&format!("CHECK (test_outcome ~ '^({words})$')")));
    }
}
