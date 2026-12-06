//! Translations: English source texts, French from the catalogs embedded at
//! compile time (`build.rs`). The language is the rabbit's
//! (`nabd_config.locale`), as with Django (pynab: nabweb/middleware/locale.py).

use askama::filters::HtmlSafeOutput;

include!(concat!(env!("OUT_DIR"), "/catalog.rs"));

/// Languages offered on the home page (pynab: `LANGUAGES`, nabweb/settings.py):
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

    /// Translation of a message, or the message itself.
    pub fn gettext(self, msgid: &str) -> &str {
        match self {
            Lang::English => msgid,
            Lang::French => french(msgid).unwrap_or(msgid),
        }
    }

    /// Translation of a message in a context (`{% trans "x" context "c" %}`).
    pub fn pgettext<'a>(self, context: &str, msgid: &'a str) -> &'a str {
        match self {
            Lang::English => msgid,
            // The key of po::context_key.
            Lang::French => french(&format!("{context}\u{4}{msgid}")).unwrap_or(msgid),
        }
    }

    /// For the templates: `{{ lang.pt("button", "Connect") }}`.
    pub fn pt<'a>(self, context: &str, msgid: &'a str) -> HtmlSafeOutput<&'a str> {
        HtmlSafeOutput(self.pgettext(context, msgid))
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

    /// For the templates: `{{ lang.t("Home") }}`, Django's
    /// `{% trans "Home" %}`. Messages are written by us and may hold HTML
    /// (links): not escaped, as with Django.
    pub fn t(self, msgid: &str) -> HtmlSafeOutput<&str> {
        HtmlSafeOutput(self.gettext(msgid))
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
        Html(interpolate(self.gettext(msgid), &escaped))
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

/// Django's `escapejs`: a text safe inside a JavaScript string.
pub fn escapejs(text: &str) -> Html {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' | '\'' | '"' | '>' | '<' | '&' | '=' | '-' | ';' | '`' | '\u{2028}'
            | '\u{2029}' => escaped.push_str(&format!("\\u{:04X}", u32::from(c))),
            c if u32::from(c) < 32 => escaped.push_str(&format!("\\u{:04X}", u32::from(c))),
            c => escaped.push(c),
        }
    }
    Html(escaped)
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

    #[test]
    fn translates_into_french() {
        assert_eq!(Lang::French.gettext("Home"), "Accueil");
        assert_eq!(Lang::French.gettext("French"), "Français");
        assert_eq!(Lang::English.gettext("Home"), "Home");
    }

    #[test]
    fn falls_back_to_english() {
        assert_eq!(Lang::French.gettext("No such message"), "No such message");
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
        assert_eq!(
            escapejs("l'an - <b>").0,
            "l\\u0027an \\u002D \\u003Cb\\u003E"
        );
    }

    #[test]
    fn contexts() {
        assert_eq!(Lang::French.pgettext("button", "Connect"), "Connexion");
        assert_eq!(
            Lang::French.pgettext("Surprise frequency", "Never"),
            "Jamais"
        );
        assert_eq!(Lang::French.pgettext("other", "Never"), "Never");
        assert_eq!(Lang::English.pgettext("button", "Connect"), "Connect");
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
            Lang::French.gettext("Unknown server error"),
            "Erreur inconnue du serveur"
        );
        assert_eq!(Lang::French.gettext("Check now"), "Vérifier maintenant");
    }

    #[test]
    fn message_ids_beyond_ascii() {
        // The modal of base.html during an upgrade: "…", not "...".
        assert_eq!(
            Lang::French.gettext("Please wait while upgrading nabz…"),
            "Mise à jour de nabz en cours, patientez…"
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
    fn templates_get_unescaped_html() {
        let html = Lang::English.t("<a href='/'>x</a>").to_string();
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
