//! Services that show information on the LEDs, updated regularly from the
//! Internet, and say it on request (NabInfoService of pynab): weather and
//! air quality.
//!
//! The card's "Now" button sets the next performance to now with a type
//! ("today", "tomorrow"); "info" only refreshes the LEDs.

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

/// One information service.
#[allow(async_fn_in_trait)] // used with static dispatch only
pub trait Info {
    /// Name of the pynab service (info id of the LEDs, table prefix).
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
    /// Data from the Internet (None: unavailable).
    async fn fetch(&mut self, db: &Client, settings: &Self::Settings) -> Option<Self::Data>;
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
    /// After a performance (weather: spoken forecasts of its own schedule).
    async fn after_perform(
        &mut self,
        _db: &Client,
        _nabd: &Nabd,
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

/// Message packet: signature, then the sounds.
pub fn message_packet(service: &str, sounds: &[String]) -> Value {
    json!({
        "type": "message",
        "signature": {"audio": [format!("{service}/signature.mp3")]},
        "body": [{"audio": sounds}],
        "expiration": super::expires_in(1),
    })
}

async fn perform<I: Info>(
    service: &mut I,
    db: &Client,
    nabd: &Nabd,
    kind: &str,
    settings: &I::Settings,
) -> Result<()> {
    let data = service.fetch(db, settings).await;
    for (info_id, animation) in service.animations(data.as_ref(), settings) {
        let mut packet = json!({"type": "info", "info_id": info_id});
        if let Some(animation) = animation {
            packet["animation"] = animation;
        }
        nabd.send(&packet).await?;
    }
    if kind != INFO
        && let Some(message) = service.message(kind, data.as_ref(), settings)
    {
        nabd.send(&message).await?;
    }
    Ok(())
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
    let mut events = nabd.subscribe();
    let mut reason = Reason::Boot;
    loop {
        let (saved_when, saved_kind, settings) = service.settings(&db).await?;
        let saved = saved_when.zip(saved_kind.clone());
        let now = Timestamp::now();
        let (when, kind) = schedule(saved.clone(), reason, I::interval(), now);
        if when <= now {
            perform(&mut service, &db, &nabd, &kind, &settings).await?;
            service.after_perform(&db, &nabd, &settings).await?;
            reason = Reason::Performed;
            db.execute(
                &format!("UPDATE {table} SET next_performance_date = NULL, next_performance_type = NULL WHERE id = 1"),
                &[],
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
}
