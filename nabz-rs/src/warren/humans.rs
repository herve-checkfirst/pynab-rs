//! Messages of people allowed in the row, sent from a Nostr application as
//! private messages (NIP-17: a rumor, sealed and signed by the person, in a
//! gift wrap signed by a throwaway key; NIP-59). Only the people of the
//! list count; the text is never logged nor stored.

use nostr::nips::nip44;
use nostr::prelude::*;
use serde::Deserialize;

use super::protocol::{KIND_GIFT_WRAP, KIND_PRIVATE_MESSAGE, KIND_SEAL, MAX_EAR, MAX_WRAP};
/// The longest text said aloud (characters); beyond, cut.
pub const MAX_TEXT: usize = 280;

/// A private message: its author (the signer of the seal), its id and
/// date (the rumor's), its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Letter {
    pub author: PublicKey,
    pub id: String,
    pub created_at: u64,
    pub text: String,
}

#[derive(Deserialize)]
struct Rumor {
    #[serde(default)]
    id: String,
    pubkey: String,
    created_at: u64,
    kind: u16,
    content: String,
}

/// Opens the gift wrap `wrap` for `keys` (one decryption): its seal, not
/// checked yet. The caller looks at the author of the seal before paying
/// for [`open_seal`].
pub fn open_wrap(keys: &Keys, wrap: &Event) -> Option<Event> {
    if wrap.kind != Kind::from(KIND_GIFT_WRAP) || wrap.content.len() > MAX_WRAP {
        return None;
    }
    let seal = nip44::decrypt(keys.secret_key(), &wrap.pubkey, &wrap.content).ok()?;
    let seal = Event::from_json(seal).ok()?;
    (seal.kind == Kind::from(KIND_SEAL) && seal.content.len() <= MAX_WRAP).then_some(seal)
}

/// Opens the seal of a gift wrap (its signature, one decryption): the
/// rumor must be written by the signer of the seal. None for anything else.
pub fn open_seal(keys: &Keys, seal: &Event) -> Option<Letter> {
    seal.verify().ok()?;
    let rumor = nip44::decrypt(keys.secret_key(), &seal.pubkey, &seal.content).ok()?;
    let rumor: Rumor = serde_json::from_str(&rumor).ok()?;
    let author = PublicKey::from_hex(&rumor.pubkey).ok()?;
    if author != seal.pubkey || rumor.kind != KIND_PRIVATE_MESSAGE {
        return None;
    }
    // Without an id (some applications), the seal's stands for it.
    let id = if rumor.id.is_empty() {
        seal.id.to_hex()
    } else {
        rumor.id
    };
    Some(Letter {
        author,
        id,
        created_at: rumor.created_at,
        text: rumor.content,
    })
}

/// Both steps, for the tests.
#[cfg(test)]
fn unwrap(keys: &Keys, wrap: &Event) -> Option<Letter> {
    open_seal(keys, &open_wrap(keys, wrap)?)
}

/// What a message asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// `/oreilles 4 12` or `/ears 4 12`.
    Ears(u8, u8),
    /// Anything else: a wink, then the text said aloud (if the row allows
    /// it and the rabbit can speak).
    Say(String),
}

pub fn request(text: &str) -> Option<Request> {
    let text = text.trim();
    let mut words = text.split_whitespace();
    let first = words.next()?;
    if matches!(first, "/oreilles" | "/ears") {
        let left: u8 = words.next()?.parse().ok()?;
        let right: u8 = words.next()?.parse().ok()?;
        return (words.next().is_none() && left <= MAX_EAR && right <= MAX_EAR)
            .then_some(Request::Ears(left, right));
    }
    let said: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_TEXT)
        .collect();
    Some(Request::Say(said))
}

