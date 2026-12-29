//! Birthday wishes said with the rabbit's voice, before the song.
//!
//! Each wish is a voice prepared in advance (`messages::prepare`, the crate
//! nabvoices): its file is named after its text, so the performance finds
//! it from the text, and a new text gets a new file.

use std::path::Path;

use jiff::civil::Date;
use nabvoices::Tone;

use nabweb_settings::calendar;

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
    /// The year of a wedding (1.17, [`anniversary`]): sung with the
    /// melody of the wedding, the years after it only.
    pub wedding: Option<i16>,
}

impl Wish {
    /// The text said: the custom wish (or the default one), with the name.
    pub fn text(&self) -> String {
        nabvoices::wish_text(&self.name, &self.wish, self.default_wish)
    }
}

/// The anniversary of the wedding of `me` and `spouse` on `wedding`, as
/// one more birthday (1.17): named after the couple
/// ([`nabpresence::warren::couple`]), its wish for the next anniversary
/// from `today` ([`nabpresence::warren::anniversary_wish`]).
pub fn anniversary(
    me: &str,
    spouse: &str,
    wedding: Date,
    today: Date,
    french: bool,
) -> Option<Wish> {
    let (_, years) = calendar::next_anniversary(wedding, today)?;
    Some(Wish {
        month: wedding.month(),
        day: wedding.day(),
        name: nabpresence::warren::couple(me, spouse, french),
        wish: nabpresence::warren::anniversary_wish(years, me, spouse, french)?,
        default_wish: "",
        wedding: Some(wedding.year()),
    })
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
            .filter(|wish| calendar::celebrated_on(wish.month, wish.day, date))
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
            wedding: None,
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

    /// The wish of the anniversary: named or not, in French and in
    /// English, for the next anniversary (none the day of the wedding);
    /// February 29; a name empty.
    #[test]
    fn wishes_of_the_anniversary() {
        let date = |text: &str| text.parse::<Date>().unwrap_or_default();
        let wedding = date("2027-05-03");
        let text = |today: &str, french| {
            anniversary("Pompon", "Caramel", wedding, date(today), french).map(|wish| wish.text())
        };
        assert_eq!(
            text("2027-05-03", true).as_deref(),
            Some("Noces de trèfle ! Pompon et Caramel sont mariés depuis un an.")
        );
        assert_eq!(
            text("2029-05-03", true).as_deref(),
            Some("Noces de luzerne ! Pompon et Caramel sont mariés depuis 2 ans.")
        );
        assert_eq!(
            text("2029-05-03", false).as_deref(),
            Some("Alfalfa anniversary! Pompon and Caramel have been married for 2 years.")
        );
        assert_eq!(
            text("2038-05-01", true).as_deref(),
            Some("Joyeux anniversaire de mariage ! Pompon et Caramel sont mariés depuis 11 ans.")
        );
        assert_eq!(
            text("2028-01-01", false).as_deref(),
            Some("Clover anniversary! Pompon and Caramel have been married for one year.")
        );
        let wish = anniversary(
            "Pompon",
            "Caramel",
            date("2028-02-29"),
            date("2029-02-28"),
            true,
        );
        assert_eq!(
            wish.as_ref()
                .map(|wish| (wish.month, wish.day, wish.wedding, wish.name.as_str())),
            Some((2, 29, Some(2028), "Pompon et Caramel"))
        );
        assert!(wish.is_some_and(|wish| wish.text().contains("un an")));
        // A spouse without a name: « un lapin », as the page says it.
        let unnamed = anniversary("Pompon", " ", wedding, wedding, true);
        assert_eq!(
            unnamed.map(|wish| wish.text()).as_deref(),
            Some("Noces de trèfle ! Pompon et un lapin sont mariés depuis un an.")
        );
    }
}
