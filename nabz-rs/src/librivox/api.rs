//! The API of LibriVox (`https://librivox.org/api/feed/`), as its rules
//! of 16/09/2026 ask: 500 books per request at most, several seconds
//! between two requests ([`PAUSE`]), never at midnight UTC sharp
//! ([`midnight_wait`]), `since` for the new books once the catalogue is
//! copied. Every request of nabz to LibriVox goes through one [`Api`], so
//! the pause holds for all of them. Its user agent names nabz and the
//! address of the project, nothing about the rabbit nor its owner.
//!
//! The answers give numbers as numbers or as strings (`"id":"47"`,
//! `"totaltimesecs":75082`): both are read. A book or a chapter that cannot
//! be read is left out, the others are kept.

use std::time::Duration;

use jiff::Timestamp;
use serde_json::Value;
use tokio::time::Instant;

/// The API, in production.
const BASE: &str = "https://librivox.org/api/feed/";
/// Books per request: the most LibriVox allows.
pub const PAGE: usize = 500;
/// The least time between two requests.
pub const PAUSE: Duration = Duration::from_secs(5);
/// No request this long before or after midnight UTC.
const MIDNIGHT_MARGIN: i64 = 120;
/// The requests with the genres (`extended=1`) are slow to make.
const TIMEOUT: Duration = Duration::from_secs(120);
/// A page of 500 books weighs about 150 KB; the chapters of a long book,
/// a few hundred.
const MAX_ANSWER_BYTES: usize = 4 * 1024 * 1024;
/// The fields of a book in the catalogue.
const BOOK_FIELDS: &str =
    "{id,title,authors,language,totaltimesecs,num_sections,genres,url_librivox}";
/// Longest texts kept (the columns of migration 0015_librivox).
pub const MAX_TEXT: usize = 500;
const MAX_LANGUAGE: usize = 40;
const MAX_GENRE: usize = 100;
/// Most chapters kept for a book (a longer one is refused).
pub const MAX_CHAPTERS: usize = 2000;

/// Why a request gave nothing usable.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ApiError {
    /// 404: no such book (any more), or no book after this offset.
    #[error("not found")]
    NotFound,
    /// No answer, an error status, or a cut answer: tried again later.
    #[error("unreachable: {0}")]
    Unreachable(String),
    /// An answer that is not the expected JSON, or too large.
    #[error("unusable answer")]
    Unusable,
}

/// A book of the catalogue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogBook {
    pub id: i32,
    pub title: String,
    /// « Victor Hugo, Paul Meurice ».
    pub authors: String,
    pub language: String,
    pub seconds: i32,
    pub chapters: i32,
    pub genres: Vec<String>,
    /// Its page at LibriVox, in https (else empty).
    pub url: String,
}

/// A chapter (a « section » of LibriVox), numbered from 1 in its order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chapter {
    pub number: i32,
    pub title: String,
    pub seconds: i32,
    /// Its MP3 (archive.org), http or https.
    pub url: String,
}

/// The chapters of a book and its readers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contents {
    pub chapters: Vec<Chapter>,
    /// The readers, each once, in the order of the chapters.
    pub readers: Vec<String>,
}

/// The client of the API, and when it last asked.
pub struct Api {
    http: reqwest::Client,
    base: String,
    pause: Duration,
    last: Option<Instant>,
}

impl Api {
    pub fn new() -> reqwest::Result<Api> {
        Api::at(BASE, PAUSE)
    }

    /// The API at `base` (a fake one in the tests), `pause` between two
    /// requests.
    pub fn at(base: &str, pause: Duration) -> reqwest::Result<Api> {
        Ok(Api {
            http: reqwest::Client::builder()
                .user_agent(crate::http::USER_AGENT)
                .timeout(TIMEOUT)
                .redirect(reqwest::redirect::Policy::limited(3))
                .build()?,
            base: base.to_owned(),
            pause,
            last: None,
        })
    }

