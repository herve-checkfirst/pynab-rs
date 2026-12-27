//! The audio books of LibriVox (new in 1.13): the Audio books row of the
//! Services page (the service on or off, the languages kept, the copy of
//! the catalogue), the Audio books page (search the catalogue copied on
//! the rabbit, a book, the library) and the tags of the application
//! nablibrivox (their text: the number of a book of the library).
//!
//! nabweb-rs never asks LibriVox: nabz (nabz-rs/src/librivox) copies the
//! catalogue and fetches the chapters of a book added to the library, told
//! by SIGUSR1; the Listen button writes its request on the row
//! (`play_book`), which the reading of nabz takes within the minute.
//! Tables of migration 0015_librivox.

use std::collections::HashMap;
use std::sync::Arc;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use nabweb_settings::librivox::{LANGUAGES, kept_languages, languages_column};
use serde_json::json;
use tokio_postgres::Client;
use tokio_postgres::types::ToSql;

use crate::app::{
    ASLEEP, App, AppError, BUSY, Page, html, json_error, json_ok, page_lang, page_locale,
};
use crate::auth::Session;
use crate::dates::{duration, format_utc};
use crate::db;
use crate::i18n::{Lang, interpolate};

/// Most books in the library (each keeps its list of chapters).
pub const MAX_BOOKS: i64 = 100;
/// Results shown at a time.
const PER_PAGE: usize = 20;
/// Words of a search used (the others are ignored).
const MAX_WORDS: usize = 8;
/// The lengths of the search, in seconds: short below, long above.
const SHORT: i32 = 3 * 3600;
const LONG: i32 = 10 * 3600;

/// The name of a language of LibriVox (msgid).
fn language_name(lang: Lang, language: &str) -> String {
    lang.t(language).to_owned()
}

/// `count` chapters, in words.
fn chapters_text(lang: Lang, count: i64) -> String {
    interpolate(
        lang.ngettext(
            "%(count)s chapter",
            "%(count)s chapters",
            u64::try_from(count).unwrap_or_default(),
        ),
        &[("count", &count.to_string())],
    )
}

/// The text of a problem code written by nabz (nabz-rs/src/librivox,
/// Problem::code); an unknown one (from another nabz) as it is.
fn problem_text(lang: Lang, code: &str) -> String {
    let msgid = match code {
        "unreachable" => "LibriVox could not be reached. The rabbit tries again in 15 minutes.",
        "unusable" => {
            "The answer of LibriVox could not be read. The rabbit tries again in 15 minutes."
        }
        "storage" => "The SD card is too full to keep the list of the books.",
        other => return other.to_owned(),
    };
    lang.t(msgid).to_owned()
}

/// The row of the service, as the pages show it.
struct Config {
    enabled: bool,
    /// The timer: a stop at the end of each chapter.
    stop_after_chapter: bool,
    /// The languages kept (the interface's when none is chosen).
    languages: Vec<&'static str>,
    copying: bool,
    copied_at: Option<jiff::Timestamp>,
    problem: String,
}

async fn config(db: &Client, lang: Lang, locale: &str) -> Result<Config, AppError> {
    db::singleton(db, "nablibrivox_config").await?;
    let row = db
        .query_one(
            "SELECT enabled, languages, copy_offset IS NOT NULL, copied_at, copy_error, \
             stop_after_chapter FROM nablibrivox_config WHERE id = 1",
            &[],
        )
        .await?;
    let languages: String = row.try_get(1)?;
    let problem: String = row.try_get(4)?;
    Ok(Config {
        enabled: row.try_get(0)?,
        stop_after_chapter: row.try_get(5)?,
        languages: kept_languages(&languages, locale),
        copying: row.try_get(2)?,
        copied_at: row.try_get(3)?,
        problem: if problem.is_empty() {
            problem
        } else {
            problem_text(lang, &problem)
        },
    })
}

async fn catalogue_size(db: &Client, languages: &[&str]) -> Result<i64, AppError> {
    Ok(db
        .query_one(
            "SELECT count(*) FROM nablibrivox_book WHERE language = ANY($1)",
            &[&languages],
        )
        .await?
        .try_get(0)?)
}

// ---- The row of the Services page.

