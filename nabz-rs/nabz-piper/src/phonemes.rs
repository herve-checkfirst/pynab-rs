//! A text turned into the phonemes of Piper, phrase by phrase, as piper1-gpl
//! does it (`PiperVoice.phonemize`, `phonemize_espeak.py`, `espeakbridge.c`),
//! with the program espeak-ng in place of its library: the same clauses,
//! the same punctuation kept, the same cleaning, the same ids.
//!
//! espeak-ng writes the phonemes of each clause on a line of its own, but
//! not what ended it, that Piper keeps (a `?` is said otherwise than a
//! `.`). [`clauses`] finds it again in the text, as `ReadClause` of
//! espeak-ng (readclause.c) does.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::process::{Command, Stdio};

use unicode_normalization::UnicodeNormalization;

/// The phonemes of a phrase: a character of the IPA each (decomposed, so an
/// accent is a phoneme of its own), or a cluster of vowels merged (`aɪ`).
pub type Phrase = Vec<String>;

/// How a clause of espeak-ng ends: the punctuation Piper adds to its
/// phonemes (or none), and whether it ends a phrase (said apart).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clause {
    pub terminator: &'static str,
    pub phrase_end: bool,
}

/// The end of a text without punctuation, of a paragraph (a blank line),
/// of a `!` or `?` before a blank line: a phrase ends, nothing is added.
const END: Clause = Clause {
    terminator: "",
    phrase_end: true,
};

/// A character that may end a clause: its [`Clause`], whether it ends one
/// even glued to the next word (`…`, `¡`), whether it is a `?` or a `!`
/// (those that follow it are then part of it).
struct Punctuation {
    clause: Clause,
    optional_space: bool,
    question_or_exclamation: bool,
}

/// The punctuation of the Latin alphabet of `clause_type_from_codepoint`
/// (readclause.c, with the Unicode properties of espeak-ng), turned into the
/// terminators of espeakbridge.c: a plain `.` `?` `!` `,` `:` `;` (a dash
/// is a `;`) has one there, an ellipsis or a `¿`, whose type carries another
/// flag, has none; `⁈` and `⁉` end nothing. The punctuation of other
/// alphabets is not here: if espeak-ng finds other clauses than these,
/// [`phonemize`] keeps its clauses without punctuation.
fn punctuation(c: char) -> Option<Punctuation> {
    let (terminator, phrase_end, optional_space) = match c {
        '.' => (".", true, false),
        '?' | '⁇' => ("?", true, false),
        '!' | '‼' => ("!", true, false),
        ',' => (",", false, false),
        ':' => (":", false, false),
        ';' | '–' | '—' | '⸺' | '⸻' | '︱' | '︲' => (";", false, false),
        '…' | '¡' | '¿' => ("", false, true),
        _ => return None,
    };
    Some(Punctuation {
        clause: Clause {
            terminator,
            phrase_end,
        },
        optional_space,
        question_or_exclamation: matches!(c, '?' | '!' | '‼' | '⁇'),
    })
}

/// A space for espeak-ng: a blank that is not a no-break one.
fn is_space(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\u{a0}' | '\u{2007}' | '\u{202f}')
}

/// A bracket or a quote for espeak-ng (`IsBracket`, common.c): a
/// punctuation glued to one still ends its clause.
fn is_bracket(c: char) -> bool {
    matches!(c, '\u{2014}'..='\u{201f}') || "()[]{}<>\"'`«»《》".contains(c)
}

