//! The directory of the radios of the world (new in 1.16): a copy of the
//! IPRD directory (International Public Radio Directory, MIT licence,
//! <https://iprd-org.github.io/iprd/>), searched by the page Find a radio
//! of nabweb-rs, which asks nothing of IPRD.
//!
//! Made as the copy of the LibriVox catalogue (`crate::librivox`): one
//! request at a time, a country after the other (its M3U playlist,
//! `by_country/<code>.m3u`, a few hundred kilobytes: never the whole
//! catalogue in memory), each radio written or updated by its address with
//! the start of the copy (`copied_at`); a copy finished removes the radios
//! it did not see, so that the previous directory stays whole until it is
//! replaced. The copy resumes at the country it was at (`copy_offset`) when
//! the rabbit restarts; a failure (no network, SD card full) is tried again
//! later from the same country, and a country IPRD keeps failing is skipped
//! after MAX_FAILURES tries, its radios kept, as those of a country it
//! does not give (404). Nothing is asked of IPRD before the page
//! asks for it once (`update_asked`: its first visit, or its button Update
//! the directory); then once a month.
//!
//! Tables of migration 0020_radio_directory of nabweb-rs:
//! nabradio_directory_config and nabradio_directory. The rules of a radio
//! (its name, its address, its themes) are those of nabweb-rs too:
//! `nabweb_settings::radios`.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use jiff::{SignedDuration, Timestamp};
use nabtags::valid_url;
use nabweb_settings::radios::{COUNTRIES, clean_name, home_country, is_playlist, themes_of};
use nabweb_settings::text::search_words;
use tokio::sync::watch;
use tokio_postgres::Client;

use crate::services::copy::{
    self, GetError, MIN_FREE_BYTES, Next, PacedClient, Problem, UPDATE_SECONDS, next_update,
};

/// The playlists of IPRD, one per country (`<code>.m3u`).
const BASE: &str = "https://iprd-org.github.io/iprd/site_data/by_country/";
/// Between two requests (IPRD asks to be spared: GitHub Pages).
const PAUSE: Duration = Duration::from_secs(2);
/// Longest wait for a playlist.
const TIMEOUT: Duration = Duration::from_secs(60);
/// Largest part of a playlist read (the United States: 0.7 MB in 2026);
/// past it, the radios read are kept.
const MAX_PLAYLIST_BYTES: usize = 2 * 1024 * 1024;
/// Most radios kept of a country (the United States: 3,600 in 2026).
const MAX_PER_COUNTRY: usize = 5000;
/// Longest line of a playlist read; a longer one is skipped.
const MAX_LINE: usize = 4096;
/// Most genres kept of a radio, and their longest name.
const MAX_GENRES: usize = 8;
const MAX_GENRE: usize = 40;
/// Longest text of the genres of a radio (column `genres`).
const MAX_GENRES_TEXT: usize = 300;
/// A copy that found fewer radios is not trusted (IPRD gone, or moved):
/// the directory kept is not replaced.
const MIN_RADIOS: i64 = 1000;
/// Failures in a row of IPRD for a country (an error status, a cut
/// answer) after which it is skipped, its radios kept: else one country
/// would stop the copy for good.
const MAX_FAILURES: u8 = 4;
/// The month between two copies.
const UPDATE_EVERY: SignedDuration = SignedDuration::from_hours(30 * 24);
/// After a copy that found almost nothing, the next one.
const RETRY_LATER: SignedDuration = SignedDuration::from_hours(24);
/// The row of the copy (`copy::failed`).
const TABLE: &str = "nabradio_directory_config";

/// The countries in the order of the copy: that of the locale of the
/// rabbit first ([`home_country`]), so that its radios are found within
/// seconds, then the others. A locale changed during a copy may make it
/// skip a country until the next one: harmless.
fn countries(locale: &str) -> Vec<&'static str> {
    let home = home_country(locale);
    home.into_iter()
        .chain(COUNTRIES.iter().copied().filter(|code| Some(*code) != home))
        .collect()
}

/// A radio of a playlist of IPRD, its name cleaned, its address one the
/// rabbit may play.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Station {
    pub name: String,
    pub url: String,
    pub genres: Vec<String>,
}

