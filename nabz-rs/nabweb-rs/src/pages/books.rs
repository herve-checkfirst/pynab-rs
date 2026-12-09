//! Interactive books (pynab: nabbookd/views.py, rfid_data.py): a
//! card without settings, and tags holding `voice/isbn`, the books being
//! the folders of `nabbookd/sounds/nabbookd/books/`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::app::{App, AppError, html, json_error};
use crate::auth::Session;
use crate::i18n::Lang;

#[derive(Template)]
#[template(path = "nabbookd/settings.html")]
struct Settings {
    lang: Lang,
}

/// GET and POST (the card has no form): the explanation.
pub async fn settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    let card = app.card(&session).await?;
    html(&Settings { lang: card.lang }, &card.locale)
}

/// ISBN-10 or ISBN-13, digits only.
fn valid_isbn(isbn: &str) -> bool {
    matches!(isbn.len(), 10 | 13) && isbn.bytes().all(|b| b.is_ascii_digit())
}

fn valid_voice(voice: &str) -> bool {
    !voice.is_empty() && !voice.contains('/') && !voice.starts_with('.')
}

/// `voice/isbn` of a tag, if valid.
fn parse_tag(data: &str) -> Option<(&str, &str)> {
    let (voice, isbn) = data.split_once('/')?;
    (valid_voice(voice) && valid_isbn(isbn)).then_some((voice, isbn))
}

/// Data of a tag, empty if the book or the voice is invalid. (Django meant
/// to remove the dashes of the ISBN but did not: same here.)
fn tag_text(voice: &str, isbn: &str) -> String {
    if valid_voice(voice) && valid_isbn(isbn) {
        format!("{voice}/{isbn}")
    } else {
        String::new()
    }
}

pub struct Voice {
    id: String,
    description: Option<String>,
    selected: bool,
}

pub struct Book {
    isbn: String,
    title: Option<String>,
    selected: bool,
    voices: Vec<Voice>,
}

fn read_text(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|text| text.trim().to_owned())
}

/// The books and their voices, sorted (Django listed them in the order of
/// the file system); `tag` selects a book and a voice.
fn list_books(root: &Path, tag: Option<(&str, &str)>) -> Vec<Book> {
    let folder = root.join("nabbookd/sounds/nabbookd/books");
    let mut books: Vec<Book> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .map(|entry| {
            let path = entry.path();
            let isbn = entry.file_name().to_string_lossy().into_owned();
            let selected = tag.is_some_and(|(_, book)| book == isbn);
            let mut voices: Vec<Voice> = std::fs::read_dir(&path)
                .into_iter()
                .flatten()
                .filter_map(|voice| voice.ok())
                .filter(|voice| voice.path().is_dir())
                .map(|voice| {
                    let id = voice.file_name().to_string_lossy().into_owned();
                    Voice {
                        description: read_text(&voice.path().join("description.txt")),
                        selected: selected && tag.is_some_and(|(chosen, _)| chosen == id),
                        id,
                    }
                })
                .collect();
            voices.sort_by(|a, b| a.id.cmp(&b.id));
            Book {
                title: read_text(&path.join("title.txt")),
                isbn,
                selected,
                voices,
            }
        })
        .collect();
    books.sort_by(|a, b| a.isbn.cmp(&b.isbn));
    books
}

#[derive(Template)]
#[template(path = "nabbookd/rfid-data.html")]
struct RfidData {
    lang: Lang,
    books: Vec<Book>,
}

pub async fn rfid_data(
    State(app): State<Arc<App>>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let tag = query.get("data").and_then(|data| parse_tag(data));
    let form = RfidData {
        lang: Lang::of_locale(&locale),
        books: list_books(&app.settings.data_dir, tag),
    };
    html(&form, &locale)
}

/// POST: the data of the tag, `voice/isbn`: a book of the rabbit and one of
/// its voices (each book has its list of voices; only the one of the book
/// chosen is sent). Missing or unknown: refused, nothing written.
pub async fn rfid_serialize(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let (Some(book), Some(voice)) = (form.get("book"), form.get("voice")) else {
        return json_error(StatusCode::BAD_REQUEST, "book and voice: missing");
    };
    let known = list_books(&app.settings.data_dir, None)
        .iter()
        .any(|known| known.isbn == *book && known.voices.iter().any(|known| known.id == *voice));
    if !known {
        return json_error(
            StatusCode::BAD_REQUEST,
            "book and voice: a book of the rabbit and one of its voices",
        );
    }
    axum::Json(json!({ "data": tag_text(voice, book) })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags() {
        assert_eq!(
            parse_tag("default/9782070548064"),
            Some(("default", "9782070548064"))
        );
        assert_eq!(parse_tag("default/978-2070548064"), None);
        assert_eq!(parse_tag(".hidden/9782070548064"), None);
        assert_eq!(parse_tag("a/b/9782070548064"), None);
        assert_eq!(tag_text("nabaztag", "2070548064"), "nabaztag/2070548064");
        assert_eq!(tag_text("", "2070548064"), "");
        assert_eq!(tag_text("v", "978-2070548064"), "");
    }

    /// The data of a tag: a book of the rabbit and one of its voices;
    /// missing (a form not loaded yet) or another book's voice: refused.
    #[tokio::test]
    async fn donnees_du_tag() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_json};
        use axum::http::StatusCode;
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../donnees");
        let test = TestApp::new(|settings| settings.data_dir = root)?;
        const URL: &str = "/nabbookd/rfid-data";
        let written = test
            .post_form(URL, &[("book", "9782070548064"), ("voice", "nabaztag")])
            .await?;
        assert_eq!(
            body_json(written).await?,
            json!({"data": "nabaztag/9782070548064"})
        );
        for refused in [
            &[][..],
            &[("book", "9782070548064")][..],
            &[("voice", "default")][..],
            // The second book has no voice "nabaztag".
            &[("book", "9782092512593"), ("voice", "nabaztag")][..],
            &[("book", "9780000000000"), ("voice", "default")][..],
        ] {
            let answer = test.post_form(URL, refused).await?;
            assert_eq!(answer.status(), StatusCode::BAD_REQUEST, "{refused:?}");
        }
        Ok(())
    }

    #[test]
    fn books_of_the_repository() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../donnees");
        let books = list_books(&root, Some(("nabaztag", "9782070548064")));
        let first = books.first();
        assert_eq!(first.map(|book| book.isbn.as_str()), Some("9782070548064"));
        assert!(first.is_some_and(|book| book.selected && book.title.is_some()));
        let voices: Vec<(&str, bool)> = first
            .map(|book| {
                book.voices
                    .iter()
                    .map(|v| (v.id.as_str(), v.selected))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(voices, [("default", false), ("nabaztag", true)]);
    }
}
