//! What the people allowed in the row ask the warren, in their private
//! messages (opened and checked by the Nostr hub: `nostr_hub::letters`): the
//! ears, or a text said aloud. The text is never logged nor stored.

use super::protocol::MAX_EAR;
/// The longest text said aloud (characters); beyond, cut.
pub const MAX_TEXT: usize = 280;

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

#[cfg(test)]
mod tests {
    use super::*;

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
