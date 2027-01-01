//! The lists of words (`mots/<language>/*.tsv`, in the crate), read once.
//! One word a line, its fields separated by tabulations; a line starting
//! with `#` is a comment (the licence, the columns). Every line is checked
//! ([`Error`]): a line badly annotated makes the whole language unusable,
//! and the tests of the crate say which. What both languages share is
//! here ([`Lexicon`], [`Verb`]); their nouns and adjectives are in
//! [`french`] and [`english`].

use std::sync::LazyLock;

/// How a verb takes its complement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Construction {
    /// A direct object (« chatouille le chat »).
    Direct,
    /// No complement (« ronfle »).
    Alone,
    /// An object after this preposition (« rêve de », "plays with").
    Preposition(&'static str),
}

/// A verb: its forms in the present, third person singular and plural.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verb {
    pub singular: &'static str,
    pub plural: &'static str,
    pub construction: Construction,
    /// Its complement is a thing, never a name nor a living being
    /// (« mange », "sells"): for the children who hear it.
    pub things_only: bool,
}

impl Verb {
    pub fn form(&self, plural: bool) -> &'static str {
        if plural { self.plural } else { self.singular }
    }
}

/// A noun of either language.
pub trait Noun {
    /// A person or an animal.
    fn living(&self) -> bool;
}

/// An adjective of either language.
pub trait Adjective {
    /// It is said after « très », « un peu », "very", "a little".
    fn gradable(&self) -> bool;
}

/// The words of a language: its nouns `N` and adjectives `A`, and what
/// both languages have alike.
#[derive(Debug)]
pub struct Lexicon<N, A> {
    pub nouns: Vec<N>,
    pub adjectives: Vec<A>,
    pub verbs: Vec<Verb>,
    /// Complements of place, whole (« dans la baignoire »).
    pub places: Vec<&'static str>,
    /// Complements of time, whole (« à minuit »).
    pub times: Vec<&'static str>,
}

/// A line of a list that is not as its columns say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub file: &'static str,
    /// From 1, as an editor counts them.
    pub line: usize,
    pub why: &'static str,
}

/// The words of a file made by `word` from the fields of each line (its
/// lines that are not comments, split at the tabulations into `columns`
/// fields, none empty), an error saying the file and the line.
fn words<T>(
    file: &'static str,
    text: &'static str,
    columns: usize,
    word: impl Fn(&[&'static str]) -> Result<T, &'static str>,
) -> Result<Vec<T>, Error> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty() && !line.starts_with('#'))
        .map(|(index, line)| {
            let fields: Vec<&'static str> = line.split('\t').collect();
            let checked = if fields.len() != columns {
                Err("wrong number of columns")
            } else if fields
                .iter()
                .any(|field| field.is_empty() || field.trim() != *field || field.contains("  "))
            {
                Err("empty field, or spaces around or doubled")
            } else {
                word(&fields)
            };
            checked.map_err(|why| Error {
                file,
                line: index + 1,
                why,
            })
        })
        .collect()
}

