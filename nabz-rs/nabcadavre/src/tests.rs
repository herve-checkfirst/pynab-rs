//! The tests of the whole crate: the lists of words, then the sentences of
//! every style in both languages, over many seeds, as a child hears them.

use super::*;
use crate::lexicon::{Construction, Lexicon};
use std::collections::HashSet;

/// How many seeds each style and language is drawn with…
const SEEDS: u64 = 2000;
/// … and how many sentences of any style each language, for the children.
const CHILD_SEEDS: u64 = 10_000;

/// Names of the family that no list holds (so that the tests see where
/// they are): one starting with a vowel, one with a h, one with a y.
fn family() -> Vec<String> {
    ["Émilie", "Hugo", "Bartholomé", "Jean-Pierre", "Yves"]
        .map(str::to_owned)
        .to_vec()
}

/// Names a card could not save, given to `draw` anyway.
fn invalid() -> Vec<String> {
    ["<b>", "Zorglub  Premier", "R2D2", "-Zut", "Иван"]
        .map(str::to_owned)
        .to_vec()
}

fn starts_with_vowel(word: &str) -> bool {
    word.chars()
        .next()
        .and_then(|first| first.to_lowercase().next())
        .is_some_and(|first| "aàâäeéèêëiîïoôöuùûü".contains(first))
}

/// French nouns that start with a vowel but do not elide (« le
/// ouistiti »), by usage.
const NOT_ELIDED: [&str; 2] = ["ouistiti", "ukulélé"];

/// English words that start with a vowel but take "a" ("a unicorn").
const A_BEFORE_VOWEL: [&str; 1] = ["unicorn"];

/// Words that mock someone, or frighten: in no list.
const FORBIDDEN: [&str; 20] = [
    "gros",
    "grosse",
    "dodu",
    "chauve",
    "poilu",
    "moustachu",
    "moche",
    "bête",
    "idiot",
    "nul",
    "fantôme",
    "sorcière",
    "bald",
    "hairy",
    "fat",
    "ugly",
    "stupid",
    "lazy",
    "ghost",
    "witch",
];

fn duplicates<'a>(words: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    let mut seen = HashSet::new();
    words
        .into_iter()
        .filter(|word| !seen.insert(*word))
        .collect()
}

#[test]
fn every_line_is_annotated() {
    // The error says the file, the line and why.
    assert_eq!(lexicon::french::parse().err(), None);
    assert_eq!(lexicon::english::parse().err(), None);
}

/// What both languages must have: long lists without duplicates, each
/// construction, verbs of things and of anything, things to sell.
fn check_lists<N: lexicon::Noun, A>(
    lexicon: &Lexicon<N, A>,
    singular: impl Fn(&N) -> &'static str,
    adjective: impl Fn(&A) -> &'static str,
) {
    assert!(lexicon.nouns.len() >= 150, "{}", lexicon.nouns.len());
    assert!(
        lexicon.adjectives.len() >= 80,
        "{}",
        lexicon.adjectives.len()
    );
    assert!(lexicon.verbs.len() >= 80, "{}", lexicon.verbs.len());
    assert!(lexicon.places.len() >= 40);
    assert!(lexicon.times.len() >= 20);
    assert!(lexicon.nouns.iter().filter(|noun| !noun.living()).count() >= 80);
    assert_eq!(duplicates(lexicon.nouns.iter().map(&singular)), [""; 0]);
    assert_eq!(
        duplicates(lexicon.adjectives.iter().map(&adjective)),
        [""; 0]
    );
    assert_eq!(duplicates(lexicon.places.iter().copied()), [""; 0]);
    assert_eq!(duplicates(lexicon.times.iter().copied()), [""; 0]);
    let forms = lexicon
        .verbs
        .iter()
        .map(|verb| format!("{} {:?}", verb.singular, verb.construction))
        .collect::<Vec<_>>();
    assert_eq!(duplicates(forms.iter().map(String::as_str)), [""; 0]);
    let words = lexicon
        .nouns
        .iter()
        .map(&singular)
        .chain(lexicon.adjectives.iter().map(&adjective));
    for word in words {
        assert!(!FORBIDDEN.contains(&word), "{word}");
    }
    // Each construction has its verbs, of things and of anything, for
    // every variant.
    for things_only in [false, true] {
        let verbs = || {
            lexicon
                .verbs
                .iter()
                .filter(move |verb| verb.things_only == things_only)
        };
        assert!(verbs().any(|verb| verb.construction == Construction::Direct));
        assert!(verbs().any(|verb| matches!(verb.construction, Construction::Preposition(_))));
    }
    assert!(
        lexicon
            .verbs
            .iter()
            .any(|verb| verb.construction == Construction::Alone)
    );
}

