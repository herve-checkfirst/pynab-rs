//! Translations: English source texts, French from the catalogs embedded at
//! compile time (`build.rs`). The language is the rabbit's
//! (`nabd_config.locale`), as with Django (pynab: nabweb/middleware/locale.py).

use askama::filters::HtmlSafeOutput;

include!(concat!(env!("OUT_DIR"), "/catalog.rs"));

/// Languages offered on the Rabbit page (pynab: `LANGUAGES`, nabweb/settings.py):
/// locale and English name, translated on display.
pub const LANGUAGES: [(&str, &str); 8] = [
    ("fr_FR", "French"),
    ("de_DE", "German"),
    ("en_US", "U.S. English"),
    ("en_GB", "British English"),
    ("it_IT", "Italian"),
    ("es_ES", "Spanish"),
    ("ja_JP", "Japanese"),
    ("pt_BR", "Brazilian Portuguese"),
];

/// Locale of the rabbit when none is saved (pynab: nabd/i18n.py).
pub const DEFAULT_LOCALE: &str = "fr_FR";

/// Language of the pages: only French has catalogs, every other language
/// shows the English source texts (as Django does for the messages of the
/// applications).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    English,
    French,
}

impl Lang {
    /// Language of a locale of the rabbit (`fr_FR`…).
    pub fn of_locale(locale: &str) -> Lang {
        if to_language(locale) == "fr-fr" {
            Lang::French
        } else {
            Lang::English
        }
    }

    /// Language code of the pages (`<html lang>`).
    pub fn code(self) -> &'static str {
        match self {
            Lang::English => "en",
            Lang::French => "fr",
        }
    }

    /// Translation of a message, or the message itself: text, escaped by
    /// askama in a template (`{{ lang.t("Home") }}`, Django's
    /// `{% trans "Home" %}`), also in an attribute.
    pub fn t(self, msgid: &str) -> &str {
        match self {
            Lang::English => msgid,
            Lang::French => french(msgid).unwrap_or(msgid),
        }
    }

    /// Translation of a message in a context (`{% trans "x" context "c" %}`),
    /// escaped as [`Lang::t`].
    pub fn pt<'a>(self, context: &str, msgid: &'a str) -> &'a str {
        match self {
            Lang::English => msgid,
            // The key of po::context_key.
            Lang::French => french(&format!("{context}\u{4}{msgid}")).unwrap_or(msgid),
        }
    }

    /// Translation of a message with a plural form, for `n` items.
    pub fn ngettext<'a>(self, singular: &'a str, plural: &'a str, n: u64) -> &'a str {
        match self {
            Lang::English => {
                if n == 1 {
                    singular
                } else {
                    plural
                }
            }
            Lang::French => {
                let translation = FRENCH_PLURALS
                    .binary_search_by(|(id, ..)| (*id).cmp(singular))
                    .ok()
                    .and_then(|index| FRENCH_PLURALS.get(index));
                // French: the singular for 0 and 1 (Plural-Forms: n > 1).
                match translation {
                    Some((_, _, one, many)) => {
                        if n > 1 {
                            many
                        } else {
                            one
                        }
                    }
                    None if n > 1 => plural,
                    None => singular,
                }
            }
        }
    }

    /// A count with its thousands grouped: « 22 000 » (a no-break space),
    /// “22,000”.
    pub fn number(self, n: u64) -> String {
        let separator = match self {
            Lang::English => ",",
            Lang::French => "\u{a0}",
        };
        let digits = n.to_string();
        let first = digits.len() % 3;
        let mut groups = Vec::new();
        if first > 0 {
            groups.push(&digits[..first]);
        }
        groups.extend(
            digits.as_bytes()[first..]
                .chunks(3)
                .filter_map(|group| std::str::from_utf8(group).ok()),
        );
        groups.join(separator)
    }

    /// [`Lang::t`] of a message whose msgid or translation holds HTML (a
    /// link, an emphasis): not escaped, as Django's `{% trans %}`. Only for
    /// those messages, and never in a tag nor a `{% let %}` (an attribute):
    /// the test `html_messages_go_through_t_html` checks both.
    pub fn t_html(self, msgid: &str) -> HtmlSafeOutput<&str> {
        HtmlSafeOutput(self.t(msgid))
    }
}

/// HTML built by us (translated message with escaped values): not
/// escaped again by the templates.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Html(pub String);