/// The name and the genres of a line `#EXTINF:-1 tvg-logo="…"
/// group-title="jazz;blues",FIP Jazz` (without `#EXTINF:`): the name
/// after the first comma outside quotes, the genres in `group-title`.
fn extinf(attributes_and_name: &str) -> Option<(String, Vec<String>)> {
    let mut quoted = false;
    let comma = attributes_and_name.char_indices().find_map(|(at, c)| {
        if c == '"' {
            quoted = !quoted;
        }
        (c == ',' && !quoted).then_some(at)
    })?;
    let (attributes, name) = attributes_and_name.split_at(comma);
    let name = clean_name(&name[1..])?;
    let genres = attributes
        .split_once("group-title=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map_or("", |(title, _)| title);
    let genres = genres
        .split([';', ','])
        .filter_map(clean_name)
        .map(|genre| genre.chars().take(MAX_GENRE).collect::<String>())
        .take(MAX_GENRES)
        .collect();
    Some((name, genres))
}

/// The radios of a playlist of IPRD (M3U), in its order: each `#EXTINF`
/// line and the address after it. An address that is not one the rabbit
/// keeps (`valid_url`), a playlist (HLS, `.pls`), one already seen, one
/// without its `#EXTINF` and a line longer than MAX_LINE are skipped;
/// MAX_PER_COUNTRY radios at most.
pub fn parse_playlist(text: &str) -> Vec<Station> {
    let mut stations = Vec::new();
    let mut seen = HashSet::new();
    let mut pending: Option<(String, Vec<String>)> = None;
    for line in text.lines() {
        let line = line.trim_matches(|c: char| c.is_whitespace() || c == '\u{FEFF}');
        if line.len() > MAX_LINE {
            pending = None;
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            pending = extinf(rest);
            continue;
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((name, genres)) = pending.take() else {
            continue;
        };
        if valid_url(line) && !is_playlist(line) && seen.insert(line) {
            stations.push(Station {
                name,
                url: line.to_owned(),
                genres,
            });
            if stations.len() >= MAX_PER_COUNTRY {
                break;
            }
        }
    }
    stations
}

/// The text of a playlist read (`read_prefix`): whole, or, when it was
/// longer than `max` bytes, up to its last whole line (a cut address may
/// still look valid). An invalid UTF-8 sequence replaced.
fn playlist_text(mut body: Vec<u8>, max: usize) -> String {
    if body.len() >= max {
        let whole = body
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(0, |at| at + 1);
        body.truncate(whole);
    }
    String::from_utf8(body)
        .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned())
}

/// The playlists of IPRD, asked one at a time, PAUSE apart.
pub struct Directory {
    http: PacedClient,
    base: String,
    /// A copy finding fewer radios is not trusted ([`MIN_RADIOS`]).
    min_radios: i64,
    /// The country of the last failures, and how many in a row (in memory:
    /// a restart counts again, harmless).
    failing: &'static str,
    failures: u8,
}

impl Directory {
    pub fn new() -> reqwest::Result<Directory> {
        Directory::at(BASE, PAUSE, MIN_RADIOS)
    }

    /// The directory at `base` (a fake one in the tests: `http://`), with
    /// `pause` between two requests. Its client reaches the Internet only,
    /// as that of the podcasts (`http::internet_only`): a redirection never
    /// leads home.
    fn at(base: &str, pause: Duration, min_radios: i64) -> reqwest::Result<Directory> {
        let http = crate::http::internet_only_builder()
            .user_agent(crate::http::USER_AGENT)
            .timeout(TIMEOUT)
            .https_only(base.starts_with("https://"))
            .build()?;
        Ok(Directory {
            http: PacedClient::new(http, pause),
            base: base.to_owned(),
            min_radios,
            failing: "",
            failures: 0,
        })
    }

    /// The playlist of `country`, read up to MAX_PLAYLIST_BYTES; None: IPRD
    /// does not have this country (404).
    async fn playlist(&mut self, country: &str) -> Result<Option<String>, GetError> {
        let Some(mut response) = self
            .http
            .get(&format!("{}{country}.m3u", self.base))
            .await?
        else {
            return Ok(None);
        };
        let body = crate::http::read_prefix(&mut response, MAX_PLAYLIST_BYTES)
            .await
            .map_err(|error| GetError {
                detail: error.to_string(),
                answered: true,
            })?;
        if body.len() >= MAX_PLAYLIST_BYTES {
            tracing::warn!(
                country,
                "radio directory: playlist too large, its start kept"
            );
        }
        Ok(Some(playlist_text(body, MAX_PLAYLIST_BYTES)))
    }

    /// One more failure of IPRD for `country`: how many in a row.
    fn failed(&mut self, country: &'static str) -> u8 {
        if self.failing != country {
            self.failing = country;
            self.failures = 0;
        }
        self.failures = self.failures.saturating_add(1);
        self.failures
    }
}

/// The row of the copy.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Config {
    update_asked: bool,
    copy_offset: Option<i32>,
    copy_started_at: Option<Timestamp>,
    next_update_at: Option<Timestamp>,
}