/// The clauses espeak-ng finds in `text`, in order, as `ReadClause`: a
/// punctuation followed by a space (or a bracket, or the end), unless it is
/// the first thing of its clause, or a `.` before a word in lower case (an
/// abbreviation); a blank line. The last clause, that ends the text without
/// punctuation, is not in the list.
pub fn clauses(text: &str) -> Vec<Clause> {
    let chars: Vec<char> = text.chars().collect();
    let at = |i: usize| chars.get(i).copied();
    let mut found = Vec::new();
    let mut letters = false;
    let mut i = 0;
    while let Some(mut c) = at(i) {
        letters |= c.is_alphanumeric();
        let mut next = i + 1;
        if c == '\n' {
            let blank = chars[next..].iter().take_while(|c| is_space(**c));
            if blank.clone().any(|c| *c == '\n') {
                found.push(END);
                letters = false;
                i = next + blank.count();
                continue;
            }
        }
        // Three dots or more: an ellipsis.
        let dots = chars[i..].iter().take_while(|c| **c == '.').count();
        if dots >= 3 {
            c = '…';
            next = i + dots;
        }
        let Some(mark) = punctuation(c) else {
            i += 1;
            continue;
        };
        if mark.question_or_exclamation {
            next += chars[next..]
                .iter()
                .take_while(|c| punctuation(**c).is_some())
                .count();
        }
        let glued = at(next).is_some_and(|c| !is_space(c) && !is_bracket(c) && c != '?');
        if glued && !mark.optional_space {
            i = next;
            continue;
        }
        let after = next + chars[next..].iter().take_while(|c| is_space(**c)).count();
        let newlines = chars[next..after].iter().filter(|c| **c == '\n').count();
        let mut ends = true;
        if newlines == 0 {
            let word = at(after);
            // An English acronym, "U.S.A.'s".
            let genitive = c == '.' && word == Some('\'') && at(after + 1) == Some('s');
            let abbreviation = c == '.' && word.is_some_and(char::is_lowercase);
            ends = letters && !genitive && !abbreviation;
        }
        if ends {
            found.push(if newlines > 1 { END } else { mark.clause });
            letters = false;
        }
        i = after;
    }
    found
}

/// espeak-ng could not be run: absent from the `PATH`, or it failed.
#[derive(Debug)]
pub enum EspeakError {
    Missing,
    Failed(String),
}

/// The phonemes (IPA) of each clause of `text`, one line each, from
/// espeak-ng in `voice` (the text on its standard input, read at once).
fn espeak(voice: &str, text: &str) -> Result<Vec<String>, EspeakError> {
    let mut child = Command::new(nabvoices::ESPEAK)
        .args(["-q", "-b", "1", "--ipa", "--stdin", "-v", voice])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => EspeakError::Missing,
            _ => EspeakError::Failed(error.to_string()),
        })?;
    // espeak-ng drops the last character of its input (a new line, for it).
    let written = child
        .stdin
        .take()
        .map(|mut stdin| stdin.write_all(format!("{text}\n").as_bytes()));
    let output = child
        .wait_with_output()
        .map_err(|error| EspeakError::Failed(error.to_string()))?;
    if let Some(Err(error)) = written {
        return Err(EspeakError::Failed(error.to_string()));
    }
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr);
        return Err(EspeakError::Failed(format!(
            "{}: {}",
            output.status,
            message.trim()
        )));
    }
    let lines = String::from_utf8(output.stdout)
        .map_err(|_| EspeakError::Failed("phonemes not in UTF-8".to_owned()))?;
    Ok(lines.lines().map(str::to_owned).collect())
}

/// `phonemes` without the changes of language of espeak-ng: `(en)` before a
/// word of English, `(fr)` after (Piper: the regular expression
/// `\([^)]+\)`).
fn without_languages(phonemes: &str) -> String {
    let mut kept = String::with_capacity(phonemes.len());
    let mut rest = phonemes;
    while let Some(open) = rest.find('(') {
        match rest[open + 1..].find(')') {
            // "()": not a language; the "(" stays.
            Some(0) => {
                kept.push_str(&rest[..=open]);
                rest = &rest[open + 1..];
            }
            Some(length) => {
                kept.push_str(&rest[..open]);
                rest = &rest[open + length + 2..];
            }
            None => break,
        }
    }
    kept.push_str(rest);
    kept
}

/// The clusters of vowels of a voice (`vowel_clusters` of its settings):
/// each, a sequence of phonemes said as one (`a`, `ɪ` → `aɪ`).
pub type Clusters = HashSet<Vec<String>>;

/// `phrase` with every cluster merged, the longest first (Piper:
/// `_merge_known_vowel_clusters`).
fn merge_clusters(phrase: Phrase, clusters: &Clusters) -> Phrase {
    let Some(longest) = clusters.iter().map(Vec::len).max() else {
        return phrase;
    };
    let mut merged = Vec::with_capacity(phrase.len());
    let mut i = 0;
    while i < phrase.len() {
        let length = (2..=longest.min(phrase.len() - i))
            .rev()
            .find(|length| clusters.contains(&phrase[i..i + length]))
            .unwrap_or(1);
        merged.push(phrase[i..i + length].concat());
        i += length;
    }
    merged
}