/// `yes` or `no` of `field`, else `why`.
fn flag(field: &str, yes: &str, no: &str, why: &'static str) -> Result<bool, &'static str> {
    if field == yes {
        Ok(true)
    } else if field == no {
        Ok(false)
    } else {
        Err(why)
    }
}

/// The words that say yes and no in the files of a language, its
/// constructions without a preposition, and the objects of its verbs.
struct Keywords {
    yes: &'static str,
    no: &'static str,
    direct: &'static str,
    alone: &'static str,
    any: &'static str,
    thing: &'static str,
}

/// A file of the crate: its name, and its text.
type File = (&'static str, &'static str);

/// The lexicon of a language: its nouns and adjectives, with the verbs,
/// places and times of its files.
fn lexicon<N, A>(
    nouns: Vec<N>,
    adjectives: Vec<A>,
    [verbs, places, times]: [File; 3],
    keywords: &Keywords,
) -> Result<Lexicon<N, A>, Error> {
    let verbs = words(verbs.0, verbs.1, 4, |fields| {
        let construction = match fields[2] {
            field if field == keywords.direct => Construction::Direct,
            field if field == keywords.alone => Construction::Alone,
            preposition => Construction::Preposition(preposition),
        };
        Ok(Verb {
            singular: fields[0],
            plural: fields[1],
            construction,
            things_only: flag(
                fields[3],
                keywords.thing,
                keywords.any,
                "object: thing or any",
            )?,
        })
    })?;
    // One whole complement a line.
    let phrases = |(file, text): File| words(file, text, 1, |fields| Ok(fields[0]));
    Ok(Lexicon {
        nouns,
        adjectives,
        verbs,
        places: phrases(places)?,
        times: phrases(times)?,
    })
}

/// The French nouns and adjectives.
pub mod french {
    use super::{Error, Keywords, Lexicon, flag, lexicon, words};

    /// A French noun.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Noun {
        pub singular: &'static str,
        pub plural: &'static str,
        pub feminine: bool,
        /// It elides what comes before: « l'éléphant », « d'escargots »
        /// (not « le hérisson », « le ouistiti »).
        pub elided: bool,
        pub living: bool,
    }

    impl super::Noun for Noun {
        fn living(&self) -> bool {
            self.living
        }
    }

    /// A French adjective: its four forms, and its place.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Adjective {
        /// Masculine, feminine, masculine plural, feminine plural.
        pub forms: [&'static str; 4],
        /// Before the noun (« un petit chat »), else after (« un chat
        /// bleu »).
        pub before: bool,
        pub gradable: bool,
    }

    impl Adjective {
        pub fn agreed(&self, feminine: bool, plural: bool) -> &'static str {
            self.forms[usize::from(feminine) + 2 * usize::from(plural)]
        }
    }

    impl super::Adjective for Adjective {
        fn gradable(&self) -> bool {
            self.gradable
        }
    }

    pub type French = Lexicon<Noun, Adjective>;

    const KEYWORDS: Keywords = Keywords {
        yes: "oui",
        no: "non",
        direct: "direct",
        alone: "seul",
        any: "tout",
        thing: "chose",
    };

    pub fn parse() -> Result<French, Error> {
        let yes_no = |field, why| flag(field, KEYWORDS.yes, KEYWORDS.no, why);
        let nouns = words(
            "mots/fr/noms.tsv",
            include_str!("../mots/fr/noms.tsv"),
            5,
            |fields| {
                Ok(Noun {
                    singular: fields[0],
                    plural: fields[2],
                    feminine: flag(fields[1], "f", "m", "gender: m or f")?,
                    elided: yes_no(fields[3], "elision: oui or non")?,
                    living: yes_no(fields[4], "living: oui or non")?,
                })
            },
        )?;
        let adjectives = words(
            "mots/fr/adjectifs.tsv",
            include_str!("../mots/fr/adjectifs.tsv"),
            6,
            |fields| {
                Ok(Adjective {
                    forms: [fields[0], fields[1], fields[2], fields[3]],
                    before: flag(fields[4], "avant", "après", "place: avant or après")?,
                    gradable: yes_no(fields[5], "gradable: oui or non")?,
                })
            },
        )?;
        lexicon(
            nouns,
            adjectives,
            [
                ("mots/fr/verbes.tsv", include_str!("../mots/fr/verbes.tsv")),
                ("mots/fr/lieux.tsv", include_str!("../mots/fr/lieux.tsv")),
                (
                    "mots/fr/moments.tsv",
                    include_str!("../mots/fr/moments.tsv"),
                ),
            ],
            &KEYWORDS,
        )
    }
}

/// The English nouns and adjectives.
pub mod english {
    use super::{Error, Keywords, Lexicon, flag, lexicon, words};

    /// An English noun.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Noun {
        pub singular: &'static str,
        pub plural: &'static str,
        /// "an" before it ("an elephant").
        pub an: bool,
        pub living: bool,
    }

    impl super::Noun for Noun {
        fn living(&self) -> bool {
            self.living
        }
    }

    /// An English adjective.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Adjective {
        pub word: &'static str,
        /// "an" before it ("an orange cat").
        pub an: bool,
        pub gradable: bool,
    }

    impl super::Adjective for Adjective {
        fn gradable(&self) -> bool {
            self.gradable
        }
    }

    pub type English = Lexicon<Noun, Adjective>;

    const KEYWORDS: Keywords = Keywords {
        yes: "yes",
        no: "no",
        direct: "direct",
        alone: "alone",
        any: "any",
        thing: "thing",
    };

    pub fn parse() -> Result<English, Error> {
        let yes_no = |field, why| flag(field, KEYWORDS.yes, KEYWORDS.no, why);
        let article = |field| flag(field, "an", "a", "article: a or an");
        let nouns = words(
            "mots/en/nouns.tsv",
            include_str!("../mots/en/nouns.tsv"),
            4,
            |fields| {
                Ok(Noun {
                    singular: fields[0],
                    plural: fields[1],
                    an: article(fields[2])?,
                    living: yes_no(fields[3], "living: yes or no")?,
                })
            },
        )?;
        let adjectives = words(
            "mots/en/adjectives.tsv",
            include_str!("../mots/en/adjectives.tsv"),
            3,
            |fields| {
                Ok(Adjective {
                    word: fields[0],
                    an: article(fields[1])?,
                    gradable: yes_no(fields[2], "gradable: yes or no")?,
                })
            },
        )?;
        lexicon(
            nouns,
            adjectives,
            [
                ("mots/en/verbs.tsv", include_str!("../mots/en/verbs.tsv")),
                ("mots/en/places.tsv", include_str!("../mots/en/places.tsv")),
                ("mots/en/times.tsv", include_str!("../mots/en/times.tsv")),
            ],
            &KEYWORDS,
        )
    }
}

static FRENCH: LazyLock<Result<french::French, Error>> = LazyLock::new(french::parse);
static ENGLISH: LazyLock<Result<english::English, Error>> = LazyLock::new(english::parse);

/// The French words; None if a line is broken (tested).
pub fn french() -> Option<&'static french::French> {
    FRENCH.as_ref().ok()
}

/// The English words; None if a line is broken (tested).
pub fn english() -> Option<&'static english::English> {
    ENGLISH.as_ref().ok()
}
