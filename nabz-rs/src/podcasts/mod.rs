//! Podcasts (pynab #22): the Podcasts card (nabweb-rs) subscribes the
//! rabbit to RSS feeds; nabz reads them every hour (and when a card is
//! saved), downloads the latest episode of each one (mp3, AAC, Ogg Vorbis or
//! FLAC, bounded in size, in place of the one before), and shows a new one
//! on the LEDs until it is listened to. An episode is played by a tag of the
//! application nabpodcastd, by /podcast (Telegram) or by Home Assistant
//! (MQTT): `actions::podcast`; played to its end, it is listened to.
//!
//! Tables nabpodcastd_config and nabpodcastd_feed (migration 0004_podcasts
//! of nabweb-rs); episodes in EPISODES_DIR (a folder of nabz, the only one
//! of the data directory it may write). A check writes on the card the
//! code of the problem met (`Problem::code`), which nabweb-rs translates.
//! A feed typed by the owner may be on the local network, never the rabbit
//! itself; one received from the family (`elsewhere`, migration
//! 0021_tag_offers) is read by the Internet only, as every episode.

pub mod feed;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::time::Instant;
use tokio_postgres::Client;

use crate::nabd::{self, Event, Nabd};
use crate::services::{data_path, wait_or_reload};

/// The episodes, one per feed (`<feed id>.<extension>`), under
/// [`DATA_DIR`](crate::services::DATA_DIR), as resources of nabd.
pub const EPISODES_DIR: &str = "nabpodcastd/sounds/nabpodcastd/episodes";
const EPISODES_RESOURCE: &str = "nabpodcastd/episodes";
const CHECK_EVERY: Duration = Duration::from_secs(3600);
const FIRST_CHECK: Duration = Duration::from_secs(60);
/// Only the start of a feed is read: its latest episode comes first.
const MAX_FEED_BYTES: usize = 2 * 1024 * 1024;
const MAX_EPISODE_BYTES: u64 = 200 * 1024 * 1024;
/// Free space left on the SD card once an episode has replaced the one
/// before.
const KEEP_FREE_BYTES: u64 = 500 * 1024 * 1024;
/// Free space never used, even while the new episode and the one it
/// replaces are both on the SD card.
const MIN_FREE_BYTES: u64 = 100 * 1024 * 1024;
const FEED_TIMEOUT: Duration = Duration::from_secs(30);
const EPISODE_TIMEOUT: Duration = Duration::from_secs(1800);
/// After a failed download, the same episode waits 1, 2, 4… hours before
/// it is tried again, at most RETRY_AT_MOST.
const RETRY_AFTER: Duration = Duration::from_secs(3600);
const RETRY_AT_MOST: Duration = Duration::from_secs(24 * 3600);
/// request_id of a played episode: `podcast-<feed id>-<episode mark>`.
const PLAYED_PREFIX: &str = "podcast-";
/// Length of the mark of an episode (hexadecimal SHA-256 of its guid).
const MARK_LENGTH: usize = 8;
/// Bytes kept from the start of an episode, to check its format.
const HEAD_BYTES: usize = 64;
const INFO_ID: &str = "nabpodcastd";

/// A feed of the card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feed {
    pub id: i32,
    pub name: String,
    pub url: String,
    pub episode_guid: String,
    /// Name of the downloaded episode in EPISODES_DIR (empty: none).
    pub episode_file: String,
    /// Received from the family (1.16): its feed read by the Internet only.
    pub elsewhere: bool,
}

impl Feed {
    /// The downloaded episode, if its file is there.
    pub async fn episode(&self) -> Option<PathBuf> {
        let path = episode_file(&self.episode_file)?;
        let metadata = tokio::fs::metadata(&path).await.ok()?;
        metadata.is_file().then_some(path)
    }
}

pub async fn feeds(db: &Client) -> Result<Vec<Feed>> {
    let rows = db
        .query(
            "SELECT id, name, url, episode_guid, episode_file, elsewhere \
             FROM nabpodcastd_feed ORDER BY name",
            &[],
        )
        .await?;
    rows.iter()
        .map(|row| {
            Ok(Feed {
                id: row.try_get(0)?,
                name: row.try_get(1)?,
                url: row.try_get(2)?,
                episode_guid: row.try_get(3)?,
                episode_file: row.try_get(4)?,
                elsewhere: row.try_get(5)?,
            })
        })
        .collect()
}

/// The path of an episode's file: a name written by nabz,
/// `<feed id>.<extension>`, and nothing else (the table can be written by
/// nabweb too: no path leaves the folder).
pub fn episode_file(file: &str) -> Option<PathBuf> {
    let (id, extension) = file.split_once('.')?;
    let valid = !id.is_empty()
        && id.bytes().all(|byte| byte.is_ascii_digit())
        && feed::EXTENSIONS.contains(&extension);
    valid.then(|| data_path(EPISODES_DIR).join(file))
}

