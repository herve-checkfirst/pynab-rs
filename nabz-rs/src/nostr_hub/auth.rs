//! NIP-42 on one connection to a relay: a relay may ask the rabbit to prove
//! its key (`["AUTH", <challenge>]`) before it lets it read (the private
//! messages, often) or write. The rabbit answers at once with an event of
//! kind 22242 signed by its key, tagged with the address of the relay and the
//! challenge (`["AUTH", <event>]`). Once the relay accepts it (`OK`), or
//! after [`AUTH_WAIT`] without an answer, what it refused for lack of
//! authentication (a subscription closed, an event refused, with the prefix
//! `auth-required:`) is sent again: the subscriptions, and the replaceable
//! events (a publication refused is lost, as with an unreachable relay).
//! Authenticated, a refusal for lack of authentication is sent again at
//! once, once only for each subscription (and once for the replaceables):
//! never a loop with a relay that keeps refusing.
//!
//! The signature is made on the runtime: a Schnorr signature takes a few
//! milliseconds on the Pi Zero, and at most [`MAX_CHALLENGES`] are made on
//! one connection; not worth a blocking thread.

use std::collections::BTreeSet;
use std::time::Duration;

use nostr::prelude::*;
use tokio::time::Instant;

use super::RelayUrl;

/// The prefix of a refusal for lack of authentication (NIP-01, NIP-42).
const AUTH_REQUIRED: &str = "auth-required:";
/// The longest challenge answered (16 to 64 characters in practice).
pub const MAX_CHALLENGE: usize = 256;
/// The most challenges answered on one connection: each costs a signature,
/// on a Pi Zero; a relay asks once.
pub const MAX_CHALLENGES: u8 = 4;
/// Without an `OK` to the answer after this long, what was refused is sent
/// again all the same (a relay that accepts without saying so).
pub const AUTH_WAIT: Duration = Duration::from_secs(5);

/// The authentication of one connection.
#[derive(Debug, Default)]
pub(super) struct Auth {
    /// The answer to the last challenge, until the relay says `OK` to it.
    answer: Option<EventId>,
    /// Until when the `OK` to the answer is waited for.
    deadline: Option<Instant>,
    /// Challenges answered on this connection.
    answered: u8,
    /// The relay accepted an answer (or did not say within [`AUTH_WAIT`]).
    authenticated: bool,
    /// The subscriptions sent here that the relay closed for lack of
    /// authentication, before it.
    closed: BTreeSet<String>,
    /// The relay refused an event for lack of authentication, before it.
    refused: bool,
    /// The subscriptions already sent again (never twice).
    resent: BTreeSet<String>,
    /// The replaceable events already sent again (never twice).
    replaceables_resent: bool,
}

/// What to send again once the relay accepted the authentication.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Again {
    /// The ids of the subscriptions it closed.
    pub subscriptions: BTreeSet<String>,
    /// The replaceable events (one of the rabbit's events was refused).
    pub replaceables: bool,
}

impl Auth {
    /// The answer to the `challenge` of the relay at `url`, signed with
    /// `keys` (None: a challenge empty or too long, or too many of them).
    pub fn answer(&mut self, keys: &Keys, url: &RelayUrl, challenge: &str) -> Option<Event> {
        if challenge.is_empty()
            || challenge.len() > MAX_CHALLENGE
            || self.answered >= MAX_CHALLENGES
        {
            return None;
        }
        let tags = [
            Tag::parse(["relay".to_owned(), url.to_string()]).ok()?,
            Tag::parse(["challenge", challenge]).ok()?,
        ];
        let event = EventBuilder::new(Kind::Authentication, "")
            .tags(tags)
            .finalize(keys)
            .ok()?;
        self.answered += 1;
        self.answer = Some(event.id);
        self.deadline = Some(Instant::now() + AUTH_WAIT);
        Some(event)
    }

    /// Until when the `OK` to the answer is waited for, if it is.
    pub fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    /// No `OK` to the answer within [`AUTH_WAIT`]: as if accepted.
    pub fn waited(&mut self) -> Option<Again> {
        self.deadline = None;
        self.accepted()
    }

    /// The relay closed the subscription `id` (`sent`: one sent here),
    /// saying `message`: what to send again, authenticated.
    pub fn closed(&mut self, id: &str, sent: bool, message: &str) -> Option<Again> {
        if !sent || !message.starts_with(AUTH_REQUIRED) {
            return None;
        }
        if !self.authenticated {
            self.closed.insert(id.to_owned());
            return None;
        }
        self.resent.insert(id.to_owned()).then(|| Again {
            subscriptions: BTreeSet::from([id.to_owned()]),
            replaceables: false,
        })
    }

