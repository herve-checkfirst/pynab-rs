//! The settings of the Welcome home card (nabweb-rs, tables
//! nabpresenced_* of migration 0005_presence) that nabz and nabweb-rs must
//! read alike: the bounds of the columns, the greetings, the quiet hours,
//! the phrases of the welcome (table nabpresenced_phrase, migration
//! 0009_voices).

/// Most phones followed: every phone is called once a minute, and a round of
/// calls must fit in the shortest period (nabz checks it at compile time,
/// src/presence/household.rs).
pub const MAX_PHONES: usize = 6;
/// Longest first name (column `name`).
pub const MAX_NAME: usize = 40;
/// The absence after which a return is greeted, in minutes: bounds and
/// default (column `absence_minutes`).
pub const MIN_ABSENCE: i32 = 5;
pub const MAX_ABSENCE: i32 = 1440;
pub const DEFAULT_ABSENCE: i32 = 30;
/// Longest key of a greeting (column `greeting`).
pub const MAX_GREETING: usize = 60;

/// Most phrases of the welcome for everyone, and for each phone: each one
/// is a voice to prepare (for everyone: one per phone that says a phrase).
pub const MAX_PHRASES: usize = 10;
/// Longest phrase of the welcome, `{prénom}` included (column `text`).
pub const MAX_PHRASE: usize = 120;

/// A first name: 1 to [`MAX_NAME`] characters, on one line, without
/// invisible characters ([`visible_line`]).
pub fn valid_name(name: &str) -> bool {
    (1..=MAX_NAME).contains(&name.chars().count()) && visible_line(name)
}

/// A phrase of the welcome: 1 to [`MAX_PHRASE`] characters, on one line,
/// without invisible characters ([`visible_line`]).
pub fn valid_phrase(phrase: &str) -> bool {
    (1..=MAX_PHRASE).contains(&phrase.chars().count()) && visible_line(phrase)
}

/// None of the characters is a control character (a new line…) nor an
/// invisible format character (Unicode category Cf: direction marks such
/// as U+202E, zero width spaces such as U+200B…).
fn visible_line(text: &str) -> bool {
    !text.chars().any(|c| c.is_control() || format_character(c))
}

/// The characters of Unicode category Cf (format) that a name could hide
/// or turn around: the ranges of Unicode 15 (without a table of categories
/// in the standard library). Also ignored in a typed address
/// ([`crate::Address::from_typed`]).
pub(crate) fn format_character(c: char) -> bool {
    matches!(c,
        '\u{AD}' | '\u{600}'..='\u{605}' | '\u{61C}' | '\u{6DD}' | '\u{70F}' | '\u{890}'..='\u{891}'
        | '\u{8E2}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206F}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}'
        | '\u{110BD}' | '\u{110CD}' | '\u{13430}'..='\u{1343F}' | '\u{1BCA0}'..='\u{1BCA3}'
        | '\u{1D173}'..='\u{1D17A}' | '\u{E0001}' | '\u{E0020}'..='\u{E007F}')
}

/// What the rabbit does to greet someone back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Greeting {
    /// Ears and lights (a choreography of nabz, without sound): the default.
    EarsAndLights,
    /// The tai chi of pynab.
    Taichi,
    /// A sound of the moods (Surprises).
    Surprise,
    /// A sound of waking up (Clock).
    Wakeup,
    /// A choreography saved in the page Choreographies.
    Choreography(String),
}

/// Prefix of the key of a saved choreography.
const CHOREOGRAPHY: &str = "chor:";

impl Greeting {
    /// The greetings of the list of the card, before the saved choreographies.
    pub const BUILT_IN: [Greeting; 4] = [
        Greeting::EarsAndLights,
        Greeting::Taichi,
        Greeting::Surprise,
        Greeting::Wakeup,
    ];