/// The mark of an episode in the request_id that plays it: the end of a
/// play counts for this episode only, not for one downloaded meanwhile.
fn episode_mark(guid: &str) -> String {
    crate::mqtt::topics::digest(&[guid], MARK_LENGTH)
}

/// The command that plays an episode, the `file` of a feed (played to its
/// end: listened to).
pub fn play_packet(feed_id: i32, file: &str, guid: &str, expiration: &str) -> Value {
    json!({
        "type": "command",
        "sequence": [{"audio": [format!("{EPISODES_RESOURCE}/{file}")]}],
        "expiration": expiration,
        "request_id": format!("{PLAYED_PREFIX}{feed_id}-{}", episode_mark(guid)),
    })
}

/// The feed and the episode mark of a played episode's request_id.
fn played_episode(request_id: &str) -> Option<(i32, &str)> {
    let (feed, mark) = request_id.strip_prefix(PLAYED_PREFIX)?.split_once('-')?;
    Some((feed.parse().ok()?, mark))
}

/// The problem met by the last check of a feed. Its code is written on the
/// card (column `error`), which translates it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// The feed could not be downloaded.
    FeedUnreachable,
    /// Not an RSS feed.
    NotRss,
    /// No episode with an audio file.
    NoAudio,
    /// The latest episode is in a format the rabbit cannot play.
    Unsupported,
    /// The feed leads to the rabbit itself, or, received from the family,
    /// to the local network.
    FeedLocal,
    /// The episode could not be downloaded.
    EpisodeUnreachable,
    /// The episode is on the local network, which a feed must not reach.
    LocalAddress,
    /// The episode is too large, or the SD card too full.
    TooLarge,
    /// What was downloaded is not audio (a web page…).
    NotAudio,
    /// The episode is in Opus, which the rabbit cannot play.
    Opus,
    /// Writing on the SD card failed.
    Storage,
}

impl Problem {
    /// The code written on the card (msgids in nabweb-rs, pages/podcasts.rs).
    pub fn code(self) -> &'static str {
        match self {
            Self::FeedUnreachable => "feed-unreachable",
            Self::FeedLocal => "feed-local",
            Self::NotRss => "not-rss",
            Self::NoAudio => "no-audio",
            Self::Unsupported => "unsupported",
            Self::EpisodeUnreachable => "episode-unreachable",
            Self::LocalAddress => "local-address",
            Self::TooLarge => "too-large",
            Self::NotAudio => "not-audio",
            Self::Opus => "opus",
            Self::Storage => "storage",
        }
    }
}

/// A problem, with what the log says of it.
#[derive(Debug)]
struct Failure {
    problem: Problem,
    detail: String,
}

impl Failure {
    fn new(problem: Problem, detail: impl std::fmt::Display) -> Self {
        Self {
            problem,
            detail: detail.to_string(),
        }
    }

    /// A failed request (its URL left out: it may hold a secret); a refused
    /// address of the local network is the problem `local`.
    fn http(problem: Problem, local: Problem, error: reqwest::Error) -> Self {
        let problem = if crate::http::is_local_address(&error) {
            local
        } else {
            problem
        };
        Self::new(problem, error.without_url())
    }
}

/// Free bytes of the file system of `path` (statvfs, off the async loop).
pub(crate) async fn free_bytes(path: &Path) -> u64 {
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || {
        let stats = rustix::fs::statvfs(&path).ok()?;
        Some(stats.f_bavail.saturating_mul(stats.f_frsize))
    })
    .await
    .ok()
    .flatten()
    .unwrap_or(0)
}

/// Bytes a new episode may take: what is free plus the episode it replaces,
/// keeping KEEP_FREE_BYTES once that one is gone, and MIN_FREE_BYTES while
/// both are there; at most MAX_EPISODE_BYTES.
fn room(free: u64, replaced: u64) -> u64 {
    free.saturating_add(replaced)
        .saturating_sub(KEEP_FREE_BYTES)
        .min(free.saturating_sub(MIN_FREE_BYTES))
        .min(MAX_EPISODE_BYTES)
}

/// An Ogg file holding Opus: its first page carries `OpusHead`.
fn is_ogg_opus(head: &[u8]) -> bool {
    head.starts_with(b"OggS") && head.windows(8).any(|window| window == b"OpusHead")
}

