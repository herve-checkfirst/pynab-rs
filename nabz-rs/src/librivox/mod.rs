//! The audio books of LibriVox (new in 1.13): books of the public domain
//! read by volunteers, in chapters, their MP3 at archive.org. The Audio
//! books row of nabweb-rs switches the service on (off at first) and
//! chooses the languages kept; its page searches the catalogue copied here
//! (nothing is asked of LibriVox for a search) and fills the library.
//!
//! This service does the work that asks LibriVox, one request at a time
//! (`api`): the chapters of a book added to the library first (someone
//! waits for them), then the copy of the catalogue, page by page: the
//! whole of it once (and again when the languages change), then once a
//! week only the books catalogued since. The copy resumes where it was
//! (`copy_offset`, saved after each page) when the rabbit restarts. The
//! books are read by the reading of the interactive books
//! (services::interactive, `Library::LibriVox`): a tag of the application
//! nablibrivox, or the Listen button of the page.
//!
//! Tables of migration 0015_librivox of nabweb-rs: nablibrivox_config,
//! nablibrivox_book (the catalogue), nablibrivox_library and
//! nablibrivox_chapter. A problem of the copy is written on the row as a
//! code (`Problem::code`), which nabweb-rs translates.

pub mod api;

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use jiff::{SignedDuration, Timestamp};
use tokio::sync::watch;
use tokio_postgres::Client;

use api::{Api, ApiError, CatalogBook, Contents, PAGE};
use nabweb_settings::librivox::{kept_languages, languages_column};
use nabweb_settings::text::search_words;

use crate::services::{data_path, wait_or_reload};

/// After a failure (no network, LibriVox away, SD card full), the next try
/// (or at the next change of a card).
const RETRY_AFTER: Duration = Duration::from_secs(15 * 60);
/// Free space left on the SD card by the catalogue (the rule of the
/// podcasts: what the system needs).
const MIN_FREE_BYTES: u64 = 100 * 1024 * 1024;
/// A request of the Listen button is served within this delay, or dropped.
const PLAY_REQUEST_VALIDITY: &str = "1 minute";
/// The week between two updates of the catalogue.
const UPDATE_EVERY: SignedDuration = SignedDuration::from_hours(7 * 24);
/// The update starts at a time drawn in this part of the day (seconds
/// after midnight UTC): never at midnight.
const UPDATE_SECONDS: std::ops::Range<i64> = 600..85_800;

/// The problem met by the copy of the catalogue. Its code is written on
/// the row (column `copy_error`), which translates it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// LibriVox could not be reached (no network, an error of its own).
    Unreachable,
    /// LibriVox answered something that is not its catalogue.
    Unusable,
    /// The SD card is too full.
    Storage,
}

impl Problem {
    /// The code written on the row (msgids in nabweb-rs, pages/librivox.rs).
    pub fn code(self) -> &'static str {
        match self {
            Self::Unreachable => "unreachable",
            Self::Unusable => "unusable",
            Self::Storage => "storage",
        }
    }

    fn of(error: &ApiError) -> Problem {
        match error {
            ApiError::Unusable => Problem::Unusable,
            ApiError::NotFound | ApiError::Unreachable(_) => Problem::Unreachable,
        }
    }
}

/// The row of the service, as the copy reads it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Config {
    enabled: bool,
    /// The languages kept (`French,English`), the interface's when none
    /// is chosen.
    languages: String,
    /// The languages of the copy made or under way.
    copy_languages: String,
    copy_offset: Option<i32>,
    copy_started_at: Option<Timestamp>,
    copy_since: Option<Timestamp>,
    copied_at: Option<Timestamp>,
    next_update_at: Option<Timestamp>,
}