    /// Its key in the database: "ears-and-lights", "taichi", "surprise",
    /// "wakeup" or "chor:<name>".
    pub fn key(&self) -> String {
        match self {
            Greeting::EarsAndLights => "ears-and-lights".to_owned(),
            Greeting::Taichi => "taichi".to_owned(),
            Greeting::Surprise => "surprise".to_owned(),
            Greeting::Wakeup => "wakeup".to_owned(),
            Greeting::Choreography(name) => format!("{CHOREOGRAPHY}{name}"),
        }
    }

    /// The greeting of a key; None if it is not one (the card refuses it,
    /// nabz plays the default one).
    pub fn from_key(key: &str) -> Option<Greeting> {
        match key {
            "ears-and-lights" => Some(Greeting::EarsAndLights),
            "taichi" => Some(Greeting::Taichi),
            "surprise" => Some(Greeting::Surprise),
            "wakeup" => Some(Greeting::Wakeup),
            _ => key
                .strip_prefix(CHOREOGRAPHY)
                .filter(|name| nabchor::valid_name(name))
                .map(|name| Greeting::Choreography(name.to_owned())),
        }
    }
}

/// Quiet hours, in minutes since midnight (local time of the rabbit): no
/// greeting from `start` (included) to `end` (excluded), over midnight if
/// `end` comes first; none if they are equal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quiet {
    pub start: u16,
    pub end: u16,
}

/// Minutes in a day: a time of the card is below.
pub const DAY_MINUTES: u16 = 24 * 60;

impl Quiet {
    pub fn contains(self, minute: u16) -> bool {
        if self.start <= self.end {
            (self.start..self.end).contains(&minute)
        } else {
            minute >= self.start || minute < self.end
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greeting_keys() {
        for greeting in Greeting::BUILT_IN
            .into_iter()
            .chain([Greeting::Choreography("danse-1".to_owned())])
        {
            assert_eq!(Greeting::from_key(&greeting.key()), Some(greeting));
        }
        for refused in [
            "chor:",
            "chor:../x",
            "chor:A",
            "chor:a;b",
            "Taichi",
            "sound:x",
        ] {
            assert_eq!(Greeting::from_key(refused), None, "{refused}");
        }
        assert!(
            Greeting::Choreography("a".repeat(nabchor::MAX_NAME))
                .key()
                .len()
                <= MAX_GREETING
        );
    }

    #[test]
    fn names() {
        assert!(valid_name("Alice"));
        assert!(valid_name(&"é".repeat(MAX_NAME)));
        assert!(!valid_name(""));
        assert!(!valid_name(&"a".repeat(MAX_NAME + 1)));
        assert!(!valid_name("Bru\nno"));
        for hidden in [
            "Alice\u{202E}",
            "Al\u{200B}ice",
            "\u{FEFF}Bruno",
            "Chlo\u{AD}é",
        ] {
            assert!(!valid_name(hidden), "{hidden:?}");
        }
    }

    #[test]
    fn phrases() {
        assert!(valid_phrase("Te revoilà, {prénom} !"));
        assert!(valid_phrase(&"é".repeat(MAX_PHRASE)));
        assert!(!valid_phrase(""));
        assert!(!valid_phrase(&"a".repeat(MAX_PHRASE + 1)));
        assert!(!valid_phrase("Bonjour\n{prénom}"));
        assert!(!valid_phrase("Bonjour\u{202E} {prénom}"));
    }

    #[test]
    fn quiet_hours() {
        let night = Quiet {
            start: 22 * 60,
            end: 8 * 60,
        };
        assert!(night.contains(23 * 60));
        assert!(night.contains(0));
        assert!(night.contains(7 * 60 + 59));
        assert!(!night.contains(8 * 60));
        assert!(!night.contains(12 * 60));
        assert!(night.contains(22 * 60));
        let afternoon = Quiet {
            start: 13 * 60,
            end: 15 * 60,
        };
        assert!(afternoon.contains(14 * 60));
        assert!(!afternoon.contains(15 * 60));
        assert!(!afternoon.contains(9 * 60));
        let none = Quiet {
            start: 600,
            end: 600,
        };
        assert!(!(0..DAY_MINUTES).any(|minute| none.contains(minute)));
    }
}