/// The start of an audio file of the formats played: ID3 tag or mp3/ADTS
/// frame, MP4 (`ftyp`), Ogg or FLAC. A web page (captive portal, expired
/// link) is not.
fn is_audio(head: &[u8]) -> bool {
    head.starts_with(b"ID3")
        || head.starts_with(b"OggS")
        || head.starts_with(b"fLaC")
        || head.get(4..8) == Some(b"ftyp".as_slice())
        || matches!(head, [0xFF, second, ..] if second & 0xE0 == 0xE0)
}

/// A content type that is not audio, whatever the bytes say.
fn is_text(content_type: &str) -> bool {
    let content_type = content_type.to_lowercase();
    content_type.starts_with("text/")
        || ["html", "xml", "json"]
            .iter()
            .any(|kind| content_type.contains(kind))
}

/// Downloads `url` to `path` (through `<id>.part`), at most `room` bytes;
/// never in memory. The episode must be audio, and not Opus.
async fn download(
    http: &reqwest::Client,
    url: &str,
    path: &Path,
    room: u64,
) -> Result<(), Failure> {
    let mut response = http
        .get(url)
        .timeout(EPISODE_TIMEOUT)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| {
            Failure::http(Problem::EpisodeUnreachable, Problem::LocalAddress, error)
        })?;
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    if is_text(content_type) {
        return Err(Failure::new(Problem::NotAudio, content_type));
    }
    let partial = path.with_extension("part");
    let written = async {
        let file = tokio::fs::File::create(&partial)
            .await
            .map_err(|error| Failure::new(Problem::Storage, error))?;
        // Large writes: one call off the async loop per 256 KiB, not per
        // chunk of the network.
        let mut file = tokio::io::BufWriter::with_capacity(256 * 1024, file);
        let mut head: Vec<u8> = Vec::new();
        nabhttp::copy_limited(&mut response, room, &mut file, |chunk| {
            if head.len() < HEAD_BYTES {
                head.extend(chunk.iter().take(HEAD_BYTES - head.len()));
            }
        })
        .await
        .map_err(|error| match error {
            nabhttp::CopyError::Body(crate::http::BodyError::TooLarge) => {
                Failure::new(Problem::TooLarge, "length")
            }
            nabhttp::CopyError::Body(error) => Failure::new(Problem::EpisodeUnreachable, error),
            nabhttp::CopyError::Write(error) => Failure::new(Problem::Storage, error),
        })?;
        if is_ogg_opus(&head) {
            return Err(Failure::new(Problem::Opus, "OpusHead"));
        }
        if !is_audio(&head) {
            return Err(Failure::new(Problem::NotAudio, "start of the file"));
        }
        file.get_ref()
            .sync_all()
            .await
            .map_err(|error| Failure::new(Problem::Storage, error))?;
        Ok(())
    }
    .await;
    if let Err(failure) = written {
        let _ = tokio::fs::remove_file(&partial).await;
        return Err(failure);
    }
    tokio::fs::rename(&partial, path)
        .await
        .map_err(|error| Failure::new(Problem::Storage, error))
}

/// The latest episode of a feed (the start of the feed only is read), by
/// `http`, its address refused if `refused` (an address written as such is
/// not resolved: [`Clients::of`]).
async fn latest(
    http: &reqwest::Client,
    refused: fn(&reqwest::Url) -> bool,
    url: &str,
) -> Result<feed::Episode, Failure> {
    let parsed =
        reqwest::Url::parse(url).map_err(|error| Failure::new(Problem::FeedUnreachable, error))?;
    if refused(&parsed) {
        return Err(Failure::new(Problem::FeedLocal, "literal address"));
    }
    let mut response = http
        .get(parsed)
        .timeout(FEED_TIMEOUT)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| Failure::http(Problem::FeedUnreachable, Problem::FeedLocal, error))?;
    let body = crate::http::read_prefix(&mut response, MAX_FEED_BYTES)
        .await
        .map_err(|error| Failure::new(Problem::FeedUnreachable, error))?;
    feed::latest(&feed::text(&body)).map_err(|why| match why {
        feed::NoEpisode::Unreadable => Failure::new(Problem::NotRss, "not an RSS feed"),
        feed::NoEpisode::Empty => Failure::new(Problem::NoAudio, "no episode with audio"),
        feed::NoEpisode::Unsupported => Failure::new(Problem::Unsupported, "format"),
    })
}

/// An episode whose download failed, waiting before it is tried again.
struct Retry {
    guid: String,
    failures: u32,
    after: Instant,
    problem: Problem,
}

/// The episodes waiting after a failure, by feed: a large episode, or one
/// the rabbit refuses, is not downloaded again every hour.
#[derive(Default)]
struct Retries(HashMap<i32, Retry>);