impl std::fmt::Display for Html {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl askama::filters::HtmlSafe for Html {}

impl Lang {
    /// Django's `{% blocktrans with name=value %}…{{ name }}…{% endblocktrans %}`:
    /// the translated message, `%(name)s` replaced by the values, escaped.
    pub fn blocktrans<'a>(self, msgid: &str, values: impl AsRef<[(&'a str, &'a str)]>) -> Html {
        let escaped: Vec<(&str, String)> = values
            .as_ref()
            .iter()
            .map(|(name, value)| (*name, escape_html(value)))
            .collect();
        let escaped: Vec<(&str, &str)> = escaped
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        Html(interpolate(self.t(msgid), &escaped))
    }
}

/// Python's `text % {"name": value}`: `%(name)s` replaced, `%%` is `%`.
/// Unknown names are left as they are.
pub fn interpolate(text: &str, values: &[(&str, &str)]) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        result.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(tail) = after.strip_prefix('%') {
            result.push('%');
            rest = tail;
            continue;
        }
        let named = after
            .strip_prefix('(')
            .and_then(|inner| inner.split_once(")s"))
            .and_then(|(name, tail)| {
                values
                    .iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| (*value, tail))
            });
        match named {
            Some((value, tail)) => {
                result.push_str(value);
                rest = tail;
            }
            None => {
                result.push('%');
                rest = after;
            }
        }
    }
    result.push_str(rest);
    result
}

/// Django's HTML escaping.
pub fn escape_html(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#x27;"),
            _ => escaped.push(c),
        }
    }
    escaped
}

/// Whether the catalogs translate `msgid` (tests of the msgids built in
/// the code).
#[cfg(test)]
pub fn has_french(msgid: &str) -> bool {
    french(msgid).is_some()
}

/// French translation of a catalog key.
fn french(key: &str) -> Option<&'static str> {
    FRENCH
        .binary_search_by(|(id, _)| (*id).cmp(key))
        .ok()
        .and_then(|index| FRENCH.get(index))
        .map(|(_, text)| *text)
}

