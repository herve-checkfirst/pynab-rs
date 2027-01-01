//! The draw of the words of a sentence, the same in both languages
//! ([`Words`]); what differs is the [`Grammar`] of each (french.rs,
//! english.rs): its articles, its groups of words, its styles.
//!
//! For the children who hear them: a name of the family, or a living
//! being, is never the complement of a verb of things (« mange », "sells":
//! [`Verb::things_only`]), and what a small ad sells or swaps is a thing
//! ([`Words::thing`]).

use crate::lexicon::{Adjective, Construction, Lexicon, Noun, Verb};
use crate::random::Rng;
use crate::{Style, capitalized};

/// How often a group of a sentence is a name of the family, when there
/// are some (one a sentence at most)…
const NAME_CHANCE: usize = 25;
/// … has an adjective…
const ADJECTIVE_CHANCE: usize = 60;
/// … is plural (a subject or an object).
const PLURAL_CHANCE: usize = 30;

/// A group of words: a noun with its article and adjective, or a name.
pub trait Group {
    /// As it is said alone (« l'éléphant », "an owl").
    fn text(&self) -> String;
    /// After `preposition` (« au chat », « d'Emma », "with the cat").
    fn after(&self, preposition: &str) -> String;
}

/// What differs from one language to the other.
pub trait Grammar: Sized {
    type Noun: Noun + 'static;
    type Adjective: Adjective + PartialEq + 'static;
    type Article: Copy;
    type Group: Group;
    /// The articles of a subject or an object, one drawn: definite and
    /// indefinite.
    const SOMEONE: [Self::Article; 2];

    /// Its words; None if a list is broken (tested).
    fn lexicon() -> Option<&'static Lexicon<Self::Noun, Self::Adjective>>;

    /// `noun`, `plural` or not, with `adjective` and `article`.
    fn group(
        noun: &Self::Noun,
        adjective: Option<&Self::Adjective>,
        plural: bool,
        article: Self::Article,
    ) -> Self::Group;

    /// A name of the family, never with an article.
    fn name(name: &str) -> Self::Group;

    /// A sentence of `style`, not capitalized yet.
    fn sentence(words: &mut Words<Self>, style: Style) -> Option<String>;
}

/// The draw of the words of one sentence; a name of the family used at
/// most once.
pub struct Words<'a, G: Grammar> {
    lexicon: &'static Lexicon<G::Noun, G::Adjective>,
    names: &'a [&'a str],
    rng: &'a mut Rng,
    /// The name said, if any.
    name: Option<&'a str>,
}

/// A sentence of `style` in the language of `G` with the names `names`,
/// and the name it holds.
pub fn draw<'a, G: Grammar>(
    style: Style,
    names: &'a [&'a str],
    rng: &'a mut Rng,
) -> Option<(String, Option<&'a str>)> {
    let mut words = Words::<G> {
        lexicon: G::lexicon()?,
        names,
        rng,
        name: None,
    };
    let text = G::sentence(&mut words, style)?;
    Some((capitalized(&text), words.name))
}