impl Retries {
    /// Err(the problem met) while this episode of this feed waits.
    fn allowed(&self, feed: i32, guid: &str) -> Result<(), Failure> {
        match self.0.get(&feed) {
            Some(retry) if retry.guid == guid && Instant::now() < retry.after => Err(Failure::new(
                retry.problem,
                "waiting before trying this episode again",
            )),
            _ => Ok(()),
        }
    }

    fn failed(&mut self, feed: i32, guid: &str, problem: Problem) {
        let failures = match self.0.get(&feed) {
            Some(retry) if retry.guid == guid => retry.failures.saturating_add(1),
            _ => 1,
        };
        let wait = RETRY_AFTER
            .saturating_mul(1 << failures.saturating_sub(1).min(5))
            .min(RETRY_AT_MOST);
        self.0.insert(
            feed,
            Retry {
                guid: guid.to_owned(),
                failures,
                after: Instant::now() + wait,
                problem,
            },
        );
    }
}

/// HTTP clients: the feeds typed by the owner (the local network allowed,
/// never the rabbit itself) and the addresses given by a third party (the
/// episodes, the feeds received from the family: the Internet only).
struct Clients {
    feeds: reqwest::Client,
    internet: reqwest::Client,
}

impl Clients {
    fn new() -> reqwest::Result<Clients> {
        Ok(Clients {
            feeds: crate::http::never_the_rabbit()?,
            internet: crate::http::internet_only()?,
        })
    }

    /// The client of a feed, and the rule of its address written as such.
    fn of(&self, feed: &Feed) -> (&reqwest::Client, fn(&reqwest::Url) -> bool) {
        if feed.elsewhere {
            (&self.internet, crate::http::is_local_literal)
        } else {
            (&self.feeds, crate::http::is_rabbit_literal)
        }
    }
}

/// One feed: the name of its episode's file once checked (the new one, or
/// the one before).
async fn check(
    db: &Client,
    clients: &Clients,
    folder: &Path,
    feed: &Feed,
    retries: &mut Retries,
) -> Result<String, Failure> {
    let current = feed.episode().await;
    if current.is_none() && !feed.episode_file.is_empty() {
        // Its file is gone: the card and the LEDs must not count on it.
        db.execute(
            "UPDATE nabpodcastd_feed SET episode_file = '' WHERE id = $1",
            &[&feed.id],
        )
        .await
        .map_err(|error| Failure::new(Problem::Storage, error))?;
    }
    let (http, refused) = clients.of(feed);
    let episode = latest(http, refused, &feed.url).await?;
    if episode.guid == feed.episode_guid && current.is_some() {
        return Ok(feed.episode_file.clone());
    }
    retries.allowed(feed.id, &episode.guid)?;
    let downloaded = async {
        let url = reqwest::Url::parse(&episode.url)
            .map_err(|error| Failure::new(Problem::EpisodeUnreachable, error))?;
        if crate::http::is_local_literal(&url) {
            return Err(Failure::new(Problem::LocalAddress, "literal address"));
        }
        let replaced = match &current {
            Some(path) => tokio::fs::metadata(path).await.map_or(0, |data| data.len()),
            None => 0,
        };
        let file = format!("{}.{}", feed.id, episode.extension);
        let room = room(free_bytes(folder).await, replaced);
        download(&clients.internet, &episode.url, &folder.join(&file), room).await?;
        Ok(file)
    }
    .await;
    let file = match downloaded {
        Ok(file) => file,
        Err(failure) => {
            retries.failed(feed.id, &episode.guid, failure.problem);
            return Err(failure);
        }
    };
    retries.0.remove(&feed.id);
    // The file before (another format) goes with the orphans, once the
    // table names the new one.
    db.execute(
        "UPDATE nabpodcastd_feed SET episode_guid = $2, episode_title = $3, episode_file = $4, \
         listened = false WHERE id = $1",
        &[&feed.id, &episode.guid, &episode.title, &file],
    )
    .await
    .map_err(|error| Failure::new(Problem::Storage, error))?;
    tracing::info!(
        feed = feed.name,
        title = episode.title,
        "podcasts: new episode"
    );
    Ok(file)
}

/// Every feed of the card; then the files of no feed are removed.
async fn check_all(
    db: &Client,
    clients: &Clients,
    folder: &Path,
    retries: &mut Retries,
) -> Result<()> {
    let mut kept = Vec::new();
    for feed in &feeds(db).await? {
        let (file, code) = match check(db, clients, folder, feed, retries).await {
            Ok(file) => (file, ""),
            Err(failure) => {
                tracing::warn!(
                    feed = feed.name,
                    problem = failure.problem.code(),
                    detail = failure.detail,
                    "podcasts: check"
                );
                (feed.episode_file.clone(), failure.problem.code())
            }
        };
        db.execute(
            "UPDATE nabpodcastd_feed SET checked_at = now(), error = $2 WHERE id = $1",
            &[&feed.id, &code],
        )
        .await?;
        kept.push(file);
    }
    remove_orphans(folder, &kept).await;
    Ok(())
}

