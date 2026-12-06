//! Birthday wishes said with the rabbit's voice, before the song.
//!
//! Each wish is synthesized in advance by the message server (an announcement
//! for this rabbit only: synthesis takes tens of seconds) and kept in
//! sounds/nabbirthdayd/voices/ under a name derived from its text: a new
//! text gets a new file, and the performance finds the file from the text.
//! The voice speaks French, hence the French default wish.

use std::path::{Path, PathBuf};

use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp};
use sha2::{Digest, Sha256};

use super::schedule;

pub const DEFAULT_WISH: &str = "Joyeux anniversaire {prénom} !";
pub const PLACEHOLDER: &str = "{prénom}";
/// Synthesized wishes, under [`DATA_DIR`](crate::services::DATA_DIR).
pub const VOICES_DIR: &str = "nabbirthdayd/sounds/nabbirthdayd/voices";
/// A synthesis refused by the server is tried again after this delay (the
/// failure may be temporary).
pub fn retry_failed() -> SignedDuration {
    SignedDuration::from_hours(24)
}

/// A birthday as the voice preparation sees it (table nabbirthdayd_birthday).
#[derive(Debug, Clone, PartialEq)]
pub struct Wish {
    pub id: i32,
    pub month: i8,
    pub day: i8,
    pub name: String,
    /// Custom wish ("" : the default one).
    pub wish: String,
    pub request: Option<i32>,
    pub request_text: String,
    pub failed_at: Option<Timestamp>,
}

impl Wish {
    /// The text said: the custom wish (or the default one), with the name.
    pub fn text(&self) -> String {
        let wish = self.wish.trim();
        let wish = if wish.is_empty() { DEFAULT_WISH } else { wish };
        wish.replace(PLACEHOLDER, &self.name)
    }
}

pub fn file_key(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn voice_path(folder: &Path, text: &str) -> PathBuf {
    folder.join(format!("{}.mp3", file_key(text)))
}

/// Resource name for nabd (it looks into every service's sounds).
pub fn voice_resource(text: &str) -> String {
    format!("nabbirthdayd/voices/{}.mp3", file_key(text))
}

/// What to do for a wish.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// The file exists.
    Ready,
    /// The server could not synthesize this text: try again later.
    Failed,
    /// A synthesis was requested for this text: check it.
    Check(i32),
    Request,
}

pub fn next_action(wish: &Wish, text: &str, ready: bool, now: Timestamp) -> Action {
    if ready {
        return Action::Ready;
    }
    if wish.request_text == text {
        if let Some(request) = wish.request {
            return Action::Check(request);
        }
        if wish
            .failed_at
            .is_some_and(|failed| now.duration_since(failed) < retry_failed())
        {
            return Action::Failed;
        }
    }
    Action::Request
}

/// Wishes ready to be said for these names on this date. Two people with
/// the same name may have different wishes: the one celebrated on that date
/// is chosen; "Sing now!" (another date) says every wish of the name.
pub fn wish_sounds(names: &[String], wishes: &[Wish], date: Date, folder: &Path) -> Vec<String> {
    let mut texts: Vec<String> = Vec::new();
    for name in names {
        let same_name: Vec<&Wish> = wishes.iter().filter(|wish| &wish.name == name).collect();
        let today: Vec<&Wish> = same_name
            .iter()
            .copied()
            .filter(|wish| schedule::celebrated_on(wish.month, wish.day, date))
            .collect();
        for wish in if today.is_empty() { same_name } else { today } {
            let text = wish.text();
            if !texts.contains(&text) {
                texts.push(text);
            }
        }
    }
    texts
        .iter()
        .filter(|text| voice_path(folder, text).exists())
        .map(|text| voice_resource(text))
        .collect()
}

