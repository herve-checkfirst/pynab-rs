//! The English sentences: the groups of words and their articles ("a" or
//! "an", plurals), the verbs in -s, then the five styles and their
//! variants.

use crate::Style;
use crate::lexicon::english::{Adjective, Noun};
use crate::lexicon::{self, Lexicon};
use crate::words::{self, Group as _, Words};

/// The English grammar.
pub struct English;

/// What comes before the words of a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Article {
    The,
    /// "a" or "an" in the singular, nothing in the plural.
    A,
    /// Nothing ("showers of socks", a name).
    Bare,
}

/// A group of words: a noun and its adjective, or a name.
#[derive(Debug, Clone)]
pub struct Group {
    article: Article,
    words: String,
    /// "an" before its first word.
    an: bool,
    plural: bool,
}

impl Group {
    fn noun(noun: &Noun, adjective: Option<&Adjective>, plural: bool, article: Article) -> Group {
        let word = if plural { noun.plural } else { noun.singular };
        let (words, an) = match adjective {
            Some(adjective) => (format!("{} {word}", adjective.word), adjective.an),
            None => (word.to_owned(), noun.an),
        };
        Group {
            article,
            words,
            an,
            plural,
        }
    }
}

impl words::Group for Group {
    fn text(&self) -> String {
        match self.article {
            Article::The => format!("the {}", self.words),
            Article::A if !self.plural => {
                format!("{} {}", if self.an { "an" } else { "a" }, self.words)
            }
            Article::A | Article::Bare => self.words.clone(),
        }
    }

    fn after(&self, preposition: &str) -> String {
        format!("{preposition} {}", self.text())
    }
}

impl words::Grammar for English {
    type Noun = Noun;
    type Adjective = Adjective;
    type Article = Article;
    type Group = Group;
    const SOMEONE: [Article; 2] = [Article::The, Article::A];

    fn lexicon() -> Option<&'static Lexicon<Noun, Adjective>> {
        lexicon::english()
    }

    fn group(noun: &Noun, adjective: Option<&Adjective>, plural: bool, article: Article) -> Group {
        Group::noun(noun, adjective, plural, article)
    }

    fn name(name: &str) -> Group {
        Group {
            article: Article::Bare,
            words: name.to_owned(),
            an: false,
            plural: false,
        }
    }

    fn sentence(words: &mut Words<English>, style: Style) -> Option<String> {
        match style {
            Style::Classic => classic(words),
            Style::Proverb => proverb(words),
            Style::Forecast => forecast(words),
            Style::Fact => fact(words),
            Style::Ad => ad(words),
        }
    }
}

fn classic(words: &mut Words<English>) -> Option<String> {
    let subject = words.someone(false)?;
    let plural = subject.plural;
    Some(match words.variant(4, 0) {
        0 => format!("{} {}.", subject.text(), words.direct(plural)?),
        1 => format!(
            "{} {} {}.",
            subject.text(),
            words.alone(plural)?,
            words.place()?
        ),
        2 => format!(
            "{} {} {}.",
            subject.text(),
            words.indirect(plural)?,
            words.time()?
        ),
        _ => format!(
            "{}, {} {} {}.",
            crate::capitalized(words.time()?),
            subject.text(),
            words.direct(plural)?,
            words.place()?
        ),
    })
}

fn proverb(words: &mut Words<English>) -> Option<String> {
    Some(match words.variant(6, 0) {
        0 => format!("Whoever {} {}.", words.direct(false)?, words.direct(false)?),
        1 => format!(
            "The early {} catches {}.",
            words.plain(Article::Bare, false)?.text(),
            // What it catches is a thing, as for every verb of things.
            Group::noun(words.thing()?, None, false, Article::The).text()
        ),
        2 => format!(
            "Don't count your {} before they {}.",
            words.plain(Article::Bare, true)?.text(),
            words.alone(true)?
        ),
        3 => format!(
            "{} a day keeps {} away.",
            words.plain(Article::A, false)?.text(),
            words.plain(Article::The, false)?.text()
        ),
        4 => format!(
            "Never wake a sleeping {}.",
            words.plain(Article::Bare, false)?.text()
        ),
        _ => format!(
            "Every {} has {}.",
            words.plain(Article::Bare, false)?.text(),
            words.described(Article::A, false)?.text()
        ),
    })
}