#[test]
fn lists_are_long_enough_without_duplicates() -> Result<(), &'static str> {
    let french = lexicon::french().ok_or("French")?;
    check_lists(french, |noun| noun.singular, |adjective| adjective.forms[0]);
    let english = lexicon::english().ok_or("English")?;
    check_lists(english, |noun| noun.singular, |adjective| adjective.word);
    Ok(())
}

#[test]
fn french_annotations_follow_the_spelling() -> Result<(), &'static str> {
    let french = lexicon::french().ok_or("French")?;
    for noun in &french.nouns {
        // A vowel elides, but for a few words; a h may (« l'horloge ») or
        // not (« le hérisson »); another consonant never.
        let h = noun.singular.starts_with('h');
        let vowel = starts_with_vowel(noun.singular) && !NOT_ELIDED.contains(&noun.singular);
        assert!(h || noun.elided == vowel, "{}", noun.singular);
    }
    for adjective in french
        .adjectives
        .iter()
        .filter(|adjective| adjective.before)
    {
        // Nothing to elide before it (« le petit éléphant »).
        let first = adjective.forms[0];
        assert!(
            !starts_with_vowel(first) && !first.starts_with('h'),
            "{first}"
        );
    }
    for verb in &french.verbs {
        if let Construction::Preposition(preposition) = verb.construction {
            assert!(!preposition.contains(' '), "{preposition}");
        }
    }
    Ok(())
}

#[test]
fn english_annotations_follow_the_sound() -> Result<(), &'static str> {
    let english = lexicon::english().ok_or("English")?;
    let words = english
        .nouns
        .iter()
        .map(|noun| (noun.singular, noun.an))
        .chain(
            english
                .adjectives
                .iter()
                .map(|adjective| (adjective.word, adjective.an)),
        );
    for (word, an) in words {
        let expected = starts_with_vowel(word) && !A_BEFORE_VOWEL.contains(&word);
        assert_eq!(an, expected, "{word}");
    }
    for noun in &english.nouns {
        // "snowmen", not "snowmans".
        assert!(!noun.plural.ends_with("mans"), "{}", noun.plural);
    }
    Ok(())
}

/// What no sentence holds, whatever its language.
fn check_common(text: &str) {
    assert!(
        text.chars().next().is_some_and(char::is_uppercase),
        "{text}"
    );
    assert!(text.ends_with('.') || text.ends_with('!'), "{text}");
    for wrong in ["  ", " ,", " .", "' ", "{", "}", ",,", ".."] {
        assert!(!text.contains(wrong), "{wrong:?} in {text}");
    }
    assert!(text.chars().count() <= MAX_TEXT, "{text}");
}

/// The words of a sentence, in lower case, without punctuation, split at
/// the apostrophes too (« l'éléphant »: « l », « éléphant »).
fn tokens(text: &str) -> Vec<String> {
    text.split([' ', ',', '\'', '’'])
        .map(|word| word.trim_matches(['.', '!', '?', ':']).to_lowercase())
        .filter(|word| !word.is_empty())
        .collect()
}

fn check_french(text: &str) {
    check_common(text);
    let words = tokens(text);
    for pair in words.windows(2) {
        let [word, next] = pair else { continue };
        let not_elided = NOT_ELIDED.iter().any(|noun| next.starts_with(noun));
        if ["le", "la", "de", "sa", "ce", "se", "ne", "que"].contains(&word.as_str()) && !not_elided
        {
            assert!(!starts_with_vowel(next), "{word} {next}: {text}");
        }
        // « au », « aux », « du », « des », and « de chats » for « de des chats ».
        let contracted = match word.as_str() {
            "à" => &["le", "les"][..],
            "de" => &["le", "les", "des"][..],
            _ => &[],
        };
        assert!(!contracted.contains(&next.as_str()), "{text}");
    }
}

fn check_english(text: &str) {
    check_common(text);
    let words = tokens(text);
    for pair in words.windows(2) {
        let [word, next] = pair else { continue };
        let vowel = starts_with_vowel(next) && !A_BEFORE_VOWEL.contains(&next.as_str());
        match word.as_str() {
            "a" => assert!(!vowel, "{text}"),
            "an" => assert!(vowel, "{text}"),
            _ => {}
        }
    }
}

