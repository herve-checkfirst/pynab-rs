//! Exquisite corpses (« cadavres exquis », nabz 1.25): funny sentences
//! drawn at random from lists of words, in French and in English, with
//! the right agreements. Pure: no input, no output, the same sentence for
//! the same seed ([`draw`]), so that the tests replay any of them.
//!
//! - The words are in `mots/` (TSV, one word a line, annotated: gender,
//!   plural, elision, living or not, place of the adjective and whether it
//!   is gradable, forms of the verb, its construction, whether its object
//!   is a thing only), read once ([`lexicon`]). They are under CC0 1.0:
//!   free for everyone, with no condition.
//! - Five styles ([`Style`]), each with several variants, drawn the same
//!   way in both languages (words.rs); the names of the family
//!   ([`valid_name`]: first names, pets) stand as subjects or complements,
//!   without an article.
//! - For children: a name or a living being is never the object of a verb
//!   of things (« mange », "sells"), a small ad sells only things, and no
//!   word frightens or mocks anyone (the lists say so, the tests check).
//! - French: definite and indefinite articles, elision (« l'éléphant »,
//!   « le hérisson », « d'Yves »), « de » and « d' », « au », « aux »,
//!   « du », « des », « son » and « sa »; the adjective before or after
//!   the noun. English: "a" and "an", the plurals, the third person in -s.
//!
//! nabz draws the sentences said by the rabbit (and written by /cadavre),
//! nabweb-rs the example of the card, and checks the names of the family;
//! both share what the row of the Services page holds ([`MAX_FREQUENCY`],
//! [`Style::parse_list`], [`Outcome`]).

mod english;
mod french;
mod lexicon;
mod random;
mod words;

use random::Rng;

/// The longest name of the family (characters, as PostgreSQL counts them:
/// `nabcadavred_name.name` is as long).
pub const MAX_NAME: usize = 30;
/// The most names of the family.
pub const MAX_NAMES: usize = 30;
/// The most sentences a day (the row: 0 to 3, as its CHECK says).
pub const MAX_FREQUENCY: i32 = 3;
/// The longest sentence (characters): `nabcadavred_phrase.text` is as
/// long; [`draw`] gives none longer.
pub const MAX_TEXT: usize = 300;

/// The language of a sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Language {
    French,
    English,
}

impl Language {
    /// French for a rabbit that speaks French, else English.
    pub fn of(french: bool) -> Language {
        if french {
            Language::French
        } else {
            Language::English
        }
    }

    /// Its code in the database (`fr`, `en`).
    pub fn code(self) -> &'static str {
        match self {
            Language::French => "fr",
            Language::English => "en",
        }
    }
}

/// The five styles of the sentences (the kinds of sentences of the card).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Style {
    /// Classics: « Le chat timide chatouille la lune. »
    Classic,
    /// Twisted proverbs: « Qui chatouille le pingouin caresse la lune. »
    Proverb,
    /// Fake weather forecasts: « Demain, averses de chaussettes… »
    Forecast,
    /// Did you know?: « Le saviez-vous ? Les hiboux… »
    Fact,
    /// Small ads: « Vends théière polie, très bavarde, cause trampoline. »
    Ad,
}

impl Style {
    /// Every style, in the order of the card.
    pub const ALL: [Style; 5] = [
        Style::Classic,
        Style::Proverb,
        Style::Forecast,
        Style::Fact,
        Style::Ad,
    ];

    /// Its name in the database and in the form of the card.
    pub fn id(self) -> &'static str {
        match self {
            Style::Classic => "classic",
            Style::Proverb => "proverb",
            Style::Forecast => "forecast",
            Style::Fact => "fact",
            Style::Ad => "ad",
        }
    }

    /// The style named `id` ([`Style::id`]); None for another name.
    pub fn from_id(id: &str) -> Option<Style> {
        Style::ALL.into_iter().find(|style| style.id() == id)
    }

    /// The styles of the column `styles` of the row: their ids, separated
    /// by commas, the unknown ones left out.
    pub fn parse_list(column: &str) -> Vec<Style> {
        column.split(',').filter_map(Style::from_id).collect()
    }

    /// The column `styles` of the row for `styles` ([`Style::parse_list`]
    /// reads it back).
    pub fn join(styles: &[Style]) -> String {
        styles
            .iter()
            .map(|style| style.id())
            .collect::<Vec<_>>()
            .join(",")
    }
}