impl Config {
    async fn read(db: &Client) -> Result<Config> {
        let row = db
            .query_one(
                "SELECT enabled, languages::text, copy_languages::text, copy_offset, \
                 copy_started_at, copy_since, copied_at, next_update_at \
                 FROM nablibrivox_config WHERE id = 1",
                &[],
            )
            .await?;
        let locale = crate::db::locale(db).await?;
        let chosen: String = row.try_get(1)?;
        Ok(Config {
            enabled: row.try_get(0)?,
            languages: languages_column(&kept_languages(&chosen, &locale)),
            copy_languages: row.try_get(2)?,
            copy_offset: row.try_get(3)?,
            copy_started_at: row.try_get(4)?,
            copy_since: row.try_get(5)?,
            copied_at: row.try_get(6)?,
            next_update_at: row.try_get(7)?,
        })
    }
}

/// What the copy of the catalogue has to do now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Copy {
    /// Start a copy: the whole catalogue (`since` None), or the books
    /// catalogued since this date.
    Start { since: Option<Timestamp> },
    /// Go on with the copy under way, from this offset.
    Page {
        offset: usize,
        since: Option<Timestamp>,
        started: Timestamp,
    },
    /// Nothing before the next update.
    WaitUntil(Timestamp),
}

/// What the copy does at `now` (pure): a whole copy first, and again when
/// the languages change (even during a copy); a copy under way goes on;
/// then a weekly update, asking the books catalogued since midnight UTC of
/// the day of the last copy.
fn copy_now(config: &Config, now: Timestamp) -> Copy {
    if config.copy_languages != config.languages {
        return Copy::Start { since: None };
    }
    if let (Some(offset), Some(started)) = (config.copy_offset, config.copy_started_at) {
        return Copy::Page {
            offset: usize::try_from(offset).unwrap_or(0),
            since: config.copy_since,
            started,
        };
    }
    match (config.copied_at, config.next_update_at) {
        (Some(_), Some(next)) if now < next => Copy::WaitUntil(next),
        (Some(copied), _) => Copy::Start {
            since: Some(midnight_utc(copied)),
        },
        (None, _) => Copy::Start { since: None },
    }
}

/// Midnight UTC of the day of `moment`.
fn midnight_utc(moment: Timestamp) -> Timestamp {
    let second = moment.as_second();
    Timestamp::from_second(second - second.rem_euclid(86_400)).unwrap_or(moment)
}

/// The next update: a week after the copy `started`, at `second` of that
/// day (UTC), drawn in UPDATE_SECONDS.
fn next_update(started: Timestamp, second: i64) -> Timestamp {
    let second = second.clamp(UPDATE_SECONDS.start, UPDATE_SECONDS.end - 1);
    midnight_utc(started + UPDATE_EVERY) + SignedDuration::from_secs(second)
}

/// What the service does after a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    /// The next request at once (after the pause of the API).
    Again,
    /// Nothing to do until this delay (None: until a card changes).
    Wait(Option<Duration>),
    /// A failure: try again after RETRY_AFTER.
    Failed,
}

/// Runs until nabz stops: the chapters of the books added, then the copy
/// of the catalogue, while the service is on.
pub async fn run(db: Arc<Client>, mut reload: watch::Receiver<()>) -> Result<()> {
    let mut api = Api::new()?;
    let folder = data_path("");
    loop {
        let free = crate::podcasts::free_bytes(&folder).await;
        let wait = match step(&db, &mut api, free, Timestamp::now()).await? {
            Next::Again => continue,
            Next::Wait(delay) => delay,
            Next::Failed => Some(RETRY_AFTER),
        };
        wait_or_reload(&mut reload, wait).await?;
    }
}

