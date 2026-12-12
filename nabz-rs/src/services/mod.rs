//! The services of pynab rewritten in Rust (their settings cards are in
//! nabweb-rs).

pub mod clock;
pub mod info;
pub mod interactive;
pub mod mastodon;
pub mod random;
pub mod tags;

use std::convert::Infallible;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::time::Duration;

use anyhow::Result;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use tokio::sync::watch;

/// The data directory: the services' sounds and choreographies, which nabd
/// reads, and the files nabz writes for it (messages, wishes, episodes).
pub use nabtags::DATA_DIR;

/// A path under [`DATA_DIR`].
pub fn data_path(relative: &str) -> PathBuf {
    Path::new(DATA_DIR).join(relative)
}

/// Languages of the tags (first byte of their data), as written by the
/// cards of pynab (rfid_data.py); "" is the rabbit's own language.
pub const TAG_LANGS: [&str; 9] = [
    "", "fr_FR", "de_DE", "en_US", "en_GB", "it_IT", "es_ES", "ja_JP", "pt_BR",
];

/// Folder prefix of a language's sounds ("fr_FR/"), "" for the rabbit's.
pub fn lang_prefix(lang: &str) -> String {
    if lang.is_empty() {
        String::new()
    } else {
        format!("{lang}/")
    }
}

/// Waits for `delay` (None: no limit) or a change of the settings
/// (SIGUSR1); an error only when the daemon stops.
pub async fn wait_or_reload(
    reload: &mut watch::Receiver<()>,
    delay: Option<Duration>,
) -> Result<()> {
    match delay {
        Some(delay) => tokio::select! {
            () = tokio::time::sleep(delay) => {}
            changed = reload.changed() => changed?,
        },
        None => reload.changed().await?,
    }
    Ok(())
}

/// The rabbit's time zone (`nabweb_settings::rabbit_zone`, the same as the
/// interface's). For every service.
pub fn rabbit_zone() -> TimeZone {
    nabweb_settings::rabbit_zone(std::path::Path::new(nabweb_settings::TIMEZONE_FILE))
}

/// Date and time of the rabbit.
pub fn local_now() -> jiff::Zoned {
    jiff::Zoned::now().with_time_zone(rabbit_zone())
}

/// Expiration of a nabd packet, `minutes` from now (RFC 3339): nabd drops
/// it if the rabbit could not play it by then (asleep, busy).
pub fn expires_in(minutes: i64) -> String {
    expires_after(Timestamp::now(), minutes)
}

/// Expiration of a nabd packet, `minutes` after `start` (RFC 3339).
pub fn expires_after(start: Timestamp, minutes: i64) -> String {
    rfc3339(start + SignedDuration::from_mins(minutes))
}

/// RFC 3339 with an explicit offset (`2026-11-28T09:00:00+00:00`), as
/// nabz has always sent its dates to nabd.
pub fn rfc3339(moment: Timestamp) -> String {
    moment
        .display_with_offset(jiff::tz::Offset::UTC)
        .to_string()
}

/// Time from `now` until `when`, zero if it is past (for tokio's sleep).
pub fn time_until(when: Timestamp, now: Timestamp) -> Duration {
    Duration::try_from(when.duration_since(now)).unwrap_or_default()
}

/// A service, as `main` starts it: runs until an error.
pub type Service = Pin<Box<dyn Future<Output = Result<()>> + Send>>;

/// First pause before a failed service starts again; it doubles on each
/// failure, up to [`RESTART_PAUSE_MAX`].
pub const RESTART_PAUSE: Duration = Duration::from_secs(30);
pub const RESTART_PAUSE_MAX: Duration = Duration::from_secs(30 * 60);

