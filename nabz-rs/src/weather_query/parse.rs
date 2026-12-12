//! A question about the weather, in French or in English, as people write
//! it: « quelle est la météo à Moscou dimanche », « la rochelle samedi »,
//! "weather in New York on the 14th". Its day (`dates`), and what is left
//! once the empty words are taken out: the place.
//!
//! The empty words (« à », « météo », « quel temps fera-t-il »…) are taken
//! out at the start and at the end of the place only: « Aix en Provence »
//! keeps its « en ». An article (« la », « le », « les », « l' », "the") is
//! kept when a word of the place follows it: « La Rochelle », « Le Havre »,
//! « l'Isle-Adam », but not « la météo ».

use jiff::civil::Date;

use super::dates::{When, find_day, is_day_word};

/// Longest question read: the rest is left out.
const MAX_CHARS: usize = 200;

/// A question about the weather.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    /// The place as written (« La Rochelle »); None: the rabbit's.
    pub place: Option<String>,
    /// The day asked; today if none is said.
    pub when: When,
}

/// The question in `text`; `today` is the rabbit's date. A first word
/// starting with « / » (the command, « /meteo ») is left out.
pub fn parse(text: &str, today: Date) -> Query {
    let text: String = text.chars().take(MAX_CHARS).collect();
    let mut words = words(&text);
    if words.first().is_some_and(|word| word.text.starts_with('/')) {
        words.remove(0);
    }
    let folded: Vec<String> = words.iter().map(|word| word.folded.clone()).collect();
    let (when, day) = match find_day(&folded, today) {
        Some((when, range)) => (when, range),
        None => (When::On(today), 0..0),
    };
    let kind = |index: usize| -> Kind {
        if day.contains(&index) {
            Kind::Day
        } else {
            kind_of(&folded[index])
        }
    };
    // The place: what is not the day, without the empty words around it.
    let mut place: Vec<usize> = (0..words.len())
        .filter(|index| !day.contains(index))
        .collect();
    let kept_at_start = |index: usize| match kind(index) {
        Kind::Word => true,
        Kind::Article => index + 1 < words.len() && kind(index + 1) == Kind::Word,
        Kind::Empty | Kind::Day => false,
    };
    while place.first().is_some_and(|index| !kept_at_start(*index)) {
        place.remove(0);
    }
    while place.last().is_some_and(|index| kind(*index) != Kind::Word) {
        place.pop();
    }
    let mut written = String::new();
    for (position, index) in place.iter().enumerate() {
        if position > 0 && !words[place[position - 1]].elided {
            written.push(' ');
        }
        written.push_str(&words[*index].text);
    }
    Query {
        place: (!written.is_empty()).then_some(written),
        when,
    }
}

/// A word of the question: as written, and folded (`fold`).
#[derive(Debug)]
struct Word {
    text: String,
    folded: String,
    /// An elided article or preposition (« l' », « d' »), glued to the
    /// word that follows.
    elided: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Word,
    Article,
    Empty,
    Day,
}

/// The words of `text`: split on spaces, punctuation around them taken
/// off, the elided articles split off (« l'Isle-Adam »: « l' », « Isle-Adam »).
fn words(text: &str) -> Vec<Word> {
    let mut words = Vec::new();
    for raw in text.split_whitespace() {
        let raw = raw.replace('’', "'");
        let raw = raw.trim_matches(|c: char| {
            matches!(
                c,
                ',' | ';' | ':' | '!' | '?' | '.' | '(' | ')' | '"' | '«' | '»' | '\''
            )
        });
        if raw.is_empty() {
            continue;
        }
        let folded = fold(raw);
        if folded == "aujourd'hui" {
            words.push(Word {
                text: raw.to_owned(),
                folded: "aujourdhui".to_owned(),
                elided: false,
            });
            continue;
        }
        let elision = raw.find('\'').and_then(|end| {
            let (article, rest) = raw.split_at(end + 1);
            (ELIDED.contains(&fold(article).as_str()) && !rest.is_empty())
                .then_some((article, rest))
        });
        match elision {
            Some((article, rest)) => {
                words.push(Word {
                    text: article.to_owned(),
                    folded: fold(article),
                    elided: true,
                });
                words.push(Word {
                    text: rest.to_owned(),
                    folded: fold(rest),
                    elided: false,
                });
            }
            None => words.push(Word {
                text: raw.to_owned(),
                folded,
                elided: false,
            }),
        }
    }
    words
}

/// Elided words split off the word they are glued to.
const ELIDED: [&str; 7] = ["l'", "d'", "qu'", "j'", "s'", "c'", "t'"];

const ARTICLES: [&str; 5] = ["le", "la", "les", "l'", "the"];

/// The words that are never a place, folded. French, then English.
const EMPTY: &[&str] = &[
    "a",
    "au",
    "aux",
    "en",
    "pour",
    "de",
    "du",
    "des",
    "d'",
    "dans",
    "sur",
    "chez",
    "vers",
    "et",
    "ou",
    "meteo",
    "quelle",
    "quel",
    "quels",
    "quelles",
    "est",
    "sera",
    "temps",
    "fera",
    "fait",
    "faire",
    "il",
    "va",
    "y",
    "aura",
    "ce",
    "cette",
    "quoi",
    "comment",
    "prevision",
    "previsions",
    "prevue",
    "prevu",
    "donne",
    "donnes",
    "dis",
    "moi",
    "s'il",
    "s'",
    "te",
    "plait",
    "stp",
    "svp",
    "qu'",
    "c'",
    "j'",
    "t'",
    "je",
    "voudrais",
    "veux",
    "savoir",
    "connaitre",
    "peux",
    "tu",
    "me",
    "merci",
    "bonjour",
    "salut",
    "t",
    "what",
    "what's",
    "whats",
    "is",
    "weather",
    "in",
    "at",
    "for",
    "on",
    "will",
    "be",
    "it",
    "like",
    "how",
    "forecast",
    "tell",
    "please",
    "of",
    "going",
    "to",
    "give",
    "can",
    "you",
    "hello",
    "hi",
    "thanks",
];