/// One step: one request to LibriVox at most. `free`: the bytes free on
/// the SD card.
async fn step(db: &Client, api: &mut Api, free: u64, now: Timestamp) -> Result<Next> {
    let config = Config::read(db).await?;
    if !config.enabled {
        return Ok(Next::Wait(None));
    }
    if let Some(row) = db
        .query_opt(
            "SELECT id FROM nablibrivox_library WHERE status = 'waiting' \
             ORDER BY added_at, id LIMIT 1",
            &[],
        )
        .await?
    {
        return fetch_contents(db, api, row.try_get(0)?).await;
    }
    let (offset, since, started) = match copy_now(&config, now) {
        Copy::WaitUntil(next) => {
            return Ok(Next::Wait(Some(crate::services::time_until(next, now))));
        }
        Copy::Page {
            offset,
            since,
            started,
        } => (offset, since, started),
        Copy::Start { since } => {
            db.execute(
                "UPDATE nablibrivox_config SET copy_offset = 0, copy_started_at = $1, \
                 copy_since = $2, copy_languages = $3, copy_error = '' WHERE id = 1",
                &[&now, &since, &config.languages],
            )
            .await?;
            (0, since, now)
        }
    };
    if free < MIN_FREE_BYTES {
        return failed(db, Problem::Storage, "SD card too full").await;
    }
    let (given, books) = match api.books(offset, since).await {
        Ok(page) => page,
        Err(error) => return failed(db, Problem::of(&error), error).await,
    };
    let languages: Vec<&str> = config.languages.split(',').collect();
    for book in books
        .iter()
        .filter(|book| languages.contains(&book.language.as_str()))
    {
        save_book(db, book, started).await?;
    }
    if given >= PAGE {
        let next = i32::try_from(offset + given)?;
        db.execute(
            "UPDATE nablibrivox_config SET copy_offset = $1 WHERE id = 1",
            &[&next],
        )
        .await?;
        return Ok(Next::Again);
    }
    // The last page: a whole copy removes the books it did not see.
    if since.is_none() {
        db.execute(
            "DELETE FROM nablibrivox_book WHERE copied_at < $1",
            &[&started],
        )
        .await?;
    }
    let next = next_update(started, fastrand::i64(UPDATE_SECONDS));
    db.execute(
        "UPDATE nablibrivox_config SET copy_offset = NULL, copy_since = NULL, \
         copied_at = $1, next_update_at = $2, copy_error = '' WHERE id = 1",
        &[&started, &next],
    )
    .await?;
    tracing::info!(
        whole = since.is_none(),
        "librivox: catalogue copied, next update at {next}"
    );
    Ok(Next::Again)
}

/// The problem written on the row, and the log.
async fn failed(db: &Client, problem: Problem, detail: impl std::fmt::Display) -> Result<Next> {
    tracing::warn!(
        problem = problem.code(),
        detail = detail.to_string(),
        "librivox: copy of the catalogue"
    );
    db.execute(
        "UPDATE nablibrivox_config SET copy_error = $1 WHERE id = 1",
        &[&problem.code()],
    )
    .await?;
    Ok(Next::Failed)
}

/// A book of the catalogue, written or updated, with its words to search.
async fn save_book(db: &Client, book: &CatalogBook, copied_at: Timestamp) -> Result<()> {
    let words = search_words(&format!(
        "{} {} {}",
        book.title,
        book.authors,
        book.genres.join(" ")
    ))
    .join(" ");
    let title_words = search_words(&book.title).join(" ");
    db.execute(
        "INSERT INTO nablibrivox_book (id, title, authors, language, seconds, chapters, genres, \
         url, words, title_words, copied_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) \
         ON CONFLICT (id) DO UPDATE SET title = EXCLUDED.title, authors = EXCLUDED.authors, \
         language = EXCLUDED.language, seconds = EXCLUDED.seconds, chapters = EXCLUDED.chapters, \
         genres = EXCLUDED.genres, url = EXCLUDED.url, words = EXCLUDED.words, \
         title_words = EXCLUDED.title_words, copied_at = EXCLUDED.copied_at",
        &[
            &book.id,
            &book.title,
            &book.authors,
            &book.language,
            &book.seconds,
            &book.chapters,
            &book.genres,
            &book.url,
            &words,
            &title_words,
            &copied_at,
        ],
    )
    .await?;
    Ok(())
}

