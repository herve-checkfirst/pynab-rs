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
pub const APPLICATIONS: [(u8, &str); 17] = [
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
];
/// A tag without application.
pub const NO_APP: &str = "none";
pub const NO_APP_ID: u8 = 255;

/// Longest name of a podcast (column `name` of nabpodcastd_feed, migration
/// 0004_podcasts of nabweb-rs).
pub const MAX_PODCAST_NAME: usize = 60;

/// A podcast's name, as the Podcasts card (nabweb-rs) takes it and Home
/// Assistant sends it back (nabz): 1 to MAX_PODCAST_NAME characters, without
/// control characters.
pub fn valid_podcast_name(name: &str) -> bool {
    (1..=MAX_PODCAST_NAME).contains(&name.chars().count()) && !name.chars().any(char::is_control)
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