    /// An `OK` of the relay: what to send again when it accepts the answer
    /// to its challenge, or when it refuses an event for lack of
    /// authentication once authenticated.
    pub fn ok(&mut self, event_id: EventId, accepted: bool, message: &str) -> Option<Again> {
        if self.answer == Some(event_id) {
            self.answer = None;
            self.deadline = None;
            return if accepted { self.accepted() } else { None };
        }
        if accepted || !message.starts_with(AUTH_REQUIRED) {
            return None;
        }
        if !self.authenticated {
            self.refused = true;
            return None;
        }
        (!std::mem::replace(&mut self.replaceables_resent, true)).then(|| Again {
            subscriptions: BTreeSet::new(),
            replaceables: true,
        })
    }

    /// Authenticated: what was refused before, if anything, once.
    fn accepted(&mut self) -> Option<Again> {
        self.authenticated = true;
        let subscriptions = std::mem::take(&mut self.closed);
        self.resent.extend(subscriptions.iter().cloned());
        let replaceables = std::mem::take(&mut self.refused) && !self.replaceables_resent;
        self.replaceables_resent |= replaceables;
        (!subscriptions.is_empty() || replaceables).then_some(Again {
            subscriptions,
            replaceables,
        })
    }
}

#[cfg(test)]
mod tests {
    use nostr::nips::nip42;

    use super::*;

    fn url(text: &str) -> RelayUrl {
        RelayUrl::parse(text).unwrap_or_else(|| unreachable!("{text}"))
    }

    fn tag(event: &Event, name: &str) -> Option<String> {
        event
            .tags
            .iter()
            .find(|tag| tag.as_slice().first().map(String::as_str) == Some(name))
            .and_then(|tag| tag.content())
            .map(str::to_owned)
    }