/// The chapters of a book of the library, asked of LibriVox once, when it
/// was added. A book gone from LibriVox, or whose answer is of no use,
/// says so on the page; no answer: tried again later.
async fn fetch_contents(db: &Client, api: &mut Api, id: i32) -> Result<Next> {
    let status = match api.contents(id).await {
        Ok(contents) => return save_contents(db, id, &contents).await,
        Err(ApiError::NotFound) => "removed",
        Err(ApiError::Unusable) => "failed",
        Err(ApiError::Unreachable(detail)) => {
            tracing::warn!(book = id, detail, "librivox: chapters");
            return Ok(Next::Failed);
        }
    };
    tracing::warn!(book = id, status, "librivox: chapters");
    db.execute(
        "UPDATE nablibrivox_library SET status = $2 WHERE id = $1",
        &[&id, &status],
    )
    .await?;
    Ok(Next::Again)
}

/// The chapters and the readers, in one statement: a book removed from the
/// library meanwhile gets none.
async fn save_contents(db: &Client, id: i32, contents: &Contents) -> Result<Next> {
    let numbers: Vec<i32> = contents.chapters.iter().map(|c| c.number).collect();
    let titles: Vec<&str> = contents.chapters.iter().map(|c| c.title.as_str()).collect();
    let seconds: Vec<i32> = contents.chapters.iter().map(|c| c.seconds).collect();
    let urls: Vec<&str> = contents.chapters.iter().map(|c| c.url.as_str()).collect();
    let readers: String = contents.readers.join(", ").chars().take(1000).collect();
    db.execute(
        "WITH book AS (UPDATE nablibrivox_library SET status = 'ready', readers = $6 \
         WHERE id = $1 RETURNING id) \
         INSERT INTO nablibrivox_chapter (book, number, title, seconds, url) \
         SELECT book.id, chapter.number, chapter.title, chapter.seconds, chapter.url \
         FROM book, unnest($2::integer[], $3::text[], $4::integer[], $5::text[]) \
         AS chapter (number, title, seconds, url) ON CONFLICT DO NOTHING",
        &[&id, &numbers, &titles, &seconds, &urls, &readers],
    )
    .await?;
    tracing::info!(
        book = id,
        chapters = numbers.len(),
        "librivox: chapters of a book"
    );
    Ok(Next::Again)
}

// ---- For the reading (services::interactive).

/// A book of the library, to read: its title and the sounds of its
/// chapters, in order.
pub struct Readable {
    pub title: String,
    pub chapters: Vec<String>,
}

/// A book of the library to read; None if the service is off, the book
/// not in the library (removed since), or its chapters not there yet.
pub async fn readable(db: &Client, id: i32) -> Result<Option<Readable>> {
    let rows = db
        .query(
            "SELECT library.title, chapter.url \
             FROM nablibrivox_library library, nablibrivox_chapter chapter, \
             nablibrivox_config config \
             WHERE library.id = $1 AND chapter.book = library.id AND config.id = 1 \
             AND config.enabled ORDER BY chapter.number",
            &[&id],
        )
        .await?;
    let Some(first) = rows.first() else {
        return Ok(None);
    };
    Ok(Some(Readable {
        title: first.try_get(0)?,
        chapters: rows
            .iter()
            .map(|row| row.try_get(1))
            .collect::<Result<_, _>>()?,
    }))
}

/// Whether the rabbit stops at the end of each chapter (the timer of the
/// row).
pub async fn stops_after_chapter(db: &Client) -> Result<bool> {
    let row = db
        .query_opt(
            "SELECT stop_after_chapter FROM nablibrivox_config WHERE id = 1",
            &[],
        )
        .await?;
    Ok(row.map(|row| row.try_get(0)).transpose()?.unwrap_or(false))
}

/// Longest part of a title in the voice of a resumption (the message
/// server takes [`nabvoices::MAX_TEXT`] characters).
const TITLE_SAID: usize = 200;

/// What the rabbit says when it resumes a book, in its own voice (a voice
/// prepared by the message server, src/messages/prepare.rs): the title of
/// the book, the chapter.
pub fn resume_text(title: &str, chapter: i32, french: bool) -> String {
    let title: String = title.chars().take(TITLE_SAID).collect();
    if french {
        format!("{title}, chapitre {chapter}, je reprends.")
    } else {
        format!("{title}, chapter {chapter}, resuming.")
    }
}

