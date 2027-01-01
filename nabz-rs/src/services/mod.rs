//! The services of pynab rewritten in Rust (their settings cards are in
//! nabweb-rs).

pub mod cadavres;
pub mod clock;
pub mod copy;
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

/// The request of a card not answered yet (a button that asks nabz, the
/// card polling for the answer meanwhile): the time in the column `asked`
/// of the row of `table`, with the service `enabled`, not answered yet
/// (the column `answered`), and asked within
/// [`nabweb_settings::CARD_REQUEST_VALIDITY`]: the card no longer waits
/// for an older one. The names are written by the code, never typed.
pub async fn card_request(
    db: &tokio_postgres::Client,
    table: &str,
    asked: &str,
    answered: &str,
) -> Result<Option<Timestamp>> {
    let query = format!(
        "SELECT {asked} FROM {table} WHERE id = 1 AND enabled \
         AND {asked} > now() - make_interval(secs => $1) \
         AND {answered} IS DISTINCT FROM {asked}"
    );
    let validity = nabweb_settings::CARD_REQUEST_VALIDITY.as_secs_f64();
    let row = db.query_opt(&query, &[&validity]).await?;
    Ok(row.map(|row| row.try_get(0)).transpose()?)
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

/// The rabbit is awake, by nabd's `state`: connected (a state known) and
/// not asleep.
pub fn awake(state: &watch::Receiver<Option<String>>) -> bool {
    state
        .borrow()
        .as_deref()
        .is_some_and(|state| state != "asleep")
}

/// Says `text`, its voice prepared in `folder` (`nabvoices`), after the
/// choreography `before` if there is one (a resource, or a data URI),
/// dropped by nabd if not played within `minutes`: Ok(false) when its
/// voice is not ready. The alerts of the room, the rain within the hour,
/// the exquisite corpses.
pub async fn say_prepared(
    nabd: &crate::nabd::Nabd,
    folder: &Path,
    text: &str,
    minutes: i64,
    before: Option<&str>,
) -> Result<bool> {
    let Some(resource) = nabvoices::ready(folder, text, nabvoices::Tone::Normal) else {
        return Ok(false);
    };
    nabd.send(&said_after(resource, before, &expires_in(minutes)))
        .await?;
    Ok(true)
}

/// The command that plays `resource`, after the choreography `before`.
fn said_after(resource: String, before: Option<&str>, expiration: &str) -> serde_json::Value {
    let mut packet = nabclient::command(vec![resource], expiration);
    if let Some(choreography) = before
        && let Some(sequence) = packet["sequence"].as_array_mut()
    {
        sequence.insert(0, serde_json::json!({"choreography": choreography}));
    }
    packet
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

/// Comparison in constant time, for secrets (a pairing code, the token of
/// the automations): the time taken says nothing of where they differ.
pub fn same_secret(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |difference, (x, y)| difference | (x ^ y))
            == 0
}

/// A service, as `main` starts it: runs until an error.
pub type Service = Pin<Box<dyn Future<Output = Result<()>> + Send>>;

/// First pause before a failed service starts again; it doubles on each
/// failure, up to [`RESTART_PAUSE_MAX`].
pub const RESTART_PAUSE: Duration = Duration::from_secs(30);
pub const RESTART_PAUSE_MAX: Duration = Duration::from_secs(30 * 60);

/// A service that failed this many times within [`FAILING_WINDOW`] keeps
/// failing: [`supervise`] says so once.
pub const FAILING_TIMES: usize = 3;
pub const FAILING_WINDOW: Duration = Duration::from_secs(30 * 60);

/// Runs a service for good: when it fails or stops, the error is logged
/// and the service started again (`start`) after a pause, `first` then
/// doubled up to `max`; back to `first` once it has run for longer than
/// `max`. The other services go on: one failing service (settings missing,
/// a server out of reach) never stops the rabbit. A panic is not caught:
/// it stops nabz (`panic = "abort"`), which systemd starts again.
/// `failing` is called once the service failed [`FAILING_TIMES`] within
/// [`FAILING_WINDOW`] (the alert of the people), once until it runs for
/// longer than `max` again.
pub async fn supervise<F>(
    name: &'static str,
    mut start: F,
    first: Duration,
    max: Duration,
    failing: impl Fn(&'static str),
) -> Infallible
where
    F: FnMut() -> Service,
{
    let mut pause = first;
    let mut failures: Vec<tokio::time::Instant> = Vec::new();
    let mut told = false;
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
            failures.clear();
            told = false;
        }
        let now = tokio::time::Instant::now();
        failures.retain(|at| now.duration_since(*at) < FAILING_WINDOW);
        failures.push(now);
        if failures.len() >= FAILING_TIMES && !std::mem::replace(&mut told, true) {
            failing(name);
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
    use crate::{messages::RECEIVED_DIR, nostr_hub::identity::KEY_DIR, podcasts::EPISODES_DIR};
    use nabvoices::VOICES_DIR;

    /// A phrase prepared alone, or after a choreography (the exquisite
    /// corpses: the ears first).
    #[test]
    fn phrase_after_a_choreography() {
        let expiration = "2027-01-01T10:05:00+00:00";
        let alone = said_after("voices/a.mp3".to_owned(), None, expiration);
        assert_eq!(
            alone["sequence"],
            serde_json::json!([{"audio": ["voices/a.mp3"]}])
        );
        let after = said_after("voices/a.mp3".to_owned(), Some("data:x"), expiration);
        assert_eq!(
            after["sequence"],
            serde_json::json!([{"choreography": "data:x"}, {"audio": ["voices/a.mp3"]}])
        );
        assert_eq!(after["expiration"], expiration);
        assert_eq!(after["type"], "command");
    }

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
        let written: BTreeSet<PathBuf> = [
            RECEIVED_DIR,
            VOICES_DIR,
            EPISODES_DIR,
            KEY_DIR,
            nabvoices::PIPER_DIR,
        ]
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
            |_| {},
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
            |_| {},
        ));
        tokio::time::sleep(Duration::from_millis(100_500)).await;
        // Started at 0, 10, 30 and 70 s (pauses of 10, 20, 40, 40 s).
        assert_eq!(failing.load(Ordering::SeqCst), 4);
        assert_eq!(healthy.load(Ordering::SeqCst), 100);
        // The supervisors never end.
        assert!(services.try_join_next().is_none());
        services.abort_all();
    }

    /// A service that keeps failing is told once; one that fails now and
    /// then, never.
    #[tokio::test(start_paused = true)]
    async fn a_service_that_keeps_failing_told_once() {
        let told = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut services = tokio::task::JoinSet::new();
        for (name, runs) in [
            ("failing", Duration::ZERO),
            ("now and then", Duration::from_secs(50)),
        ] {
            let told = Arc::clone(&told);
            services.spawn(supervise(
                name,
                move || {
                    Box::pin(async move {
                        tokio::time::sleep(runs).await;
                        anyhow::bail!("out of reach")
                    })
                },
                Duration::from_secs(10),
                Duration::from_secs(40),
                move |name| told.lock().map(|mut told| told.push(name)).unwrap_or(()),
            ));
        }
        // An hour: the first fails every 40 s, the second runs 50 s first.
        tokio::time::sleep(Duration::from_secs(3600)).await;
        assert_eq!(
            told.lock().map(|told| told.clone()).unwrap_or_default(),
            ["failing"]
        );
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
            |_| {},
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
