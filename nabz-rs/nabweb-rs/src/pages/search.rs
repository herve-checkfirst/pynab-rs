//! What the searches in a catalogue copied on the rabbit share: the Audio
//! books page (pages/librivox.rs, 1.13) and the page Find a radio
//! (pages/radio_directory.rs, 1.16). Words typed, folded as nabz folds the
//! catalogue (`nabweb_settings::text::search_words`), each the start of a
//! word of a column; results by pages, addresses that work with Back and
//! without a script.

use tokio_postgres::types::ToSql;
use tokio_postgres::{Client, Row};

use crate::app::AppError;

/// Results shown at a time.
pub const PER_PAGE: usize = 20;
/// Furthest page of results (20 × 250: past them, more words help).
pub const MAX_PAGE: usize = 250;
/// Words of a search used (the others are ignored), and the longest text
/// read.
pub const MAX_WORDS: usize = 8;
pub const MAX_QUERY: usize = 200;

/// The values of a query, in the order of its `$n`.
pub type Values = Vec<Box<dyn ToSql + Sync + Send>>;

/// The page asked in an address (`page`, counted from 0): one that is not
/// a number (`-1`, empty, too large for one) is the first; MAX_PAGE at
/// most.
pub fn page_number(typed: &str) -> usize {
    typed
        .trim()
        .parse::<usize>()
        .map_or(0, |page| page.min(MAX_PAGE))
}

/// The address of the results at `page`: `path`, then the fields that are
/// not empty, then the page past the first.
pub fn results_address(path: &str, fields: &[(&str, &str)], page: usize) -> String {
    let mut query = form_urlencoded::Serializer::new(String::new());
    for (name, value) in fields {
        if !value.is_empty() {
            query.append_pair(name, value);
        }
    }
    if page > 0 {
        query.append_pair("page", &page.to_string());
    }
    format!("{path}?{}", query.finish())
}

/// The conditions of the words `typed` (MAX_WORDS of its first MAX_QUERY
/// characters), their values added to `values`: each begins a word of
/// `column`. With the start of an ORDER BY: those with the most words in
/// `title_column` first (empty without words). Letters and digits only
/// reach LIKE: nothing it would read.
pub fn word_conditions(
    typed: &str,
    column: &str,
    title_column: &str,
    values: &mut Values,
) -> (Vec<String>, String) {
    let typed: String = typed.chars().take(MAX_QUERY).collect();
    let mut conditions = Vec::new();
    let mut relevance = Vec::new();
    for word in nabweb_settings::text::search_words(&typed)
        .iter()
        .take(MAX_WORDS)
    {
        values.push(Box::new(format!("% {word}%")));
        let n = values.len();
        conditions.push(format!("(' ' || {column}) LIKE ${n}"));
        relevance.push(format!("((' ' || {title_column}) LIKE ${n})::int"));
    }
    let order = if relevance.is_empty() {
        String::new()
    } else {
        format!("{} DESC, ", relevance.join(" + "))
    };
    (conditions, order)
}

/// The end of the query of a page: one row more than shown, to know there
/// is a next page.
pub fn limit_offset(page: usize) -> String {
    format!(
        "LIMIT {} OFFSET {}",
        PER_PAGE + 1,
        page.min(MAX_PAGE) * PER_PAGE
    )
}

/// The rows of a search.
pub async fn rows(db: &Client, sql: &str, values: &Values) -> Result<Vec<Row>, AppError> {
    let values: Vec<&(dyn ToSql + Sync)> = values
        .iter()
        .map(|value| &**value as &(dyn ToSql + Sync))
        .collect();
    Ok(db.query(sql, &values).await?)
}

/// The results of `page` (asked with [`limit_offset`]) cut to PER_PAGE,
/// and the addresses of the next page and of the previous one (`at`).
pub fn pages<T>(
    found: &mut Vec<T>,
    page: usize,
    at: impl Fn(usize) -> String,
) -> (Option<String>, Option<String>) {
    let page = page.min(MAX_PAGE);
    let mut next = None;
    if found.len() > PER_PAGE {
        found.truncate(PER_PAGE);
        if page < MAX_PAGE {
            next = Some(at(page + 1));
        }
    }
    let previous = page.checked_sub(1).map(&at);
    (next, previous)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_numbers() {
        for (typed, page) in [
            ("", 0),
            ("-1", 0),
            ("abc", 0),
            ("18446744073709551616", 0),
            (" 3 ", 3),
            ("999999999", MAX_PAGE),
        ] {
            assert_eq!(page_number(typed), page, "{typed}");
        }
        assert!(limit_offset(usize::MAX).ends_with(&format!("OFFSET {}", MAX_PAGE * PER_PAGE)));
    }

    #[test]
    fn pages_and_addresses() {
        let at = |page| results_address("/x/", &[("q", "Été"), ("country", "")], page);
        assert_eq!(at(0), "/x/?q=%C3%89t%C3%A9");
        assert_eq!(at(2), "/x/?q=%C3%89t%C3%A9&page=2");
        let mut found: Vec<usize> = (0..=PER_PAGE).collect();
        assert_eq!(pages(&mut found, 0, at), (Some(at(1)), None));
        assert_eq!(found.len(), PER_PAGE);
        let mut last: Vec<usize> = (0..3).collect();
        assert_eq!(pages(&mut last, 4, at), (None, Some(at(3))));
        let mut furthest: Vec<usize> = (0..=PER_PAGE).collect();
        assert_eq!(
            pages(&mut furthest, MAX_PAGE, at),
            (None, Some(at(MAX_PAGE - 1)))
        );
    }

    #[test]
    fn words() {
        let mut values = Values::new();
        values.push(Box::new(1));
        let (conditions, order) =
            word_conditions("Le Comte, de", "b.words", "b.title", &mut values);
        assert_eq!(values.len(), 4);
        assert_eq!(conditions[0], "(' ' || b.words) LIKE $2");
        assert!(
            order.starts_with("((' ' || b.title) LIKE $2)::int + "),
            "{order}"
        );
        assert!(order.ends_with(" DESC, "), "{order}");
        let (conditions, order) = word_conditions("%_' ", "w", "t", &mut Values::new());
        assert!(conditions.is_empty() && order.is_empty());
        let mut many = Values::new();
        word_conditions(&"mot ".repeat(100), "w", "t", &mut many);
        assert_eq!(many.len(), MAX_WORDS);
    }
}