/// The phrases of a text without raw phonemes, from espeak-ng (Piper:
/// `EspeakPhonemizer.phonemize`). The punctuation that ends a clause is
/// kept as a phoneme, followed by a space when the phrase goes on.
fn phonemize_text(
    voice: &str,
    text: &str,
    clusters: &Clusters,
) -> Result<Vec<Phrase>, EspeakError> {
    if text.is_empty() {
        return Ok(vec![Vec::new()]);
    }
    let lines = espeak(voice, text)?;
    let mut ends = clauses(text);
    if ends.len() < lines.len() {
        ends.push(END);
    }
    if ends.len() != lines.len() {
        eprintln!(
            "nabz-piper: {} clauses from espeak-ng, {} found in the text: said without punctuation",
            lines.len(),
            ends.len()
        );
        ends = vec![END; lines.len()];
    }
    let mut phrases = Vec::new();
    let mut phrase = Vec::new();
    for (line, end) in lines.iter().zip(ends) {
        let mut clause = without_languages(line);
        clause.push_str(end.terminator);
        if matches!(end.terminator, "," | ":" | ";") {
            clause.push(' ');
        }
        phrase.extend(clause.nfd().map(String::from));
        if end.phrase_end {
            phrases.push(merge_clusters(std::mem::take(&mut phrase), clusters));
        }
    }
    if !phrase.is_empty() {
        phrases.push(merge_clusters(phrase, clusters));
    }
    Ok(phrases)
}

/// `text` cut around its raw phonemes, `[[…]]` on one line (Piper: the
/// regular expression `(\[\[.*?\]\])`): (raw, part), in order.
fn raw_parts(text: &str) -> Vec<(bool, &str)> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut from = 0;
    while let Some(open) = text[from..].find("[[").map(|at| from + at) {
        let inner = &text[open + 2..];
        match inner.find("]]") {
            Some(close) if !inner[..close].contains('\n') => {
                parts.push((false, &text[start..open]));
                let end = open + 2 + close + 2;
                parts.push((true, &text[open..end]));
                start = end;
                from = end;
            }
            _ => from = open + 1,
        }
    }
    parts.push((false, &text[start..]));
    parts
}

/// The phonemes of `text` said by a voice of espeak-ng `voice`, phrase by
/// phrase (Piper: `PiperVoice.phonemize`), none longer than
/// [`MAX_PHRASE`] ([`bounded`]). Raw phonemes, `[[bɔ̃ʒuʁ]]`, are taken as
/// written, in the phrase around them. A phrase may be empty (a blank line
/// at the start): it has nothing to say.
pub fn phonemize(voice: &str, text: &str, clusters: &Clusters) -> Result<Vec<Phrase>, EspeakError> {
    let parts = raw_parts(text);
    let mut phrases: Vec<Phrase> = Vec::new();
    let mut after_raw = false;
    for (index, (raw, part)) in parts.iter().enumerate() {
        if *raw {
            let space_before = index > 0 && parts[index - 1].1.ends_with(' ');
            let space_after = parts
                .get(index + 1)
                .is_some_and(|(_, next)| next.starts_with(' '));
            if phrases.is_empty() {
                phrases.push(Vec::new());
            }
            if let Some(phrase) = phrases.last_mut() {
                if space_before {
                    phrase.push(" ".to_owned());
                }
                let inner = &part[2..part.len() - 2];
                phrase.extend(inner.trim().chars().map(String::from));
                if space_after {
                    phrase.push(" ".to_owned());
                }
            }
            after_raw = true;
            continue;
        }
        let mut own = phonemize_text(voice, part, clusters)?.into_iter();
        if after_raw && let (Some(first), Some(last)) = (own.next(), phrases.last_mut()) {
            last.extend(first);
        }
        phrases.extend(own);
        after_raw = false;
    }
    if phrases.last().is_some_and(Vec::is_empty) {
        phrases.pop();
    }
    Ok(phrases.into_iter().flat_map(bounded).collect())
}

/// The longest phrase given to the model, in phonemes: about 130
/// characters of French, 9 seconds of speech. The memory of a computation
/// grows with the length of its phrase (293 MB measured on a Pi Zero W for
/// 6.6 seconds); a phrase of [`nabvoices::MAX_TEXT`] characters without a
/// point would not fit. Longer than any of the corpus (test-piper.sh: 96 at
/// most), where Piper and nabz-piper say the same.
pub const MAX_PHRASE: usize = 120;

