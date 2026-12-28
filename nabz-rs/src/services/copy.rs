//! What the copies of a catalogue of the Internet share: that of LibriVox
//! (`crate::librivox`, 1.13) and that of the directory of radios
//! (`crate::radio_directory`, 1.16). Each asks its source one request at a
//! time ([`PacedClient`]), one step after the other ([`run`]), and writes
//! the problem met on its row ([`failed`]), which nabweb-rs translates.

use std::time::Duration;

use anyhow::Result;
use jiff::{SignedDuration, Timestamp};
use tokio::sync::watch;
use tokio::time::Instant;
use tokio_postgres::Client;

use super::{clock, data_path, wait_or_reload};

/// After a failure (no network, the source away, SD card full), the next
/// try (or at the next change of a card).
pub(crate) const RETRY_AFTER: Duration = Duration::from_secs(15 * 60);
/// Free space left on the SD card by a copy (the rule of the podcasts:
/// what the system needs).
pub(crate) const MIN_FREE_BYTES: u64 = 100 * 1024 * 1024;
/// An update starts at a time drawn in this part of the day (seconds after
/// midnight UTC): never at midnight.
pub(crate) const UPDATE_SECONDS: std::ops::Range<i64> = 600..85_800;

/// The problem met by a copy. Its code is written on the row (column
/// `copy_error`), which nabweb-rs translates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// The source (LibriVox, IPRD) could not be reached: no network, an
    /// error of its own.
    Unreachable,
    /// The source answered something that is not its catalogue.
    Unusable,
    /// The SD card is too full.
    Storage,
}

impl Problem {
    /// The code written on the row (msgids in nabweb-rs: pages/librivox.rs,
    /// pages/radio_directory.rs).
    pub fn code(self) -> &'static str {
        match self {
            Self::Unreachable => "unreachable",
            Self::Unusable => "unusable",
            Self::Storage => "storage",
        }
    }
}

/// What a copy does after a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// The next step at once (after the pause between two requests).
    Again,
    /// Nothing to do until a card changes (SIGUSR1).
    Idle,
    /// Nothing to do until this time of the wall clock.
    Until(Timestamp),
    /// A failure: tried again after RETRY_AFTER.
    Failed,
}

/// A copy: its client of the source, which makes one step at a time.
pub trait Copier {
    /// One step: one request to the source at most. `free`: the bytes free
    /// on the SD card.
    fn step(
        &mut self,
        db: &Client,
        free: u64,
        now: Timestamp,
    ) -> impl Future<Output = Result<Next>> + Send;
}

/// Runs the steps of a copy until nabz stops. Nothing before the clock is
/// synchronized (the Pi has no clock of its own: the date of a copy must
/// be right), and the wait for the next one follows the wall clock.
pub async fn run(
    db: &Client,
    mut reload: watch::Receiver<()>,
    mut copier: impl Copier,
) -> Result<()> {
    while !clock::wait_synchronized(&mut reload, clock::synchronized_since_boot).await? {}
    let folder = data_path("");
    loop {
        let free = crate::podcasts::free_bytes(&folder).await;
        match copier.step(db, free, Timestamp::now()).await? {
            Next::Again => {}
            Next::Idle => wait_or_reload(&mut reload, None).await?,
            Next::Failed => wait_or_reload(&mut reload, Some(RETRY_AFTER)).await?,
            Next::Until(when) => tokio::select! {
                () = clock::sleep_until_wall(when, Timestamp::now) => {}
                changed = reload.changed() => changed?,
            },
        }
    }
}

/// The problem written on the row of `table` (a constant of the copy,
/// never a datum), and the log (`source`: `librivox`, `radio directory`).
pub async fn failed(
    db: &Client,
    table: &'static str,
    source: &'static str,
    problem: Problem,
    detail: impl std::fmt::Display,
) -> Result<Next> {
    tracing::warn!(
        problem = problem.code(),
        detail = detail.to_string(),
        "{source}: copy"
    );
    db.execute(
        &format!("UPDATE {table} SET copy_error = $1 WHERE id = 1"),
        &[&problem.code()],
    )
    .await?;
    Ok(Next::Failed)
}

/// Midnight UTC of the day of `moment`.
pub(crate) fn midnight_utc(moment: Timestamp) -> Timestamp {
    let second = moment.as_second();
    Timestamp::from_second(second - second.rem_euclid(86_400)).unwrap_or(moment)
}

/// The next update: `every` after the copy `started` (a week for
/// LibriVox, a month for the radios), at `second` of that day (UTC), drawn
/// in UPDATE_SECONDS.
pub(crate) fn next_update(started: Timestamp, every: SignedDuration, second: i64) -> Timestamp {
    let second = second.clamp(UPDATE_SECONDS.start, UPDATE_SECONDS.end - 1);
    midnight_utc(started + every) + SignedDuration::from_secs(second)
}

/// A client that asks its source one request at a time, `pause` apart.
pub struct PacedClient {
    http: reqwest::Client,
    pause: Duration,
    last: Option<Instant>,
}

impl PacedClient {
    pub fn new(http: reqwest::Client, pause: Duration) -> PacedClient {
        PacedClient {
            http,
            pause,
            last: None,
        }
    }

    /// The answer of `url` (after the pause), its body to read; None: 404.
    pub async fn get(&mut self, url: &str) -> Result<Option<reqwest::Response>, GetError> {
        if let Some(last) = self.last {
            tokio::time::sleep_until(last + self.pause).await;
        }
        let answer = self.http.get(url).send().await;
        self.last = Some(Instant::now());
        let response = answer.map_err(|error| GetError {
            detail: error.without_url().to_string(),
            answered: false,
        })?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !response.status().is_success() {
            return Err(GetError {
                detail: response.status().to_string(),
                answered: true,
            });
        }
        Ok(Some(response))
    }
}

/// Why a request of a [`PacedClient`] gave nothing to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GetError {
    /// For the log.
    pub detail: String,
    /// The source answered (an error status, a cut answer); else no
    /// answer at all (no network).
    pub answered: bool,
}