impl<G: Grammar> Words<'_, G> {
    /// A noun; a thing only if `things`.
    fn noun(&mut self, things: bool) -> Option<&'static G::Noun> {
        self.rng
            .pick_where(&self.lexicon.nouns, |noun| !things || !noun.living())
    }

    /// A noun of a thing (what a small ad sells or swaps).
    pub fn thing(&mut self) -> Option<&'static G::Noun> {
        self.noun(true)
    }

    /// An adjective for which `keep` holds, or none [`ADJECTIVE_CHANCE`]
    /// times in a hundred… unless `always`.
    pub fn adjective(
        &mut self,
        always: bool,
        keep: impl Fn(&G::Adjective) -> bool,
    ) -> Option<&'static G::Adjective> {
        if !always && !self.rng.chance(ADJECTIVE_CHANCE) {
            return None;
        }
        self.rng.pick_where(&self.lexicon.adjectives, keep)
    }

    /// An adjective said after « très » or "very", other than `first`.
    pub fn graded(&mut self, first: &G::Adjective) -> Option<&'static G::Adjective> {
        self.adjective(true, |adjective| adjective.gradable() && adjective != first)
    }

    /// One of the names not used yet, sometimes.
    fn maybe_name(&mut self) -> Option<G::Group> {
        if self.name.is_some() || !self.rng.chance(NAME_CHANCE) {
            return None;
        }
        self.a_name()
    }

    /// One of the names; None if there is none.
    pub fn a_name(&mut self) -> Option<G::Group> {
        let name = *self.rng.pick(self.names)?;
        self.name = Some(name);
        Some(G::name(name))
    }

    /// A noun group with `article`, a thing only if `things`, with an
    /// adjective sometimes, or `always`.
    fn noun_group(
        &mut self,
        article: G::Article,
        plural: bool,
        things: bool,
        always: bool,
    ) -> Option<G::Group> {
        let noun = self.noun(things)?;
        let adjective = self.adjective(always, |_| true);
        Some(G::group(noun, adjective, plural, article))
    }

    /// A noun group with `article`, its adjective maybe.
    pub fn group(&mut self, article: G::Article, plural: bool) -> Option<G::Group> {
        self.noun_group(article, plural, false, false)
    }

    /// A noun group with `article` and an adjective.
    pub fn described(&mut self, article: G::Article, plural: bool) -> Option<G::Group> {
        self.noun_group(article, plural, false, true)
    }

    /// A noun group without adjective.
    pub fn plain(&mut self, article: G::Article, plural: bool) -> Option<G::Group> {
        Some(G::group(self.noun(false)?, None, plural, article))
    }

    /// A subject or an object: a name sometimes, else a noun group, the
    /// definite or indefinite article, singular or plural; a thing only
    /// if `things` (the object of a verb of things).
    pub fn someone(&mut self, things: bool) -> Option<G::Group> {
        let name = if things { None } else { self.maybe_name() };
        if let Some(name) = name {
            return Some(name);
        }
        let article = *self.rng.pick(&G::SOMEONE)?;
        let plural = self.rng.chance(PLURAL_CHANCE);
        self.noun_group(article, plural, things, false)
    }

    fn verb(&mut self, construction: Construction) -> Option<&'static Verb> {
        self.rng.pick_where(&self.lexicon.verbs, |verb| {
            verb.construction == construction
        })
    }

    /// A verb with a direct object, and its object.
    pub fn direct(&mut self, plural: bool) -> Option<String> {
        let verb = self.verb(Construction::Direct)?;
        let object = self.someone(verb.things_only)?;
        Some(format!("{} {}", verb.form(plural), object.text()))
    }

    /// A verb with a preposition, and its object.
    pub fn indirect(&mut self, plural: bool) -> Option<String> {
        let (verb, preposition) =
            self.rng
                .pick_map(&self.lexicon.verbs, |verb| match verb.construction {
                    Construction::Preposition(preposition) => Some((verb, preposition)),
                    _ => None,
                })?;
        let object = self.someone(verb.things_only)?;
        Some(format!(
            "{} {}",
            verb.form(plural),
            object.after(preposition)
        ))
    }

    /// A verb without complement.
    pub fn alone(&mut self, plural: bool) -> Option<&'static str> {
        Some(self.verb(Construction::Alone)?.form(plural))
    }

    pub fn place(&mut self) -> Option<&'static str> {
        self.rng.pick(&self.lexicon.places).copied()
    }

    pub fn time(&mut self) -> Option<&'static str> {
        self.rng.pick(&self.lexicon.times).copied()
    }

    /// One of `count` variants, the last `with_name` of them only when
    /// there are names of the family.
    pub fn variant(&mut self, count: usize, with_name: usize) -> usize {
        let count = if self.names.is_empty() {
            count - with_name
        } else {
            count
        };
        self.rng.below(count)
    }
}
