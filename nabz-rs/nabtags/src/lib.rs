//! The NFC tags shared by nabd-rs, nabz and nabweb-rs: the table of the
//! tag applications, the uid of a tag (shared with nabchor), and the tags
//! remembered by the rabbit.
//!
//! Tags remembered by the rabbit (pynab #419): a tag that cannot be
//! written (locked, read-only, unknown chip) gets its application, picture
//! and data from a file of the rabbit, by its uid. nabweb-rs writes the file
//! (NFC page, « Remember on the rabbit »), nabd-rs reads it at each detection
//! and reports the tag as if it held these data: the services need no
//! change. No input or output here: each program reads and writes the file
//! its own way.
//!
//! Under the data directory ([`DATA_DIR`]): `nabtags/etat/tags.json`
//! ([`Remembered`]). Only the leaf `etat` belongs to nabweb: `nabtags` stays
//! root's, otherwise nabweb could put sounds or choreographies there that
//! nabd (root) would play (nabd-rs/src/resources.rs looks in every folder of
//! the data directory). nabd-rs reads it bounded (MAX_FILE_BYTES), without following
//! a link nor blocking on a pipe; nabweb-rs never writes a larger one
//! ([`Remembered::fits`]).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The data directory of the rabbit: one folder per service (or other
/// source of sounds: nabchor, nabpodcastd, nabblockly…) with its sounds and
/// choreographies, and the files written for nabd (tags, choreographies,
/// messages, episodes). Defined here only, the crate every program shares:
/// nabchor, nabd-rs and nabz re-export it, nabweb-rs takes it as the default
/// of `NABWEB_DATA_DIR`.
pub const DATA_DIR: &str = "/opt/nabz/donnees";

/// Applications of the Nabaztag tags (TAG_APPLICATIONS of pynab): the
/// number written on a tag, and the name nabd gives the services.
pub const APPLICATIONS: [(u8, &str); 18] = [
    (NO_APP_ID, NO_APP),
    (1, "nab8balld"),
    (2, "nabairqualityd"),
    (3, "nabblockly"),
    (4, "nabbookd"),
    (5, "nabclockd"),
    (6, "nabmastodond"),
    (7, "nabsurprised"),
    (8, "nabtaichid"),
    (9, "nabweatherd"),
    (10, "nabiftttd"),
    (11, "nabairqualityd"),
    (12, "nabradio"),
    (13, "nabwebhook"),
    // New in nabz: a choreography saved in the web page (nabweb-rs).
    (14, "nabchor"),
    // New in nabz: shuts down or reboots the rabbit (pynab #418); the tag's
    // text is the mode (shutdown_mode).
    (15, "nabshutdown"),
    // New in nabz: plays the latest episode of a podcast (pynab #22); the
    // tag's text is the number of the feed.
    (16, "nabpodcastd"),
    // New in nabz 1.13: reads an audio book of LibriVox, from where it was
    // left; the tag's text is the number of the book at LibriVox.
    (17, "nablibrivox"),
];
/// A tag without application.
pub const NO_APP: &str = "none";
pub const NO_APP_ID: u8 = 255;

/// Longest name of a podcast (column `name` of nabpodcastd_feed, migration
/// 0004_podcasts of nabweb-rs).
pub const MAX_PODCAST_NAME: usize = 60;

/// A podcast's name, as the Podcasts card (nabweb-rs) takes it and Home
/// Assistant sends it back (nabz): a label of MAX_PODCAST_NAME characters
/// at most ([`valid_label`]). A podcast added before 1.16 with an invisible
/// character in its name is no longer started by Home Assistant: rare, and
/// the rule of the card.
pub fn valid_podcast_name(name: &str) -> bool {
    valid_label(name, MAX_PODCAST_NAME)
}

/// Longest name of a radio (column `name` of nabradio_station and
/// nabradio_directory, migration 0012_radios of nabweb-rs): the card, the
/// directory and a radio sent by the family.
pub const MAX_RADIO_NAME: usize = 60;

/// The book of a tag of the application nablibrivox: its text, the number
/// of the book at LibriVox (1 to 9 digits, no sign, no leading zero).
pub fn librivox_book(data: Option<&str>) -> Option<i32> {
    let text = data?.trim();
    let digits = (1..=9).contains(&text.len())
        && text.bytes().all(|byte| byte.is_ascii_digit())
        && !text.starts_with('0');
    digits.then(|| text.parse().ok()).flatten()
}

/// Longest address on the web kept by the rabbit: the stream of a radio,
/// a podcast feed, the address of a webhook tag (columns `url` of
/// nabradio_station, nabradio_directory and nabpodcastd_feed of nabweb-rs).
pub const MAX_URL: usize = 500;