    #[test]
    fn answer_is_signed_for_the_relay_and_the_challenge() -> anyhow::Result<()> {
        let keys = Keys::generate();
        let relay = url("wss://Relay.Example.org:443/");
        let mut auth = Auth::default();
        let event = auth
            .answer(&keys, &relay, "défi-1234")
            .ok_or_else(|| anyhow::anyhow!("no answer"))?;
        assert_eq!(event.kind, Kind::Authentication);
        assert_eq!(event.kind.as_u16(), 22242);
        assert_eq!(event.pubkey, keys.public_key());
        assert!(event.content.is_empty());
        event.verify()?;
        // The address as it is kept (the one the user typed, tidied).
        assert_eq!(
            tag(&event, "relay").as_deref(),
            Some("wss://relay.example.org")
        );
        assert_eq!(tag(&event, "challenge").as_deref(), Some("défi-1234"));
        // As a relay checks it (rust-nostr).
        let theirs = nostr::types::RelayUrl::parse("wss://relay.example.org")?;
        assert!(nip42::is_valid_auth_event(&event, &theirs, "défi-1234"));
        assert!(!nip42::is_valid_auth_event(&event, &theirs, "autre"));
        // Now: a relay refuses an answer out of date.
        let age = Timestamp::now()
            .as_secs()
            .abs_diff(event.created_at.as_secs());
        assert!(age < 60, "{age}");
        // The message sent.
        let message = ClientMessage::auth(event.clone()).as_json();
        assert!(message.starts_with(r#"["AUTH",{"#), "{message}");
        Ok(())
    }

    #[test]
    fn a_relay_of_the_house_keeps_its_port_and_path() {
        let keys = Keys::generate();
        let mut auth = Auth::default();
        let event = auth.answer(&keys, &url("ws://relais:7777/nostr"), "x");
        assert_eq!(
            event.and_then(|event| tag(&event, "relay")).as_deref(),
            Some("ws://relais:7777/nostr")
        );
    }

    #[test]
    fn challenges_out_of_bounds_are_not_answered() {
        let keys = Keys::generate();
        let relay = url("wss://relay.example.org");
        let mut auth = Auth::default();
        assert!(auth.answer(&keys, &relay, "").is_none());
        assert!(
            auth.answer(&keys, &relay, &"a".repeat(MAX_CHALLENGE + 1))
                .is_none()
        );
        assert!(
            auth.answer(&keys, &relay, &"a".repeat(MAX_CHALLENGE))
                .is_some()
        );
        for _ in 1..MAX_CHALLENGES {
            assert!(auth.answer(&keys, &relay, "encore").is_some());
        }
        assert!(
            auth.answer(&keys, &relay, "de trop").is_none(),
            "a signature per challenge: bounded"
        );
    }

    /// Closed and refused for lack of authentication, then accepted: sent
    /// again.
    #[test]
    fn accepted_sends_again_what_was_refused() -> anyhow::Result<()> {
        let keys = Keys::generate();
        let relay = url("wss://relay.example.org");
        let mut auth = Auth::default();
        auth.closed(
            "warren:letters",
            true,
            "auth-required: we only serve DMs to their owner",
        );
        auth.closed("warren:states", true, "error: something else");
        let other = EventBuilder::new(Kind::from(10934), "état").finalize(&keys)?;
        assert_eq!(
            auth.ok(other.id, false, "auth-required: sign in first"),
            None
        );
        let answer = auth
            .answer(&keys, &relay, "défi")
            .ok_or_else(|| anyhow::anyhow!("no answer"))?;
        // The OK of another event changes nothing.
        assert_eq!(auth.ok(other.id, true, ""), None);
        assert_eq!(
            auth.ok(answer.id, true, ""),
            Some(Again {
                subscriptions: BTreeSet::from(["warren:letters".to_owned()]),
                replaceables: true,
            })
        );
        // Once only.
        assert_eq!(auth.ok(answer.id, true, ""), None);
        Ok(())
    }

    /// Refused: nothing sent again (no loop with a relay that does not
    /// want this key); a new challenge may be answered.
    #[test]
    fn refused_sends_nothing_again() -> anyhow::Result<()> {
        let keys = Keys::generate();
        let relay = url("wss://relay.example.org");
        let mut auth = Auth::default();
        auth.closed("warren:letters", true, "auth-required:");
        let answer = auth
            .answer(&keys, &relay, "défi")
            .ok_or_else(|| anyhow::anyhow!("no answer"))?;
        assert_eq!(auth.ok(answer.id, false, "restricted: not allowed"), None);
        let again = auth
            .answer(&keys, &relay, "nouveau défi")
            .ok_or_else(|| anyhow::anyhow!("no answer"))?;
        assert_eq!(
            auth.ok(again.id, true, "").map(|again| again.subscriptions),
            Some(BTreeSet::from(["warren:letters".to_owned()]))
        );
        Ok(())
    }

    /// A subscription not sent here, closed by the relay: not kept.
    #[test]
    fn unknown_subscription_is_not_kept() -> anyhow::Result<()> {
        let keys = Keys::generate();
        let mut auth = Auth::default();
        assert_eq!(auth.closed("invented", false, "auth-required:"), None);
        let answer = auth
            .answer(&keys, &url("wss://relay.example.org"), "défi")
            .ok_or_else(|| anyhow::anyhow!("no answer"))?;
        assert_eq!(auth.ok(answer.id, true, ""), None, "nothing to send again");
        assert!(auth.closed.is_empty());
        Ok(())
    }

    /// Refused after the authentication was accepted: sent again at once,
    /// but once only for each subscription and for the replaceables.
    #[test]
    fn refused_after_the_ok_is_sent_again_once() -> anyhow::Result<()> {
        let keys = Keys::generate();
        let mut auth = Auth::default();
        let answer = auth
            .answer(&keys, &url("wss://relay.example.org"), "défi")
            .ok_or_else(|| anyhow::anyhow!("no answer"))?;
        assert_eq!(auth.ok(answer.id, true, ""), None);
        assert_eq!(
            auth.closed("warren:letters", true, "auth-required: again"),
            Some(Again {
                subscriptions: BTreeSet::from(["warren:letters".to_owned()]),
                replaceables: false,
            })
        );
        assert_eq!(
            auth.closed("warren:letters", true, "auth-required: again"),
            None,
            "no loop"
        );
        let state = EventBuilder::new(Kind::from(10934), "état").finalize(&keys)?;
        assert_eq!(
            auth.ok(state.id, false, "auth-required: sign in"),
            Some(Again {
                subscriptions: BTreeSet::new(),
                replaceables: true,
            })
        );
        assert_eq!(auth.ok(state.id, false, "auth-required: sign in"), None);
        Ok(())
    }

    /// No `OK` to the answer: what was refused is sent again when the wait
    /// is over, and later refusals at once.
    #[tokio::test(start_paused = true)]
    async fn no_ok_sends_again_after_the_wait() -> anyhow::Result<()> {
        let keys = Keys::generate();
        let mut auth = Auth::default();
        assert_eq!(auth.deadline(), None);
        auth.closed("warren:letters", true, "auth-required:");
        auth.answer(&keys, &url("wss://relay.example.org"), "défi")
            .ok_or_else(|| anyhow::anyhow!("no answer"))?;
        assert_eq!(auth.deadline(), Some(Instant::now() + AUTH_WAIT));
        assert_eq!(
            auth.waited().map(|again| again.subscriptions),
            Some(BTreeSet::from(["warren:letters".to_owned()]))
        );
        assert_eq!(auth.deadline(), None);
        assert!(
            auth.closed("warren:states", true, "auth-required:")
                .is_some()
        );
        Ok(())
    }
}
