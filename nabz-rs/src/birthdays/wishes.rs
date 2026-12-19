//! Birthday wishes said with the rabbit's voice, before the song.
//!
//! Each wish is a voice prepared in advance (`messages::prepare`, the crate
//! nabvoices): its file is named after its text, so the performance finds
//! it from the text, and a new text gets a new file.

use std::path::Path;

use jiff::civil::Date;
use nabvoices::Tone;

use super::schedule;

/// A birthday as the wishes see it (table nabbirthdayd_birthday).
#[derive(Debug, Clone, PartialEq)]
pub struct Wish {
    pub month: i8,
    pub day: i8,
    pub name: String,
    /// Custom wish ("" : the default one).
    pub wish: String,
    /// The default wish in the language of the rabbit
    /// (`nabvoices::default_wish`).
    pub default_wish: &'static str,
}

impl Wish {
    /// The text said: the custom wish (or the default one), with the name.
    pub fn text(&self) -> String {
        nabvoices::wish_text(&self.name, &self.wish, self.default_wish)
    }
}

/// Wishes ready to be said for these names on this date (the voices in
/// `folder`). Two people with the same name may have different wishes: the
/// one celebrated on that date is chosen; "Sing now!" (another date) says
/// every wish of the name.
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
        .filter(|text| nabvoices::path(folder, text, Tone::Normal).exists())
        .map(|text| nabvoices::resource(text, Tone::Normal))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wish(name: &str, month: i8, day: i8, custom: &str) -> Wish {
        Wish {
            month,
            day,
            name: name.to_owned(),
            wish: custom.to_owned(),
            default_wish: nabvoices::DEFAULT_WISH,
        }
    }

    #[test]
    fn default_and_custom_wishes() {
        assert_eq!(wish("Léa", 3, 4, "").text(), "Joyeux anniversaire Léa !");
        assert_eq!(
            wish("Tom", 3, 4, "Bravo {prénom}, {prénom} !").text(),
            "Bravo Tom, Tom !"
        );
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
            std::fs::write(nabvoices::path(folder.path(), text, Tone::Normal), b"")
                .unwrap_or_default();
        }
        let names = vec!["Léa".to_owned(), "Tom".to_owned()];
        let sept = Date::new(2027, 9, 1).unwrap_or_default();
        // Tom's wish is not ready: skipped.
        assert_eq!(
            wish_sounds(&names, &wishes, sept, folder.path()),
            vec![nabvoices::resource("B", Tone::Normal)]
        );
        let june = Date::new(2027, 6, 1).unwrap_or_default();
        assert_eq!(
            wish_sounds(&names[..1], &wishes, june, folder.path()),
            vec![
                nabvoices::resource("A", Tone::Normal),
                nabvoices::resource("B", Tone::Normal)
            ]
        );
        assert!(wish_sounds(&["test".to_owned()], &wishes, june, folder.path()).is_empty());
    }
}