/// An address on the web, as the rabbit keeps it (a feed; the stream of a
/// radio, typed, from the directory of radios or from the family; the
/// address of a webhook tag): http(s), at most MAX_URL characters, no
/// spaces nor control characters. The one rule of nabz and nabweb-rs.
pub fn valid_url(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && url.len() > "https://".len()
        && url.chars().count() <= MAX_URL
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// A name or a title shown as it is (a radio, a choreography, a book sent
/// by the family): 1 to `max` characters, without control characters nor
/// invisible ones ([`invisible`]).
pub fn valid_label(text: &str, max: usize) -> bool {
    (1..=max).contains(&text.chars().count())
        && !text.chars().any(|c| c.is_control() || invisible(c))
}

/// A text from elsewhere (a directory, a catalogue, an answer of Shazam)
/// made a valid label ([`valid_label`]): without invisible characters, its
/// control characters and blanks made single spaces, cut to `max`
/// characters. None: nothing left.
pub fn clean_label(raw: &str, max: usize) -> Option<String> {
    let kept: String = raw
        .chars()
        .filter(|c| !invisible(*c))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let single: Vec<&str> = kept.split_whitespace().collect();
    let label: String = single.join(" ").chars().take(max).collect();
    let label = label.trim_end();
    (!label.is_empty()).then(|| label.to_owned())
}

/// A known application name.
pub fn known_app(app: &str) -> bool {
    APPLICATIONS.iter().any(|(_, name)| *name == app)
}

/// Mode of a tag of the application nabshutdown: its text, "reboot" or
/// "shutdown" (anything else: shutdown, the safe side of a damaged tag).
pub fn shutdown_mode(data: Option<&str>) -> &'static str {
    if data == Some("reboot") {
        "reboot"
    } else {
        "shutdown"
    }
}

/// The file, relative to the data directory.
pub const FILE: &str = "nabtags/etat/tags.json";
/// Read no further: a larger file is refused.
pub const MAX_FILE_BYTES: u64 = 64 * 1024;
/// Most tags remembered (TAGS_FULL of nabweb-rs says it).
pub const MAX_TAGS: usize = 200;
/// Longest uid of a tag, as nabd writes it (`d0:02:1b:…`).
pub const MAX_UID: usize = 64;
/// Longest data of a tag (written tags hold far less; the applications of
/// nabweb-rs keep theirs in the database and write `DATA_IN_LOCAL_DB`).
pub const MAX_DATA: usize = 256;

/// The uid of a tag as nabd gives it: lower case hexadecimal and `:`.
pub fn valid_uid(uid: &str) -> bool {
    (1..=MAX_UID).contains(&uid.len())
        && uid
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte) || byte == b':')
}

/// Longest name of a remembered tag (« porte-clés bleu, tiroir de l'entrée »).
pub const MAX_NAME: usize = 60;

/// The name of a tag as the NFC tags page takes it: spaces trimmed, at most
/// MAX_NAME characters, without control characters nor invisible ones
/// ([`invisible`]); empty: no name.
pub fn tidy_name(name: &str) -> Option<&str> {
    let name = name.trim();
    (name.chars().count() <= MAX_NAME && !name.chars().any(|c| c.is_control() || invisible(c)))
        .then_some(name)
}

/// A character of the Unicode categories Cf (format: the bidirectional
/// marks and overrides that turn a text round, the zero-width spaces and
/// joiners, the soft hyphen, the byte order mark…), Zl and Zp (line and
/// paragraph separators): invisible, or changing how the text around is
/// shown. The list of Unicode 16, with U+2065, unassigned, among them.
pub fn invisible(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{0600}'..='\u{0605}'
            | '\u{061C}'
            | '\u{06DD}'
            | '\u{070F}'
            | '\u{0890}'..='\u{0891}'
            | '\u{08E2}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{2028}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}'
            | '\u{110BD}'
            | '\u{110CD}'
            | '\u{13430}'..='\u{1343F}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0001}'
            | '\u{E0020}'..='\u{E007F}'
    )
}

/// Data of a tag: printable, at most MAX_DATA characters.
pub fn valid_data(data: &str) -> bool {
    data.chars().count() <= MAX_DATA && !data.chars().any(char::is_control)
}

/// What a remembered tag holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tag {
    /// Application name, as nabd reports it (`nabclockd`…).
    pub app: String,
    /// Picture of the tag (ztamps), as written tags hold it.
    pub picture: u8,
    /// Data of the application (`DATA_IN_LOCAL_DB`, `reboot`…), empty if
    /// none.
    #[serde(default)]
    pub data: String,
}

