//! The French sentences: the groups of words and their articles (elision,
//! contractions, agreement), then the five styles and their variants.

use crate::Style;
use crate::lexicon::french::{Adjective, Noun};
use crate::lexicon::{self, Lexicon};
use crate::words::{self, Group as _, Words};

/// The French grammar.
pub struct French;

/// What comes before the words of a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Article {
    /// le, la, l', les.
    Definite,
    /// un, une, des (de before an adjective).
    Indefinite,
    /// son, sa, ses.
    His,
    /// Nothing (« averses de chaussettes », « Vends girafe », a name).
    Bare,
}

/// A group of words: a noun with its adjective, or a name.
#[derive(Debug, Clone)]
pub struct Group {
    article: Article,
    /// The words after the article (« petite girafe », « escargots »).
    words: String,
    /// Its first word elides what comes before (« l'éléphant »).
    elided: bool,
    feminine: bool,
    plural: bool,
    /// The adjective comes before the noun (« de petits chats »).
    adjective_first: bool,
}

/// The first letter of a name elides what comes before it: a vowel, a h
/// (mute in first names: « d'Hugo », « d'Emma »), a y before a consonant
/// (« d'Yves », but « de Yasmine »).
fn name_elides(name: &str) -> bool {
    const VOWELS: &str = "aàâäeéèêëiîïoôöuùûü";
    let mut letters = name.chars().flat_map(char::to_lowercase);
    match letters.next() {
        Some('y') => letters.next().is_some_and(|next| !VOWELS.contains(next)),
        Some(first) => VOWELS.contains(first) || first == 'h',
        None => false,
    }
}

impl Group {
    fn noun(noun: &Noun, adjective: Option<&Adjective>, plural: bool, article: Article) -> Group {
        let word = if plural { noun.plural } else { noun.singular };
        let (words, adjective_first) = match adjective {
            Some(adjective) if adjective.before => (
                format!("{} {word}", adjective.agreed(noun.feminine, plural)),
                true,
            ),
            Some(adjective) => (
                format!("{word} {}", adjective.agreed(noun.feminine, plural)),
                false,
            ),
            None => (word.to_owned(), false),
        };
        Group {
            article,
            words,
            // The adjectives put before start with a consonant (tested).
            elided: noun.elided && !adjective_first,
            feminine: noun.feminine,
            plural,
            adjective_first,
        }
    }

    fn name(name: &str) -> Group {
        Group {
            article: Article::Bare,
            words: name.to_owned(),
            elided: name_elides(name),
            feminine: false,
            plural: false,
            adjective_first: false,
        }
    }

    fn determiner(&self) -> &'static str {
        match self.article {
            Article::Definite if self.plural => "les ",
            Article::Definite if self.elided => "l'",
            Article::Definite if self.feminine => "la ",
            Article::Definite => "le ",
            Article::Indefinite if self.plural && self.adjective_first => "de ",
            Article::Indefinite if self.plural => "des ",
            Article::Indefinite if self.feminine => "une ",
            Article::Indefinite => "un ",
            Article::His if self.plural => "ses ",
            Article::His if self.feminine && !self.elided => "sa ",
            Article::His => "son ",
            Article::Bare => "",
        }
    }
}

impl words::Group for Group {
    /// The group as it is said alone (« l'éléphant », « une girafe »).
    fn text(&self) -> String {
        format!("{}{}", self.determiner(), self.words)
    }

    /// The group after `preposition`: « au chat », « aux chats », « du
    /// hérisson », « des hiboux », « de l'éléphant », « d'un chat »,
    /// « d'escargots » (for « de des escargots »), « d'Emma », « avec la
    /// lune ».
    fn after(&self, preposition: &str) -> String {
        let masculine_sound = !self.plural && !self.feminine && !self.elided;
        match (preposition, self.article) {
            ("à", Article::Definite) if self.plural => format!("aux {}", self.words),
            ("à", Article::Definite) if masculine_sound => format!("au {}", self.words),
            ("de", Article::Definite) if self.plural => format!("des {}", self.words),
            ("de", Article::Definite) if masculine_sound => format!("du {}", self.words),
            // « un », « une » start with a vowel.
            ("de", Article::Indefinite) if !self.plural => of(&self.text(), true),
            ("de", Article::Indefinite | Article::Bare) => of(&self.words, self.elided),
            (preposition, _) => format!("{preposition} {}", self.text()),
        }
    }
}

/// « de » before `words`, « d' » when they elide it.
fn of(words: &str, elided: bool) -> String {
    if elided {
        format!("d'{words}")
    } else {
        format!("de {words}")
    }
}

impl words::Grammar for French {
    type Noun = Noun;
    type Adjective = Adjective;
    type Article = Article;
    type Group = Group;
    const SOMEONE: [Article; 2] = [Article::Definite, Article::Indefinite];

