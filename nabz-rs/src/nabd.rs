//! Connection to nabd-rs (or pynab's nabd), the daemon that drives the
//! rabbit: the client of the crate `nabclient`, shared with the
//! third-party applications.
//!
//! The main connection serves most services of nabz: it subscribes to
//! their events (voice commands `asr/<service>`, tags `rfid/<service>`,
//! button) and hands them to each service through a broadcast channel. The interactive services and
//! Mastodon change the mode of their connection: they have their own
//! (`on_own_connection`). When nabd goes away, nabz stops with an error and
//! systemd restarts it.

use anyhow::Result;
pub use nabclient::{ADDRESS, Event, Nabd, next_event};
use tokio::sync::broadcast;

/// Runs `service` on a connection of its own (subscribed to
/// `subscriptions`) until nabd goes away: for the services that change the
/// mode of their connection (interactive services, Mastodon's ears).
pub async fn on_own_connection<F, Fut>(subscriptions: &[&str], service: F) -> Result<()>
where
    F: FnOnce(std::sync::Arc<Nabd>, broadcast::Receiver<Event>) -> Fut,
    Fut: Future<Output = Result<()>>,
{
    let (nabd, _state, reader) = Nabd::connect(ADDRESS, subscriptions).await?;
    let nabd = std::sync::Arc::new(nabd);
    let events = nabd.events();
    tokio::select! {
        result = reader.run() => result,
        result = service(nabd, events) => result,
    }
}
