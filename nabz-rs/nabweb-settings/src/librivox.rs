//! The audio books of LibriVox (new in 1.13): the languages of the
//! catalogue the rabbit keeps, shared by nabz (src/librivox, which copies
//! the catalogue) and nabweb-rs (the Audio books row, which chooses them).
//! Saved in `nablibrivox_config.languages` (migration 0015_librivox).

/// The languages that can be kept, as LibriVox names them (the field
/// `language` of its books): those of the rabbit's interface.
pub const LANGUAGES: [&str; 7] = [
    "French",
    "English",
    "German",
    "Spanish",
    "Italian",
    "Portuguese",
    "Japanese",
];

/// The LibriVox language of a locale of the rabbit (`fr_FR`…); French for
/// an unknown one, as the rabbit's default.
pub fn language_of_locale(locale: &str) -> &'static str {
    match locale.split('_').next().unwrap_or_default() {
        "en" => "English",
        "de" => "German",
        "es" => "Spanish",
        "it" => "Italian",
        "pt" => "Portuguese",
        "ja" => "Japanese",
        _ => "French",
    }
}

/// The languages of the column, known ones only, in the order of
/// [`LANGUAGES`]: `French,English`. Empty: none chosen.
pub fn parse_languages(text: &str) -> Vec<&'static str> {
    let chosen: Vec<&str> = text.split(',').map(str::trim).collect();
    LANGUAGES
        .into_iter()
        .filter(|language| chosen.contains(language))
        .collect()
}

/// The languages kept: those of the column, or, when none is chosen, the
/// language of the interface (`locale`, the rabbit's).
pub fn kept_languages(column: &str, locale: &str) -> Vec<&'static str> {
    let chosen = parse_languages(column);
    if chosen.is_empty() {
        vec![language_of_locale(locale)]
    } else {
        chosen
    }
}

/// The column of these languages (each known, in the order of
/// [`LANGUAGES`]).
pub fn languages_column(languages: &[&str]) -> String {
    parse_languages(&languages.join(",")).join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages() {
        assert_eq!(language_of_locale("fr_FR"), "French");
        assert_eq!(language_of_locale("en_GB"), "English");
        assert_eq!(language_of_locale("pt_BR"), "Portuguese");
        assert_eq!(language_of_locale(""), "French");
        assert_eq!(
            parse_languages(" English ,French,Klingon,French"),
            ["French", "English"]
        );
        assert!(parse_languages("").is_empty());
        assert_eq!(kept_languages("", "de_DE"), ["German"]);
        assert_eq!(kept_languages("Klingon", "de_DE"), ["German"]);
        assert_eq!(kept_languages("Spanish", "de_DE"), ["Spanish"]);
        assert_eq!(
            languages_column(&["Japanese", "French", "x"]),
            "French,Japanese"
        );
        assert_eq!(languages_column(&[]), "");
    }
}