fn kind_of(folded: &str) -> Kind {
    if ARTICLES.contains(&folded) {
        return Kind::Article;
    }
    // « fera-t-il », « dis-moi »: every part empty.
    let empty = |part: &str| part.is_empty() || EMPTY.contains(&part) || is_day_word(part);
    if empty(folded) || folded.split('-').all(empty) {
        Kind::Empty
    } else {
        Kind::Word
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

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    /// Saturday 12 December 2026.
    const TODAY: Date = date(2026, 12, 12);

    fn query(place: Option<&str>, year: i16, month: i8, day: i8) -> Query {
        Query {
            place: place.map(str::to_owned),
            when: When::On(date(year, month, day)),
        }
    }

    #[test]
    fn questions() {
        for (text, expected) in [
            (
                "météo à Moscou dimanche",
                query(Some("Moscou"), 2026, 12, 13),
            ),
            (
                "quelle est la météo à Moscou dimanche ?",
                query(Some("Moscou"), 2026, 12, 13),
            ),
            (
                "Moscou, quel temps dimanche ?",
                query(Some("Moscou"), 2026, 12, 13),
            ),
            ("/meteo demain", query(None, 2026, 12, 13)),
            ("/meteo@NabzBot Brest", query(Some("Brest"), 2026, 12, 12)),
            ("demain", query(None, 2026, 12, 13)),
            (
                "la rochelle samedi",
                query(Some("la rochelle"), 2026, 12, 12),
            ),
            (
                "la météo de La Rochelle samedi",
                query(Some("La Rochelle"), 2026, 12, 12),
            ),
            ("New York le 14", query(Some("New York"), 2026, 12, 14)),
            ("le 14 à New York", query(Some("New York"), 2026, 12, 14)),
            (
                "Saint-Malo après-demain",
                query(Some("Saint-Malo"), 2026, 12, 14),
            ),
            (
                "quel temps fera-t-il au Havre demain",
                query(Some("Havre"), 2026, 12, 13),
            ),
            (
                "quel temps fera-t-il pour le Havre demain",
                query(Some("le Havre"), 2026, 12, 13),
            ),
            ("météo Le Mans", query(Some("Le Mans"), 2026, 12, 12)),
            (
                "météo à l’Isle-Adam lundi",
                query(Some("l'Isle-Adam"), 2026, 12, 14),
            ),
            (
                "Aix en Provence 14/12",
                query(Some("Aix en Provence"), 2026, 12, 14),
            ),
            (
                "météo Paris 14 demain",
                query(Some("Paris 14"), 2026, 12, 13),
            ),
            ("Tokyo 14 décembre", query(Some("Tokyo"), 2026, 12, 14)),
            (
                "dis-moi la météo de Brest aujourd'hui",
                query(Some("Brest"), 2026, 12, 12),
            ),
            ("Brest aujourd’hui", query(Some("Brest"), 2026, 12, 12)),
            (
                "what's the weather in New York tomorrow?",
                query(Some("New York"), 2026, 12, 13),
            ),
            (
                "weather in The Hague next sunday",
                query(Some("The Hague"), 2026, 12, 13),
            ),
            (
                "london on december 14th",
                query(Some("london"), 2026, 12, 14),
            ),
            ("Lyon samedi prochain", query(Some("Lyon"), 2026, 12, 19)),
            // Empty words alone: the rabbit's place, today.
            ("quelle est la météo", query(None, 2026, 12, 12)),
            ("quel temps fera-t-il ?", query(None, 2026, 12, 12)),
            ("", query(None, 2026, 12, 12)),
            ("/meteo", query(None, 2026, 12, 12)),
            ("  ?! ", query(None, 2026, 12, 12)),
        ] {
            assert_eq!(parse(text, TODAY), expected, "{text}");
        }
    }

    #[test]
    fn impossible_days() {
        let asked = parse("Brest le 31/04", TODAY);
        assert_eq!(asked.place.as_deref(), Some("Brest"));
        assert_eq!(asked.when, When::Impossible);
        assert_eq!(parse("29 février", TODAY).when, When::Impossible);
    }

    /// A day said on that day of the week is today.
    #[test]
    fn weekday_of_today() {
        assert_eq!(parse("Brest samedi", TODAY).when, When::On(TODAY));
        assert_eq!(
            parse("Brest dimanche", date(2026, 12, 13)).when,
            When::On(date(2026, 12, 13))
        );
    }

    /// A long question is cut, never refused.
    #[test]
    fn long_questions() {
        let long = format!("Brest {}", "x".repeat(10_000));
        let asked = parse(&long, TODAY);
        assert!(
            asked
                .place
                .is_some_and(|place| place.chars().count() <= MAX_CHARS)
        );
    }

    #[test]
    fn folding() {
        assert_eq!(fold("Météo"), "meteo");
        assert_eq!(fold("APRÈS-DEMAIN"), "apres-demain");
        assert_eq!(fold("L’Haÿ-les-Roses"), "l'hay-les-roses");
        assert_eq!(fold("Œuf"), "oeuf");
    }
}