/// What a child hears in the words of a language: its nouns (living or
/// not), its verbs of things, its gradable adjectives.
struct Heard {
    /// Each form of a noun, singular and plural, as its words are said:
    /// living or not.
    nouns: Vec<(Vec<String>, bool)>,
    /// Each verb as its words are said (with its preposition), and
    /// whether its object is a thing only.
    verbs: Vec<(Vec<String>, bool)>,
    gradable: HashSet<String>,
    /// The words before a gradable adjective (« très », "a little").
    grades: [&'static [&'static str]; 2],
}

impl Heard {
    fn of<N, A>(
        lexicon: &Lexicon<N, A>,
        noun: impl Fn(&N) -> [&'static str; 2],
        living: impl Fn(&N) -> bool,
        adjective: impl Fn(&A) -> (Vec<&'static str>, bool),
        grades: [&'static [&'static str]; 2],
    ) -> Heard {
        let nouns = lexicon
            .nouns
            .iter()
            .flat_map(|word| noun(word).map(|form| (tokens(form), living(word))))
            .collect();
        let verbs = lexicon
            .verbs
            .iter()
            .flat_map(|verb| {
                [verb.singular, verb.plural].map(|form| {
                    let mut words = tokens(form);
                    if let Construction::Preposition(preposition) = verb.construction {
                        words.extend(tokens(preposition));
                    }
                    (words, verb.things_only)
                })
            })
            .collect();
        let gradable = lexicon
            .adjectives
            .iter()
            .map(&adjective)
            .filter(|(_, gradable)| *gradable)
            .flat_map(|(forms, _)| forms.into_iter().map(str::to_owned))
            .collect();
        Heard {
            nouns,
            verbs,
            gradable,
            grades,
        }
    }

    /// Whether `words` start with a noun (the longest: "watering can",
    /// not "can"), and then a living one.
    fn noun(&self, words: &[String]) -> Option<bool> {
        self.nouns
            .iter()
            .filter(|(said, _)| words.starts_with(said))
            .max_by_key(|(said, _)| said.len())
            .map(|(_, living)| *living)
    }

    /// Whether `words` start with a name of `names` or a living being;
    /// None if neither with a name nor with a noun.
    fn living(&self, words: &[String], names: &[String]) -> Option<bool> {
        let name = words.first().is_some_and(|word| names.contains(word));
        if name { Some(true) } else { self.noun(words) }
    }

    /// What a child should not hear in `text`, of `style`, with the names
    /// `names`: a name of the family, or a living being, as the object of a
    /// verb of things (the first noun or name after it), or in what a small
    /// ad sells, swaps or looks for (before its first comma or full stop);
    /// after « très » or "very", an adjective that is not gradable, or the
    /// first one again.
    fn fault(&self, text: &str, style: Style, names: &[String]) -> Option<&'static str> {
        let words = tokens(text);
        let names: Vec<String> = names.iter().map(|name| name.to_lowercase()).collect();
        let mut index = 0;
        while index < words.len() {
            // The longest verb said here (« se cache derrière », not « cache »).
            let verb = self
                .verbs
                .iter()
                .filter(|(said, _)| words[index..].starts_with(said))
                .max_by_key(|(said, _)| said.len());
            let Some((said, things_only)) = verb else {
                index += 1;
                continue;
            };
            index += said.len();
            // The object: the first name or noun after the verb.
            let object = (index..words.len()).find_map(|at| self.living(&words[at..], &names));
            if *things_only && object == Some(true) {
                return Some("a living being as the object of a verb of things");
            }
        }
        if style != Style::Ad {
            return None;
        }
        let end = text.find([',', '.']).unwrap_or(text.len());
        let first = tokens(&text[..end]);
        if (0..first.len()).any(|at| self.living(&first[at..], &names) == Some(true)) {
            return Some("a living being in a small ad");
        }
        for grade in self.grades {
            for (index, window) in words.windows(grade.len()).enumerate() {
                if !window.iter().map(String::as_str).eq(grade.iter().copied()) {
                    continue;
                }
                let Some(adjective) = words.get(index + grade.len()) else {
                    return Some("nothing after a grade");
                };
                if !self.gradable.contains(adjective) {
                    return Some("an adjective that is not gradable after a grade");
                }
                if first.contains(adjective) {
                    return Some("the same adjective twice");
                }
            }
        }
        None
    }
}

fn french_heard() -> Option<Heard> {
    Some(Heard::of(
        lexicon::french()?,
        |noun| [noun.singular, noun.plural],
        |noun| noun.living,
        |adjective| (adjective.forms.to_vec(), adjective.gradable),
        [&["très"], &["un", "peu"]],
    ))
}

