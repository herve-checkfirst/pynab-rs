//! Texts compared the way people type them: without case nor accents.
//! Shared by nabz (the place of a weather question, the words of the
//! LibriVox catalogue it keeps) and nabweb-rs (the code of the warren, the
//! search of an audio book), so that both sides fold a text the same way;
//! and names joined in a sentence ([`and_list`]), as both tell a family.

/// « A », « A and B », « A, B and C »: `and` between the last two names
/// (« et » in French, the translation of the page).
pub fn and_list(names: &[&str], and: &str) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [first @ .., last] => format!("{} {and} {last}", first.join(", ")),
    }
}

/// Lower case, without accents, the typographic apostrophe made straight:
/// « Météo » and « meteo », « Après-demain » and « apres-demain » are the
/// same word.
pub fn fold(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            'à' | 'â' | 'ä' | 'á' | 'å' | 'ã' => folded.push('a'),
            'é' | 'è' | 'ê' | 'ë' => folded.push('e'),
            'î' | 'ï' | 'í' | 'ì' => folded.push('i'),
            'ô' | 'ö' | 'ó' | 'ò' | 'õ' => folded.push('o'),
            'ù' | 'û' | 'ü' | 'ú' => folded.push('u'),
            'ç' => folded.push('c'),
            'ÿ' => folded.push('y'),
            'ñ' => folded.push('n'),
            'œ' => folded.push_str("oe"),
            'æ' => folded.push_str("ae"),
            '’' => folded.push('\''),
            c => folded.push(c),
        }
    }
    folded
}

/// The words of a text, folded ([`fold`]): letters and digits only, every
/// other character a separator. « Le Comte de Monte-Cristo » gives `le`,
/// `comte`, `de`, `monte`, `cristo`. A word holds neither `%` nor `_`: it
/// can go in a `LIKE` as it is.
pub fn search_words(text: &str) -> Vec<String> {
    fold(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_joined() {
        assert_eq!(and_list(&[], "et"), "");
        assert_eq!(and_list(&["A"], "et"), "A");
        assert_eq!(and_list(&["A", "B"], "and"), "A and B");
        assert_eq!(and_list(&["A", "B", "C"], "et"), "A, B et C");
    }

    #[test]
    fn folding() {
        assert_eq!(fold("Météo"), "meteo");
        assert_eq!(fold("APRÈS-DEMAIN"), "apres-demain");
        assert_eq!(fold("L’Haÿ-les-Roses"), "l'hay-les-roses");
        assert_eq!(fold("Œuf"), "oeuf");
    }

    #[test]
    fn words_of_a_search() {
        assert_eq!(
            search_words("Le Comte de Monte-Cristo"),
            ["le", "comte", "de", "monte", "cristo"]
        );
        assert_eq!(search_words("  Hugo,  Victor "), ["hugo", "victor"]);
        assert_eq!(
            search_words("L’Île mystérieuse"),
            ["l", "ile", "mysterieuse"]
        );
        assert_eq!(search_words("100% _x_"), ["100", "x"]);
        assert!(search_words(" - ; ").is_empty());
    }
}