impl Tag {
    /// A known application, and printable data.
    pub fn valid(&self) -> bool {
        known_app(&self.app) && valid_data(&self.data)
    }
}

/// The file: the remembered tags by uid.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Remembered {
    pub tags: BTreeMap<String, Tag>,
}

impl Remembered {
    /// The file read back; None if it is not valid (JSON, bounds, names).
    pub fn parse(text: &str) -> Option<Remembered> {
        let remembered: Remembered = serde_json::from_str(text).ok()?;
        let valid = remembered.tags.len() <= MAX_TAGS
            && remembered
                .tags
                .iter()
                .all(|(uid, tag)| valid_uid(uid) && tag.valid());
        valid.then_some(remembered)
    }

    /// The tag remembered for this uid.
    pub fn of(&self, uid: &str) -> Option<&Tag> {
        self.tags.get(uid)
    }

    /// The file as nabweb-rs writes it (indented), if nabd-rs will read it
    /// (at most MAX_FILE_BYTES).
    pub fn to_file(&self) -> Option<Vec<u8>> {
        let text = serde_json::to_vec_pretty(self).ok()?;
        u64::try_from(text.len())
            .is_ok_and(|length| length <= MAX_FILE_BYTES)
            .then_some(text)
    }
}

/// The file of the names, relative to the data directory: beside the
/// tags, saved with them by nabzctl, but nabweb-rs's alone (nabd-rs never
/// reads it, and the file of the tags keeps the format of 1.5: a nabz
/// brought back to 1.5 still reads it).
pub const NAMES_FILE: &str = "nabtags/etat/tag-names.json";

/// The names given to remembered tags on the NFC tags page, by uid. Local:
/// never logged, never sent to nabd-rs nor elsewhere.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Names {
    pub names: BTreeMap<String, String>,
}

impl Names {
    /// The file read back; None if it is not valid (JSON, bounds, a name
    /// empty or not tidy).
    pub fn parse(text: &str) -> Option<Names> {
        let names: Names = serde_json::from_str(text).ok()?;
        let valid = names.names.len() <= MAX_TAGS
            && names.names.iter().all(|(uid, name)| {
                valid_uid(uid) && !name.is_empty() && tidy_name(name) == Some(name.as_str())
            });
        valid.then_some(names)
    }

    /// The name of the tag `uid`, if it has one.
    pub fn of(&self, uid: &str) -> Option<&str> {
        self.names.get(uid).map(String::as_str)
    }

    /// Gives `uid` the name `name` (tidy; empty: no name any more).
    pub fn set(&mut self, uid: &str, name: &str) {
        if name.is_empty() {
            self.names.remove(uid);
        } else {
            self.names.insert(uid.to_owned(), name.to_owned());
        }
    }