fn forecast(words: &mut Words<English>) -> Option<String> {
    Some(match words.variant(5, 1) {
        0 => format!(
            "Tomorrow, showers of {} {}, with {} sunny spells.",
            words.plain(Article::Bare, true)?.text(),
            words.place()?,
            words.adjective(true, |_| true)?.word
        ),
        1 => format!(
            "Tonight, a fog of {} {}. Bring {}.",
            words.plain(Article::Bare, true)?.text(),
            words.place()?,
            words.plain(Article::A, false)?.text()
        ),
        2 => format!(
            "This weekend, sunshine {}, but watch out for {}.",
            words.place()?,
            words.group(Article::The, true)?.text()
        ),
        3 => format!(
            "This evening, a shower of {} {}.",
            words.described(Article::Bare, true)?.text(),
            words.place()?
        ),
        _ => format!(
            "According to {}, it will rain {} {} {}.",
            words.a_name()?.text(),
            words.plain(Article::Bare, true)?.text(),
            words.place()?,
            words.time()?
        ),
    })
}

fn fact(words: &mut Words<English>) -> Option<String> {
    let known = |subject: Group| crate::capitalized(&subject.text());
    Some(match words.variant(4, 1) {
        0 => format!(
            "Did you know? {} {} {}.",
            known(words.group(Article::Bare, true)?),
            words.direct(true)?,
            words.time()?
        ),
        1 => format!(
            "Did you know? {} {} {}.",
            known(words.group(Article::Bare, true)?),
            words.alone(true)?,
            words.place()?
        ),
        2 => format!(
            "Did you know? {} {} {}.",
            known(words.described(Article::A, false)?),
            words.indirect(false)?,
            words.time()?
        ),
        _ => format!(
            "Did you know? {} {} {}.",
            words.a_name()?.text(),
            words.direct(false)?,
            words.time()?
        ),
    })
}

/// A small ad: what it sells, swaps or looks for is a thing.
fn ad(words: &mut Words<English>) -> Option<String> {
    let first = words.adjective(true, |_| true)?;
    let sold = Group::noun(words.thing()?, Some(first), false, Article::A).text();
    Some(match words.variant(4, 1) {
        0 => format!(
            "For sale: {sold}, very {}. Reason for selling: {}.",
            words.graded(first)?.word,
            words.plain(Article::A, false)?.text()
        ),
        1 => {
            let other = words.thing()?;
            let adjective = words.adjective(true, |_| true);
            format!(
                "Will swap {sold} for {}. Urgent!",
                Group::noun(other, adjective, false, Article::A).text()
            )
        }
        2 => format!(
            "Wanted: {sold}, even a little {}. Price negotiable.",
            words.graded(first)?.word
        ),
        _ => format!(
            "For sale: {sold}, hardly used. Ask {}.",
            words.a_name()?.text()
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::Grammar as _;

    #[test]
    fn articles() {
        let owl = Noun {
            singular: "owl",
            plural: "owls",
            an: true,
            living: true,
        };
        let cat = Noun {
            singular: "cat",
            plural: "cats",
            an: false,
            living: true,
        };
        let tiny = Adjective {
            word: "tiny",
            an: false,
            gradable: false,
        };
        let orange = Adjective {
            word: "orange",
            an: true,
            gradable: false,
        };
        let text = |noun: &Noun, adjective, plural, article| {
            Group::noun(noun, adjective, plural, article).text()
        };
        assert_eq!(text(&owl, None, false, Article::A), "an owl");
        assert_eq!(text(&owl, Some(&tiny), false, Article::A), "a tiny owl");
        assert_eq!(
            text(&cat, Some(&orange), false, Article::A),
            "an orange cat"
        );
        assert_eq!(text(&cat, None, true, Article::A), "cats");
        assert_eq!(text(&cat, None, true, Article::The), "the cats");
        assert_eq!(text(&owl, None, true, Article::Bare), "owls");
        assert_eq!(
            Group::noun(&cat, None, false, Article::The).after("with"),
            "with the cat"
        );
        assert_eq!(English::name("Emma").text(), "Emma");
    }
}