/// Removes every file of the folder except the episodes `kept`: those of
/// feeds removed from the card, of an older format, or partial downloads.
async fn remove_orphans(folder: &Path, kept: &[String]) {
    let Ok(mut entries) = tokio::fs::read_dir(folder).await else {
        return;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !kept.contains(&name) {
            let _ = tokio::fs::remove_file(entry.path()).await;
        }
    }
}

/// LEDs while an episode is new: the center one, violet, slowly.
fn new_episode_animation() -> Value {
    let off = json!({"left": "000000", "center": "000000", "right": "000000"});
    json!({
        "tempo": 60,
        "colors": [{"left": "000000", "center": "8000ff", "right": "000000"}, off],
    })
}

/// The LEDs show a new episode while one is not listened to (and the card
/// says so). The row of nabpodcastd_config exists: migration 0004.
async fn announce(db: &Client, nabd: &Nabd) -> Result<()> {
    let row = db
        .query_one(
            "SELECT announce, EXISTS (SELECT 1 FROM nabpodcastd_feed \
             WHERE NOT listened AND episode_file <> '') \
             FROM nabpodcastd_config WHERE id = 1",
            &[],
        )
        .await?;
    let shown = row.try_get::<_, bool>(0)? && row.try_get::<_, bool>(1)?;
    let mut packet = json!({"type": "info", "info_id": INFO_ID});
    if shown {
        packet["animation"] = new_episode_animation();
    }
    nabd.send(&packet).await
}

/// Runs until nabz stops: the feeds checked every hour or when a card is
/// saved; the episodes played to their end marked as listened to.
pub async fn run(db: Arc<Client>, nabd: Arc<Nabd>, mut reload: watch::Receiver<()>) -> Result<()> {
    let folder = data_path(EPISODES_DIR);
    let clients = Clients::new()?;
    let mut retries = Retries::default();
    let listener = tokio::spawn(mark_listened(Arc::clone(&db), Arc::clone(&nabd)));
    // The LEDs at once (nabz restarts with nabd), not after the first check.
    if let Err(error) = announce(&db, &nabd).await {
        tracing::warn!(error = format!("{error:#}"), "podcasts: LEDs");
    }
    let mut delay = FIRST_CHECK;
    let result = async {
        loop {
            wait_or_reload(&mut reload, Some(delay)).await?;
            delay = CHECK_EVERY;
            if !tokio::fs::metadata(&folder)
                .await
                .is_ok_and(|data| data.is_dir())
            {
                tracing::warn!(folder = %folder.display(), "podcasts: no folder for the episodes");
                continue;
            }
            if let Err(error) = check_all(&db, &clients, &folder, &mut retries).await {
                tracing::warn!(error = format!("{error:#}"), "podcasts: check");
            }
            if let Err(error) = announce(&db, &nabd).await {
                tracing::warn!(error = format!("{error:#}"), "podcasts: LEDs");
            }
        }
    }
    .await;
    listener.abort();
    result
}

/// The episodes played to their end: listened to. An error is logged, the
/// listening goes on.
async fn mark_listened(db: Arc<Client>, nabd: Arc<Nabd>) {
    let mut events = nabd.events();
    while let Some(event) = nabd::next_event(&mut events).await {
        let Event::Response {
            request_id, status, ..
        } = event
        else {
            continue;
        };
        let (Some((feed, mark)), "ok") = (played_episode(&request_id), status.as_str()) else {
            continue;
        };
        if let Err(error) = listened(&db, feed, mark).await {
            tracing::warn!(error = format!("{error:#}"), feed, "podcasts: listened");
            continue;
        }
        if let Err(error) = announce(&db, &nabd).await {
            tracing::warn!(error = format!("{error:#}"), "podcasts: LEDs");
        }
    }
}