/// Runs a service for good: when it fails or stops, the error is logged
/// and the service started again (`start`) after a pause, `first` then
/// doubled up to `max`; back to `first` once it has run for longer than
/// `max`. The other services go on: one failing service (settings missing,
/// a server out of reach) never stops the rabbit. A panic is not caught:
/// it stops nabz (`panic = "abort"`), which systemd starts again.
pub async fn supervise<F>(
    name: &'static str,
    mut start: F,
    first: Duration,
    max: Duration,
) -> Infallible
where
    F: FnMut() -> Service,
{
    let mut pause = first;
    loop {
        let started = tokio::time::Instant::now();
        match start().await {
            Ok(()) => tracing::error!(service = name, "service stopped"),
            Err(error) => {
                tracing::error!(
                    service = name,
                    error = format!("{error:#}"),
                    "service failed"
                );
            }
        }
        if started.elapsed() > max {
            pause = first;
        }
        tracing::warn!(service = name, "restarting in {} s", pause.as_secs());
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(max);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::{
        birthdays::wishes::VOICES_DIR, messages::RECEIVED_DIR, nostr_hub::identity::KEY_DIR,
        podcasts::EPISODES_DIR,
    };

    /// The folders of the data directory where nabz writes are exactly the
    /// ones its unit lets it write (`ProtectSystem=strict`, then
    /// `ReadWritePaths`): a folder renamed on one side only would fail on
    /// the rabbit alone, with a read-only file system.
    #[test]
    fn unit_lets_nabz_write_its_folders() {
        let unit = include_str!("../../nabz.service");
        let writable: BTreeSet<PathBuf> = unit
            .lines()
            .filter_map(|line| line.strip_prefix("ReadWritePaths="))
            .flat_map(str::split_whitespace)
            // "-": nabz starts even if the folder is missing.
            .map(|path| PathBuf::from(path.strip_prefix('-').unwrap_or(path)))
            .collect();
        let written: BTreeSet<PathBuf> = [RECEIVED_DIR, VOICES_DIR, EPISODES_DIR, KEY_DIR]
            .into_iter()
            .map(data_path)
            .collect();
        assert_eq!(writable, written);
    }

    #[test]
    fn dates_for_nabd() {
        let start: Timestamp = "2026-11-28T09:00:00Z".parse().unwrap_or_default();
        assert_eq!(expires_after(start, 3), "2026-11-28T09:03:00+00:00");
        let later = start + SignedDuration::from_secs(90);
        assert_eq!(time_until(later, start), Duration::from_secs(90));
        assert_eq!(time_until(start, later), Duration::ZERO);
    }

    #[test]
    fn language_prefixes() {
        assert_eq!(lang_prefix(""), "");
        assert_eq!(lang_prefix(TAG_LANGS[1]), "fr_FR/");
    }

    /// A service that always fails is started again after longer and
    /// longer pauses, and the others keep running.
    #[tokio::test(start_paused = true)]
    async fn a_failing_service_never_stops_the_others() {
        let (failing, healthy) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let mut services = tokio::task::JoinSet::new();
        let count = Arc::clone(&failing);
        services.spawn(supervise(
            "failing",
            move || {
                count.fetch_add(1, Ordering::SeqCst);
                Box::pin(async { anyhow::bail!("no weather settings") })
            },
            Duration::from_secs(10),
            Duration::from_secs(40),
        ));
        let count = Arc::clone(&healthy);
        services.spawn(supervise(
            "healthy",
            move || {
                let count = Arc::clone(&count);
                Box::pin(async move {
                    loop {
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        count.fetch_add(1, Ordering::SeqCst);
                    }
                })
            },
            Duration::from_secs(10),
            Duration::from_secs(40),
        ));
        tokio::time::sleep(Duration::from_millis(100_500)).await;
        // Started at 0, 10, 30 and 70 s (pauses of 10, 20, 40, 40 s).
        assert_eq!(failing.load(Ordering::SeqCst), 4);
        assert_eq!(healthy.load(Ordering::SeqCst), 100);
        // The supervisors never end.
        assert!(services.try_join_next().is_none());
        services.abort_all();
    }

    /// A supervisor aborted takes its service with it (no task left behind).
    #[tokio::test(start_paused = true)]
    async fn an_aborted_supervisor_stops_its_service() {
        let ticks = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&ticks);
        let supervisor = tokio::spawn(supervise(
            "ticking",
            move || {
                let count = Arc::clone(&count);
                Box::pin(async move {
                    loop {
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        count.fetch_add(1, Ordering::SeqCst);
                    }
                })
            },
            Duration::from_secs(10),
            Duration::from_secs(40),
        ));
        tokio::time::sleep(Duration::from_millis(3_500)).await;
        supervisor.abort();
        let _ = supervisor.await;
        tokio::time::sleep(Duration::from_secs(10)).await;
        assert_eq!(ticks.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn waits_for_the_delay_or_a_reload() -> Result<()> {
        let (sender, mut reload) = watch::channel(());
        wait_or_reload(&mut reload, Some(Duration::from_millis(1))).await?;
        sender.send_replace(());
        wait_or_reload(&mut reload, None).await?;
        // The daemon stops: no more reload, an error instead of waiting forever.
        drop(sender);
        assert!(wait_or_reload(&mut reload, None).await.is_err());
        Ok(())
    }
}