    /// The JSON answer of `query`, after the pause and away from midnight.
    async fn get(&mut self, query: &str) -> Result<Value, ApiError> {
        if let Some(last) = self.last {
            tokio::time::sleep_until(last + self.pause).await;
        }
        tokio::time::sleep(midnight_wait(Timestamp::now())).await;
        let answer = self.http.get(format!("{}{query}", self.base)).send().await;
        self.last = Some(Instant::now());
        let mut response =
            answer.map_err(|error| ApiError::Unreachable(error.without_url().to_string()))?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ApiError::NotFound);
        }
        if !response.status().is_success() {
            return Err(ApiError::Unreachable(response.status().to_string()));
        }
        let body = crate::http::read_limited(&mut response, MAX_ANSWER_BYTES)
            .await
            .map_err(|error| match error {
                crate::http::BodyError::Interrupted => ApiError::Unreachable(error.to_string()),
                _ => ApiError::Unusable,
            })?;
        serde_json::from_slice(&body).map_err(|_| ApiError::Unusable)
    }

    /// The books from `offset` (all of them, or those catalogued `since`):
    /// how many LibriVox gave (`PAGE` while there are more), and those that
    /// could be read. No book after `offset`: none.
    pub async fn books(
        &mut self,
        offset: usize,
        since: Option<Timestamp>,
    ) -> Result<(usize, Vec<CatalogBook>), ApiError> {
        let mut query = format!(
            "audiobooks/?format=json&extended=1&limit={PAGE}&offset={offset}&fields={BOOK_FIELDS}"
        );
        if let Some(since) = since {
            query.push_str(&format!("&since={}", since.as_second()));
        }
        match self.get(&query).await {
            Ok(answer) => parse_books(&answer),
            Err(ApiError::NotFound) => Ok((0, Vec::new())),
            Err(error) => Err(error),
        }
    }

    /// The chapters of book `id` and its readers.
    pub async fn contents(&mut self, id: i32) -> Result<Contents, ApiError> {
        let answer = self
            .get(&format!(
                "audiobooks/?format=json&extended=1&id={id}&fields={{id,sections}}"
            ))
            .await?;
        parse_contents(&answer)
    }
}

/// How long to wait before a request at `now` so that none is sent near
/// midnight UTC, when every client of LibriVox asks at once.
pub fn midnight_wait(now: Timestamp) -> Duration {
    let second = now.as_second().rem_euclid(86_400);
    let wait = if second >= 86_400 - MIDNIGHT_MARGIN {
        86_400 - second + MIDNIGHT_MARGIN
    } else if second < MIDNIGHT_MARGIN {
        MIDNIGHT_MARGIN - second
    } else {
        0
    };
    Duration::from_secs(wait.unsigned_abs())
}

/// A number given as a number or as a string.
fn number(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|text| text.trim().parse().ok()))
}

/// A whole number of a column (`0..=i32::MAX`).
fn count(value: &Value) -> Option<i32> {
    i32::try_from(number(value)?)
        .ok()
        .filter(|count| *count >= 0)
}

/// A text kept: trimmed, at most `max` characters, without control
/// characters nor invisible ones (nabtags::invisible).
fn text(value: &Value, max: usize) -> String {
    value
        .as_str()
        .unwrap_or_default()
        .trim()
        .chars()
        .filter(|c| !c.is_control() && !nabtags::invisible(*c))
        .take(max)
        .collect()
}

/// An address of the web, http or https as asked, short and without
/// spaces; a literal address of the local network is not one.
fn address(value: &Value, https_only: bool) -> Option<String> {
    let url = value.as_str()?.trim();
    let scheme = url.starts_with("https://") || (!https_only && url.starts_with("http://"));
    let clean = url.chars().count() <= MAX_TEXT
        && !url.chars().any(|c| c.is_control() || c.is_whitespace());
    let parsed = reqwest::Url::parse(url).ok()?;
    (scheme && clean && !crate::http::is_local_literal(&parsed)).then(|| url.to_owned())
}

fn parse_book(book: &Value) -> Option<CatalogBook> {
    let id = count(&book["id"]).filter(|id| *id > 0)?;
    let title = text(&book["title"], MAX_TEXT);
    if title.is_empty() {
        return None;
    }
    let authors: Vec<String> = book["authors"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|author| {
            let first = text(&author["first_name"], MAX_TEXT);
            let last = text(&author["last_name"], MAX_TEXT);
            format!("{first} {last}").trim().to_owned()
        })
        .filter(|name| !name.is_empty())
        .collect();
    let genres = book["genres"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|genre| text(&genre["name"], MAX_GENRE))
        .filter(|name| !name.is_empty())
        .collect();
    Some(CatalogBook {
        id,
        title,
        authors: authors.join(", ").chars().take(MAX_TEXT).collect(),
        language: text(&book["language"], MAX_LANGUAGE),
        seconds: count(&book["totaltimesecs"]).unwrap_or(0),
        chapters: count(&book["num_sections"]).unwrap_or(0),
        genres,
        url: address(&book["url_librivox"], true).unwrap_or_default(),
    })
}

/// A page of the catalogue: how many books it gives, and those read.
pub fn parse_books(answer: &Value) -> Result<(usize, Vec<CatalogBook>), ApiError> {
    let books = answer["books"].as_array().ok_or(ApiError::Unusable)?;
    Ok((books.len(), books.iter().filter_map(parse_book).collect()))
}

