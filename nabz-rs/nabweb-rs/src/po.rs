//! Reader of gettext catalogs (`.po`), keeping what `msgfmt` compiles:
//! translated messages, without the fuzzy, obsolete (`#~`) and untranslated
//! ones. A message with a context (`msgctxt`) is keyed as gettext does:
//! `context\u{4}msgid` (see `context_key`). Used by `build.rs` (catalogs
//! embedded at compile time), by its tests and by those of nabz (the rows
//! named in its alerts, `main.rs`).

/// Key of a message with a context, as in compiled catalogs.
pub fn context_key(context: &str, msgid: &str) -> String {
    format!("{context}\u{4}{msgid}")
}

/// Translated messages of a catalog, in file order.
#[derive(Debug, Default, PartialEq)]
pub struct Catalog {
    pub messages: Vec<(String, String)>,
    pub plurals: Vec<Plural>,
}

/// A message with plural forms (`msgid_plural`, `msgstr[n]`).
#[derive(Debug, PartialEq)]
pub struct Plural {
    pub singular: String,
    pub plural: String,
    pub forms: Vec<String>,
}

#[derive(Default)]
struct Entry {
    fuzzy: bool,
    context: Option<String>,
    id: Option<String>,
    id_plural: Option<String>,
    strings: Vec<(usize, String)>,
}

#[derive(Clone, Copy)]
enum Field {
    Context,
    Id,
    IdPlural,
    String(usize),
}

impl Entry {
    fn field(&mut self, field: Field) -> Option<&mut String> {
        match field {
            Field::Context => self.context.as_mut(),
            Field::Id => self.id.as_mut(),
            Field::IdPlural => self.id_plural.as_mut(),
            Field::String(index) => self
                .strings
                .iter_mut()
                .find(|(i, _)| *i == index)
                .map(|(_, text)| text),
        }
    }

    /// Adds the entry to the catalog if msgfmt would compile it.
    fn finish(self, catalog: &mut Catalog) {
        let Some(id) = self.id else { return };
        // The header (empty msgid) is not a message.
        if id.is_empty() || self.fuzzy {
            return;
        }
        let id = match &self.context {
            Some(context) => context_key(context, &id),
            None => id,
        };
        let mut strings = self.strings;
        strings.sort_by_key(|(index, _)| *index);
        let forms: Vec<String> = strings.into_iter().map(|(_, text)| text).collect();
        if forms.is_empty() || forms.iter().any(String::is_empty) {
            return;
        }
        match self.id_plural {
            Some(plural) => catalog.plurals.push(Plural {
                singular: id,
                plural,
                forms,
            }),
            None => {
                if let Some(text) = forms.into_iter().next() {
                    catalog.messages.push((id, text));
                }
            }
        }
    }
}

/// Parses a catalog; errors name the line (1-based).
pub fn parse(text: &str) -> Result<Catalog, String> {
    let mut catalog = Catalog::default();
    let mut entry = Entry::default();
    let mut current: Option<Field> = None;
    for (number, line) in text.lines().enumerate() {
        let line = line.trim();
        let error = |message: &str| format!("line {}: {message}", number + 1);
        if line.is_empty() {
            std::mem::take(&mut entry).finish(&mut catalog);
            current = None;
        } else if line.starts_with("#~") {
            // Obsolete message: never compiled.
        } else if let Some(flags) = line.strip_prefix("#,") {
            if entry.id.is_some() {
                std::mem::take(&mut entry).finish(&mut catalog);
            }
            entry.fuzzy |= flags.split(',').any(|flag| flag.trim() == "fuzzy");
            current = None;
        } else if line.starts_with('#') {
            // Comment.
        } else if line.starts_with('"') {
            let field = current.ok_or_else(|| error("text outside of a field"))?;
            let text = unquote(line).map_err(|message| error(&message))?;
            entry
                .field(field)
                .ok_or_else(|| error("text outside of a field"))?
                .push_str(&text);
        } else {
            let (keyword, rest) = line
                .split_once(char::is_whitespace)
                .ok_or_else(|| error("unknown line"))?;
            let text = unquote(rest.trim()).map_err(|message| error(&message))?;
            let field = match keyword {
                "msgctxt" | "msgid" => {
                    if entry.id.is_some() {
                        std::mem::take(&mut entry).finish(&mut catalog);
                    }
                    if keyword == "msgctxt" {
                        entry.context = Some(text);
                        Field::Context
                    } else {
                        entry.id = Some(text);
                        Field::Id
                    }
                }
                "msgid_plural" => {
                    entry.id_plural = Some(text);
                    Field::IdPlural
                }
                "msgstr" => {
                    entry.strings.push((0, text));
                    Field::String(0)
                }
                _ => {
                    let index = keyword
                        .strip_prefix("msgstr[")
                        .and_then(|index| index.strip_suffix(']'))
                        .and_then(|index| index.parse::<usize>().ok())
                        .ok_or_else(|| error("unknown keyword"))?;
                    entry.strings.push((index, text));
                    Field::String(index)
                }
            };
            current = Some(field);
        }
    }
    entry.finish(&mut catalog);
    Ok(catalog)
}