/// `phrase` cut in phrases of [`MAX_PHRASE`] phonemes at most: after its
/// last clause that fits (`,` `:` `;`, followed by a space), else after its
/// last space, else where it is full. Said apart, as two phrases: only a
/// long phrase sounds otherwise than from the server.
fn bounded(mut phrase: Phrase) -> Vec<Phrase> {
    let mut phrases = Vec::new();
    while phrase.len() > MAX_PHRASE {
        let fits = &phrase[..MAX_PHRASE];
        let clause = fits
            .windows(2)
            .rposition(|pair| matches!(pair[0].as_str(), "," | ":" | ";") && pair[1] == " ")
            .map(|at| at + 2);
        let space = fits
            .iter()
            .rposition(|phoneme| phoneme == " ")
            .map(|at| at + 1);
        let rest = phrase.split_off(clause.or(space).unwrap_or(MAX_PHRASE));
        phrases.push(std::mem::replace(&mut phrase, rest));
    }
    phrases.push(phrase);
    phrases
}

/// The ids of the phonemes of a voice (`phoneme_id_map` of its settings).
pub type IdMap = HashMap<String, Vec<i32>>;

/// The ids of a phrase for the model: the start, then every phoneme known
/// to the voice followed by a pad, then the end (Piper: `phonemes_to_ids`).
/// A phoneme unknown to the voice is left out. None if the voice has no
/// start, pad or end.
pub fn ids(phrase: &[String], map: &IdMap) -> Option<Vec<i32>> {
    let (start, pad, end) = (map.get("^")?, map.get("_")?, map.get("$")?);
    let mut ids = start.clone();
    ids.extend(pad);
    for phoneme in phrase {
        if let Some(own) = map.get(phoneme) {
            ids.extend(own);
            ids.extend(pad);
        }
    }
    ids.extend(end);
    Some(ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terminators(text: &str) -> Vec<(&'static str, bool)> {
        clauses(text)
            .into_iter()
            .map(|clause| (clause.terminator, clause.phrase_end))
            .collect()
    }

    #[test]
    fn clauses_as_espeak() {
        assert_eq!(terminators("Bonjour !"), [("!", true)]);
        assert_eq!(terminators("Bonjour"), []);
        assert_eq!(terminators(""), []);
        assert_eq!(
            terminators("Oui, non ; peut-être : bon. Fin"),
            [(",", false), (";", false), (":", false), (".", true)]
        );
        // A `?` or `!` takes the punctuation after it.
        assert_eq!(
            terminators("Quoi ?! Non !!! Si…"),
            [("?", true), ("!", true), ("", false)]
        );
        // Three dots: an ellipsis, even glued; two: not.
        assert_eq!(terminators("Eh bien...je"), [("", false)]);
        assert_eq!(terminators("Eh.. Bien"), [(".", true)]);
        assert_eq!(terminators("Eh.. bien"), []);
        // Glued: not an end (a number, a web address).
        assert_eq!(terminators("3,5 et www.example.org"), []);
        // A lower-case word after a dot: an abbreviation; not after a `!`.
        assert_eq!(
            terminators("etc. et toi. Ah ! ah"),
            [(".", true), ("!", true)]
        );
        // Nothing said yet: not an end.
        assert_eq!(terminators("... Bonjour. 😀 ! Oui"), [(".", true)]);
        // A no-break space is not a space (French typography: « Oui !  »).
        assert_eq!(terminators("Oui\u{a0}!\u{a0}Non."), [(".", true)]);
        // A bracket or a quote after the punctuation.
        assert_eq!(terminators("« Oui. » Puis"), [(".", true)]);
        // A blank line ends a phrase without punctuation, even after a `.`.
        assert_eq!(
            terminators("Un.\n\nDeux\n\n\nTrois\nquatre."),
            [("", true), ("", true), (".", true)]
        );
        assert_eq!(terminators("Oui !\n\nNon"), [("", true)]);
        assert_eq!(terminators("\n\nTrois"), [("", true)]);
        // One new line: a `.` before a lower-case word still ends.
        assert_eq!(terminators("Un.\ndeux"), [(".", true)]);
        // An English genitive: "U.S.A.'s".
        assert_eq!(terminators("The U.S.A.'s flag."), [(".", true)]);
        // Dashes, Spanish marks.
        // ¿ is the first thing of its clause: not an end.
        assert_eq!(
            terminators("Porte — moi. ¿Qué? ¡Hola!"),
            [(";", false), (".", true), ("?", true), ("!", true)]
        );
        assert_eq!(terminators("Oui ¿Qué"), [("", false)]);
    }

    #[test]
    fn languages_removed() {
        assert_eq!(
            without_languages("lə- (en)wˈiːkˈɛnd(fr) a"),
            "lə- wˈiːkˈɛnd a"
        );
        assert_eq!(without_languages("a () b (c"), "a () b (c");
        assert_eq!(without_languages("(()x"), "x");
        assert_eq!(without_languages(""), "");
    }

    #[test]
    fn clusters_merged() {
        let clusters: Clusters = [vec!["a".to_owned(), "ɪ".to_owned()]].into();
        let phrase = |text: &str| text.chars().map(String::from).collect::<Phrase>();
        assert_eq!(merge_clusters(phrase("maɪn"), &clusters), ["m", "aɪ", "n"]);
        assert_eq!(merge_clusters(phrase("a"), &clusters), ["a"]);
        assert_eq!(merge_clusters(phrase("ɪa"), &Clusters::new()), ["ɪ", "a"]);
    }

    #[test]
    fn raw_phonemes_found() {
        assert_eq!(
            raw_parts("a [[bɔ̃]] b"),
            [(false, "a "), (true, "[[bɔ̃]]"), (false, " b")]
        );
        assert_eq!(
            raw_parts("[[x]]"),
            [(false, ""), (true, "[[x]]"), (false, "")]
        );
        // Not on two lines, not unclosed.
        assert_eq!(raw_parts("[[a\n]] [[b"), [(false, "[[a\n]] [[b")]);
        assert_eq!(
            raw_parts("[[[x]]"),
            [(false, ""), (true, "[[[x]]"), (false, "")]
        );
    }

    /// A text of [`nabvoices::MAX_TEXT`] characters without a point: no
    /// phrase longer than [`MAX_PHRASE`], cut after a clause, else after a
    /// space, nothing lost; a short one as it is.
    #[test]
    fn long_phrases_cut() {
        let phrase = |text: &str| text.chars().map(String::from).collect::<Phrase>();
        let commas = "bonjour mamie, je pense à toi ".repeat(10);
        let words = "bonjour mamie je pense à toi ".repeat(10);
        let glued = "a".repeat(nabvoices::MAX_TEXT);
        for text in [&commas, &words, &glued] {
            let text = &text[..text
                .char_indices()
                .nth(nabvoices::MAX_TEXT)
                .map_or(text.len(), |(at, _)| at)];
            let cut = bounded(phrase(text));
            assert!(cut.len() > 1, "{text}");
            assert!(
                cut.iter()
                    .all(|part| !part.is_empty() && part.len() <= MAX_PHRASE)
            );
            assert_eq!(cut.concat(), phrase(text), "nothing lost");
        }
        let cut = bounded(phrase(&commas));
        assert!(
            cut[..cut.len() - 1]
                .iter()
                .all(|part| part.ends_with(&[",".to_owned(), " ".to_owned()]))
        );
        let cut = bounded(phrase(&words));
        assert!(
            cut[..cut.len() - 1]
                .iter()
                .all(|part| part.last().is_some_and(|last| last == " "))
        );
        assert_eq!(
            bounded(phrase("Bonjour, mamie")),
            [phrase("Bonjour, mamie")]
        );
        assert_eq!(bounded(Vec::new()), [Phrase::new()]);
    }

    #[test]
    fn ids_of_a_phrase() {
        let map: IdMap = [("^", 1), ("_", 0), ("$", 2), ("a", 14), ("aɪ", 161)]
            .map(|(phoneme, id)| (phoneme.to_owned(), vec![id]))
            .into();
        let phrase = ["a", "?", "aɪ"].map(String::from);
        assert_eq!(ids(&phrase, &map), Some(vec![1, 0, 14, 0, 161, 0, 2]));
        assert_eq!(ids(&[], &map), Some(vec![1, 0, 2]));
        assert_eq!(ids(&phrase, &IdMap::new()), None);
    }
}