#[derive(Template)]
#[template(path = "nablibrivox/settings.html")]
struct Card {
    lang: Lang,
    csrf_token: String,
    error: Option<String>,
    enabled: bool,
    stop_after_chapter: bool,
    /// (language, its name, kept).
    languages: Vec<(&'static str, String, bool)>,
    /// Where the copy of the catalogue is, in words.
    progress: String,
    problem: String,
    /// How many books the library holds, in words (empty: none).
    library: String,
}

async fn render(app: &App, session: &Session, error: Option<String>) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let card = app.card(session).await?;
    let lang = card.lang;
    let config = config(&db, lang, &card.locale).await?;
    let size = catalogue_size(&db, &config.languages).await?.to_string();
    let progress = match config.copied_at {
        _ if config.copying => interpolate(
            lang.t("The rabbit is copying the list of the books of LibriVox: %(count)s books so far. It takes about ten minutes; you can leave this page."),
            &[("count", &size)],
        ),
        Some(copied) => interpolate(
            lang.t("List of the books copied on %(date)s: %(count)s books."),
            &[
                ("date", &format_utc(lang, copied, "j F Y")),
                ("count", &size),
            ],
        ),
        None => lang
            .t("The copy of the list of the books starts in a moment.")
            .to_owned(),
    };
    let books: i64 = db
        .query_one("SELECT count(*) FROM nablibrivox_library", &[])
        .await?
        .try_get(0)?;
    html(
        &Card {
            lang,
            csrf_token: card.csrf_token,
            error,
            enabled: config.enabled,
            stop_after_chapter: config.stop_after_chapter,
            languages: LANGUAGES
                .into_iter()
                .map(|language| {
                    let kept = config.languages.contains(&language);
                    (language, language_name(lang, language), kept)
                })
                .collect(),
            progress,
            problem: config.problem,
            library: match u64::try_from(books) {
                Ok(0) | Err(_) => String::new(),
                Ok(count) => interpolate(
                    lang.ngettext(
                        "%(count)s book in the library.",
                        "%(count)s books in the library.",
                        count,
                    ),
                    &[("count", &count.to_string())],
                ),
            },
        },
        &card.locale,
    )
}

pub async fn settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    render(&app, &session, None).await
}

/// POST `/nablibrivox/settings`: the switch of the row (no action,
/// `enabled=true` or `false`), `action=languages` (`language`, once per
/// language kept), `action=timer` (`stop_after_chapter=true`, or nothing).
pub async fn save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<Vec<(String, String)>>,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    db::singleton(&db, "nablibrivox_config").await?;
    let values = |name: &'static str| {
        form.iter()
            .filter(move |(field, _)| field == name)
            .map(|(_, value)| value.as_str())
    };
    let error = match values("action").next() {
        // The switch of the row.
        None => {
            let enabled = values("enabled").any(|value| value == "true");
            db.execute(
                "UPDATE nablibrivox_config SET enabled = $1 WHERE id = 1",
                &[&enabled],
            )
            .await?;
            None
        }
        Some("languages") => {
            let chosen: Vec<&str> = values("language").collect();
            db.execute(
                "UPDATE nablibrivox_config SET languages = $1 WHERE id = 1",
                &[&languages_column(&chosen)],
            )
            .await?;
            None
        }
        Some("timer") => {
            let stop = values("stop_after_chapter").any(|value| value == "true");
            db.execute(
                "UPDATE nablibrivox_config SET stop_after_chapter = $1 WHERE id = 1",
                &[&stop],
            )
            .await?;
            None
        }
        _ => Some(page_lang(&app).await.t("Unknown action").to_owned()),
    };
    if error.is_none() {
        app.privileged.reload("nablibrivox").await;
    }
    render(&app, &session, error).await
}

// ---- The Audio books page.

/// A book, as the page lists it.
struct Book {
    id: i32,
    title: String,
    authors: String,
    language: String,
    /// Its length, in words.
    length: String,
    /// How many chapters, in words.
    chapters: String,
    in_library: bool,
}

/// A book of the library.
struct Shelved {
    id: i32,
    title: String,
    authors: String,
    length: String,
    url: String,
    readers: String,
    /// Where it is, or why it cannot be read, in words.
    state: String,
    ready: bool,
    /// Left in the middle (Start again).
    started: bool,
    problem: String,
}

/// A chapter of the book shown.
struct Chapter {
    number: i32,
    title: String,
    length: String,
}

/// The book shown (`?book=`).
struct Shown {
    id: i32,
    title: String,
    authors: String,
    language: String,
    length: String,
    chapters: i32,
    genres: String,
    url: String,
    readers: String,
    in_library: bool,
    ready: bool,
    contents: Vec<Chapter>,
}