/// Text of a quoted string, escapes resolved.
fn unquote(quoted: &str) -> Result<String, String> {
    let inner = quoted
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .ok_or("expected a quoted string")?;
    let mut text = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            text.push(c);
            continue;
        }
        text.push(match chars.next() {
            Some('n') => '\n',
            Some('t') => '\t',
            Some('r') => '\r',
            Some('"') => '"',
            Some('\\') => '\\',
            _ => return Err("unknown escape".to_owned()),
        });
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
# Header comment
#, fuzzy
msgid ""
msgstr ""
"Plural-Forms: nplurals=2; plural=(n > 1);\n"

#: templates/a.html:1
msgid "Home"
msgstr "Accueil"

msgid ""
"Long "
"message with \"quotes\""
msgstr "Long "
"message avec \"guillemets\"\n"

#, fuzzy
msgid "Guess"
msgstr "Devinette"

msgid "Untranslated"
msgstr ""

#, python-format
msgid "%(age)s year"
msgid_plural "%(age)s years"
msgstr[0] "%(age)s an"
msgstr[1] "%(age)s ans"

msgctxt "menu"
msgid "File"
msgstr "Fichier"

#~ msgid "Old"
#~ msgstr "Vieux"
msgid "Last"
msgstr "Dernier""#;

    #[test]
    fn keeps_what_msgfmt_compiles() -> Result<(), String> {
        let catalog = parse(SAMPLE)?;
        let messages = [
            ("Home", "Accueil"),
            (
                "Long message with \"quotes\"",
                "Long message avec \"guillemets\"\n",
            ),
            ("menu\u{4}File", "Fichier"),
            ("Last", "Dernier"),
        ];
        assert_eq!(
            catalog.messages,
            messages
                .iter()
                .map(|(id, text)| (id.to_string(), text.to_string()))
                .collect::<Vec<_>>()
        );
        assert_eq!(
            catalog.plurals,
            vec![Plural {
                singular: "%(age)s year".into(),
                plural: "%(age)s years".into(),
                forms: vec!["%(age)s an".into(), "%(age)s ans".into()],
            }]
        );
        Ok(())
    }

    #[test]
    fn reports_malformed_lines() {
        assert_eq!(
            parse("msgid \"a\"\nmsgstr \"b\\q\""),
            Err("line 2: unknown escape".into())
        );
        assert_eq!(
            parse("\"orphan\""),
            Err("line 1: text outside of a field".into())
        );
        assert_eq!(
            parse("msgid a"),
            Err("line 1: expected a quoted string".into())
        );
    }

    #[test]
    fn reads_every_catalog_of_the_repository() -> Result<(), String> {
        // Also run by nabz, which reads these catalogs in its tests (main.rs).
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let crate_dir = match env!("CARGO_PKG_NAME") {
            "nabweb-rs" => manifest.to_path_buf(),
            _ => manifest.join("nabweb-rs"),
        };
        let mut count = 0;
        for catalog in crate::catalogs::FRENCH_CATALOGS {
            let path = crate_dir.join(catalog);
            let text = std::fs::read_to_string(&path).map_err(|e| format!("{path:?}: {e}"))?;
            count += parse(&text)?.messages.len();
        }
        assert!(count > 300, "{count} messages");
        Ok(())
    }
}