/// A gift wrap as an application makes it (tests, and the integration
/// test of the warren).
#[cfg(test)]
pub fn wrap(
    sender: &Keys,
    recipient: &PublicKey,
    text: &str,
    created_at: u64,
) -> anyhow::Result<Event> {
    let rumor = serde_json::json!({
        "id": format!("{:064x}", fastrand::u128(..)),
        "pubkey": sender.public_key().to_hex(),
        "created_at": created_at,
        "kind": KIND_PRIVATE_MESSAGE,
        "tags": [["p", recipient.to_hex()]],
        "content": text,
    });
    let sealed = nip44::encrypt(
        sender.secret_key(),
        recipient,
        rumor.to_string(),
        nip44::Version::V2,
    )?;
    let seal = EventBuilder::new(Kind::from(KIND_SEAL), sealed)
        .custom_created_at(Timestamp::from_secs(created_at))
        .finalize(sender)?;
    let throwaway = Keys::generate();
    let wrapped = nip44::encrypt(
        throwaway.secret_key(),
        recipient,
        seal.as_json(),
        nip44::Version::V2,
    )?;
    Ok(EventBuilder::new(Kind::from(KIND_GIFT_WRAP), wrapped)
        .tag(Tag::public_key(*recipient))
        // NIP-59: the date of the wrap is moved back (up to two days).
        .custom_created_at(Timestamp::from_secs(created_at.saturating_sub(3600)))
        .finalize(&throwaway)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_a_private_message() -> anyhow::Result<()> {
        let (lea, lapin, eve) = (Keys::generate(), Keys::generate(), Keys::generate());
        let wrapped = wrap(&lea, &lapin.public_key(), "Bonne nuit !", 1_800_000_000)?;
        let letter = unwrap(&lapin, &wrapped).ok_or_else(|| anyhow::anyhow!("not opened"))?;
        assert_eq!(letter.author, lea.public_key());
        assert_eq!(letter.text, "Bonne nuit !");
        assert_eq!(letter.created_at, 1_800_000_000);
        // Not for Eve.
        assert_eq!(unwrap(&eve, &wrapped), None);
        Ok(())
    }

    #[test]
    fn refuses_a_rumor_of_another_author() -> anyhow::Result<()> {
        let (lea, lapin, eve) = (Keys::generate(), Keys::generate(), Keys::generate());
        // Eve seals a rumor that claims to be Léa's.
        let rumor = serde_json::json!({
            "pubkey": lea.public_key().to_hex(),
            "created_at": 1, "kind": 14, "tags": [], "content": "je suis Léa",
        });
        let sealed = nip44::encrypt(
            eve.secret_key(),
            &lapin.public_key(),
            rumor.to_string(),
            nip44::Version::V2,
        )?;
        let seal = EventBuilder::new(Kind::from(KIND_SEAL), sealed).finalize(&eve)?;
        let throwaway = Keys::generate();
        let wrapped = nip44::encrypt(
            throwaway.secret_key(),
            &lapin.public_key(),
            seal.as_json(),
            nip44::Version::V2,
        )?;
        let wrapped =
            EventBuilder::new(Kind::from(KIND_GIFT_WRAP), wrapped).finalize(&throwaway)?;
        assert_eq!(unwrap(&lapin, &wrapped), None);
        // A seal whose signature is broken.
        let mut broken = seal.clone();
        broken.content = nip44::encrypt(
            lea.secret_key(),
            &lapin.public_key(),
            rumor.to_string(),
            nip44::Version::V2,
        )?;
        let wrapped = nip44::encrypt(
            throwaway.secret_key(),
            &lapin.public_key(),
            broken.as_json(),
            nip44::Version::V2,
        )?;
        let wrapped =
            EventBuilder::new(Kind::from(KIND_GIFT_WRAP), wrapped).finalize(&throwaway)?;
        assert_eq!(unwrap(&lapin, &wrapped), None);
        Ok(())
    }

    #[test]
    fn requests() {
        assert_eq!(request("/oreilles 4 12"), Some(Request::Ears(4, 12)));
        assert_eq!(request("  /ears 0 16 "), Some(Request::Ears(0, 16)));
        assert_eq!(request("/oreilles 4 17"), None);
        assert_eq!(request("/oreilles 4"), None);
        assert_eq!(request("/oreilles 4 5 6"), None);
        assert_eq!(request(""), None);
        assert_eq!(
            request("Coucou\nle lapin"),
            Some(Request::Say("Coucou\nle lapin".replace('\n', " ")))
        );
        let long = "a".repeat(MAX_TEXT + 10);
        assert_eq!(request(&long), Some(Request::Say("a".repeat(MAX_TEXT))));
    }
}
