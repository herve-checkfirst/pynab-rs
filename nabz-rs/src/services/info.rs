//! Services that show information on the LEDs, updated regularly from the
//! Internet, and say it on request (NabInfoService of pynab): weather and
//! air quality.
//!
//! The card's "Now" button sets the next performance to now with a type
//! ("today", "tomorrow"); "info" only refreshes the LEDs.
//!
//! A download that fails (no network yet, at the first boot of the image)
//! is tried again a minute later, not one interval later (an hour for the
//! air quality): the LEDs show the information soon after the network comes.
//! Each new failure doubles the wait (1, 2, 4… minutes, never more than the
//! interval); a success starts again from a minute.
//!
//! Nothing is downloaded for the LEDs when they show nothing of it (the
//! card's animation "nothing") and no alert follows it (the rain within the
//! hour announced, 1.24), nor at all without a town (1.21): a voice
//! command, a tag or the card still ask, and are answered.

pub mod airquality;
pub mod weather;

use std::sync::Arc;

use anyhow::Result;
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio_postgres::Client;

use crate::nabd::{self, Event, Nabd};

/// Refresh of the LEDs only.
pub const INFO: &str = "info";
/// Wait before trying a failed download again, the first time.
const RETRY: SignedDuration = SignedDuration::from_mins(1);

/// One information service.
#[allow(async_fn_in_trait)] // used with static dispatch only
pub trait Info {
    /// Name of the service (info id of the LEDs, table prefix).
    const NAME: &'static str;
    /// Delay between two refreshes.
    fn interval() -> SignedDuration;
    type Settings;
    type Data;
    /// Next performance (time, type) and settings, from the card's table.
    async fn settings(
        &mut self,
        db: &Client,
    ) -> Result<(Option<Timestamp>, Option<String>, Self::Settings)>;
    /// Data from the Internet: None when there is nothing to fetch (no
    /// town chosen), an error when the download failed.
    async fn fetch(&mut self, db: &Client, settings: &Self::Settings)
    -> Result<Option<Self::Data>>;
    /// The LEDs show this information: else a refresh of the LEDs alone
    /// (`INFO`) downloads nothing.
    fn on_leds(&self, settings: &Self::Settings) -> bool;
    /// An alert follows this information (weather: the rain within the
    /// hour announced): refreshed at the interval even when the LEDs show
    /// nothing of it.
    fn watched(&self, _settings: &Self::Settings) -> bool {
        false
    }
    /// LED animations: (info id, animation or None to clear).
    fn animations(
        &self,
        data: Option<&Self::Data>,
        settings: &Self::Settings,
    ) -> Vec<(String, Option<Value>)>;
    /// Says the information (`kind`: "today", "tomorrow").
    fn message(
        &self,
        kind: &str,
        data: Option<&Self::Data>,
        settings: &Self::Settings,
    ) -> Option<Value>;
    /// What a voice command or a tag asks for ("today"…), if anything.
    fn requested(&self, event: &Event) -> Option<String>;
    /// After a performance, its `data` if downloaded (weather: the rain
    /// within the hour announced, spoken forecasts of its own schedule).
    async fn after_perform(
        &mut self,
        _db: &Client,
        _nabd: &Nabd,
        _data: Option<&Self::Data>,
        _settings: &Self::Settings,
    ) -> Result<()> {
        Ok(())
    }
    /// After the next performance was saved (weather: next spoken forecast).
    async fn after_schedule(&mut self, _db: &Client) -> Result<()> {
        Ok(())
    }
}

/// Why the schedule is computed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Boot,
    Reloaded,
    Performed,
}

/// Next performance (pure): a due saved one is kept; at boot or after a
/// change, a refresh at once; otherwise the saved one, or one interval after
/// the last performance.
pub fn schedule(
    saved: Option<(Timestamp, String)>,
    reason: Reason,
    interval: SignedDuration,
    now: Timestamp,
) -> (Timestamp, String) {
    match saved {
        Some((when, kind)) if when < now => (when, kind),
        _ if reason != Reason::Performed => (now, INFO.to_owned()),
        Some(saved) => saved,
        None => (now + interval, INFO.to_owned()),
    }
}