#[derive(Template)]
#[template(path = "nablibrivox/page.html")]
struct AudioBooksPage {
    page: Page,
    enabled: bool,
    full: bool,
    shown: Option<Shown>,
    library: Vec<Shelved>,
    search: Search,
    /// The languages kept, to choose among (more than one).
    languages: Vec<(&'static str, String)>,
    genres: Vec<String>,
    /// None: no search asked.
    results: Option<Vec<Book>>,
    /// The address of the next results, of the previous ones.
    next: Option<String>,
    previous: Option<String>,
}

/// The fields of the search form (`GET /nablibrivox/`), as typed.
#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(default)]
pub struct Search {
    /// Words of the title or of the author.
    q: String,
    language: String,
    genre: String,
    /// `short`, `hours`, `long`, or empty.
    length: String,
    /// The results from `page` × PER_PAGE.
    page: usize,
    book: Option<i32>,
}

impl Search {
    fn asked(&self) -> bool {
        !(self.q.trim().is_empty()
            && self.language.is_empty()
            && self.genre.is_empty()
            && self.length.is_empty())
    }

    /// The address of these results at `page`.
    fn at(&self, page: usize) -> String {
        let mut query = form_urlencoded::Serializer::new(String::new());
        for (name, value) in [
            ("q", self.q.as_str()),
            ("language", &self.language),
            ("genre", &self.genre),
            ("length", &self.length),
        ] {
            if !value.is_empty() {
                query.append_pair(name, value);
            }
        }
        if page > 0 {
            query.append_pair("page", &page.to_string());
        }
        format!("/nablibrivox/?{}", query.finish())
    }
}

/// The SQL of a search: its condition, its order and its values. Each word
/// begins a word of the title, the authors or the genres (`words`, folded
/// by nabz); the books with the most words in their title first.
fn search_sql(
    search: &Search,
    kept: &[&'static str],
) -> (String, Vec<Box<dyn ToSql + Sync + Send>>) {
    let mut values: Vec<Box<dyn ToSql + Sync + Send>> = Vec::new();
    let mut conditions = Vec::new();
    let mut relevance = Vec::new();
    let words = nabweb_settings::text::search_words(&search.q);
    for word in words.iter().take(MAX_WORDS) {
        // Letters and digits only: nothing LIKE would read.
        values.push(Box::new(format!("% {word}%")));
        let n = values.len();
        conditions.push(format!("(' ' || b.words) LIKE ${n}"));
        relevance.push(format!("((' ' || b.title_words) LIKE ${n})::int"));
    }
    let languages: Vec<String> = match kept.iter().find(|language| **language == search.language) {
        Some(language) => vec![(*language).to_owned()],
        None => kept.iter().map(|language| (*language).to_owned()).collect(),
    };
    values.push(Box::new(languages));
    conditions.push(format!("b.language = ANY(${})", values.len()));
    if !search.genre.is_empty() {
        values.push(Box::new(search.genre.clone()));
        conditions.push(format!("${} = ANY(b.genres)", values.len()));
    }
    match search.length.as_str() {
        "short" => conditions.push(format!("b.seconds < {SHORT}")),
        "hours" => conditions.push(format!("b.seconds BETWEEN {SHORT} AND {LONG}")),
        "long" => conditions.push(format!("b.seconds > {LONG}")),
        _ => {}
    }
    // The words found in the title first (without words: by title).
    let order = if relevance.is_empty() {
        String::new()
    } else {
        format!("{} DESC, ", relevance.join(" + "))
    };
    let sql = format!(
        "SELECT b.id, b.title, b.authors, b.language, b.seconds, b.chapters, l.id IS NOT NULL \
         FROM nablibrivox_book b LEFT JOIN nablibrivox_library l ON l.id = b.id \
         WHERE {} ORDER BY {order}b.title, b.id LIMIT {} OFFSET {}",
        conditions.join(" AND "),
        PER_PAGE + 1,
        search.page.saturating_mul(PER_PAGE),
    );
    (sql, values)
}

async fn search_books(
    db: &Client,
    lang: Lang,
    search: &Search,
    kept: &[&'static str],
) -> Result<Vec<Book>, AppError> {
    let (sql, values) = search_sql(search, kept);
    let values: Vec<&(dyn ToSql + Sync)> = values
        .iter()
        .map(|value| &**value as &(dyn ToSql + Sync))
        .collect();
    let mut books = Vec::new();
    for row in db.query(&sql, &values).await? {
        let language: String = row.try_get(3)?;
        books.push(Book {
            id: row.try_get(0)?,
            title: row.try_get(1)?,
            authors: row.try_get(2)?,
            language: language_name(lang, &language),
            length: duration(lang, i64::from(row.try_get::<_, i32>(4)?)),
            chapters: chapters_text(lang, i64::from(row.try_get::<_, i32>(5)?)),
            in_library: row.try_get(6)?,
        });
    }
    Ok(books)
}

/// Where a book of the library is, in words: `status`, `chapter` and
/// `chapter_seconds` of nablibrivox_library, `count` its chapters.
fn shelf_state(lang: Lang, status: &str, chapter: Option<i32>, seconds: i32, count: i64) -> String {
    let msgid = match status {
        "waiting" => "The rabbit is fetching its chapters from LibriVox.",
        "removed" => "This book is no longer on LibriVox.",
        "failed" => "The answer of LibriVox about this book could not be read.",
        _ => {
            return match chapter {
                Some(chapter) if seconds >= 60 => interpolate(
                    lang.t("Stopped at chapter %(chapter)s of %(count)s, after %(time)s."),
                    &[
                        ("chapter", &chapter.to_string()),
                        ("count", &count.to_string()),
                        ("time", &duration(lang, i64::from(seconds))),
                    ],
                ),
                Some(chapter) => interpolate(
                    lang.t("Stopped at chapter %(chapter)s of %(count)s."),
                    &[
                        ("chapter", &chapter.to_string()),
                        ("count", &count.to_string()),
                    ],
                ),
                None => interpolate(
                    lang.t("%(chapters)s, from the start."),
                    &[("chapters", &chapters_text(lang, count))],
                ),
            };
        }
    };
    lang.t(msgid).to_owned()
}

async fn library(db: &Client, lang: Lang) -> Result<Vec<Shelved>, AppError> {
    let rows = db
        .query(
            "SELECT l.id, l.title, l.authors, l.seconds, l.url, l.readers, l.status, l.chapter, \
             l.missing_chapter, (SELECT count(*) FROM nablibrivox_chapter c WHERE c.book = l.id), \
             l.chapter_seconds \
             FROM nablibrivox_library l ORDER BY l.added_at DESC, l.id",
            &[],
        )
        .await?;
    let mut books = Vec::new();
    for row in rows {
        let status: String = row.try_get(6)?;
        let chapter: Option<i32> = row.try_get(7)?;
        let missing: Option<i32> = row.try_get(8)?;
        let count: i64 = row.try_get(9)?;
        let seconds: i32 = row.try_get(10)?;
        let ready = status == "ready" && count > 0;
        books.push(Shelved {
            id: row.try_get(0)?,
            title: row.try_get(1)?,
            authors: row.try_get(2)?,
            length: duration(lang, i64::from(row.try_get::<_, i32>(3)?)),
            url: row.try_get(4)?,
            readers: row.try_get(5)?,
            state: shelf_state(lang, &status, chapter, seconds, count),
            ready,
            started: chapter.is_some(),
            problem: missing.map_or_else(String::new, |missing| {
                interpolate(
                    lang.t("Chapter %(chapter)s could not be played last time: its file could not be reached. Try again later."),
                    &[("chapter", &missing.to_string())],
                )
            }),
        });
    }
    Ok(books)
}

/// The book `id`: from the library (its chapters) or the catalogue.
async fn shown(db: &Client, lang: Lang, id: i32) -> Result<Option<Shown>, AppError> {
    let shelved = db
        .query_opt(
            "SELECT l.title, l.authors, l.language, l.seconds, l.url, l.readers, \
             l.status = 'ready', b.chapters, coalesce(b.genres, '{}') \
             FROM nablibrivox_library l LEFT JOIN nablibrivox_book b ON b.id = l.id \
             WHERE l.id = $1",
            &[&id],
        )
        .await?;
    let catalogued = db
        .query_opt(
            "SELECT title, authors, language, seconds, url, '', false, chapters, genres \
             FROM nablibrivox_book WHERE id = $1",
            &[&id],
        )
        .await?;
    let in_library = shelved.is_some();
    let Some(row) = shelved.or(catalogued) else {
        return Ok(None);
    };
    let contents = db
        .query(
            "SELECT number, title, seconds FROM nablibrivox_chapter WHERE book = $1 \
             ORDER BY number",
            &[&id],
        )
        .await?
        .iter()
        .map(|chapter| {
            Ok(Chapter {
                number: chapter.try_get(0)?,
                title: chapter.try_get(1)?,
                length: duration(lang, i64::from(chapter.try_get::<_, i32>(2)?)),
            })
        })
        .collect::<Result<Vec<_>, tokio_postgres::Error>>()?;
    let language: String = row.try_get(2)?;
    let genres: Vec<String> = row.try_get(8)?;
    Ok(Some(Shown {
        id,
        title: row.try_get(0)?,
        authors: row.try_get(1)?,
        language: language_name(lang, &language),
        length: duration(lang, i64::from(row.try_get::<_, i32>(3)?)),
        url: row.try_get(4)?,
        readers: row.try_get(5)?,
        ready: row.try_get::<_, bool>(6)? && !contents.is_empty(),
        chapters: row
            .try_get::<_, Option<i32>>(7)?
            .unwrap_or(contents.len().try_into().unwrap_or(i32::MAX)),
        genres: genres.join(", "),
        in_library,
        contents,
    }))
}

/// GET `/nablibrivox/`: the library, the search (`q`, `language`,
/// `genre`, `length`, `page`), a book (`book`).
pub async fn page(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Query(search): Query<Search>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let page = app.page(&locale, &session, "/nablibrivox/");
    let lang = page.lang;
    let db = app.db.client().await?;
    let config = config(&db, lang, &locale).await?;
    let library = library(&db, lang).await?;
    let shown = match search.book {
        Some(id) => shown(&db, lang, id).await?,
        None => None,
    };
    let genres = db
        .query(
            "SELECT DISTINCT unnest(genres) AS genre FROM nablibrivox_book \
             WHERE language = ANY($1) ORDER BY genre",
            &[&config.languages],
        )
        .await?
        .iter()
        .map(|row| row.try_get(0))
        .collect::<Result<Vec<String>, _>>()?;
    let mut results = None;
    let (mut next, mut previous) = (None, None);
    if search.asked() {
        let mut books = search_books(&db, lang, &search, &config.languages).await?;
        if books.len() > PER_PAGE {
            books.truncate(PER_PAGE);
            next = Some(search.at(search.page.saturating_add(1)));
        }
        if search.page > 0 {
            previous = Some(search.at(search.page - 1));
        }
        results = Some(books);
    }
    let languages = if config.languages.len() > 1 {
        config
            .languages
            .iter()
            .map(|language| (*language, language_name(lang, language)))
            .collect()
    } else {
        Vec::new()
    };
    let full = i64::try_from(library.len()).is_ok_and(|count| count >= MAX_BOOKS);
    html(
        &AudioBooksPage {
            page,
            enabled: config.enabled,
            full,
            shown,
            library,
            search,
            languages,
            genres,
            results,
            next,
            previous,
        },
        &locale,
    )
}

/// The book of a request of the page (`id`).
fn book_of(form: &HashMap<String, String>) -> Option<i32> {
    form.get("id").and_then(|id| id.trim().parse::<i32>().ok())
}

/// The answer to a request without a book.
fn no_book() -> Response {
    json_error(StatusCode::BAD_REQUEST, "id: the number of a book")
}

/// POST `/nablibrivox/add` (`id`): a book of the catalogue into the
/// library; nabz fetches its chapters.
pub async fn add(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let Some(id) = book_of(&form) else {
        return Ok(no_book());
    };
    let db = app.db.client().await?;
    // The count and the insertion in one statement: two requests sent
    // together cannot pass MAX_BOOKS.
    let added = db
        .execute(
            &format!(
                "INSERT INTO nablibrivox_library (id, title, authors, language, seconds, url) \
                 SELECT id, title, authors, language, seconds, url FROM nablibrivox_book \
                 WHERE id = $1 AND (SELECT count(*) FROM nablibrivox_library) < {MAX_BOOKS} \
                 ON CONFLICT DO NOTHING"
            ),
            &[&id],
        )
        .await?;
    if added == 0 {
        let lang = page_lang(&app).await;
        let known = db
            .query_opt("SELECT 1 FROM nablibrivox_library WHERE id = $1", &[&id])
            .await?
            .is_some();
        if !known {
            let catalogued = db
                .query_opt("SELECT 1 FROM nablibrivox_book WHERE id = $1", &[&id])
                .await?
                .is_some();
            let message = if catalogued {
                interpolate(
                    lang.t("The library holds %(count)s books at most: remove one first."),
                    &[("count", &MAX_BOOKS.to_string())],
                )
            } else {
                lang.t("This book is no longer in the list: reload the page.")
                    .to_owned()
            };
            return Ok(json_error(StatusCode::CONFLICT, &message));
        }
    }
    app.privileged.reload("nablibrivox").await;
    Ok(json_ok(json!({})))
}

/// POST `/nablibrivox/remove` (`id`): out of the library, with its
/// chapters and where it was left.
pub async fn remove(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let Some(id) = book_of(&form) else {
        return Ok(no_book());
    };
    app.db
        .client()
        .await?
        .execute("DELETE FROM nablibrivox_library WHERE id = $1", &[&id])
        .await?;
    Ok(json_ok(json!({})))
}

/// POST `/nablibrivox/restart` (`id`): the book read from its first
/// chapter next time.
pub async fn restart(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let Some(id) = book_of(&form) else {
        return Ok(no_book());
    };
    app.db
        .client()
        .await?
        .execute(
            "UPDATE nablibrivox_library SET chapter = NULL, chapter_seconds = 0, \
             missing_chapter = NULL WHERE id = $1",
            &[&id],
        )
        .await?;
    Ok(json_ok(json!({})))
}

/// POST `/nablibrivox/listen` (`id`): the rabbit reads the book now, as
/// with its tag. Refused when the rabbit sleeps or is busy (nabz would drop
/// the request without a word).
pub async fn listen(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let Some(id) = book_of(&form) else {
        return Ok(no_book());
    };
    let lang = page_lang(&app).await;
    let db = app.db.client().await?;
    db::singleton(&db, "nablibrivox_config").await?;
    let ready = db
        .query_opt(
            "SELECT 1 FROM nablibrivox_library l, nablibrivox_config c \
             WHERE l.id = $1 AND l.status = 'ready' AND c.enabled",
            &[&id],
        )
        .await?
        .is_some();
    if !ready {
        let message = lang.t("This book cannot be read yet: reload the page.");
        return Ok(json_error(StatusCode::CONFLICT, message));
    }
    // A state that cannot be read: asked all the same.
    if let Ok(state) = app.nabd.state().await
        && state != "idle"
    {
        let message = if state == "asleep" { ASLEEP } else { BUSY };
        return Ok(json_error(StatusCode::CONFLICT, lang.t(message)));
    }
    db.execute(
        "UPDATE nablibrivox_config SET play_book = $1, play_asked_at = now() WHERE id = 1",
        &[&id],
    )
    .await?;
    app.privileged.reload("nablibrivox").await;
    Ok(json_ok(json!({})))
}

// ---- NFC tags of the application nablibrivox.

#[derive(Template)]
#[template(path = "nablibrivox/rfid-data.html")]
struct TagForm {
    lang: Lang,
    /// (id, title, chosen for this tag).
    books: Vec<(i32, String, bool)>,
}

/// GET `/nablibrivox/rfid-data?data=`: the book of a tag (its text is the
/// number of the book).
pub async fn rfid_data(
    State(app): State<Arc<App>>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let locale = page_locale(&app).await;
    let lang = Lang::of_locale(&locale);
    let chosen = nabtags::librivox_book(query.get("data").map(String::as_str));
    let books = app
        .db
        .client()
        .await?
        .query(
            "SELECT id, title FROM nablibrivox_library ORDER BY title, id",
            &[],
        )
        .await?
        .iter()
        .map(|row| {
            let id: i32 = row.try_get(0)?;
            Ok((id, row.try_get(1)?, Some(id) == chosen))
        })
        .collect::<Result<Vec<_>, tokio_postgres::Error>>()?;
    html(&TagForm { lang, books }, &locale)
}

/// POST `/nablibrivox/rfid-data` (field `nablibrivox_book`): the text
/// written on the tag, the number of a book of the library.
pub async fn rfid_serialize(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let id = nabtags::librivox_book(form.get("nablibrivox_book").map(String::as_str));
    let known = match id {
        Some(id) => app
            .db
            .client()
            .await?
            .query_opt("SELECT 1 FROM nablibrivox_library WHERE id = $1", &[&id])
            .await?
            .is_some(),
        None => false,
    };
    match id {
        Some(id) if known => Ok(axum::Json(json!({ "data": id.to_string() })).into_response()),
        _ => Ok(json_error(
            StatusCode::BAD_REQUEST,
            "nablibrivox_book: the number of a book of the library",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches() {
        let kept = ["French", "English"];
        let search = Search {
            q: "Le Comte, de".to_owned(),
            language: "English".to_owned(),
            genre: "Poetry".to_owned(),
            length: "long".to_owned(),
            page: 2,
            book: None,
        };
        assert!(search.asked());
        assert!(!Search::default().asked());
        let (sql, values) = search_sql(&search, &kept);
        // Three words, the language, the genre.
        assert_eq!(values.len(), 5);
        assert!(sql.contains("(' ' || b.words) LIKE $3"), "{sql}");
        assert!(sql.contains("b.language = ANY($4)"), "{sql}");
        assert!(sql.contains("$5 = ANY(b.genres)"), "{sql}");
        assert!(sql.contains(&format!("b.seconds > {LONG}")), "{sql}");
        assert!(sql.ends_with("LIMIT 21 OFFSET 40"), "{sql}");
        // A language not kept: all the kept ones; at most MAX_WORDS words.
        let other = Search {
            q: "a b c d e f g h i j".to_owned(),
            language: "Klingon".to_owned(),
            ..Search::default()
        };
        let (sql, values) = search_sql(&other, &kept);
        assert_eq!(values.len(), MAX_WORDS + 1);
        assert!(!sql.contains("genres"), "{sql}");
        assert_eq!(
            search.at(3),
            "/nablibrivox/?q=Le+Comte%2C+de&language=English&genre=Poetry&length=long&page=3"
        );
        assert_eq!(Search::default().at(0), "/nablibrivox/?");
    }

    /// The row, the page, the library and the tags, as nabz would fill
    /// the catalogue (the test base is in French).
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn audio_books_postgres() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_json, body_text};
        let test = TestApp::with_database(|_| {}).await?;
        let (db, connection) =
            tokio_postgres::connect(&test.app.settings.database, tokio_postgres::NoTls).await?;
        tokio::spawn(connection);
        // Off at first, with the sentence of the network.
        let card = body_text(test.get("/nablibrivox/settings").await?).await?;
        assert!(card.contains("data-bool data-autosave>"), "{card}");
        assert!(
            card.contains("librivox.org") && card.contains("archive.org"),
            "{card}"
        );
        let card = body_text(
            test.post_form("/nablibrivox/settings", &[("enabled", "true")])
                .await?,
        )
        .await?;
        assert!(card.contains("data-bool data-autosave checked>"), "{card}");
        // French by default (the interface), then French and German.
        assert!(
            card.contains("value=\"French\" data-autosave checked>"),
            "{card}"
        );
        let card = body_text(
            test.post_form(
                "/nablibrivox/settings",
                &[
                    ("action", "languages"),
                    ("language", "German"),
                    ("language", "French"),
                    ("language", "Klingon"),
                ],
            )
            .await?,
        )
        .await?;
        assert!(
            card.contains("value=\"German\" data-autosave checked>"),
            "{card}"
        );
        let languages: String = db
            .query_one("SELECT languages FROM nablibrivox_config", &[])
            .await?
            .try_get(0)?;
        assert_eq!(languages, "French,German");
        // The timer: on, then off (its box not sent).
        let timer = |fields: &'static [(&'static str, &'static str)]| {
            test.post_form("/nablibrivox/settings", fields)
        };
        let card =
            body_text(timer(&[("action", "timer"), ("stop_after_chapter", "true")]).await?).await?;
        assert!(
            card.contains("value=\"true\" data-autosave checked>"),
            "{card}"
        );
        let stop = "SELECT stop_after_chapter FROM nablibrivox_config";
        assert!(db.query_one(stop, &[]).await?.try_get::<_, bool>(0)?);
        body_text(timer(&[("action", "timer")]).await?).await?;
        assert!(!db.query_one(stop, &[]).await?.try_get::<_, bool>(0)?);
        // The catalogue, as nabz writes it.
        db.batch_execute(
            "INSERT INTO nablibrivox_book (id, title, authors, language, seconds, chapters, genres, \
             url, words, title_words, copied_at) VALUES \
             (47, 'Le Tour du monde en 80 jours', 'Jules Verne', 'French', 30000, 37, \
             '{Action & Adventure}', 'https://librivox.org/le-tour', \
             'le tour du monde en 80 jours jules verne action adventure', \
             'le tour du monde en 80 jours', now()), \
             (48, 'Fables', 'Jean de La Fontaine', 'French', 3600, 12, '{Poetry}', '', \
             'fables jean de la fontaine poetry', 'fables', now()), \
             (49, 'Der Tour', 'Autor', 'German', 50000, 3, '{}', '', 'der tour autor', \
             'der tour', now())",
        )
        .await?;
        let page = body_text(test.get("/nablibrivox/?q=TOUR").await?).await?;
        assert!(
            page.contains("Le Tour du monde en 80 jours") && page.contains("Der Tour"),
            "{page}"
        );
        assert!(!page.contains("<strong>Fables</strong>"), "{page}");
        let page = body_text(test.get("/nablibrivox/?q=tour&language=German").await?).await?;
        assert!(!page.contains("Le Tour du monde"), "{page}");
        let page = body_text(test.get("/nablibrivox/?genre=Poetry&length=short").await?).await?;
        assert!(page.contains("<strong>Fables</strong>"), "{page}");
        let page = body_text(test.get("/nablibrivox/?q=zzz").await?).await?;
        assert!(page.contains("Aucun livre trouvé"), "{page}");
        // Into the library: nabz then fetches its chapters.
        let added = test.post_form("/nablibrivox/add", &[("id", "47")]).await?;
        assert_eq!(body_json(added).await?, json!({"status": "ok"}));
        let again = test.post_form("/nablibrivox/add", &[("id", "47")]).await?;
        assert_eq!(again.status(), StatusCode::OK);
        let unknown = test.post_form("/nablibrivox/add", &[("id", "999")]).await?;
        assert_eq!(unknown.status(), StatusCode::CONFLICT);
        let page = body_text(test.get("/nablibrivox/").await?).await?;
        assert!(page.contains("récupère ses chapitres"), "{page}");
        // Not ready: no Listen.
        let early = test
            .post_form("/nablibrivox/listen", &[("id", "47")])
            .await?;
        assert_eq!(early.status(), StatusCode::CONFLICT);
        db.batch_execute(
            "UPDATE nablibrivox_library SET status = 'ready', readers = 'Bidou', chapter = 2, \
             missing_chapter = 3 WHERE id = 47; \
             INSERT INTO nablibrivox_chapter (book, number, title, seconds, url) VALUES \
             (47, 1, 'Chapitre 1', 600, 'https://archive.example/1.mp3'), \
             (47, 2, 'Chapitre 2', 700, 'https://archive.example/2.mp3'), \
             (47, 3, 'Chapitre 3', 800, 'https://archive.example/3.mp3')",
        )
        .await?;
        let page = body_text(test.get("/nablibrivox/?book=47").await?).await?;
        assert!(page.contains("Arrêté au chapitre 2 sur 3."), "{page}");
        assert!(page.contains("pas pu être joué"), "{page}");
        assert!(
            page.contains("Chapitre 2") && page.contains("Bidou"),
            "{page}"
        );
        assert!(
            page.contains("/rfid/?app=nablibrivox&amp;data=47"),
            "{page}"
        );
        // Listen: the request on the row (nabd cannot be reached here).
        let listened = test
            .post_form("/nablibrivox/listen", &[("id", "47")])
            .await?;
        assert_eq!(listened.status(), StatusCode::OK);
        let asked: Option<i32> = db
            .query_one("SELECT play_book FROM nablibrivox_config", &[])
            .await?
            .try_get(0)?;
        assert_eq!(asked, Some(47));
        // The tag form lists the library; the tag gets the number.
        let form = body_text(test.get("/nablibrivox/rfid-data?data=47").await?).await?;
        assert!(form.contains("<option value=\"47\" selected>"), "{form}");
        let written = test
            .post_form("/nablibrivox/rfid-data", &[("nablibrivox_book", "47")])
            .await?;
        assert_eq!(body_json(written).await?, json!({"data": "47"}));
        let foreign = test
            .post_form("/nablibrivox/rfid-data", &[("nablibrivox_book", "48")])
            .await?;
        assert_eq!(foreign.status(), StatusCode::BAD_REQUEST);
        // Start again, then remove (its chapters go with it).
        test.post_form("/nablibrivox/restart", &[("id", "47")])
            .await?;
        let left: Option<i32> = db
            .query_one("SELECT chapter FROM nablibrivox_library WHERE id = 47", &[])
            .await?
            .try_get(0)?;
        assert_eq!(left, None);
        let bad = test
            .post_form("/nablibrivox/remove", &[("id", "x")])
            .await?;
        assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
        test.post_form("/nablibrivox/remove", &[("id", "47")])
            .await?;
        let chapters: i64 = db
            .query_one("SELECT count(*) FROM nablibrivox_chapter", &[])
            .await?
            .try_get(0)?;
        assert_eq!(chapters, 0);
        // The library holds MAX_BOOKS at most.
        db.batch_execute(&format!(
            "INSERT INTO nablibrivox_library (id, title, authors, language, seconds, url) \
             SELECT n, 'Livre', '', 'French', 0, '' FROM generate_series(1000, {}) n",
            999 + MAX_BOOKS
        ))
        .await?;
        let full = test.post_form("/nablibrivox/add", &[("id", "48")]).await?;
        assert_eq!(full.status(), StatusCode::CONFLICT);
        Ok(())
    }

    #[test]
    fn states_in_words() {
        let english = Lang::of_locale("en_US");
        assert_eq!(
            shelf_state(english, "ready", Some(3), 59, 12),
            "Stopped at chapter 3 of 12."
        );
        assert_eq!(
            shelf_state(english, "ready", Some(1), 754, 12),
            "Stopped at chapter 1 of 12, after 12 minutes."
        );
        let french = Lang::of_locale("fr_FR");
        assert_eq!(
            shelf_state(french, "ready", Some(1), 754, 12),
            "Arrêté au chapitre 1 sur 12, après 12 minutes."
        );
        assert_eq!(
            shelf_state(english, "ready", None, 0, 12),
            "12 chapters, from the start."
        );
        assert_eq!(
            shelf_state(english, "ready", None, 0, 1),
            "1 chapter, from the start."
        );
        assert_eq!(
            shelf_state(english, "removed", None, 0, 0),
            "This book is no longer on LibriVox."
        );
        assert_eq!(
            problem_text(english, "storage"),
            "The SD card is too full to keep the list of the books."
        );
        assert_eq!(problem_text(english, "older-code"), "older-code");
        assert_eq!(language_name(Lang::French, "German"), "Allemand");
    }
}