/// Django's `to_language`: `fr_FR` becomes `fr-fr` (the Content-Language).
pub fn to_language(locale: &str) -> String {
    match locale.split_once('_') {
        Some((language, country)) => {
            format!("{}-{}", language.to_lowercase(), country.to_lowercase())
        }
        None => locale.to_lowercase(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The templates (`.html`) under `folder`.
    fn collect_templates(
        folder: &std::path::Path,
        found: &mut Vec<std::path::PathBuf>,
    ) -> std::io::Result<()> {
        for entry in std::fs::read_dir(folder)? {
            let path = entry?.path();
            if path.is_dir() {
                collect_templates(&path, found)?;
            } else if path
                .extension()
                .is_some_and(|extension| extension == "html")
            {
                found.push(path);
            }
        }
        Ok(())
    }

    /// Each template and its text.
    fn templates() -> std::io::Result<Vec<(String, String)>> {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("templates");
        let mut found = Vec::new();
        collect_templates(&folder, &mut found)?;
        assert!(found.len() > 20, "{} templates", found.len());
        found
            .into_iter()
            .map(|path| {
                let text = std::fs::read_to_string(&path)?;
                let name = path.strip_prefix(&folder).unwrap_or(&path);
                Ok((name.display().to_string(), text))
            })
            .collect()
    }

    /// The tags the messages use.
    const TAGS: [&str; 15] = [
        "a", "b", "br", "code", "div", "em", "i", "kbd", "li", "p", "q", "small", "span", "strong",
        "ul",
    ];

    /// Whether a text holds HTML: a tag of [`TAGS`], or an entity
    /// (`&nbsp;`). Not a placeholder such as `<host name>`, text.
    fn holds_html(text: &str) -> bool {
        let tag = |after: &str| {
            let after = after.strip_prefix('/').unwrap_or(after);
            TAGS.iter().any(|tag| {
                after
                    .strip_prefix(tag)
                    .is_some_and(|rest| rest.starts_with(['>', ' ', '/']))
            })
        };
        text.match_indices('<').any(|(at, _)| tag(&text[at + 1..]))
            || text.match_indices('&').any(|(at, _)| {
                let name: String = text[at + 1..]
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '#')
                    .collect();
                !name.is_empty() && text[at + 1 + name.len()..].starts_with(';')
            })
    }

    /// The line of the byte `at`, from 1.
    fn line_of(text: &str, at: usize) -> usize {
        text[..at].matches('\n').count() + 1
    }

    /// The string literal at the start of `text` (`"…"`, with `\"` and
    /// `\\`), and what follows it.
    fn literal(text: &str) -> Option<(String, &str)> {
        let mut chars = text.strip_prefix('"')?.char_indices();
        let mut value = String::new();
        while let Some((at, c)) = chars.next() {
            match c {
                '"' => return Some((value, &text[at + 2..])),
                '\\' => value.push(chars.next()?.1),
                _ => value.push(c),
            }
        }
        None
    }

    /// The messages whose msgid or translation holds HTML go through
    /// `t_html()`, else they would show escaped (`&lt;b&gt;`); and only
    /// those: `t()` and `pt()` escape the others. (No message with a
    /// context holds HTML: no `pt_html()`.)
    #[test]
    fn html_messages_go_through_t_html() -> std::io::Result<()> {
        let html_keys: Vec<&str> = FRENCH
            .iter()
            .filter(|(id, text)| holds_html(id) || holds_html(text))
            .map(|(id, _)| *id)
            .collect();
        assert!(
            !html_keys.is_empty(),
            "no message with HTML in the catalogs"
        );
        let mut wrong = Vec::new();
        for (name, text) in templates()? {
            for call in ["t(", "pt(", "t_html("] {
                for (at, _) in text.match_indices(&format!("lang.{call}")) {
                    let mut rest = &text[at + "lang.".len() + call.len()..];
                    let mut key = String::new();
                    if call == "pt(" {
                        let Some((context, after)) = literal(rest) else {
                            continue;
                        };
                        key = format!("{context}\u{4}");
                        rest = after.trim_start_matches([',', ' ']);
                    }
                    // A variable, not a literal: not checked.
                    let Some((msgid, _)) = literal(rest) else {
                        continue;
                    };
                    key.push_str(&msgid);
                    let html = holds_html(&msgid) || html_keys.contains(&key.as_str());
                    if html != call.contains("_html") {
                        wrong.push(format!("{name}:{} {call}{msgid:?}", line_of(&text, at)));
                    }
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "messages with HTML through t_html() only, the others through t() or pt(): {wrong:?}"
        );
        Ok(())
    }

    /// What gives HTML not escaped (`t_html()`, `blocktrans()`)
    /// never goes in a tag (an attribute: a quote of a translation would
    /// end it) nor in a `{% let %}` (its value may go in an attribute).
    #[test]
    fn html_never_in_a_tag_nor_a_let() -> std::io::Result<()> {
        let mut wrong = Vec::new();
        for (name, text) in templates()? {
            // The comments `{# #}` hidden, and the `<` and `>` of the
            // template code (`{% if a <= b %}`); the length kept, for the
            // lines.
            let mut html = text.clone().into_bytes();
            let mut lets = Vec::new();
            let mut rest = 0;
            while let Some(start) = text[rest..].find('{').map(|at| rest + at) {
                let end = match text.get(start..start + 2) {
                    Some("{{") => text[start..].find("}}"),
                    Some("{%") => text[start..].find("%}"),
                    Some("{#") => text[start..].find("#}"),
                    _ => None,
                };
                let Some(end) = end.map(|length| start + length + 2) else {
                    rest = start + 1;
                    continue;
                };
                let code = &text[start..end];
                if code.starts_with("{#") {
                    html[start..end].fill(b' ');
                } else {
                    if code
                        .trim_start_matches(['{', '%', '-', ' '])
                        .starts_with("let ")
                    {
                        lets.push(start..end);
                    }
                    for byte in &mut html[start..end] {
                        if matches!(byte, b'<' | b'>') {
                            *byte = b' ';
                        }
                    }
                }
                rest = end;
            }
            let shown = String::from_utf8_lossy(&html);
            for call in ["t_html(", "blocktrans("] {
                for (at, _) in shown.match_indices(call) {
                    let before = &html[..at];
                    // In a tag: its `<` comes after the last `>`.
                    let last = |wanted: u8| before.iter().rposition(|byte| *byte == wanted);
                    let in_let = lets.iter().any(|range| range.contains(&at));
                    if in_let || last(b'<') > last(b'>') {
                        wrong.push(format!("{name}:{} {call}", line_of(&text, at)));
                    }
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "HTML not escaped in a tag or a {{% let %}}: {wrong:?}"
        );
        Ok(())
    }

    /// The pages with messages that hold HTML show it as HTML, never
    /// escaped (`&lt;b&gt;`), in French and in English.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn pages_show_the_html_of_their_messages() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_text};
        let test = TestApp::with_database(|_| {}).await?;
        for locale in ["fr_FR", "en_US"] {
            crate::db::set_locale(&*test.app.db.client().await?, locale).await?;
            for uri in [
                "/help/",
                "/connections/",
                "/rfid/",
                "/nab8balld/settings",
                "/nabairqualityd/settings",
                "/nabbookd/settings",
                "/nabiftttd/settings",
                "/nabmastodond/settings",
                "/nabtelegramd/settings",
                "/nabweatherd/settings",
            ] {
                let page = body_text(test.get(uri).await?).await?;
                for escaped in ["&lt;a ", "&lt;b&gt;", "&lt;q&gt;", "&lt;strong", "&lt;code"] {
                    assert!(!page.contains(escaped), "{locale} {uri}: {escaped}");
                }
            }
            let help = body_text(test.get("/help/").await?).await?;
            assert!(help.contains("<a href='/system-info/'>"), "{locale}");
        }
        Ok(())
    }

    #[test]
    fn translates_into_french() {
        assert_eq!(Lang::French.t("Home"), "Accueil");
        assert_eq!(Lang::French.t("French"), "Français");
        assert_eq!(Lang::English.t("Home"), "Home");
    }

    #[test]
    fn falls_back_to_english() {
        assert_eq!(Lang::French.t("No such message"), "No such message");
    }

    #[test]
    fn interpolation() {
        let values = [("name", "Léa"), ("max", "60")];
        assert_eq!(
            interpolate("Hi %(name)s (%(max)s max, 100%%)", &values),
            "Hi Léa (60 max, 100%)"
        );
        assert_eq!(interpolate("%(other)s %", &values), "%(other)s %");
        let html = Lang::French.blocktrans("from %(sender)s", [("sender", "<Tom & Léa>")]);
        assert_eq!(html.0, "de &lt;Tom &amp; Léa&gt;");
    }

    #[test]
    fn contexts() {
        assert_eq!(Lang::French.pt("button", "Connect"), "Connexion");
        assert_eq!(Lang::French.pt("Surprise frequency", "Never"), "Jamais");
        assert_eq!(Lang::French.pt("other", "Never"), "Never");
        assert_eq!(Lang::English.pt("button", "Connect"), "Connect");
    }

    #[test]
    fn plurals() {
        let year = |lang: Lang, n| lang.ngettext("%(age)s year", "%(age)s years", n);
        assert_eq!(year(Lang::French, 0), "%(age)s an");
        assert_eq!(year(Lang::French, 1), "%(age)s an");
        assert_eq!(year(Lang::French, 2), "%(age)s ans");
        assert_eq!(year(Lang::English, 0), "%(age)s years");
        assert_eq!(year(Lang::English, 1), "%(age)s year");
        assert_eq!(Lang::French.ngettext("dog", "dogs", 3), "dogs");
    }

    #[test]
    fn first_catalog_wins() {
        // Translated by nabweatherd and nabweb: Django keeps the one of the
        // first in INSTALLED_APPS.
        assert_eq!(
            Lang::French.t("Unknown server error"),
            "Erreur inconnue du serveur"
        );
        assert_eq!(Lang::French.t("Check now"), "Vérifier maintenant");
        for (n, english, french) in [
            (0, "0", "0"),
            (999, "999", "999"),
            (1000, "1,000", "1\u{a0}000"),
            (22_000, "22,000", "22\u{a0}000"),
            (1_234_567, "1,234,567", "1\u{a0}234\u{a0}567"),
        ] {
            assert_eq!(Lang::English.number(n), english);
            assert_eq!(Lang::French.number(n), french);
        }
    }

    #[test]
    fn message_ids_beyond_ascii() {
        // The System page while it checks the versions: "…", not "...".
        assert_eq!(
            Lang::French.t("Checking the published versions…"),
            "Vérification des versions publiées…"
        );
    }

    #[test]
    fn catalog_is_sorted() {
        assert!(
            FRENCH.windows(2).all(|pair| pair[0].0 < pair[1].0),
            "sorted, without duplicates"
        );
        assert!(
            FRENCH
                .iter()
                .all(|(id, text)| !id.is_empty() && !text.is_empty())
        );
    }

    #[test]
    fn html_messages_not_escaped() {
        let html = Lang::English.t_html("<a href='/'>x</a>").to_string();
        assert_eq!(html, "<a href='/'>x</a>");
    }

    #[test]
    fn locales() {
        assert_eq!(Lang::of_locale("fr_FR"), Lang::French);
        assert_eq!(Lang::of_locale("FR_fr"), Lang::French);
        assert_eq!(Lang::of_locale("en_GB"), Lang::English);
        assert_eq!(Lang::of_locale("fr"), Lang::English);
        assert_eq!(to_language("pt_BR"), "pt-br");
        assert_eq!(to_language("en"), "en");
    }
}