/// When to try again after `failures` failed downloads in a row (pure, 1
/// or more): `RETRY` doubled at each new failure, never more than the
/// interval.
pub fn retry_after_failure(failures: u32, interval: SignedDuration, now: Timestamp) -> Timestamp {
    let doublings = failures.saturating_sub(1).min(16);
    let wait = RETRY
        .checked_mul(1 << doublings)
        .unwrap_or(interval)
        .min(interval);
    now + wait
}

/// Message packet: signature, then the sounds.
pub fn message_packet(service: &str, sounds: &[String]) -> Value {
    json!({
        "type": "message",
        "signature": {"audio": [format!("{service}/signature.mp3")]},
        "body": [{"audio": sounds}],
        "expiration": super::expires_in(1),
    })
}

/// The packet of the info `info_id` of nabd: its `animation` on the LEDs
/// (nabd shows the infos in turn), or the info taken away (None). The
/// infos of this module, the new episodes of the podcasts, the glow of the
/// Rabbit Day.
pub fn packet(info_id: &str, animation: Option<Value>) -> Value {
    let mut packet = json!({"type": "info", "info_id": info_id});
    if let Some(animation) = animation {
        packet["animation"] = animation;
    }
    packet
}

/// How the download of a performance went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Download {
    Done,
    Failed,
}

/// A performance of `kind` downloads (pure): when asked (a voice command,
/// a tag, the card), or to refresh the information (`refreshed`: the LEDs
/// show it, or an alert follows it).
fn downloads(kind: &str, refreshed: bool) -> bool {
    kind != INFO || refreshed
}

/// Shows (and says, unless `kind` is `INFO`) the information: how its
/// download went, and its data.
async fn perform<I: Info>(
    service: &mut I,
    db: &Client,
    nabd: &Nabd,
    kind: &str,
    settings: &I::Settings,
) -> Result<(Download, Option<I::Data>)> {
    let refreshed = service.on_leds(settings) || service.watched(settings);
    let fetched = if downloads(kind, refreshed) {
        service.fetch(db, settings).await
    } else {
        Ok(None)
    };
    let (data, download) = match fetched {
        Ok(data) => (data, Download::Done),
        Err(error) => {
            tracing::warn!(service = I::NAME, error = format!("{error:#}"), "download");
            (None, Download::Failed)
        }
    };
    for (info_id, animation) in service.animations(data.as_ref(), settings) {
        nabd.send(&packet(&info_id, animation)).await?;
    }
    if kind != INFO
        && let Some(message) = service.message(kind, data.as_ref(), settings)
    {
        nabd.send(&message).await?;
    }
    Ok((download, data))
}

