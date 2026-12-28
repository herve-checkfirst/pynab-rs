//! The choreographies made in the page Choreographies of nabweb-rs, shared by
//! nabweb-rs, which writes them, and nabz, which plays them: the model and its
//! encoding (`chor`), and the contract of the files, so that both programs
//! read the same names, usages and paths. No input or output here: each
//! program reads and writes the files its own way.
//!
//! Under the data directory ([`DATA_DIR`]), written by nabweb-rs:
//! - `nabchor/choreographies/nabchor/<name>.chor`, played by nabd as the
//!   resource `nabchor/<name>.chor`; `<name>.json`, its title and model
//!   ([`Saved`]); `boucle/<name>.chor`, the same played in a loop, for the
//!   usages with a sound (nabd stops a choreography at the end of the sound);
//! - `nabchor/etat/usages.json` ([`Usages`]): where the services use them.
//!
//! Only these two leaves belong to nabweb: `nabchor` and
//! `nabchor/choreographies` stay root's, otherwise nabweb could put sounds or
//! choreographies there that nabd (root) would play for other services
//! (nabd-rs/src/resources.rs looks in every folder of the data directory).

pub mod chor;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use chor::Choreography;
pub use nabtags::DATA_DIR;

/// The library, relative to the data directory.
pub const LIBRARY: &str = "nabchor/choreographies/nabchor";
/// Looped versions, in the library.
pub const LOOPED: &str = "boucle";
/// The usages, relative to the data directory.
pub const USAGES: &str = "nabchor/etat/usages.json";
pub const MAX_NAME: usize = 40;
pub const MAX_TITLE: usize = 60;
pub const MAX_SAVED: usize = 100;
pub const MAX_TAGS: usize = 200;
/// The uid of a tag as nabd gives it, shared with the remembered tags.
pub use nabtags::{MAX_UID, valid_uid};

/// Lower case letters, digits, `-` and `_`, starting with a letter or a
/// digit: nothing that a resource of nabd reads as a path or a pattern
/// (`/`, `..`, `;`, `*`).
pub fn valid_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_lowercase() || first.is_ascii_digit())
        && name.len() <= MAX_NAME
        && bytes.all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
}

/// 1 to 60 characters, without control characters nor the invisible ones
/// that change how a text is shown (`nabtags::invisible`: direction marks,
/// zero widths…).
pub fn valid_title(title: &str) -> bool {
    nabtags::valid_label(title, MAX_TITLE)
}

/// A name for a choreography of this title, as the rabbit that receives it
/// from its family makes it (1.16): letters without their accents, in
/// lower case, the rest `-`; `choregraphie` when nothing is left. Room is
/// left for a suffix (`-2`… `-100`) when the name is taken.
pub fn name_of(title: &str) -> String {
    let mut name = String::new();
    for c in title.chars().flat_map(char::to_lowercase) {
        let plain = match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => "a",
            'ç' => "c",
            'è' | 'é' | 'ê' | 'ë' => "e",
            'ì' | 'í' | 'î' | 'ï' => "i",
            'ñ' => "n",
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => "o",
            'ù' | 'ú' | 'û' | 'ü' => "u",
            'ý' | 'ÿ' => "y",
            'œ' => "oe",
            'æ' => "ae",
            c if c.is_ascii_lowercase() || c.is_ascii_digit() => {
                name.push(c);
                continue;
            }
            _ => "-",
        };
        if plain != "-" || (!name.is_empty() && !name.ends_with('-')) {
            name.push_str(plain);
        }
    }
    let mut name: String = name.chars().take(MAX_NAME - 4).collect();
    while name.ends_with('-') {
        name.pop();
    }
    if name.is_empty() {
        "choregraphie".to_owned()
    } else {
        name
    }
}

/// The resource of a saved choreography for nabd.
pub fn resource(name: &str, looped: bool) -> String {
    if looped {
        format!("nabchor/{LOOPED}/{name}.chor")
    } else {
        format!("nabchor/{name}.chor")
    }
}

/// Where a service plays a choreography; the key is the one of usages.json.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Usage {
    /// A message read aloud (nabmessagesd).
    Message,
    /// The wishes and the song (nabbirthdayd).
    Birthday,
    /// The chime of the hour (nabclockd).
    Chime,
    /// The sound of waking up (nabclockd).
    Wakeup,
    /// The sound of going to sleep (nabclockd).
    Sleep,
    /// The moods (nabsurprised).
    Surprise,
    /// The tai chi, a choreography alone, without sound (nabtaichid).
    Taichi,
}

impl Usage {
    /// In the order of the page.
    pub const ALL: [Usage; 7] = [
        Usage::Message,
        Usage::Birthday,
        Usage::Chime,
        Usage::Wakeup,
        Usage::Sleep,
        Usage::Surprise,
        Usage::Taichi,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Usage::Message => "message",
            Usage::Birthday => "birthday",
            Usage::Chime => "chime",
            Usage::Wakeup => "wakeup",
            Usage::Sleep => "sleep",
            Usage::Surprise => "surprise",
            Usage::Taichi => "taichi",
        }
    }

    pub fn from_key(key: &str) -> Option<Usage> {
        Usage::ALL.into_iter().find(|usage| usage.key() == key)
    }

    /// With a sound: the looped version, which lasts as long as the sound.
    pub fn looped(self) -> bool {
        self != Usage::Taichi
    }
}

/// `usages.json`: `{"usages": {usage: name}, "tags": {uid: name}}`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usages {
    #[serde(default)]
    pub usages: BTreeMap<String, String>,
    #[serde(default)]
    pub tags: BTreeMap<String, String>,
}