impl Config {
    async fn read(db: &Client) -> Result<Config> {
        let row = db
            .query_one(
                "SELECT update_asked, copy_offset, copy_started_at, next_update_at \
                 FROM nabradio_directory_config WHERE id = 1",
                &[],
            )
            .await?;
        Ok(Config {
            update_asked: row.try_get(0)?,
            copy_offset: row.try_get(1)?,
            copy_started_at: row.try_get(2)?,
            next_update_at: row.try_get(3)?,
        })
    }
}

/// What the copy has to do now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CopyStep {
    Start,
    /// Go on with the copy under way, at the country of this rank.
    Country {
        offset: usize,
        started: Timestamp,
    },
    WaitUntil(Timestamp),
    /// Never asked: nothing until the page asks.
    Idle,
}

/// What the copy does at `now` (pure): a copy under way goes on; one is
/// started when the page asks, or when its month is over.
fn copy_now(config: &Config, now: Timestamp) -> CopyStep {
    if let (Some(offset), Some(started)) = (config.copy_offset, config.copy_started_at) {
        return CopyStep::Country {
            offset: usize::try_from(offset).unwrap_or(0),
            started,
        };
    }
    if config.update_asked {
        return CopyStep::Start;
    }
    match config.next_update_at {
        Some(next) if now < next => CopyStep::WaitUntil(next),
        Some(_) => CopyStep::Start,
        None => CopyStep::Idle,
    }
}

/// Runs until nabz stops.
pub async fn run(db: Arc<Client>, reload: watch::Receiver<()>) -> Result<()> {
    copy::run(&db, reload, Directory::new()?).await
}

impl copy::Copier for Directory {
    fn step(
        &mut self,
        db: &Client,
        free: u64,
        now: Timestamp,
    ) -> impl Future<Output = Result<Next>> + Send {
        step(db, self, free, now)
    }
}

/// One step: one request to IPRD at most. `free`: the bytes free on the
/// SD card.
async fn step(db: &Client, directory: &mut Directory, free: u64, now: Timestamp) -> Result<Next> {
    let config = Config::read(db).await?;
    let (offset, started) = match copy_now(&config, now) {
        CopyStep::Idle => return Ok(Next::Idle),
        CopyStep::WaitUntil(next) => return Ok(Next::Until(next)),
        CopyStep::Country { offset, started } => (offset, started),
        CopyStep::Start => {
            db.execute(
                "UPDATE nabradio_directory_config SET copy_offset = 0, copy_started_at = $1, \
                 update_asked = false, copy_error = '' WHERE id = 1",
                &[&now],
            )
            .await?;
            tracing::info!("radio directory: copy started");
            (0, now)
        }
    };
    let order = countries(&crate::db::locale(db).await?);
    let Some(&country) = order.get(offset) else {
        return finish(db, directory.min_radios, started, now).await;
    };
    if free < MIN_FREE_BYTES {
        let problem = Problem::Storage;
        return copy::failed(db, TABLE, "radio directory", problem, "SD card too full").await;
    }
    match directory.playlist(country).await {
        Ok(Some(text)) => {
            let stations = parse_playlist(&text);
            drop(text);
            save_country(db, country, stations, started).await?;
        }
        Ok(None) => keep_country(db, country, started, "not in IPRD").await?,
        Err(failure) if failure.answered && directory.failed(country) >= MAX_FAILURES => {
            keep_country(db, country, started, "skipped").await?;
        }
        Err(failure) => {
            let problem = Problem::Unreachable;
            return copy::failed(db, TABLE, "radio directory", problem, failure.detail).await;
        }
    }
    directory.failing = "";
    db.execute(
        "UPDATE nabradio_directory_config SET copy_offset = $1, copy_error = '' WHERE id = 1",
        &[&i32::try_from(offset + 1)?],
    )
    .await?;
    Ok(Next::Again)
}

/// The radios of a country IPRD did not give in this copy (404, or failing
/// MAX_FAILURES times), kept as they are: the end of the copy does not
/// remove them. Said in the log when there are some (`why`).
async fn keep_country(
    db: &Client,
    country: &str,
    started: Timestamp,
    why: &'static str,
) -> Result<()> {
    let kept = db
        .execute(
            "UPDATE nabradio_directory SET copied_at = $1 WHERE country = $2 AND copied_at < $1",
            &[&started, &country],
        )
        .await?;
    if kept > 0 {
        tracing::warn!(country, kept, why, "radio directory: radios of before kept");
    }
    Ok(())
}