/// Refreshes the LEDs at the service's interval and performs when the
/// card or a tag asks; runs until nabd goes away.
pub async fn run<I: Info>(
    mut service: I,
    db: Arc<Client>,
    nabd: Arc<Nabd>,
    mut reload: watch::Receiver<()>,
) -> Result<()> {
    let table = format!("{}_config", I::NAME);
    let mut events = nabd.events();
    let mut reason = Reason::Boot;
    // Failed downloads in a row.
    let mut failures = 0;
    loop {
        let (saved_when, saved_kind, settings) = service.settings(&db).await?;
        let saved = saved_when.zip(saved_kind.clone());
        let now = Timestamp::now();
        let (when, kind) = schedule(saved.clone(), reason, I::interval(), now);
        if when <= now {
            let (download, data) = perform(&mut service, &db, &nabd, &kind, &settings).await?;
            service
                .after_perform(&db, &nabd, data.as_ref(), &settings)
                .await?;
            reason = Reason::Performed;
            // After a failed download, the LEDs only, soon.
            failures = match download {
                Download::Done => 0,
                Download::Failed => failures + 1,
            };
            let retry = (download == Download::Failed)
                .then(|| retry_after_failure(failures, I::interval(), Timestamp::now()));
            db.execute(
                &format!("UPDATE {table} SET next_performance_date = $1, next_performance_type = $2 WHERE id = 1"),
                &[&retry, &retry.map(|_| INFO)],
            )
            .await?;
            service.after_schedule(&db).await?;
            continue;
        }
        if saved != Some((when, kind.clone())) {
            db.execute(
                &format!("UPDATE {table} SET next_performance_date = $1, next_performance_type = $2 WHERE id = 1"),
                &[&when, &kind],
            )
            .await?;
            service.after_schedule(&db).await?;
        }
        let wait = super::time_until(when, now);
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            changed = reload.changed() => {
                changed?;
                reason = Reason::Reloaded;
            }
            event = nabd::next_event(&mut events) => {
                let Some(event) = event else { return Ok(()) };
                if let Some(kind) = service.requested(&event) {
                    perform(&mut service, &db, &nabd, &kind, &settings).await?;
                }
                // The schedule is unchanged.
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedules() {
        let now = Timestamp::now();
        let hour = SignedDuration::from_hours(1);
        let due = (now - SignedDuration::from_secs(5), "today".to_owned());
        assert_eq!(
            schedule(Some(due.clone()), Reason::Performed, hour, now),
            due
        );
        assert_eq!(
            schedule(None, Reason::Boot, hour, now),
            (now, INFO.to_owned())
        );
        assert_eq!(
            schedule(None, Reason::Reloaded, hour, now),
            (now, INFO.to_owned())
        );
        assert_eq!(
            schedule(None, Reason::Performed, hour, now),
            (now + hour, INFO.to_owned())
        );
        let later = (now + hour, INFO.to_owned());
        assert_eq!(
            schedule(Some(later.clone()), Reason::Boot, hour, now),
            (now, INFO.to_owned())
        );
        // A voice command or a tag does not move the next refresh.
        assert_eq!(
            schedule(Some(later.clone()), Reason::Performed, hour, now),
            later
        );
    }

    /// A new rabbit (a base made by the migrations): no town, so neither
    /// Météo-France nor api.waqi.info is asked (a download would end in data or
    /// in an error, not in nothing).
    #[tokio::test]
    #[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
    async fn nothing_asked_before_a_town_postgres() -> Result<()> {
        let db = crate::testdb::scratch_database("nabz_rien_avant_une_ville").await?;
        let mut weather =
            weather::Weather::new(watch::channel(None).1, Default::default(), Arc::default())?;
        let (_, _, settings) = weather.settings(&db).await?;
        assert!(weather.fetch(&db, &settings).await?.is_none());
        let mut air = airquality::AirQuality::new()?;
        let (_, _, settings) = air.settings(&db).await?;
        assert!(air.fetch(&db, &settings).await?.is_none());
        // Asked all the same (the card, a tag): the rabbit says why not.
        let said = air
            .message("today", None, &settings)
            .map(|message| message["body"][0]["audio"].clone());
        assert_eq!(said, Some(json!(["nabweatherd/no-location-error.mp3"])));
        Ok(())
    }

    /// LEDs that show nothing of it: no download to refresh them; asked,
    /// the information is downloaded all the same.
    #[test]
    fn downloads_only_when_needed() {
        assert!(downloads(INFO, true));
        assert!(!downloads(INFO, false));
        for asked in ["today", "tomorrow"] {
            assert!(downloads(asked, false), "{asked}");
            assert!(downloads(asked, true), "{asked}");
        }
    }

    #[test]
    fn retry_soon_after_a_failure() {
        let now = Timestamp::now();
        let minute = SignedDuration::from_mins(1);
        let hour = SignedDuration::from_hours(1);
        // Air quality (an hour), weather (five minutes): a minute later.
        assert_eq!(retry_after_failure(1, hour, now), now + minute);
        assert_eq!(
            retry_after_failure(1, SignedDuration::from_mins(5), now),
            now + minute
        );
        // Then 2, 4, 8… minutes, up to the interval.
        let waits: Vec<i64> = (1..=8)
            .map(|failures| {
                now.duration_until(retry_after_failure(failures, hour, now))
                    .as_mins()
            })
            .collect();
        assert_eq!(waits, [1, 2, 4, 8, 16, 32, 60, 60]);
        assert_eq!(retry_after_failure(u32::MAX, hour, now), now + hour);
        assert_eq!(
            retry_after_failure(4, SignedDuration::from_mins(5), now),
            now + SignedDuration::from_mins(5)
        );
        // Never later than the interval.
        let thirty = SignedDuration::from_secs(30);
        assert_eq!(retry_after_failure(1, thirty, now), now + thirty);
        // Saved after the performance, it is kept until due.
        let retry = (retry_after_failure(1, hour, now), INFO.to_owned());
        assert_eq!(
            schedule(
                Some(retry.clone()),
                Reason::Performed,
                SignedDuration::from_hours(1),
                now
            ),
            retry
        );
    }
}