/// The voices of the resumptions to have ready: one per book of the
/// library left on the way, the service on.
pub async fn resume_texts(db: &Client) -> Result<Vec<String>> {
    let french = crate::db::french(db).await?;
    let rows = db
        .query(
            "SELECT library.title, library.chapter \
             FROM nablibrivox_library library, nablibrivox_config config \
             WHERE config.id = 1 AND config.enabled AND library.chapter IS NOT NULL \
             ORDER BY library.id",
            &[],
        )
        .await?;
    rows.iter()
        .map(|row| {
            Ok(resume_text(
                &row.try_get::<_, String>(0)?,
                row.try_get(1)?,
                french,
            ))
        })
        .collect()
}

/// The book asked by the Listen button of the page, if asked within the
/// last minute; the request is taken (served once).
pub async fn take_play_request(db: &Client) -> Result<Option<i32>> {
    let row = db
        .query_opt(
            &format!(
                "UPDATE nablibrivox_config config SET play_book = NULL, play_asked_at = NULL \
                 FROM (SELECT play_book, play_asked_at FROM nablibrivox_config \
                       WHERE id = 1 FOR UPDATE) asked \
                 WHERE config.id = 1 AND asked.play_book IS NOT NULL \
                 RETURNING asked.play_book, \
                 asked.play_asked_at > now() - interval '{PLAY_REQUEST_VALIDITY}'"
            ),
            &[],
        )
        .await?;
    Ok(match row {
        Some(row) if row.try_get::<_, Option<bool>>(1)? == Some(true) => row.try_get(0)?,
        _ => None,
    })
}

/// Where a book was left, if anywhere: its chapter, and the second of
/// that chapter.
pub async fn bookmark(db: &Client, id: i32) -> Result<Option<(i32, i32)>> {
    let row = db
        .query_opt(
            "SELECT chapter, chapter_seconds FROM nablibrivox_library \
             WHERE id = $1 AND chapter IS NOT NULL",
            &[&id],
        )
        .await?;
    row.map(|row| Ok((row.try_get(0)?, row.try_get(1)?)))
        .transpose()
}

/// The book is at a chapter and its second (None: at its start).
pub async fn set_bookmark(db: &Client, id: i32, mark: Option<(i32, i32)>) -> Result<()> {
    let (chapter, seconds) = match mark {
        Some((chapter, seconds)) => (Some(chapter), seconds),
        None => (None, 0),
    };
    db.execute(
        "UPDATE nablibrivox_library SET chapter = $2, chapter_seconds = $3 WHERE id = $1",
        &[&id, &chapter, &seconds],
    )
    .await?;
    Ok(())
}