/// The episode of `feed` is listened to, if it is still the one played.
async fn listened(db: &Client, feed: i32, mark: &str) -> Result<()> {
    let Some(row) = db
        .query_opt(
            "SELECT episode_guid FROM nabpodcastd_feed WHERE id = $1",
            &[&feed],
        )
        .await?
    else {
        return Ok(());
    };
    let guid: String = row.try_get(0)?;
    if episode_mark(&guid) == mark {
        db.execute(
            "UPDATE nabpodcastd_feed SET listened = true WHERE id = $1 AND episode_guid = $2",
            &[&feed, &guid],
        )
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn played_episodes() {
        let packet = play_packet(7, "7.m4a", "pompon-12", "2026-12-06T12:00:00Z");
        assert_eq!(
            packet["sequence"][0]["audio"][0],
            "nabpodcastd/episodes/7.m4a"
        );
        let request_id = packet["request_id"].as_str().unwrap_or_default();
        assert_eq!(
            played_episode(request_id),
            Some((7, episode_mark("pompon-12").as_str()))
        );
        assert_eq!(played_episode("podcast-x-1234"), None);
        assert_eq!(played_episode("podcast-7"), None);
        assert_eq!(played_episode("reading"), None);
    }

    /// The end of the episode before does not count for a new one,
    /// downloaded while it played.
    #[test]
    fn a_new_episode_is_not_listened_to_by_the_old_one() {
        let old = play_packet(7, "7.mp3", "pompon-12", "2026-12-06T12:00:00Z");
        let new = play_packet(7, "7.mp3", "pompon-13", "2026-12-06T12:00:00Z");
        assert_ne!(old["request_id"], new["request_id"]);
    }

    #[test]
    fn the_animation_has_two_steps() {
        let animation = new_episode_animation();
        assert_eq!(animation["colors"].as_array().map(Vec::len), Some(2));
        assert_eq!(animation["colors"][0]["center"], "8000ff");
    }

    #[tokio::test]
    async fn orphans_removed() -> Result<()> {
        let folder = tempfile::tempdir()?;
        for name in ["1.mp3", "2.m4a", "2.mp3", "2.part", "9.mp3", "notes.txt"] {
            std::fs::write(folder.path().join(name), b"x")?;
        }
        let kept = ["1.mp3".to_owned(), "2.m4a".to_owned(), String::new()];
        remove_orphans(folder.path(), &kept).await;
        let mut left: Vec<String> = std::fs::read_dir(folder.path())?
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["1.mp3", "2.m4a"]);
        Ok(())
    }

    /// Only names written by nabz make a path.
    #[test]
    fn episode_names() {
        for good in ["7.mp3", "12.m4a", "3.ogg", "4.flac", "5.aac"] {
            assert!(
                episode_file(good).is_some_and(|path| path.ends_with(good)),
                "{good}"
            );
        }
        for bad in [
            "",
            "7",
            ".mp3",
            "7.part",
            "7.opus",
            "../7.mp3",
            "7.mp3/..",
            "/etc/passwd",
            "a.mp3",
            "7.mp3.mp3",
        ] {
            assert!(episode_file(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn formats_told_from_their_start() {
        let mut ogg = b"OggS\0\x02".to_vec();
        ogg.extend([0; 20]);
        let mut vorbis = ogg.clone();
        ogg.extend(b"\x13OpusHead\x01\x01");
        vorbis.extend(b"\x01vorbis\0\0\0\0");
        assert!(is_ogg_opus(&ogg) && is_audio(&ogg));
        assert!(!is_ogg_opus(&vorbis) && is_audio(&vorbis));
        assert!(!is_ogg_opus(b"ID3\x04OpusHead"));
        for audio in [
            &b"ID3\x04\0"[..],
            b"\xff\xfb\x90\x00",
            b"\xff\xf1\x50\x80",
            b"\0\0\0\x20ftypM4A ",
            b"fLaC\0",
        ] {
            assert!(is_audio(audio), "{audio:?}");
        }
        for other in [&b"<!doctype html>"[..], b"<?xml", b"{\"error\"", b""] {
            assert!(!is_audio(other), "{other:?}");
        }
        assert!(is_text("text/html; charset=utf-8") && is_text("application/xhtml+xml"));
        assert!(!is_text("audio/mpeg") && !is_text("application/octet-stream") && !is_text(""));
    }

    /// The episode replaced counts as room, down to MIN_FREE_BYTES.
    #[test]
    fn the_replaced_episode_counts_as_room() {
        const MB: u64 = 1024 * 1024;
        assert_eq!(room(550 * MB, 150 * MB), 200 * MB);
        assert_eq!(room(400 * MB, 0), 0);
        assert_eq!(room(10_000 * MB, 0), MAX_EPISODE_BYTES);
        assert_eq!(room(150 * MB, 600 * MB), 50 * MB);
        assert_eq!(room(0, 0), 0);
    }

    #[tokio::test]
    async fn failed_episodes_wait() {
        let mut retries = Retries::default();
        assert!(retries.allowed(7, "pompon-12").is_ok());
        retries.failed(7, "pompon-12", Problem::TooLarge);
        assert!(
            retries
                .allowed(7, "pompon-12")
                .is_err_and(|failure| failure.problem == Problem::TooLarge)
        );
        // Another episode, or another feed: no wait.
        assert!(retries.allowed(7, "pompon-13").is_ok());
        assert!(retries.allowed(8, "pompon-12").is_ok());
        retries.failed(7, "pompon-12", Problem::TooLarge);
        let waits = |retries: &Retries| {
            retries
                .0
                .get(&7)
                .map(|retry| (retry.failures, retry.after - Instant::now()))
        };
        assert!(waits(&retries).is_some_and(|(failures, wait)| failures == 2
            && wait > RETRY_AFTER
            && wait <= RETRY_AFTER * 2));
        for _ in 0..10 {
            retries.failed(7, "pompon-12", Problem::TooLarge);
        }
        assert!(waits(&retries).is_some_and(|(_, wait)| wait <= RETRY_AT_MOST));
    }

    /// A server of one answer (`response`, then closed); its URL.
    async fn serve_once(response: Vec<u8>) -> Result<String> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        tokio::spawn(async move {
            if let Ok((mut socket, _)) = listener.accept().await {
                let mut request = [0u8; 4096];
                let _ = socket.read(&mut request).await;
                let _ = socket.write_all(&response).await;
                let _ = socket.shutdown().await;
            }
        });
        Ok(format!("http://{address}/12.mp3"))
    }

    fn http_response(content_type: &str, length: usize, body: &[u8]) -> Vec<u8> {
        let mut response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {length}\r\n\
             Connection: close\r\n\r\n"
        )
        .into_bytes();
        response.extend_from_slice(body);
        response
    }

    /// Downloads into a new folder: the file, or the problem (and then no
    /// file left).
    async fn download_test(response: Vec<u8>) -> Result<Result<Vec<u8>, Problem>> {
        let url = serve_once(response).await?;
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("7.mp3");
        let result = download(&reqwest::Client::new(), &url, &path, 1024 * 1024).await;
        let left = std::fs::read_dir(folder.path())?.count();
        Ok(match result {
            Ok(()) => Ok(std::fs::read(&path)?),
            Err(failure) => {
                assert_eq!(left, 0, "{failure:?}");
                Err(failure.problem)
            }
        })
    }

    #[tokio::test]
    async fn an_episode_is_downloaded() -> Result<()> {
        let mp3 = b"ID3\x04\0\0\0\0\0\0\xff\xfb\x90\x00";
        let downloaded = download_test(http_response("audio/mpeg", mp3.len(), mp3)).await?;
        assert_eq!(downloaded, Ok(mp3.to_vec()));
        Ok(())
    }

    /// A captive portal or an expired link is no episode.
    #[tokio::test]
    async fn a_web_page_is_not_an_episode() -> Result<()> {
        let page = b"<!doctype html><html><body>Portail de Lucie</body></html>";
        assert_eq!(
            download_test(http_response("text/html", page.len(), page)).await?,
            Err(Problem::NotAudio)
        );
        assert_eq!(
            download_test(http_response("audio/mpeg", page.len(), page)).await?,
            Err(Problem::NotAudio)
        );
        Ok(())
    }

    #[tokio::test]
    async fn opus_and_large_episodes_are_refused() -> Result<()> {
        let mut opus = b"OggS\0\x02".to_vec();
        opus.extend([0; 20]);
        opus.extend(b"\x13OpusHead\x01\x01");
        assert_eq!(
            download_test(http_response("audio/ogg", opus.len(), &opus)).await?,
            Err(Problem::Opus)
        );
        assert_eq!(
            download_test(http_response("audio/mpeg", 2 * 1024 * 1024, b"ID3")).await?,
            Err(Problem::TooLarge)
        );
        Ok(())
    }

    /// A false length (the answer stops short): nothing is left.
    #[tokio::test]
    async fn a_cut_download_leaves_nothing() -> Result<()> {
        let start = b"ID3\x04\0\0\0\0\0\0\xff\xfb\x90\x00";
        assert_eq!(
            download_test(http_response("audio/mpeg", 100_000, start)).await?,
            Err(Problem::EpisodeUnreachable)
        );
        Ok(())
    }

    /// The latest episode of a long feed: its start is enough.
    #[tokio::test]
    async fn a_long_feed_gives_its_latest_episode() -> Result<()> {
        let mut feed = String::from(
            r#"<rss><channel><item><title>Lucie 300</title><guid>lucie-300</guid><enclosure url="https://example.org/300.mp3" type="audio/mpeg"/></item>"#,
        );
        while feed.len() < 3 * MAX_FEED_BYTES / 2 {
            feed.push_str(r#"<item><title>Ancien</title><description>Un très long résumé.</description><enclosure url="https://example.org/old.mp3" type="audio/mpeg"/></item>"#);
        }
        feed.push_str("</channel></rss>");
        let url = serve_once(http_response(
            "application/rss+xml",
            feed.len(),
            feed.as_bytes(),
        ))
        .await?;
        let episode = latest(&reqwest::Client::new(), |_| false, &url).await;
        assert_eq!(
            episode.map(|episode| episode.guid).ok(),
            Some("lucie-300".to_owned())
        );
        Ok(())
    }

    /// A feed received from the family is read by the Internet only: its
    /// address of the house written as such, `localhost` in every form, or
    /// a redirection to the house, are refused before any feed is read; a
    /// feed typed by the owner never reaches the rabbit itself either. (A
    /// name is refused by the resolver: `http::tests`.)
    #[tokio::test]
    async fn podcast_of_the_family_internet_only() -> Result<()> {
        let clients = Clients::new()?;
        let feed = |url: &str, elsewhere: bool| Feed {
            id: 1,
            name: "Pompon".to_owned(),
            url: url.to_owned(),
            episode_guid: String::new(),
            episode_file: String::new(),
            elsewhere,
        };
        let problem = |result: Result<feed::Episode, Failure>| result.err().map(|f| f.problem);
        let rss = r#"<rss><channel><item><guid>1</guid><enclosure url="https://example.org/1.mp3" type="audio/mpeg"/></item></channel></rss>"#;
        let home = serve_once(http_response(
            "application/rss+xml",
            rss.len(),
            rss.as_bytes(),
        ))
        .await?;
        for (url, elsewhere) in [
            (home.as_str(), true),
            ("http://localhost./rss", true),
            ("http://a.localhost:8080/rss", true),
            ("http://10.0.2.1/rss", true),
            ("http://[fd12::1]/rss", true),
            (home.as_str(), false),
            ("http://localhost./rss", false),
        ] {
            let (http, refused) = clients.of(&feed(url, elsewhere));
            assert_eq!(
                problem(latest(http, refused, url).await),
                Some(Problem::FeedLocal),
                "{url} {elsewhere}"
            );
        }
        // A server of the Internet (the tests have only 127.0.0.1: its
        // address is let through) that redirects to the house.
        let redirect = crate::http::tests::serve_answer(
            format!("HTTP/1.1 302 Found\r\nLocation: {home}\r\nContent-Length: 0\r\n\r\n")
                .into_bytes(),
        )
        .await?;
        assert_eq!(
            problem(latest(&clients.internet, |_| false, &redirect).await),
            Some(Problem::FeedLocal)
        );
        Ok(())
    }

    /// The table: the configuration row is there (migration 0004), an
    /// episode is listened to by the end of its own play only.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
    async fn listened_in_postgres() -> Result<()> {
        let db = crate::testdb::scratch_database("nabz_test_podcasts").await?;
        let announce: bool = db
            .query_one("SELECT announce FROM nabpodcastd_config WHERE id = 1", &[])
            .await?
            .try_get(0)?;
        assert!(announce);
        let id: i32 = db
            .query_one(
                "INSERT INTO nabpodcastd_feed (name, url, episode_guid, episode_file, listened) \
                 VALUES ('Pompon', 'https://example.org/rss', 'pompon-13', '1.mp3', false) \
                 RETURNING id",
                &[],
            )
            .await?
            .try_get(0)?;
        let is_listened = || async {
            db.query_one(
                "SELECT listened FROM nabpodcastd_feed WHERE id = $1",
                &[&id],
            )
            .await?
            .try_get::<_, bool>(0)
            .map_err(anyhow::Error::from)
        };
        listened(&db, id, &episode_mark("pompon-12")).await?;
        assert!(!is_listened().await?);
        listened(&db, id, &episode_mark("pompon-13")).await?;
        assert!(is_listened().await?);
        // A removed feed: nothing to do.
        listened(&db, id + 1, &episode_mark("pompon-13")).await?;
        let read = feeds(&db).await?;
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].episode_guid, "pompon-13");
        assert_eq!(read[0].episode_file, "1.mp3");
        Ok(())
    }

    #[test]
    fn problem_codes_are_distinct() {
        let problems = [
            Problem::FeedUnreachable,
            Problem::FeedLocal,
            Problem::NotRss,
            Problem::NoAudio,
            Problem::Unsupported,
            Problem::EpisodeUnreachable,
            Problem::LocalAddress,
            Problem::TooLarge,
            Problem::NotAudio,
            Problem::Opus,
            Problem::Storage,
        ];
        let mut codes: Vec<&str> = problems.iter().map(|problem| problem.code()).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), problems.len());
    }
}
