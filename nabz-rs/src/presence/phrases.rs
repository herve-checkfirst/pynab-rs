//! The phrase said after the greeting, for a phone whose card asks for one
//! (column `speak_phrase`): one of its phrases and of those for everyone
//! (table nabpresenced_phrase), with its first name. Their voices are made
//! in advance by the service "voices prepared" (`messages::prepare`), only
//! when the phrases, the boxes or the first names change: a return asks
//! nothing of the message server, it only looks whether a file is there.
//! Neither the draw nor the phrase is ever logged.

/// The phrases of the phones that say one, while the card Accueil is on:
/// (phone, first name, phrase), theirs and those for everyone. Read by the
/// welcome and by `messages::prepare::wanted`, which makes their voices:
/// one query, so that the texts, once the name is put in
/// ([`nabvoices::fill`]), are the same, or the voice would not be found.
/// The card off, no voice is made for nothing (up to 120).
pub const SPOKEN: &str = "SELECT phone.id, phone.name::text, phrase.text::text \
     FROM nabpresenced_phone phone JOIN nabpresenced_phrase phrase \
     ON phrase.phone_id = phone.id OR phrase.phone_id IS NULL \
     WHERE phone.speak_phrase \
     AND coalesce((SELECT enabled FROM nabpresenced_config WHERE id = 1), false) \
     ORDER BY phone.id, phrase.id";

/// The phrase said at a return, among those whose voice is `ready`: at
/// random, but never `last` (said at the previous return of this phone)
/// unless no other is ready. None when no voice is ready: the greeting
/// alone.
pub fn draw<'a>(
    ready: &[&'a str],
    last: Option<&str>,
    random: &mut fastrand::Rng,
) -> Option<&'a str> {
    let others: Vec<&'a str> = ready
        .iter()
        .copied()
        .filter(|phrase| Some(*phrase) != last)
        .collect();
    let pool = if others.is_empty() { ready } else { &others };
    if pool.is_empty() {
        return None; // an empty range would make fastrand panic
    }
    pool.get(random.usize(..pool.len())).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHRASES: [&str; 3] = ["Bonjour Léa !", "Te revoilà, Léa !", "Coucou Léa"];

    #[test]
    fn no_phrase_twice_in_a_row() {
        let mut random = fastrand::Rng::with_seed(7);
        let mut last: Option<&str> = None;
        let mut said = std::collections::HashSet::new();
        for _ in 0..200 {
            let phrase = draw(&PHRASES, last, &mut random);
            assert!(phrase.is_some());
            assert_ne!(phrase, last, "the same phrase twice in a row");
            said.extend(phrase);
            last = phrase;
        }
        assert_eq!(said.len(), PHRASES.len(), "every phrase comes in turn");
        // Two ready: they alternate.
        let two = &PHRASES[..2];
        assert_eq!(draw(two, Some(two[0]), &mut random), Some(two[1]));
        assert_eq!(draw(two, Some(two[1]), &mut random), Some(two[0]));
    }

    #[test]
    fn single_phrase_said_each_time() {
        let mut random = fastrand::Rng::with_seed(7);
        let one = &PHRASES[..1];
        assert_eq!(draw(one, None, &mut random), Some(one[0]));
        assert_eq!(draw(one, Some(one[0]), &mut random), Some(one[0]));
        // The same text twice (for everyone and for the phone): still one.
        let twice = [PHRASES[0], PHRASES[0]];
        assert_eq!(
            draw(&twice, Some(PHRASES[0]), &mut random),
            Some(PHRASES[0])
        );
        // The last one said is no longer ready (its phrase removed).
        assert_eq!(draw(one, Some(PHRASES[2]), &mut random), Some(one[0]));
    }

    #[test]
    fn no_ready_phrase_gesture_only() {
        let mut random = fastrand::Rng::with_seed(7);
        assert_eq!(draw(&[], None, &mut random), None);
        assert_eq!(draw(&[], Some(PHRASES[0]), &mut random), None);
    }
}