/// The radios of a country, written or updated by their address, with the
/// words to search them, in one statement.
async fn save_country(
    db: &Client,
    country: &str,
    stations: Vec<Station>,
    started: Timestamp,
) -> Result<()> {
    if stations.is_empty() {
        return Ok(());
    }
    let mut columns: [Vec<String>; 5] = Default::default();
    let mut themes = Vec::with_capacity(stations.len());
    for station in stations {
        let genres = station.genres.join(", ");
        let words = search_words(&format!("{} {}", station.name, station.genres.join(" ")));
        let [urls, names, genres_texts, words_texts, name_words] = &mut columns;
        genres_texts.push(genres.chars().take(MAX_GENRES_TEXT).collect());
        words_texts.push(words.join(" "));
        name_words.push(search_words(&station.name).join(" "));
        themes.push(themes_of(station.genres.iter().map(String::as_str)));
        urls.push(station.url);
        names.push(station.name);
    }
    let [urls, names, genres, words, name_words] = &columns;
    db.execute(
        "INSERT INTO nabradio_directory \
         (url, name, country, genres, themes, words, name_words, copied_at) \
         SELECT r.url, r.name, $1::text, r.genres, r.themes, r.words, r.name_words, $2::timestamptz \
         FROM unnest($3::text[], $4::text[], $5::text[], $6::int4[], $7::text[], $8::text[]) \
         AS r(url, name, genres, themes, words, name_words) \
         ON CONFLICT (url) DO UPDATE SET name = EXCLUDED.name, country = EXCLUDED.country, \
         genres = EXCLUDED.genres, themes = EXCLUDED.themes, words = EXCLUDED.words, \
         name_words = EXCLUDED.name_words, copied_at = EXCLUDED.copied_at",
        &[
            &country,
            &started,
            urls,
            names,
            genres,
            &themes,
            words,
            name_words,
        ],
    )
    .await?;
    Ok(())
}

