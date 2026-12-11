//! The services of pynab rewritten in Rust (their settings cards are in
//! nabweb-rs).

pub mod clock;
pub mod info;
pub mod interactive;
pub mod mastodon;
pub mod random;
pub mod tags;

use std::path::{Path, PathBuf};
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

/// The rabbit's time zone, as pynab reads it (/etc/timezone).
pub fn rabbit_zone() -> TimeZone {
    std::fs::read_to_string("/etc/timezone")
        .ok()
        .and_then(|name| TimeZone::get(name.trim()).ok())
        .or_else(|| TimeZone::try_system().ok())
        .unwrap_or(TimeZone::UTC)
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::{
        birthdays::wishes::VOICES_DIR, messages::RECEIVED_DIR, podcasts::EPISODES_DIR,
        warren::STATE_DIR,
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
        let written: BTreeSet<PathBuf> = [RECEIVED_DIR, VOICES_DIR, EPISODES_DIR, STATE_DIR]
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