fn english_heard() -> Option<Heard> {
    Some(Heard::of(
        lexicon::english()?,
        |noun| [noun.singular, noun.plural],
        |noun| noun.living,
        |adjective| (vec![adjective.word], adjective.gradable),
        [&["very"], &["a", "little"]],
    ))
}

#[test]
fn every_style_in_every_language() -> Result<(), String> {
    let mut with_invalid = family();
    with_invalid.extend(invalid());
    for language in [Language::French, Language::English] {
        let heard = match language {
            Language::French => french_heard(),
            Language::English => english_heard(),
        }
        .ok_or("lists")?;
        for style in Style::ALL {
            let mut named = 0;
            for seed in 0..SEEDS {
                for names in [&[][..], &with_invalid[..]] {
                    let drawn = draw(language, &[style], names, seed)
                        .ok_or(format!("{language:?} {style:?} {seed}"))?;
                    assert_eq!(drawn.style, style);
                    match language {
                        Language::French => check_french(&drawn.text),
                        Language::English => check_english(&drawn.text),
                    }
                    assert_eq!(
                        heard.fault(&drawn.text, style, &family()),
                        None,
                        "{}",
                        drawn.text
                    );
                    for name in invalid() {
                        assert!(!drawn.text.contains(&name), "{}", drawn.text);
                    }
                    let held: Vec<String> = family()
                        .into_iter()
                        .filter(|name| drawn.text.contains(name.as_str()))
                        .collect();
                    // One name at most, the one said.
                    assert_eq!(held, drawn.name.iter().cloned().collect::<Vec<_>>());
                    if names.is_empty() {
                        assert_eq!(drawn.name, None);
                    }
                    named += usize::from(drawn.name.is_some());
                }
            }
            assert!(named > 0, "{language:?} {style:?} never says a name");
        }
    }
    Ok(())
}

/// For the children: 10 000 sentences of any style in each language, with
/// names of the family; none has a name or a living being eaten, sold,
/// caught…, nor a person or an animal in a small ad.
#[test]
fn nothing_a_child_should_not_hear() -> Result<(), String> {
    for (language, heard) in [
        (Language::French, french_heard()),
        (Language::English, english_heard()),
    ] {
        let heard = heard.ok_or("lists")?;
        let mut named = 0;
        for seed in 0..CHILD_SEEDS {
            let drawn = draw(language, &[], &family(), seed).ok_or(format!("{seed}"))?;
            let fault = heard.fault(&drawn.text, drawn.style, &family());
            assert_eq!(fault, None, "{}", drawn.text);
            named += usize::from(drawn.name.is_some());
        }
        assert!(named > 1000, "{language:?}: {named}");
    }
    Ok(())
}

/// The check finds what it looks for.
#[test]
fn the_check_of_the_children_finds() -> Result<(), &'static str> {
    let french = french_heard().ok_or("French")?;
    let english = english_heard().ok_or("English")?;
    let family = family();
    let refused = |heard: &Heard, text: &str, style| heard.fault(text, style, &family).is_some();
    assert!(refused(&french, "Le chat mange Hugo.", Style::Classic));
    assert!(refused(
        &french,
        "Le chat avale la petite girafe.",
        Style::Classic
    ));
    assert!(refused(
        &french,
        "Vends girafe polie, très bavarde, cause lune.",
        Style::Ad
    ));
    assert!(refused(
        &french,
        "Vends théière polie, très polie, cause lune.",
        Style::Ad
    ));
    assert!(refused(
        &french,
        "Vends théière polie, très carrée, cause lune.",
        Style::Ad
    ));
    assert!(!refused(
        &french,
        "Vends théière polie, très bavarde, cause girafe.",
        Style::Ad
    ));
    assert!(!refused(
        &french,
        "Le chat se cache derrière Hugo.",
        Style::Classic
    ));
    assert!(!refused(
        &french,
        "Qui mange la pomme chatouille Hugo.",
        Style::Proverb
    ));
    assert!(refused(&english, "The cat laughs at Yves.", Style::Classic));
    assert!(refused(
        &english,
        "Wanted: a shy owl, even a little shy. Price negotiable.",
        Style::Ad
    ));
    assert!(!refused(
        &english,
        "The cat hides behind Yves.",
        Style::Classic
    ));
    Ok(())
}