/// Deletes the wishes no birthday says any more, and unfinished downloads.
pub fn remove_unused_files(folder: &Path, texts: &[String]) {
    let kept: Vec<String> = texts
        .iter()
        .map(|text| format!("{}.mp3", file_key(text)))
        .collect();
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let unused = name.ends_with(".part") || (name.ends_with(".mp3") && !kept.contains(&name));
        if unused {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "Joyeux anniversaire Léa !";

    fn wish(name: &str, month: i8, day: i8, custom: &str) -> Wish {
        Wish {
            id: 1,
            month,
            day,
            name: name.to_owned(),
            wish: custom.to_owned(),
            request: None,
            request_text: String::new(),
            failed_at: None,
        }
    }

    #[test]
    fn default_and_custom_wishes() {
        assert_eq!(wish("Léa", 3, 4, "").text(), TEXT);
        assert_eq!(wish("Léa", 3, 4, "  ").text(), TEXT);
        assert_eq!(
            wish("Tom", 3, 4, "Bravo {prénom}, {prénom} !").text(),
            "Bravo Tom, Tom !"
        );
        assert_eq!(wish("Tom", 3, 4, "Hourra !").text(), "Hourra !");
    }

    #[test]
    fn same_file_name_as_the_python_version() {
        // hashlib.sha256("Joyeux anniversaire Élise !".encode()).hexdigest()[:16]
        assert_eq!(file_key("Joyeux anniversaire Élise !"), "aa082c56eabbd094");
    }

    #[test]
    fn actions() {
        let now = Timestamp::now();
        let mut lea = wish("Léa", 3, 4, "");
        assert_eq!(next_action(&lea, TEXT, true, now), Action::Ready);
        assert_eq!(next_action(&lea, TEXT, false, now), Action::Request);
        lea.request = Some(7);
        lea.request_text = TEXT.to_owned();
        assert_eq!(next_action(&lea, TEXT, false, now), Action::Check(7));
        assert_eq!(next_action(&lea, "Autre !", false, now), Action::Request);
        lea.request = None;
        lea.failed_at = Some(now - SignedDuration::from_hours(2));
        assert_eq!(next_action(&lea, TEXT, false, now), Action::Failed);
        lea.failed_at = Some(now - retry_failed() - SignedDuration::from_mins(1));
        assert_eq!(next_action(&lea, TEXT, false, now), Action::Request);
    }

    #[test]
    fn sounds_by_date_and_name() {
        let folder = tempfile::tempdir().unwrap_or_else(|_| std::process::abort());
        let wishes = vec![
            wish("Léa", 3, 4, "A"),
            wish("Léa", 9, 1, "B"),
            wish("Tom", 3, 4, "C"),
        ];
        for text in ["A", "B"] {
            std::fs::write(voice_path(folder.path(), text), b"").unwrap_or_default();
        }
        let names = vec!["Léa".to_owned(), "Tom".to_owned()];
        let sept = Date::new(2027, 9, 1).unwrap_or_default();
        // Tom's wish is not ready: skipped.
        assert_eq!(
            wish_sounds(&names, &wishes, sept, folder.path()),
            vec![voice_resource("B")]
        );
        let june = Date::new(2027, 6, 1).unwrap_or_default();
        assert_eq!(
            wish_sounds(&names[..1], &wishes, june, folder.path()),
            vec![voice_resource("A"), voice_resource("B")]
        );
        assert!(wish_sounds(&["test".to_owned()], &wishes, june, folder.path()).is_empty());
    }

    #[test]
    fn unused_files_and_unfinished_downloads_removed() {
        let folder = tempfile::tempdir().unwrap_or_else(|_| std::process::abort());
        let kept = voice_path(folder.path(), TEXT);
        for path in [
            kept.clone(),
            voice_path(folder.path(), "ancien"),
            kept.with_extension("part"),
        ] {
            std::fs::write(path, b"").unwrap_or_default();
        }
        remove_unused_files(folder.path(), &[TEXT.to_owned()]);
        let left: Vec<PathBuf> = std::fs::read_dir(folder.path())
            .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
            .unwrap_or_default();
        assert_eq!(left, vec![kept]);
    }
}