/// What became of the last « Say one now » of the card: nabz writes it,
/// nabweb-rs reads it (`nabcadavred_config.outcome`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// A sentence said (`nabcadavred_config.said_text`).
    Said,
    /// No sentence whose voice is ready.
    Unready,
    /// The rabbit asleep.
    Asleep,
}

impl Outcome {
    const ALL: [Outcome; 3] = [Outcome::Said, Outcome::Unready, Outcome::Asleep];

    /// Its name in the database.
    pub fn id(self) -> &'static str {
        match self {
            Outcome::Said => "said",
            Outcome::Unready => "unready",
            Outcome::Asleep => "asleep",
        }
    }

    /// The outcome named `id` ([`Outcome::id`]); None for another name.
    pub fn from_id(id: &str) -> Option<Outcome> {
        Outcome::ALL.into_iter().find(|outcome| outcome.id() == id)
    }
}

/// A sentence drawn: its text, its style, and the name of the family it
/// holds, if any (a sentence holds one at most).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drawn {
    pub text: String,
    pub style: Style,
    pub name: Option<String>,
}

/// Draws a sentence in `language`, of one of `styles` (none: any), with
/// the names of the family `names` (the invalid ones left out), from
/// `seed`: the same seed gives the same sentence. None if the lists of
/// words were broken (a test reads each of their lines), or the sentence
/// longer than [`MAX_TEXT`] (a test draws with the longest names).
pub fn draw(language: Language, styles: &[Style], names: &[String], seed: u64) -> Option<Drawn> {
    let mut rng = Rng::new(seed);
    let style = match rng.pick(styles) {
        Some(style) => *style,
        None => *rng.pick(&Style::ALL)?,
    };
    let names: Vec<&str> = names
        .iter()
        .map(String::as_str)
        .filter(|name| valid_name(name))
        .collect();
    let (text, name) = match language {
        Language::French => words::draw::<french::French>(style, &names, &mut rng)?,
        Language::English => words::draw::<english::English>(style, &names, &mut rng)?,
    };
    if text.chars().count() > MAX_TEXT {
        return None;
    }
    Some(Drawn {
        text,
        style,
        name: name.map(str::to_owned),
    })
}

/// A letter of a name: a Latin letter, accented or not (ASCII, and U+00C0
/// to U+024F: « é », « ç », « ø », « ł »), that the voices of the rabbit
/// say.
fn latin_letter(c: char) -> bool {
    c.is_ascii_alphabetic() || (('\u{c0}'..='\u{24f}').contains(&c) && c.is_alphabetic())
}

/// A combining accent (U+0300 to U+036F), after a letter: « é » written
/// as « e » and its accent, as macOS copies it.
fn combining_mark(c: char) -> bool {
    ('\u{300}'..='\u{36f}').contains(&c)
}

/// A name of the family: 1 to [`MAX_NAME`] characters, Latin letters
/// (accents included, even written apart), single spaces, hyphens and
/// apostrophes only, starting with a letter and ending with a letter or
/// its accent (« Léa », « Papi », « Jean-Pierre », « Moustache »): only
/// what the rabbit can say, and a page can show as it is.
pub fn valid_name(name: &str) -> bool {
    let chars: Vec<char> = name.chars().collect();
    let (Some(&first), Some(&last)) = (chars.first(), chars.last()) else {
        return false;
    };
    chars.len() <= MAX_NAME
        && latin_letter(first)
        && (latin_letter(last) || combining_mark(last))
        && !name.contains("  ")
        && chars.windows(2).all(|pair| {
            // An accent apart follows a letter, or another accent.
            !combining_mark(pair[1]) || latin_letter(pair[0]) || combining_mark(pair[0])
        })
        && chars
            .iter()
            .all(|&c| latin_letter(c) || combining_mark(c) || matches!(c, ' ' | '-' | '\'' | '’'))
}

/// `text` with its first letter in capital (« à minuit » → « À minuit »).
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests;