/// The longest sentences: 30 names of 30 characters, every style, never
/// longer than the column.
#[test]
fn the_longest_names_fit() -> Result<(), String> {
    let names: Vec<String> = (0..MAX_NAMES)
        .map(|index| {
            let first = char::from(b'A' + u8::try_from(index % 26).unwrap_or(0));
            format!("{first}{}", "é".repeat(MAX_NAME - 1))
        })
        .collect();
    assert!(names.iter().all(|name| valid_name(name)));
    for language in [Language::French, Language::English] {
        for style in Style::ALL {
            for seed in 0..SEEDS {
                let drawn = draw(language, &[style], &names, seed)
                    .ok_or(format!("{language:?} {style:?} {seed}"))?;
                assert!(drawn.text.chars().count() <= MAX_TEXT, "{}", drawn.text);
            }
        }
    }
    Ok(())
}

#[test]
fn same_seed_same_sentence() {
    for seed in [0, 1, 42, u64::MAX] {
        for language in [Language::French, Language::English] {
            let first = draw(language, &Style::ALL, &family(), seed);
            assert!(first.is_some());
            assert_eq!(first, draw(language, &Style::ALL, &family(), seed));
        }
    }
    let sentences: HashSet<String> = (0..100)
        .filter_map(|seed| draw(Language::French, &[], &[], seed))
        .map(|drawn| drawn.text)
        .collect();
    assert!(sentences.len() > 90, "{}", sentences.len());
}

#[test]
fn no_style_means_any_style() {
    let styles: HashSet<Style> = (0..200)
        .filter_map(|seed| draw(Language::English, &[], &[], seed))
        .map(|drawn| drawn.style)
        .collect();
    assert_eq!(styles.len(), Style::ALL.len());
    let chosen: HashSet<Style> = (0..200)
        .filter_map(|seed| draw(Language::French, &[Style::Ad, Style::Fact], &[], seed))
        .map(|drawn| drawn.style)
        .collect();
    assert_eq!(chosen, HashSet::from([Style::Ad, Style::Fact]));
}

#[test]
fn names_of_the_family() {
    for name in [
        "Léa",
        "Papi",
        "Jean-Pierre",
        "Moustache",
        "Mamie Jo",
        "N'Golo",
        "O’Neil",
        "Zoë",
        "Łukasz",
        "Søren",
        // « Léa » as macOS copies it: « e » and its accent apart.
        "Le\u{301}a",
        "Rene\u{301}",
    ] {
        assert!(valid_name(name), "{name}");
    }
    let longest = "a".repeat(MAX_NAME);
    assert!(valid_name(&longest));
    let too_long = "a".repeat(MAX_NAME + 1);
    for name in [
        "",
        " ",
        " Léa",
        "Léa ",
        "Léa  Jo",
        "-Léa",
        "Léa-",
        "Léa2",
        "<b>",
        "Léa!",
        "Léa\tJo",
        "🐰",
        "Иван",
        "李",
        "Li×",
        "\u{301}Léa",
        "Léa \u{301}",
        "Léa-\u{301}",
        &too_long,
    ] {
        assert!(!valid_name(name), "{name:?}");
    }
}

#[test]
fn ids_of_the_styles() {
    for style in Style::ALL {
        assert_eq!(Style::from_id(style.id()), Some(style));
    }
    assert_eq!(Style::from_id("haiku"), None);
    assert_eq!(Style::join(&Style::ALL), "classic,proverb,forecast,fact,ad");
    assert_eq!(Style::parse_list(&Style::join(&Style::ALL)), Style::ALL);
    assert_eq!(Style::parse_list("ad,haiku"), [Style::Ad]);
    assert_eq!(Style::parse_list(""), []);
    assert_eq!(Style::join(&[]), "");
    for outcome in [Outcome::Said, Outcome::Unready, Outcome::Asleep] {
        assert_eq!(Outcome::from_id(outcome.id()), Some(outcome));
    }
    assert_eq!(Outcome::from_id("none"), None);
    assert_eq!(Language::of(true).code(), "fr");
    assert_eq!(Language::of(false).code(), "en");
    assert_eq!(capitalized("à minuit"), "À minuit");
    assert_eq!(capitalized(""), "");
}

/// Prints sentences to read them: `cargo test -p nabcadavre -- --ignored
/// --nocapture examples`.
#[test]
#[ignore = "prints sentences to read, checks nothing"]
fn examples() {
    for (language, count) in [(Language::French, 10), (Language::English, 5)] {
        for seed in 0..count {
            if let Some(drawn) = draw(language, &Style::ALL, &family(), seed) {
                println!("{:?}: {}", drawn.style, drawn.text);
            }
        }
    }
}