    fn lexicon() -> Option<&'static Lexicon<Noun, Adjective>> {
        lexicon::french()
    }

    fn group(noun: &Noun, adjective: Option<&Adjective>, plural: bool, article: Article) -> Group {
        Group::noun(noun, adjective, plural, article)
    }

    fn name(name: &str) -> Group {
        Group::name(name)
    }

    fn sentence(words: &mut Words<French>, style: Style) -> Option<String> {
        match style {
            Style::Classic => classic(words),
            Style::Proverb => proverb(words),
            Style::Forecast => forecast(words),
            Style::Fact => fact(words),
            Style::Ad => ad(words),
        }
    }
}

fn classic(words: &mut Words<French>) -> Option<String> {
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

fn proverb(words: &mut Words<French>) -> Option<String> {
    Some(match words.variant(6, 0) {
        0 => format!("Qui {} {}.", words.direct(false)?, words.direct(false)?),
        1 => format!(
            "Petit à petit, {} fait {}.",
            words.plain(Article::Definite, false)?.text(),
            words.plain(Article::His, false)?.text()
        ),
        2 => format!(
            "{} ne font pas {}.",
            words.plain(Article::Definite, true)?.text(),
            words.plain(Article::Indefinite, true)?.text()
        ),
        3 => format!(
            "Après {}, {}.",
            words.plain(Article::Definite, false)?.text(),
            words.group(Article::Definite, false)?.text()
        ),
        4 => format!(
            "Il ne faut pas réveiller {} qui dort.",
            words.group(Article::Definite, false)?.text()
        ),
        _ => format!(
            "{} ne fait pas {}.",
            words.plain(Article::Indefinite, false)?.text(),
            words.plain(Article::Definite, false)?.text()
        ),
    })
}

fn forecast(words: &mut Words<French>) -> Option<String> {
    Some(match words.variant(5, 1) {
        0 => {
            let showers = words.plain(Article::Bare, true)?.after("de");
            let place = words.place()?;
            let sunny = words
                .adjective(true, |adjective| !adjective.before)?
                .agreed(true, true);
            format!("Demain, averses {showers} {place}, avec des éclaircies {sunny}.")
        }
        1 => format!(
            "Cette nuit, brouillard {} {}. Prévoyez {}.",
            words.plain(Article::Bare, true)?.after("de"),
            words.place()?,
            words.plain(Article::Indefinite, false)?.text()
        ),
        2 => format!(
            "Ce week-end, grand soleil {}, mais attention {}.",
            words.place()?,
            words.group(Article::Definite, true)?.after("à")
        ),
        3 => format!(
            "Ce soir, chute {} {}.",
            words.group(Article::Bare, true)?.after("de"),
            words.place()?
        ),
        _ => format!(
            "Selon {}, il pleuvra {} {} {}.",
            words.a_name()?.text(),
            words.plain(Article::Indefinite, true)?.text(),
            words.place()?,
            words.time()?
        ),
    })
}

fn fact(words: &mut Words<French>) -> Option<String> {
    let known = |subject: Group| crate::capitalized(&subject.text());
    Some(match words.variant(4, 1) {
        0 => format!(
            "Le saviez-vous ? {} {} {}.",
            known(words.group(Article::Definite, true)?),
            words.direct(true)?,
            words.time()?
        ),
        1 => format!(
            "Le saviez-vous ? {} {} {}.",
            known(words.group(Article::Definite, true)?),
            words.alone(true)?,
            words.place()?
        ),
        2 => format!(
            "Le saviez-vous ? {} {} {}.",
            known(words.described(Article::Indefinite, false)?),
            words.indirect(false)?,
            words.time()?
        ),
        _ => format!(
            "Le saviez-vous ? {} {} {}.",
            words.a_name()?.text(),
            words.direct(false)?,
            words.time()?
        ),
    })
}

/// A small ad: what it sells, swaps or looks for is a thing.
fn ad(words: &mut Words<French>) -> Option<String> {
    let noun = words.thing()?;
    let first = words.adjective(true, |adjective| !adjective.before)?;
    let sold = Group::noun(noun, Some(first), false, Article::Bare).text();
    let wanted = Group::noun(noun, Some(first), false, Article::Indefinite).text();
    Some(match words.variant(4, 1) {
        0 => format!(
            "Vends {sold}, très {}, cause {}.",
            words.graded(first)?.agreed(noun.feminine, false),
            words.plain(Article::Bare, false)?.text()
        ),
        1 => {
            let other = words.thing()?;
            let adjective = words.adjective(true, |_| true);
            format!(
                "Échange {wanted} contre {}. Urgent !",
                Group::noun(other, adjective, false, Article::Indefinite).text()
            )
        }
        2 => format!(
            "Cherche {wanted}, même un peu {}. Prix à débattre.",
            words.graded(first)?.agreed(noun.feminine, false)
        ),
        _ => format!(
            "Vends {sold}, peu {}. S'adresser {}.",
            if noun.feminine { "servie" } else { "servi" },
            words.a_name()?.after("à")
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nom(singular: &'static str, plural: &'static str, feminine: bool, elided: bool) -> Noun {
        Noun {
            singular,
            plural,
            feminine,
            elided,
            living: false,
        }
    }

    fn adjectif(forms: [&'static str; 4], before: bool) -> Adjective {
        Adjective {
            forms,
            before,
            gradable: true,
        }
    }

    #[test]
    fn articles_and_elision() {
        let chat = nom("chat", "chats", false, false);
        let girafe = nom("girafe", "girafes", true, false);
        let elephant = nom("éléphant", "éléphants", false, true);
        let horloge = nom("horloge", "horloges", true, true);
        let herisson = nom("hérisson", "hérissons", false, false);
        let petit = adjectif(["petit", "petite", "petits", "petites"], true);
        let bleu = adjectif(["bleu", "bleue", "bleus", "bleues"], false);
        let text = |noun: &Noun, adjective, plural, article| {
            Group::noun(noun, adjective, plural, article).text()
        };
        assert_eq!(text(&chat, None, false, Article::Definite), "le chat");
        assert_eq!(text(&girafe, None, false, Article::Definite), "la girafe");
        assert_eq!(
            text(&elephant, None, false, Article::Definite),
            "l'éléphant"
        );
        assert_eq!(text(&horloge, None, false, Article::Definite), "l'horloge");
        assert_eq!(
            text(&herisson, None, false, Article::Definite),
            "le hérisson"
        );
        assert_eq!(
            text(&elephant, None, true, Article::Definite),
            "les éléphants"
        );
        // The adjective before: the article agrees with it.
        assert_eq!(
            text(&elephant, Some(&petit), false, Article::Definite),
            "le petit éléphant"
        );
        assert_eq!(
            text(&girafe, Some(&petit), false, Article::Indefinite),
            "une petite girafe"
        );
        assert_eq!(
            text(&girafe, Some(&bleu), true, Article::Indefinite),
            "des girafes bleues"
        );
        assert_eq!(
            text(&chat, Some(&petit), true, Article::Indefinite),
            "de petits chats"
        );
        assert_eq!(text(&horloge, None, false, Article::His), "son horloge");
        assert_eq!(text(&girafe, None, false, Article::His), "sa girafe");
        assert_eq!(
            text(&girafe, Some(&bleu), false, Article::Bare),
            "girafe bleue"
        );
    }

    #[test]
    fn contractions() {
        let chat = nom("chat", "chats", false, false);
        let hibou = nom("hibou", "hiboux", false, false);
        let girafe = nom("girafe", "girafes", true, false);
        let escargot = nom("escargot", "escargots", false, true);
        let petit = adjectif(["petit", "petite", "petits", "petites"], true);
        let after = |noun: &Noun, adjective, plural, article, preposition| {
            Group::noun(noun, adjective, plural, article).after(preposition)
        };
        assert_eq!(after(&chat, None, false, Article::Definite, "à"), "au chat");
        assert_eq!(
            after(&hibou, None, true, Article::Definite, "à"),
            "aux hiboux"
        );
        assert_eq!(
            after(&chat, None, false, Article::Definite, "de"),
            "du chat"
        );
        assert_eq!(
            after(&chat, None, true, Article::Definite, "de"),
            "des chats"
        );
        assert_eq!(
            after(&girafe, None, false, Article::Definite, "à"),
            "à la girafe"
        );
        assert_eq!(
            after(&escargot, None, false, Article::Definite, "à"),
            "à l'escargot"
        );
        assert_eq!(
            after(&escargot, None, false, Article::Definite, "de"),
            "de l'escargot"
        );
        assert_eq!(
            after(&escargot, None, false, Article::Indefinite, "de"),
            "d'un escargot"
        );
        assert_eq!(
            after(&escargot, None, true, Article::Bare, "de"),
            "d'escargots"
        );
        assert_eq!(
            after(&escargot, None, true, Article::Indefinite, "de"),
            "d'escargots"
        );
        assert_eq!(
            after(&escargot, Some(&petit), true, Article::Indefinite, "de"),
            "de petits escargots"
        );
        assert_eq!(
            after(&chat, None, false, Article::Definite, "avec"),
            "avec le chat"
        );
        assert_eq!(Group::name("Emma").after("de"), "d'Emma");
        assert_eq!(Group::name("Hugo").after("de"), "d'Hugo");
        assert_eq!(Group::name("Léa").after("de"), "de Léa");
        assert_eq!(Group::name("Léa").after("à"), "à Léa");
        assert_eq!(Group::name("Papi").text(), "Papi");
        // A y: a vowel before a consonant.
        assert_eq!(Group::name("Yves").after("de"), "d'Yves");
        assert_eq!(Group::name("Yasmine").after("de"), "de Yasmine");
        assert_eq!(Group::name("Yann").after("à"), "à Yann");
        let ouistiti = nom("ouistiti", "ouistitis", false, false);
        assert_eq!(
            Group::noun(&ouistiti, None, false, Article::Definite).text(),
            "le ouistiti"
        );
        assert_eq!(
            Group::noun(&ouistiti, None, false, Article::Definite).after("de"),
            "du ouistiti"
        );
    }
}