impl Usages {
    /// The name chosen for a usage, if it is a valid one.
    pub fn chosen(&self, usage: Usage) -> Option<&str> {
        self.usages
            .get(usage.key())
            .map(String::as_str)
            .filter(|name| valid_name(name))
    }

    /// The name of the choreography of a tag, if it is a valid one.
    pub fn of_tag(&self, uid: &str) -> Option<&str> {
        self.tags
            .get(uid)
            .map(String::as_str)
            .filter(|name| valid_name(name))
    }

    /// After a rename (`Some(to)`) or a delete (`None`) of `name`: the
    /// usages and the tags follow; deleted, the services get their usual
    /// choreography back and the tags no longer play anything.
    pub fn follow(&mut self, name: &str, to: Option<&str>) {
        for map in [&mut self.usages, &mut self.tags] {
            match to {
                Some(to) => map
                    .values_mut()
                    .filter(|value| value.as_str() == name)
                    .for_each(|value| to.clone_into(value)),
                None => map.retain(|_, value| value != name),
            }
        }
    }
}

/// A saved choreography (`<name>.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Saved {
    pub title: String,
    pub choreography: Choreography,
}

impl Saved {
    /// A saved choreography as the page wrote it: a valid title and model.
    pub fn parse(text: &str) -> Option<Saved> {
        let saved: Saved = serde_json::from_str(text).ok()?;
        (valid_title(&saved.title) && saved.choreography.check().is_ok()).then_some(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        for name in ["a", "fete", "reveil-2", "x_y", "0", &"a".repeat(40)] {
            assert!(valid_name(name), "{name}");
        }
        for name in [
            "",
            "-a",
            "_a",
            "A",
            "fête",
            "a/b",
            "..",
            "a.b",
            "a;b",
            "*",
            "a b",
            &"a".repeat(41),
        ] {
            assert!(!valid_name(name), "{name}");
        }
    }

    #[test]
    fn names_of_titles() {
        assert_eq!(name_of("Fête des lapins"), "fete-des-lapins");
        assert_eq!(name_of("  L'Œuf -- de Pâques !"), "l-oeuf-de-paques");
        assert_eq!(name_of("🐰"), "choregraphie");
        assert_eq!(name_of("Ça 2"), "ca-2");
        assert_eq!(name_of(&"abcdefghij".repeat(5)).len(), MAX_NAME - 4);
        for title in [
            "Fête",
            "../../etc",
            "a\u{202E}b",
            "日本",
            "-x-",
            &"é".repeat(60),
        ] {
            let name = name_of(title);
            assert!(
                valid_name(&name) && valid_name(&format!("{name}-100")),
                "{title}"
            );
        }
    }

    #[test]
    fn titles() {
        assert!(valid_title("Fête des lapins"));
        assert!(valid_title(&"é".repeat(60)));
        assert!(valid_title("🐰 Lapin"));
        for title in [
            "",
            "a\nb",
            "a\u{202E}b",
            "a\u{200B}b",
            "\u{FEFF}a",
            // Beyond the list of 1.15: a soft hyphen, a separator of
            // paragraphs (nabtags::invisible).
            "a\u{AD}b",
            "a\u{2029}b",
            &"é".repeat(61),
        ] {
            assert!(!valid_title(title), "{title:?}");
        }
    }

    #[test]
    fn uids() {
        assert!(valid_uid("d0:02:1b:05:04:03:02:01"));
        for uid in ["", "D0:02", "d0 02", "d0/02", "<b>", &"a".repeat(65)] {
            assert!(!valid_uid(uid), "{uid:?}");
        }
    }

    #[test]
    fn usages_follow_a_rename_or_a_delete() {
        let mut usages = Usages::default();
        usages
            .usages
            .insert("message".to_owned(), "fete".to_owned());
        usages
            .usages
            .insert("taichi".to_owned(), "calme".to_owned());
        usages.tags.insert("d0:02".to_owned(), "fete".to_owned());
        usages.follow("fete", Some("noel"));
        assert_eq!(usages.chosen(Usage::Message), Some("noel"));
        assert_eq!(usages.of_tag("d0:02"), Some("noel"));
        usages.follow("noel", None);
        assert_eq!(usages.chosen(Usage::Message), None);
        assert_eq!(usages.of_tag("d0:02"), None);
        assert_eq!(usages.chosen(Usage::Taichi), Some("calme"));
        // A name written by hand that is not one: ignored.
        usages.usages.insert("sleep".to_owned(), "../x".to_owned());
        assert_eq!(usages.chosen(Usage::Sleep), None);
    }

    #[test]
    fn usage_keys() {
        for usage in Usage::ALL {
            assert_eq!(Usage::from_key(usage.key()), Some(usage));
        }
        assert_eq!(Usage::from_key("radio"), None);
        assert!(!Usage::Taichi.looped() && Usage::Message.looped());
    }

    #[test]
    fn resources_and_saved_models() {
        assert_eq!(resource("fete", false), "nabchor/fete.chor");
        assert_eq!(resource("fete", true), "nabchor/boucle/fete.chor");
        let model =
            r#"{"title": "Fête", "choreography": {"tempo_ms": 100, "steps": [{"ticks": 1}]}}"#;
        assert!(Saved::parse(model).is_some());
        assert!(Saved::parse(r#"{"title": "Fête"}"#).is_none());
        let untitled =
            r#"{"title": "", "choreography": {"tempo_ms": 100, "steps": [{"ticks": 1}]}}"#;
        assert!(Saved::parse(untitled).is_none());
        let slow =
            r#"{"title": "Lent", "choreography": {"tempo_ms": 105, "steps": [{"ticks": 1}]}}"#;
        assert!(Saved::parse(slow).is_none());
    }
}