/// A chapter played to its end (`played`), or whose sound could not be
/// played (its file out of reach): the page says which one is missing.
pub async fn chapter_ended(db: &Client, id: i32, chapter: i32, played: bool) -> Result<()> {
    let statement = if played {
        "UPDATE nablibrivox_library SET missing_chapter = NULL \
         WHERE id = $1 AND missing_chapter = $2"
    } else {
        "UPDATE nablibrivox_library SET missing_chapter = $2 WHERE id = $1"
    };
    db.execute(statement, &[&id, &chapter]).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voix_de_la_reprise() {
        assert_eq!(
            resume_text("Le Comte de Monte-Cristo", 12, true),
            "Le Comte de Monte-Cristo, chapitre 12, je reprends."
        );
        assert_eq!(resume_text("Emma", 3, false), "Emma, chapter 3, resuming.");
        // A long title: the text stays within what the server says.
        let long = resume_text(&"é".repeat(500), 1000, true);
        assert!(
            long.chars().count() <= nabvoices::MAX_TEXT,
            "{}",
            long.chars().count()
        );
    }

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap_or_default()
    }

    fn copied(languages: &str) -> Config {
        Config {
            enabled: true,
            languages: languages.to_owned(),
            copy_languages: languages.to_owned(),
            copied_at: Some(at("2026-12-21T14:30:00Z")),
            next_update_at: Some(at("2026-12-28T09:00:00Z")),
            ..Config::default()
        }
    }

    #[test]
    fn what_the_copy_does() {
        let now = at("2026-12-26T10:00:00Z");
        // Never copied: the whole catalogue.
        let new = Config {
            enabled: true,
            languages: "French".to_owned(),
            ..Config::default()
        };
        assert_eq!(copy_now(&new, now), Copy::Start { since: None });
        // Copied: nothing until the update, then the books since midnight
        // UTC of the day of the last copy.
        let done = copied("French");
        assert_eq!(
            copy_now(&done, now),
            Copy::WaitUntil(at("2026-12-28T09:00:00Z"))
        );
        assert_eq!(
            copy_now(&done, at("2026-12-28T09:00:00Z")),
            Copy::Start {
                since: Some(at("2026-12-21T00:00:00Z"))
            }
        );
        // Another language: a whole copy again, even during an update.
        let mut other = copied("French");
        other.languages = "French,English".to_owned();
        other.copy_offset = Some(500);
        other.copy_started_at = Some(now);
        assert_eq!(copy_now(&other, now), Copy::Start { since: None });
        // A copy cut (the rabbit restarted): it goes on where it was.
        let mut cut = copied("French");
        cut.copy_offset = Some(1500);
        cut.copy_started_at = Some(at("2026-12-26T09:58:00Z"));
        cut.copy_since = Some(at("2026-12-21T00:00:00Z"));
        assert_eq!(
            copy_now(&cut, now),
            Copy::Page {
                offset: 1500,
                since: Some(at("2026-12-21T00:00:00Z")),
                started: at("2026-12-26T09:58:00Z"),
            }
        );
    }

    /// The update, a week later, never near midnight UTC.
    #[test]
    fn updates_once_a_week() {
        let started = at("2026-12-21T23:59:30Z");
        assert_eq!(next_update(started, 3600), at("2026-12-28T01:00:00Z"));
        assert_eq!(next_update(started, 0), at("2026-12-28T00:10:00Z"));
        assert_eq!(next_update(started, 86_399), at("2026-12-28T23:49:59Z"));
        for _ in 0..100 {
            let next = next_update(started, fastrand::i64(UPDATE_SECONDS));
            assert_eq!(api::midnight_wait(next), Duration::ZERO, "{next}");
        }
    }

    #[test]
    fn problem_codes_are_distinct() {
        let codes = [Problem::Unreachable, Problem::Unusable, Problem::Storage].map(Problem::code);
        assert!(codes.iter().all(|code| code.len() <= 20));
        assert_ne!(codes[0], codes[1]);
        assert_ne!(codes[1], codes[2]);
        assert_ne!(codes[0], codes[2]);
    }

    async fn database(name: &str) -> Result<Client> {
        let db = crate::testdb::scratch_database(name).await?;
        db.batch_execute(
            "UPDATE nablibrivox_config SET enabled = true; \
             UPDATE nabd_config SET locale = 'fr_FR' WHERE id = 1",
        )
        .await?;
        Ok(db)
    }

    async fn count(db: &Client, query: &str) -> Result<i64> {
        Ok(db.query_one(query, &[]).await?.try_get(0)?)
    }

    /// A page of `books` books of LibriVox, from `first`, every third one in
    /// French.
    fn books_page(first: usize, books: usize) -> String {
        let books: Vec<serde_json::Value> = (first..first + books)
            .map(|id| {
                serde_json::json!({
                    "id": id.to_string(),
                    "title": format!("Livre {id}"),
                    "language": if id % 3 == 0 { "French" } else { "English" },
                    "totaltimesecs": 3600, "num_sections": "3",
                    "authors": [{"first_name": "Jules", "last_name": "Verne"}],
                    "genres": [{"name": "Poetry"}],
                })
            })
            .collect();
        serde_json::json!({ "books": books }).to_string()
    }

    /// The copy of the catalogue: page by page, cut by a lost network and
    /// resumed at the page it was at; only the French books kept; the
    /// books gone from LibriVox removed at the end of a whole copy, not by
    /// an update; nothing while the SD card is full.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
    async fn copy_of_the_catalogue_postgres() -> Result<()> {
        let db = database("nabz_test_librivox_copie").await?;
        let now = at("2026-12-26T10:00:00Z");
        // A book of an older copy, no longer at LibriVox.
        db.execute(
            "INSERT INTO nablibrivox_book (id, title, authors, language, seconds, chapters, \
             genres, url, words, title_words, copied_at) VALUES (999999, 'Retiré', '', \
             'French', 0, 0, '{}', '', 'retire', 'retire', '2026-01-01T00:00:00Z')",
            &[],
        )
        .await?;
        let (base, _requests) = api::tests::fake_librivox(vec![
            (200, books_page(1, PAGE)),
            (503, "{}".to_owned()),
            (200, books_page(PAGE + 1, 10)),
        ])
        .await?;
        let mut api = Api::at(&base, Duration::ZERO)?;
        let full = 1024 * 1024 * 1024;
        // The card full: nothing asked, the problem said.
        assert_eq!(step(&db, &mut api, 1024, now).await?, Next::Failed);
        let error: String = db
            .query_one("SELECT copy_error FROM nablibrivox_config", &[])
            .await?
            .try_get(0)?;
        assert_eq!(error, "storage");
        assert_eq!(step(&db, &mut api, full, now).await?, Next::Again);
        assert_eq!(
            count(&db, "SELECT copy_offset::bigint FROM nablibrivox_config").await?,
            500
        );
        // The network lost: the copy waits, at the same page.
        assert_eq!(step(&db, &mut api, full, now).await?, Next::Failed);
        assert_eq!(
            count(&db, "SELECT copy_offset::bigint FROM nablibrivox_config").await?,
            500
        );
        assert_eq!(step(&db, &mut api, full, now).await?, Next::Again);
        // 510 books, every third one in French; the old one removed.
        assert_eq!(
            count(&db, "SELECT count(*) FROM nablibrivox_book").await?,
            170
        );
        assert_eq!(
            count(
                &db,
                "SELECT count(*) FROM nablibrivox_book WHERE language <> 'French'"
            )
            .await?,
            0
        );
        let row = db
            .query_one(
                "SELECT c.copy_offset, c.copied_at, c.next_update_at, c.copy_error, b.words \
                 FROM nablibrivox_config c, nablibrivox_book b WHERE b.id = 3",
                &[],
            )
            .await?;
        assert_eq!(row.try_get::<_, Option<i32>>(0)?, None);
        assert_eq!(row.try_get::<_, Option<Timestamp>>(1)?, Some(now));
        let next: Timestamp = row.try_get(2)?;
        assert!(next > now + SignedDuration::from_hours(24 * 6), "{next}");
        assert_eq!(row.try_get::<_, String>(3)?, "");
        assert_eq!(row.try_get::<_, String>(4)?, "livre 3 jules verne poetry");
        // Nothing more until the update.
        assert!(matches!(
            step(&db, &mut api, full, now).await?,
            Next::Wait(Some(_))
        ));
        Ok(())
    }

    /// The chapters of the books added: kept with their readers; a book
    /// gone from LibriVox, or an answer of no use, said on the page; no
    /// answer: the book waits. The reading finds them, the bookmark and a
    /// chapter out of reach are kept; the service off, nothing is read.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
    async fn chapters_of_the_library_postgres() -> Result<()> {
        let db = database("nabz_test_librivox_chapitres").await?;
        db.batch_execute(
            "UPDATE nablibrivox_config SET copy_languages = 'French', copied_at = now(), \
             next_update_at = now() + interval '1 day'; \
             INSERT INTO nablibrivox_library (id, title, authors, language, seconds, url, added_at) \
             VALUES (47, 'Monte-Cristo', 'Dumas', 'French', 3600, '', now() - interval '3 minutes'), \
             (48, 'Retiré', '', 'French', 0, '', now() - interval '2 minutes'), \
             (49, 'Vide', '', 'French', 0, '', now() - interval '1 minute'), \
             (50, 'Coupé', '', 'French', 0, '', now())",
        )
        .await?;
        let (base, _requests) = api::tests::fake_librivox(vec![
            (200, api::tests::contents().to_string()),
            (404, "{}".to_owned()),
            (200, r#"{"books":[{"id":"49","sections":[]}]}"#.to_owned()),
            (503, "{}".to_owned()),
        ])
        .await?;
        let mut api = Api::at(&base, Duration::ZERO)?;
        let full = 1024 * 1024 * 1024;
        let now = Timestamp::now();
        for _ in 0..3 {
            assert_eq!(step(&db, &mut api, full, now).await?, Next::Again);
        }
        assert_eq!(step(&db, &mut api, full, now).await?, Next::Failed);
        let statuses: Vec<String> = db
            .query("SELECT status FROM nablibrivox_library ORDER BY id", &[])
            .await?
            .iter()
            .map(|row| row.try_get(0))
            .collect::<Result<_, _>>()?;
        assert_eq!(statuses, ["ready", "removed", "failed", "waiting"]);
        let readers: String = db
            .query_one("SELECT readers FROM nablibrivox_library WHERE id = 47", &[])
            .await?
            .try_get(0)?;
        assert_eq!(readers, "Kristin LeMoine, Gord Mackenzie");
        let book = readable(&db, 47)
            .await?
            .ok_or_else(|| anyhow::anyhow!("no book"))?;
        assert_eq!(book.title, "Monte-Cristo");
        assert_eq!(book.chapters.len(), 3);
        assert!(
            book.chapters[0].ends_with("/001.mp3"),
            "{:?}",
            book.chapters
        );
        assert!(readable(&db, 48).await?.is_none());
        // The bookmark (its voice), and a chapter out of reach.
        assert!(resume_texts(&db).await?.is_empty());
        set_bookmark(&db, 47, Some((2, 754))).await?;
        assert_eq!(bookmark(&db, 47).await?, Some((2, 754)));
        assert_eq!(
            resume_texts(&db).await?,
            [resume_text(
                "Monte-Cristo",
                2,
                crate::db::french(&db).await?
            )]
        );
        set_bookmark(&db, 47, Some((1, 30))).await?;
        assert_eq!(bookmark(&db, 47).await?, Some((1, 30)));
        assert!(!stops_after_chapter(&db).await?);
        db.execute(
            "UPDATE nablibrivox_config SET stop_after_chapter = true",
            &[],
        )
        .await?;
        assert!(stops_after_chapter(&db).await?);
        chapter_ended(&db, 47, 2, false).await?;
        chapter_ended(&db, 47, 1, true).await?;
        assert_eq!(
            count(
                &db,
                "SELECT missing_chapter::bigint FROM nablibrivox_library WHERE id = 47"
            )
            .await?,
            2
        );
        chapter_ended(&db, 47, 2, true).await?;
        assert_eq!(
            count(
                &db,
                "SELECT count(missing_chapter) FROM nablibrivox_library"
            )
            .await?,
            0
        );
        set_bookmark(&db, 47, None).await?;
        assert_eq!(bookmark(&db, 47).await?, None);
        // Removed from the library: no chapters, no bookmark.
        db.execute("DELETE FROM nablibrivox_library WHERE id = 47", &[])
            .await?;
        assert!(readable(&db, 47).await?.is_none());
        assert_eq!(bookmark(&db, 47).await?, None);
        // The Listen button: served once, within the minute.
        db.execute(
            "UPDATE nablibrivox_config SET play_book = 49, play_asked_at = now()",
            &[],
        )
        .await?;
        assert_eq!(take_play_request(&db).await?, Some(49));
        assert_eq!(take_play_request(&db).await?, None);
        db.execute(
            "UPDATE nablibrivox_config SET play_book = 49, \
             play_asked_at = now() - interval '2 minutes'",
            &[],
        )
        .await?;
        assert_eq!(take_play_request(&db).await?, None);
        // The service off: nothing asked, nothing read.
        db.execute("UPDATE nablibrivox_config SET enabled = false", &[])
            .await?;
        assert_eq!(step(&db, &mut api, full, now).await?, Next::Wait(None));
        Ok(())
    }
}