/// The chapters of a book (its first one in the answer), in their order,
/// those without a sound left out; none: unusable.
pub fn parse_contents(answer: &Value) -> Result<Contents, ApiError> {
    let sections = answer["books"][0]["sections"]
        .as_array()
        .ok_or(ApiError::Unusable)?;
    if sections.len() > MAX_CHAPTERS {
        return Err(ApiError::Unusable);
    }
    let mut ordered: Vec<(i64, &Value)> = sections
        .iter()
        .map(|section| {
            (
                number(&section["section_number"]).unwrap_or(i64::MAX),
                section,
            )
        })
        .collect();
    ordered.sort_by_key(|(rank, _)| *rank);
    let mut chapters = Vec::new();
    let mut readers: Vec<String> = Vec::new();
    for (_, section) in ordered {
        let Some(url) = address(&section["listen_url"], false) else {
            continue;
        };
        let number = i32::try_from(chapters.len() + 1).map_err(|_| ApiError::Unusable)?;
        chapters.push(Chapter {
            number,
            title: text(&section["title"], MAX_TEXT),
            seconds: count(&section["playtime"]).unwrap_or(0),
            url,
        });
        for reader in section["readers"].as_array().into_iter().flatten() {
            let name = text(&reader["display_name"], MAX_TEXT);
            if !name.is_empty() && !readers.contains(&name) {
                readers.push(name);
            }
        }
    }
    if chapters.is_empty() {
        return Err(ApiError::Unusable);
    }
    Ok(Contents { chapters, readers })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    /// A page as LibriVox gives it (read on 26/12/2026): numbers as
    /// strings or numbers, the authors and genres in lists.
    pub(crate) fn page() -> Value {
        json!({"books": [
            {"id": "1228", "title": "History of Greece, Vol I", "language": "English",
             "num_sections": "43", "url_librivox": "https://librivox.org/history-of-greece/",
             "totaltimesecs": 75082,
             "authors": [{"id": "605", "first_name": "John Bagnell", "last_name": "Bury"}],
             "genres": [{"id": "113", "name": "Antiquity"}]},
            {"id": "4321", "title": "Le Comte de Monte-Cristo, Tome 1", "language": "French",
             "num_sections": "30", "url_librivox": "https://librivox.org/le-comte-1/",
             "totaltimesecs": "86400",
             "authors": [{"first_name": "Alexandre", "last_name": "Dumas"},
                         {"first_name": "", "last_name": "Auguste Maquet"}],
             "genres": [{"name": "Action & Adventure Fiction"}, {"name": "Historical Fiction"}]},
            {"id": "x", "title": "Sans numéro"},
            {"id": "77", "title": "  ", "language": "French"},
            {"id": "78", "title": "Fables\u{202E}", "language": "French",
             "url_librivox": "javascript:alert(1)"}
        ]})
    }

    #[test]
    fn a_page_of_the_catalogue() -> Result<(), ApiError> {
        let (given, books) = parse_books(&page())?;
        assert_eq!(given, 5);
        assert_eq!(books.len(), 3);
        assert_eq!(
            books[1],
            CatalogBook {
                id: 4321,
                title: "Le Comte de Monte-Cristo, Tome 1".to_owned(),
                authors: "Alexandre Dumas, Auguste Maquet".to_owned(),
                language: "French".to_owned(),
                seconds: 86_400,
                chapters: 30,
                genres: vec![
                    "Action & Adventure Fiction".to_owned(),
                    "Historical Fiction".to_owned()
                ],
                url: "https://librivox.org/le-comte-1/".to_owned(),
            }
        );
        // The invisible character and the address of a script are left out.
        assert_eq!(books[2].title, "Fables");
        assert_eq!(books[2].url, "");
        assert_eq!(books[2].authors, "");
        assert_eq!(parse_books(&json!({"error": "x"})), Err(ApiError::Unusable));
        Ok(())
    }

    /// The chapters of a book (read on 26/12/2026, project 47): in the order
    /// of their numbers, a chapter without sound left out, the readers once.
    pub(crate) fn contents() -> Value {
        json!({"books": [{"id": "47", "sections": [
            {"section_number": "2", "title": "Father and Son", "playtime": "1157",
             "listen_url": "https://www.archive.org/download/monte_cristo/002.mp3",
             "readers": [{"reader_id": "17", "display_name": "Gord Mackenzie"}]},
            {"section_number": "1", "title": "Marseilles – The Arrival ", "playtime": 1179,
             "listen_url": "http://www.archive.org/download/monte_cristo/001.mp3",
             "readers": [{"reader_id": "14", "display_name": "Kristin LeMoine"}]},
            {"section_number": "3", "title": "Lost", "playtime": "10",
             "listen_url": "http://192.0.2.20/003.mp3", "readers": []},
            {"section_number": "4", "title": "The Catalans", "playtime": "1898",
             "listen_url": "https://www.archive.org/download/monte_cristo/004.mp3",
             "readers": [{"display_name": "Gord Mackenzie"}]}
        ]}]})
    }

    #[test]
    fn the_chapters_of_a_book() -> Result<(), ApiError> {
        let read = parse_contents(&contents())?;
        let titles: Vec<(i32, &str, i32)> = read
            .chapters
            .iter()
            .map(|chapter| (chapter.number, chapter.title.as_str(), chapter.seconds))
            .collect();
        assert_eq!(
            titles,
            [
                (1, "Marseilles – The Arrival", 1179),
                (2, "Father and Son", 1157),
                (3, "The Catalans", 1898)
            ]
        );
        assert_eq!(
            read.chapters[0].url,
            "http://www.archive.org/download/monte_cristo/001.mp3"
        );
        assert_eq!(read.readers, ["Kristin LeMoine", "Gord Mackenzie"]);
        for unusable in [
            json!({"books": [{"id": "47", "sections": []}]}),
            json!({"books": [{"id": "47"}]}),
            json!({"error": "Audiobooks could not be found"}),
        ] {
            assert_eq!(parse_contents(&unusable), Err(ApiError::Unusable));
        }
        Ok(())
    }

    #[test]
    fn never_at_midnight() -> Result<(), jiff::Error> {
        let at = |time: &str| -> Result<Duration, jiff::Error> { Ok(midnight_wait(time.parse()?)) };
        assert_eq!(at("2026-12-26T12:00:00Z")?, Duration::ZERO);
        assert_eq!(at("2026-12-26T23:57:59Z")?, Duration::ZERO);
        assert_eq!(at("2026-12-26T23:58:00Z")?, Duration::from_secs(240));
        assert_eq!(at("2026-12-26T23:59:59Z")?, Duration::from_secs(121));
        assert_eq!(at("2026-12-27T00:00:00Z")?, Duration::from_secs(120));
        assert_eq!(at("2026-12-27T00:01:59Z")?, Duration::from_secs(1));
        assert_eq!(at("2026-12-27T00:02:00Z")?, Duration::ZERO);
        // In Paris, midnight UTC is 1 am: the rule is in UTC.
        assert_eq!(at("2026-12-26T23:00:00Z")?, Duration::ZERO);
        Ok(())
    }

    /// A fake LibriVox: answers `answers` in order, one per request, and
    /// keeps the requests (path, user agent).
    pub(crate) async fn fake_librivox(
        answers: Vec<(u16, String)>,
    ) -> anyhow::Result<(String, tokio::sync::mpsc::UnboundedReceiver<String>)> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let base = format!("http://{}/api/feed/", listener.local_addr()?);
        let (sender, requests) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            for (status, body) in answers {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let mut request = Vec::new();
                let mut byte = [0; 1];
                while !request.ends_with(b"\r\n\r\n") {
                    match socket.read(&mut byte).await {
                        Ok(1) => request.push(byte[0]),
                        _ => return,
                    }
                }
                let _ = sender.send(String::from_utf8_lossy(&request).into_owned());
                let answer = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(answer.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });
        Ok((base, requests))
    }

    /// The requests: the pages asked, the user agent of nabz, and the end
    /// of the catalogue (404) read as no book.
    #[tokio::test]
    async fn requests_to_librivox() -> anyhow::Result<()> {
        let (base, mut requests) = fake_librivox(vec![
            (200, page().to_string()),
            (
                404,
                r#"{"error":"Audiobooks could not be found"}"#.to_owned(),
            ),
            (200, contents().to_string()),
            (500, "{}".to_owned()),
        ])
        .await?;
        let mut api = Api::at(&base, Duration::ZERO)?;
        let since: Timestamp = "2026-12-21T00:00:00Z".parse()?;
        assert_eq!(api.books(0, None).await?.0, 5);
        assert_eq!(api.books(500, Some(since)).await?, (0, Vec::new()));
        assert_eq!(api.contents(47).await?.chapters.len(), 3);
        assert!(matches!(
            api.contents(48).await,
            Err(ApiError::Unreachable(_))
        ));
        let first = requests.recv().await.unwrap_or_default();
        assert!(
            first.starts_with(
                "GET /api/feed/audiobooks/?format=json&extended=1&limit=500&offset=0&fields="
            ),
            "{first}"
        );
        assert!(
            first.contains(&format!("user-agent: {}", crate::http::USER_AGENT)),
            "{first}"
        );
        let second = requests.recv().await.unwrap_or_default();
        assert!(
            second.contains("offset=500") && second.contains("&since=1797811200"),
            "{second}"
        );
        let third = requests.recv().await.unwrap_or_default();
        assert!(third.contains("id=47&fields="), "{third}");
        Ok(())
    }
}