/// The end of a copy: the radios it did not see removed, the next copy in
/// a month. A copy that found fewer than `min_radios` removes nothing and
/// is tried again the next day.
async fn finish(db: &Client, min_radios: i64, started: Timestamp, now: Timestamp) -> Result<Next> {
    let found: i64 = db
        .query_one(
            "SELECT count(*) FROM nabradio_directory WHERE copied_at >= $1",
            &[&started],
        )
        .await?
        .try_get(0)?;
    if found < min_radios {
        tracing::warn!(
            found,
            "radio directory: almost nothing found, the directory kept"
        );
        db.execute(
            "UPDATE nabradio_directory_config SET copy_offset = NULL, copy_started_at = NULL, \
             next_update_at = $1, copy_error = $2 WHERE id = 1",
            &[&(now + RETRY_LATER), &Problem::Unusable.code()],
        )
        .await?;
        return Ok(Next::Again);
    }
    db.execute(
        "DELETE FROM nabradio_directory WHERE copied_at < $1",
        &[&started],
    )
    .await?;
    let next = next_update(started, UPDATE_EVERY, fastrand::i64(UPDATE_SECONDS));
    db.execute(
        "UPDATE nabradio_directory_config SET copy_offset = NULL, copy_started_at = NULL, \
         copied_at = $1, next_update_at = $2, copy_error = '' WHERE id = 1",
        &[&started, &next],
    )
    .await?;
    tracing::info!(found, "radio directory: copied, next copy at {next}");
    Ok(Next::Again)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap_or_default()
    }

    #[test]
    fn countries_in_order() {
        let french = countries("fr_FR");
        assert_eq!(french[0], "fr");
        assert_eq!(french.len(), COUNTRIES.len());
        assert_eq!(french.iter().filter(|code| **code == "fr").count(), 1);
        assert_eq!(countries("en_US")[0], "us");
        // No country, or an unknown one: the alphabet.
        assert_eq!(countries("fr"), COUNTRIES);
        assert_eq!(countries("eo_ZZ"), COUNTRIES);
        assert_eq!(countries(""), COUNTRIES);
    }

    #[test]
    fn playlist_of_iprd() {
        let text = "\u{FEFF}#EXTM3U\r\n\
            #EXTINF:-1 tvg-logo=\"https://logo.example.org/a,b.png\" group-title=\"jazz;blues\",FIP Jazz\r\n\
            https://icecast.example.org/fipjazz-midfi.mp3\r\n\
            #EXTINF:-1 group-title=\"Hits,Pop\",  Radio\u{202E} Rock , 2 \n\
            http://192.0.2.1:8052/stream/;.mp3\n\
            #EXTINF:-1 group-title=\"news\",FIP HLS\n\
            https://stream.example.org/fip/fip.m3u8?id=radiofrance\n\
            #EXTINF:-1,Sans genre\n\
            \n\
            # a comment between the two\n\
            https://example.org/sans-genre\n\
            #EXTINF:-1,Doublon\n\
            https://icecast.example.org/fipjazz-midfi.mp3\n\
            https://orphan.example.org/no-extinf.mp3\n\
            #EXTINF:-1,Mauvaise adresse\n\
            ftp://example.org/x.mp3\n\
            #EXTINF:-1 group-title=\"a\"\n\
            https://example.org/no-name.mp3\n\
            #EXTINF:-1,\u{200B}\n\
            https://example.org/invisible-name.mp3\n";
        let stations = parse_playlist(text);
        let station = |name: &str, url: &str, genres: &[&str]| Station {
            name: name.to_owned(),
            url: url.to_owned(),
            genres: genres.iter().map(|genre| (*genre).to_owned()).collect(),
        };
        assert_eq!(
            stations,
            [
                station(
                    "FIP Jazz",
                    "https://icecast.example.org/fipjazz-midfi.mp3",
                    &["jazz", "blues"]
                ),
                station(
                    "Radio Rock , 2",
                    "http://192.0.2.1:8052/stream/;.mp3",
                    &["Hits", "Pop"]
                ),
                station("Sans genre", "https://example.org/sans-genre", &[]),
            ]
        );
    }

    /// A comma between quotes is not the one before the name; quotes not
    /// closed give no radio.
    #[test]
    fn playlist_quotes_and_commas() {
        let text = "#EXTINF:-1 tvg-name=\"a,b\" group-title=\"x\",Radio \"Best\", Paris\n\
                    https://example.org/best.mp3\n\
                    #EXTINF:-1 tvg-name=\"a,b group-title=x,Ouverte\n\
                    https://example.org/open.mp3\n";
        let stations = parse_playlist(text);
        assert_eq!(stations.len(), 1, "{stations:?}");
        assert_eq!(stations[0].name, "Radio \"Best\", Paris");
        assert_eq!(stations[0].genres, ["x"]);
    }

    #[test]
    fn playlist_bounds() {
        // A line too long is skipped, with the address after it.
        let long = format!(
            "#EXTINF:-1 group-title=\"{}\",Long\nhttps://example.org/long.mp3\n\
             #EXTINF:-1,Court\nhttps://example.org/court.mp3\n",
            "a".repeat(MAX_LINE)
        );
        let names: Vec<String> = parse_playlist(&long).into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["Court"]);
        // MAX_PER_COUNTRY radios at most; genres bounded in number and length.
        let many: String = (0..MAX_PER_COUNTRY + 10)
            .map(|n| format!("#EXTINF:-1,R{n}\nhttps://example.org/{n}.mp3\n"))
            .collect();
        assert_eq!(parse_playlist(&many).len(), MAX_PER_COUNTRY);
        let genres = format!(
            "#EXTINF:-1 group-title=\"{};{}\",G\nhttps://example.org/g.mp3\n",
            "x".repeat(100),
            "a;".repeat(20)
        );
        let station = &parse_playlist(&genres)[0];
        assert_eq!(station.genres.len(), MAX_GENRES);
        assert_eq!(station.genres[0].chars().count(), MAX_GENRE);
        // Not a playlist: nothing, without a panic.
        assert!(parse_playlist("<html><body>Not found</body></html>").is_empty());
        assert!(parse_playlist("").is_empty());
        assert!(parse_playlist("#EXTINF:-1 group-title=\"open,quote").is_empty());
    }

    #[test]
    fn what_the_copy_does() {
        let now = at("2026-12-28T10:00:00Z");
        assert_eq!(copy_now(&Config::default(), now), CopyStep::Idle);
        let asked = Config {
            update_asked: true,
            ..Config::default()
        };
        assert_eq!(copy_now(&asked, now), CopyStep::Start);
        let under_way = Config {
            update_asked: true,
            copy_offset: Some(12),
            copy_started_at: Some(now),
            next_update_at: None,
        };
        assert_eq!(
            copy_now(&under_way, now),
            CopyStep::Country {
                offset: 12,
                started: now
            }
        );
        let later = at("2027-01-27T03:00:00Z");
        let copied = Config {
            next_update_at: Some(later),
            ..Config::default()
        };
        assert_eq!(copy_now(&copied, now), CopyStep::WaitUntil(later));
        assert_eq!(copy_now(&copied, later), CopyStep::Start);
        // Asked before its month: at once.
        let asked_early = Config {
            update_asked: true,
            ..copied
        };
        assert_eq!(copy_now(&asked_early, now), CopyStep::Start);
    }

    async fn database(name: &str) -> Result<Client> {
        let db = crate::testdb::scratch_database(name).await?;
        db.batch_execute("UPDATE nabd_config SET locale = 'fr_FR' WHERE id = 1")
            .await?;
        Ok(db)
    }

    async fn count(db: &Client, query: &str) -> Result<i64> {
        Ok(db.query_one(query, &[]).await?.try_get(0)?)
    }

    /// A fake IPRD: `fr` and `be` have playlists, `de` fails
    /// `de_failures` times (503), the others are not there (404); the
    /// requests kept.
    async fn fake_iprd(
        fr: String,
        de_failures: usize,
    ) -> Result<(String, tokio::sync::mpsc::UnboundedReceiver<String>)> {
        use axum::extract::Path;
        use axum::http::StatusCode;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let (sender, requests) = tokio::sync::mpsc::unbounded_channel();
        let failures = Arc::new(AtomicUsize::new(0));
        let routes = axum::Router::new().route(
            "/by_country/{file}",
            axum::routing::get(move |Path(file): Path<String>| {
                let (sender, failures, fr) = (sender.clone(), Arc::clone(&failures), fr.clone());
                async move {
                    let _ = sender.send(file.clone());
                    match file.as_str() {
                        "fr.m3u" => (StatusCode::OK, fr),
                        "be.m3u" => (
                            StatusCode::OK,
                            "#EXTM3U\n#EXTINF:-1 group-title=\"news\",Bruxelles\n\
                             https://be.example.org/live.mp3\n"
                                .to_owned(),
                        ),
                        "de.m3u" if failures.fetch_add(1, Ordering::SeqCst) < de_failures => {
                            (StatusCode::SERVICE_UNAVAILABLE, String::new())
                        }
                        _ => (StatusCode::NOT_FOUND, "<html>404</html>".to_owned()),
                    }
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let base = format!("http://{}/by_country/", listener.local_addr()?);
        tokio::spawn(async move { axum::serve(listener, routes).await });
        Ok((base, requests))
    }

    /// The copy row: its error, and whether a copy is under way.
    async fn copy_error(db: &Client) -> Result<(String, bool)> {
        let row = db
            .query_one(
                "SELECT copy_error, copy_offset IS NOT NULL FROM nabradio_directory_config",
                &[],
            )
            .await?;
        Ok((row.try_get(0)?, row.try_get(1)?))
    }

    /// The names of the directory, in order.
    async fn names(db: &Client) -> Result<Vec<String>> {
        Ok(db
            .query("SELECT name FROM nabradio_directory ORDER BY name", &[])
            .await?
            .iter()
            .map(|row| row.try_get(0))
            .collect::<Result<_, _>>()?)
    }

    /// The copy: nothing before the page asks; the country of the
    /// interface first; a failure tried again from the same country; the
    /// radios gone removed at the end only, the others updated with the
    /// same id; a copy that finds almost nothing keeps the directory.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
    async fn copy_of_the_directory_postgres() -> Result<()> {
        let db = database("nabz_test_annuaire_copie").await?;
        let now = at("2026-12-28T10:00:00Z");
        let full = 1024 * 1024 * 1024;
        let fr = "#EXTM3U\n\
            #EXTINF:-1 group-title=\"jazz;blues\",FIP Jazz\n\
            https://fip.example.org/jazz.mp3\n\
            #EXTINF:-1 group-title=\"Classic Rock\",Rock Été\n\
            https://rock.example.org/live\n"
            .to_owned();
        let (base, mut requests) = fake_iprd(fr, 1).await?;
        let mut directory = Directory::at(&base, Duration::ZERO, 2)?;
        // Never asked: nothing.
        assert_eq!(step(&db, &mut directory, full, now).await?, Next::Idle);
        // A radio of an older copy, gone from IPRD; FIP Jazz already there
        // (its id kept).
        db.batch_execute(
            "INSERT INTO nabradio_directory (url, name, country, genres, themes, words, \
             name_words, copied_at) VALUES \
             ('https://gone.example.org/a.mp3', 'Partie', 'fr', '', 0, 'partie', 'partie', \
              '2026-11-01T00:00:00Z'), \
             ('https://fip.example.org/jazz.mp3', 'FIP', 'fr', '', 0, 'fip', 'fip', \
              '2026-11-01T00:00:00Z'); \
             UPDATE nabradio_directory_config SET update_asked = true",
        )
        .await?;
        let fip_id = count(
            &db,
            "SELECT id::bigint FROM nabradio_directory WHERE name = 'FIP'",
        )
        .await?;
        // The SD card full: the problem said, nothing asked.
        assert_eq!(step(&db, &mut directory, 1024, now).await?, Next::Failed);
        assert_eq!(
            count(
                &db,
                "SELECT count(*) FROM nabradio_directory_config WHERE copy_error = 'storage'"
            )
            .await?,
            1
        );
        // France first, at once searchable.
        assert_eq!(step(&db, &mut directory, full, now).await?, Next::Again);
        assert_eq!(requests.recv().await.as_deref(), Some("fr.m3u"));
        let row = db
            .query_one(
                "SELECT id, name, genres, themes, words, name_words FROM nabradio_directory \
                 WHERE url = 'https://fip.example.org/jazz.mp3'",
                &[],
            )
            .await?;
        assert_eq!(i64::from(row.try_get::<_, i32>(0)?), fip_id);
        assert_eq!(row.try_get::<_, String>(1)?, "FIP Jazz");
        assert_eq!(row.try_get::<_, String>(2)?, "jazz, blues");
        let jazz = nabweb_settings::radios::theme("jazz").map_or(0, |theme| theme.bit());
        assert_eq!(row.try_get::<_, i32>(3)?, jazz);
        assert_eq!(row.try_get::<_, String>(4)?, "fip jazz jazz blues");
        assert_eq!(row.try_get::<_, String>(5)?, "fip jazz");
        assert_eq!(
            count(
                &db,
                "SELECT count(*) FROM nabradio_directory WHERE name_words = 'rock ete'"
            )
            .await?,
            1
        );
        // The rest, in the order of the alphabet: Germany fails once,
        // tried again from Germany.
        let (mut steps, mut failed) = (0, false);
        loop {
            steps += 1;
            assert!(steps < 2 * COUNTRIES.len(), "the copy never ends");
            match step(&db, &mut directory, full, now).await? {
                Next::Again => {
                    // The error said no longer once the copy goes on.
                    if std::mem::take(&mut failed) {
                        assert_eq!(copy_error(&db).await?, (String::new(), true));
                    }
                }
                Next::Failed => {
                    failed = true;
                    assert_eq!(copy_error(&db).await?, ("unreachable".to_owned(), true));
                    // The directory of before still there meanwhile.
                    assert_eq!(
                        count(
                            &db,
                            "SELECT count(*) FROM nabradio_directory WHERE name = 'Partie'"
                        )
                        .await?,
                        1
                    );
                }
                Next::Idle | Next::Until(_) => break,
            }
        }
        let mut asked = Vec::new();
        while let Ok(file) = requests.try_recv() {
            asked.push(file);
        }
        assert_eq!(asked.iter().filter(|file| *file == "de.m3u").count(), 2);
        assert_eq!(asked.iter().filter(|file| *file == "fr.m3u").count(), 0);
        assert_eq!(asked.len(), COUNTRIES.len());
        // Finished: the radio gone removed; the next copy in a month.
        assert_eq!(names(&db).await?, ["Bruxelles", "FIP Jazz", "Rock Été"]);
        let row = db
            .query_one(
                "SELECT copy_offset, copied_at, next_update_at, copy_error, update_asked \
                 FROM nabradio_directory_config",
                &[],
            )
            .await?;
        assert_eq!(row.try_get::<_, Option<i32>>(0)?, None);
        assert_eq!(row.try_get::<_, Option<Timestamp>>(1)?, Some(now));
        let next: Timestamp = row.try_get(2)?;
        assert!(next >= now + SignedDuration::from_hours(29 * 24), "{next}");
        assert!(next <= now + SignedDuration::from_hours(31 * 24), "{next}");
        assert_eq!(row.try_get::<_, String>(3)?, "");
        assert!(!row.try_get::<_, bool>(4)?);
        // A copy that finds almost nothing: the directory kept, tried
        // again the next day.
        let mut strict = Directory::at(&base, Duration::ZERO, 1000)?;
        db.batch_execute("UPDATE nabradio_directory_config SET update_asked = true")
            .await?;
        let later = at("2026-12-29T10:00:00Z");
        let mut steps = 0;
        while step(&db, &mut strict, full, later).await? != Next::Until(later + RETRY_LATER) {
            steps += 1;
            assert!(steps < 2 * COUNTRIES.len(), "the copy never ends");
        }
        assert_eq!(
            count(&db, "SELECT count(*) FROM nabradio_directory").await?,
            3
        );
        let row = db
            .query_one(
                "SELECT copied_at, copy_error, copy_offset FROM nabradio_directory_config",
                &[],
            )
            .await?;
        assert_eq!(row.try_get::<_, Option<Timestamp>>(0)?, Some(now));
        assert_eq!(row.try_get::<_, String>(1)?, "unusable");
        assert_eq!(row.try_get::<_, Option<i32>>(2)?, None);
        Ok(())
    }

    /// A country IPRD always fails (503) is skipped after MAX_FAILURES
    /// tries: the copy ends, and keeps its radios of before, as those of a
    /// country IPRD no longer gives (404).
    #[tokio::test]
    #[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
    async fn a_country_always_failing_is_skipped_postgres() -> Result<()> {
        let db = database("nabz_test_annuaire_saute").await?;
        let now = at("2026-12-28T10:00:00Z");
        let full = 1024 * 1024 * 1024;
        let fr = "#EXTINF:-1,FIP\nhttps://fip.example.org/live.mp3\n".to_owned();
        let (base, _requests) = fake_iprd(fr, usize::MAX).await?;
        let mut directory = Directory::at(&base, Duration::ZERO, 2)?;
        db.batch_execute(
            "INSERT INTO nabradio_directory (url, name, country, genres, themes, words, \
             name_words, copied_at) VALUES \
             ('https://de.example.org/a.mp3', 'Berlin', 'de', '', 0, 'berlin', 'berlin', \
              '2026-11-01T00:00:00Z'), \
             ('https://it.example.org/a.mp3', 'Roma', 'it', '', 0, 'roma', 'roma', \
              '2026-11-01T00:00:00Z'), \
             ('https://fr.example.org/gone.mp3', 'Partie', 'fr', '', 0, 'partie', 'partie', \
              '2026-11-01T00:00:00Z'); \
             UPDATE nabradio_directory_config SET update_asked = true",
        )
        .await?;
        let (mut steps, mut failures) = (0, 0);
        loop {
            steps += 1;
            assert!(steps < 2 * COUNTRIES.len(), "the copy never ends");
            match step(&db, &mut directory, full, now).await? {
                Next::Again => {}
                Next::Failed => failures += 1,
                Next::Idle | Next::Until(_) => break,
            }
        }
        assert_eq!(failures, MAX_FAILURES - 1);
        assert_eq!(names(&db).await?, ["Berlin", "Bruxelles", "FIP", "Roma"]);
        assert_eq!(copy_error(&db).await?, (String::new(), false));
        Ok(())
    }

    /// A playlist longer than MAX_PLAYLIST_BYTES: the radios of its start
    /// kept, without the last address, cut.
    #[tokio::test]
    async fn a_country_too_large_keeps_its_first_part() -> Result<()> {
        let entry = |n: usize| {
            format!(
                "#EXTINF:-1,Radio {n:05}\nhttps://example.org/{n:05}/{}.mp3\n",
                "a".repeat(400)
            )
        };
        let (length, url_start) = (entry(0).len(), entry(0).find('\n').unwrap_or(0) + 1);
        // A first line of this length puts the end of what is read in the
        // middle of an address.
        let middle = url_start + (length - url_start) / 2;
        let mut first = (MAX_PLAYLIST_BYTES - middle) % length;
        if first < 2 {
            first += length;
        }
        let mut body = format!("#{}\n", "x".repeat(first - 2));
        let whole = (MAX_PLAYLIST_BYTES - first) / length;
        for n in 0..=whole + 2 {
            body.push_str(&entry(n));
        }
        let url = crate::http::tests::serve(body.into_bytes(), true).await?;
        let mut directory = Directory::at(&url, Duration::ZERO, 2)?;
        let text = directory
            .playlist("us")
            .await
            .map_err(|failure| anyhow::anyhow!(failure.detail))?
            .unwrap_or_default();
        let stations = parse_playlist(&text);
        assert_eq!(stations.len(), whole);
        assert!(stations.iter().all(|station| station.url.ends_with(".mp3")));
        // Whole, or invalid UTF-8: as it is, replaced.
        assert_eq!(playlist_text(b"a\nb".to_vec(), 10), "a\nb");
        assert_eq!(playlist_text(b"a\nb\xFF".to_vec(), 10), "a\nb\u{FFFD}");
        assert_eq!(playlist_text(b"a\nbcd".to_vec(), 5), "a\n");
        assert_eq!(playlist_text(b"abcde".to_vec(), 5), "");
        Ok(())
    }

    /// The client of IPRD follows no redirection home (`internet_only`).
    #[tokio::test]
    async fn directory_client_refuses_a_redirection_home() -> Result<()> {
        let url = crate::http::tests::serve_answer(
            b"HTTP/1.1 302 Found\r\nLocation: https://10.0.2.1/fr.m3u\r\nContent-Length: 0\r\n\r\n"
                .to_vec(),
        )
        .await?;
        let mut directory = Directory::at(&url, Duration::ZERO, 2)?;
        let answer =
            tokio::time::timeout(Duration::from_secs(10), directory.playlist("fr")).await?;
        assert!(
            answer.as_ref().is_err_and(|failure| !failure.answered),
            "{answer:?}"
        );
        Ok(())
    }
}