    /// The file as nabweb-rs writes it (indented); at most MAX_TAGS names
    /// of MAX_NAME characters: always small.
    pub fn to_file(&self) -> Option<Vec<u8>> {
        serde_json::to_vec_pretty(self).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn podcast_names() {
        assert!(valid_podcast_name("Les histoires de Pompon"));
        assert!(valid_podcast_name(&"é".repeat(MAX_PODCAST_NAME)));
        assert!(!valid_podcast_name(""));
        assert!(!valid_podcast_name("a\nb"));
        assert!(!valid_podcast_name(&"é".repeat(MAX_PODCAST_NAME + 1)));
        // The rule of every label shown as it is: no invisible character.
        for invisible in [
            "Pom\u{202E}pon",
            "Pom\u{200B}pon",
            "Pom\u{00AD}pon",
            "Pom\u{2028}pon",
        ] {
            assert!(!valid_podcast_name(invisible), "{invisible:?}");
        }
    }

    #[test]
    fn labels_cleaned() {
        assert_eq!(
            clean_label("  FIP \t Jazz ", 60),
            Some("FIP Jazz".to_owned())
        );
        assert_eq!(
            clean_label("FIP\u{200B}\u{202E}", 60),
            Some("FIP".to_owned())
        );
        assert_eq!(clean_label("FIP\r\nJazz", 60), Some("FIP Jazz".to_owned()));
        assert_eq!(clean_label("\u{FEFF} \u{200B}", 60), None);
        assert_eq!(clean_label("", 60), None);
        // Cut, then no blank left at its end.
        assert_eq!(clean_label("ab cd", 3), Some("ab".to_owned()));
        for raw in [
            "Les Misérables\n",
            "Le \u{202E}Petit Prince",
            &"é".repeat(300),
        ] {
            let label = clean_label(raw, 200).unwrap_or_default();
            assert!(valid_label(&label, 200), "{raw:?}");
        }
    }

    #[test]
    fn librivox_books() {
        assert_eq!(librivox_book(Some("47")), Some(47));
        assert_eq!(librivox_book(Some(" 20000 ")), Some(20000));
        assert_eq!(librivox_book(Some("999999999")), Some(999_999_999));
        for refused in [
            "",
            "0",
            "047",
            "-4",
            "+4",
            "4a",
            "1234567890",
            "DATA_IN_LOCAL_DB",
        ] {
            assert_eq!(librivox_book(Some(refused)), None, "{refused}");
        }
        assert_eq!(librivox_book(None), None);
    }

    #[test]
    fn urls() {
        assert!(valid_url("https://radio.example.org/fip.mp3?id=1&t=2"));
        assert!(valid_url("http://example.org/feed"));
        for url in [
            "",
            "https://",
            "ftp://example.org/",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://example.org/a b",
            "https://example.org/\n",
        ] {
            assert!(!valid_url(url), "{url}");
        }
        let longest = format!("https://{}", "a".repeat(MAX_URL - "https://".len()));
        assert!(valid_url(&longest));
        assert!(!valid_url(&format!("{longest}a")));
    }

    #[test]
    fn labels() {
        assert!(valid_label("FIP", 60) && valid_label(&"é".repeat(60), 60));
        for refused in ["", "a\nb", "a\u{202E}b", "a\u{200B}b", "a\u{AD}b"] {
            assert!(!valid_label(refused, 60), "{refused:?}");
        }
        assert!(!valid_label(&"é".repeat(61), 60));
    }

    #[test]
    fn uids() {
        assert!(valid_uid("d0:02:1b:05:04:03:02:01"));
        for uid in ["", "D0:02", "d0/02", "d0:02 ", &"a".repeat(MAX_UID + 1)] {
            assert!(!valid_uid(uid), "{uid:?}");
        }
    }

    #[test]
    fn data() {
        assert!(valid_data("") && valid_data("DATA_IN_LOCAL_DB") && valid_data("Pomme d'été"));
        assert!(!valid_data("a\nb"));
        assert!(!valid_data(&"é".repeat(MAX_DATA + 1)));
    }

    #[test]
    fn applications() {
        assert!(known_app("nabshutdown") && known_app("none") && known_app("nabchor"));
        assert!(known_app("nabpodcastd"));
        assert!(!known_app("nabinconnu"));
        assert!(APPLICATIONS.contains(&(16, "nabpodcastd")));
        assert!(APPLICATIONS.contains(&(17, "nablibrivox")));
        assert_eq!(shutdown_mode(Some("reboot")), "reboot");
        assert_eq!(shutdown_mode(Some("Reboot")), "shutdown");
        assert_eq!(shutdown_mode(None), "shutdown");
    }

    /// The worst file nabweb-rs could write: refused before writing, never
    /// left for nabd-rs to refuse whole.
    #[test]
    fn largest_files() {
        let tag = |data: &str| Tag {
            app: "nabairqualityd".to_owned(),
            picture: 255,
            data: data.to_owned(),
        };
        let worst = Remembered {
            tags: (0..MAX_TAGS)
                .map(|n| (format!("{n:064x}"), tag(&"\"".repeat(MAX_DATA))))
                .collect(),
        };
        assert_eq!(worst.to_file(), None);
        let usual = Remembered {
            tags: (0..MAX_TAGS)
                .map(|n| (format!("d0:02:{n:02x}"), tag("DATA_IN_LOCAL_DB")))
                .collect(),
        };
        assert!(usual.to_file().is_some_and(|text| Remembered::parse(
            std::str::from_utf8(&text).unwrap_or_default()
        ) == Some(usual.clone())));
    }

    #[test]
    fn names() {
        assert_eq!(tidy_name(""), Some(""));
        assert_eq!(tidy_name("   "), Some(""));
        assert_eq!(
            tidy_name("  porte-clés bleu, tiroir de l'entrée "),
            Some("porte-clés bleu, tiroir de l'entrée")
        );
        assert_eq!(
            tidy_name("<b>Zoé</b> & \"Léo\""),
            Some("<b>Zoé</b> & \"Léo\"")
        );
        let longest = "é".repeat(MAX_NAME);
        assert_eq!(tidy_name(&longest), Some(longest.as_str()));
        assert_eq!(tidy_name(&format!(" {longest} ")), Some(longest.as_str()));
        assert_eq!(tidy_name(&"é".repeat(MAX_NAME + 1)), None);
        for refused in [
            "a\nb",
            "a\u{7}b",
            "a\u{85}b",
            "a\u{202E}b",
            "a\u{2066}b",
            "a\u{200B}b",
            "a\u{FEFF}b",
            "a\u{AD}b",
            "a\u{2028}b",
            "a\u{2029}b",
        ] {
            assert_eq!(tidy_name(refused), None, "{refused:?}");
        }
    }

    #[test]
    fn file_of_the_names() -> anyhow::Result<()> {
        let mut names = Names::default();
        names.set("d0:02", "porte-clés bleu, tiroir de l'entrée");
        names.set("e0:04", "");
        let text = String::from_utf8(names.to_file().unwrap_or_default())?;
        assert_eq!(Names::parse(&text), Some(names.clone()));
        assert_eq!(
            names.of("d0:02"),
            Some("porte-clés bleu, tiroir de l'entrée")
        );
        assert_eq!(names.of("e0:04"), None);
        names.set("d0:02", "");
        assert_eq!(names, Names::default());
        for refused in [
            "",
            "{",
            r#"{"names": {"D0": "carte"}}"#,
            r#"{"names": {"d0": ""}}"#,
            r#"{"names": {"d0": " carte"}}"#,
            r#"{"names": {"d0": "a\tb"}}"#,
            r#"{"names": {"d0": "a\u202Eb"}}"#,
            r#"{"names": {"d0": 1}}"#,
            r#"{"names": {}, "extra": 1}"#,
        ] {
            assert_eq!(Names::parse(refused), None, "{refused}");
        }
        Ok(())
    }

    /// The file of the tags written by this version holds the fields of
    /// 1.5 only: a nabz brought back to 1.5 (which refuses any other field)
    /// still reads it.
    #[test]
    fn tags_file_keeps_the_format_of_1_5() -> anyhow::Result<()> {
        let tags = Remembered {
            tags: BTreeMap::from([(
                "d0:02".to_owned(),
                Tag {
                    app: "nabshutdown".to_owned(),
                    picture: 3,
                    data: "reboot".to_owned(),
                },
            )]),
        };
        let file: serde_json::Value = serde_json::from_slice(&tags.to_file().unwrap_or_default())?;
        let fields: Vec<&str> = file["tags"]["d0:02"]
            .as_object()
            .map(|tag| tag.keys().map(String::as_str).collect())
            .unwrap_or_default();
        assert_eq!(fields, ["app", "data", "picture"]);
        Ok(())
    }

    #[test]
    fn file() -> anyhow::Result<()> {
        let text = r#"{"tags": {"d0:02": {"app": "nabshutdown", "picture": 3, "data": "reboot"},
            "e0:04": {"app": "nabradio", "picture": 255}}}"#;
        let remembered = Remembered::parse(text).ok_or_else(|| anyhow::anyhow!("refused"))?;
        assert_eq!(
            remembered.of("d0:02"),
            Some(&Tag {
                app: "nabshutdown".to_owned(),
                picture: 3,
                data: "reboot".to_owned()
            })
        );
        assert_eq!(
            remembered.of("e0:04").map(|tag| tag.data.as_str()),
            Some("")
        );
        assert_eq!(remembered.of("e0:05"), None);
        // Written back as read.
        let again = Remembered::parse(&serde_json::to_string(&remembered)?);
        assert_eq!(again, Some(remembered));
        Ok(())
    }

    #[test]
    fn files_refused() {
        let too_many = Remembered {
            tags: (0..=MAX_TAGS)
                .map(|n| {
                    let tag = Tag {
                        app: "nabradio".to_owned(),
                        picture: 1,
                        data: String::new(),
                    };
                    (format!("{n:x}"), tag)
                })
                .collect(),
        };
        let too_many = serde_json::to_string(&too_many).unwrap_or_default();
        for text in [
            "",
            "{",
            "[]",
            r#"{"tags": {"D0": {"app": "nabradio", "picture": 1}}}"#,
            r#"{"tags": {"d0": {"app": "../nabradio", "picture": 1}}}"#,
            r#"{"tags": {"d0": {"app": "nabinconnu", "picture": 1}}}"#,
            r#"{"tags": {"d0": {"app": "nabradio", "picture": 256}}}"#,
            r#"{"tags": {"d0": {"app": "nabradio", "picture": 1, "data": "a\nb"}}}"#,
            r#"{"tags": {"d0": {"app": "nabradio", "picture": 1, "extra": 1}}}"#,
            r#"{"tags": {}, "extra": 1}"#,
            too_many.as_str(),
        ] {
            assert_eq!(Remembered::parse(text), None, "{text:.80}");
        }
        assert_eq!(
            Remembered::parse(r#"{"tags": {}}"#),
            Some(Remembered::default())
        );
    }
}
