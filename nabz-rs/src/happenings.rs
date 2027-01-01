//! What the services of nabz tell the others (new in 1.15), beside the
//! events of nabd: one channel, heard at the same moment by the webhook of
//! the automations (`automations::webhook`), by the people of the warren
//! who receive the alerts (`people`) and by the Telegram bot (the rain,
//! 1.24). Each listener keeps what is his.

use tokio::sync::broadcast;

/// A happening of nabz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Happening {
    /// Somebody came home (Welcome home), after the absence of its row.
    WelcomeHome,
    /// The Room said an alert: the air too dry or too humid.
    RoomAlert(nabclient::climate::Air),
    /// A service keeps failing: the title of its row, in French, as on the
    /// Services page (`main.rs`).
    Failing(&'static str),
    /// The rain within the hour is near (1.24): for the Telegram accounts
    /// that asked for it (`/pluie`).
    Rain(meteofrance::rain::Warning),
}

/// Where the services tell their [`Happening`]s. Cheap to clone.
#[derive(Debug, Clone)]
pub struct Happenings(broadcast::Sender<Happening>);

/// Happenings waiting for a listener: they are few (a return, an alert a
/// day, a service failing).
const WAITING: usize = 16;

impl Default for Happenings {
    fn default() -> Happenings {
        Happenings(broadcast::channel(WAITING).0)
    }
}

impl Happenings {
    /// Tells `happening`: lost for a listener that does not run.
    pub fn tell(&self, happening: Happening) {
        tracing::debug!(?happening, "told");
        let _ = self.0.send(happening);
    }

    /// The happenings told from now on.
    pub fn subscribe(&self) -> broadcast::Receiver<Happening> {
        self.0.subscribe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nabclient::climate::Air;

    /// Told while nobody listens: lost, no error; once listened, heard by
    /// every listener.
    #[test]
    fn heard_by_every_listener() {
        let happenings = Happenings::default();
        happenings.tell(Happening::Failing("Météo"));
        let mut webhook = happenings.subscribe();
        let mut people = happenings.subscribe();
        happenings.clone().tell(Happening::RoomAlert(Air::Humid));
        for listener in [&mut webhook, &mut people] {
            assert_eq!(listener.try_recv(), Ok(Happening::RoomAlert(Air::Humid)));
            assert!(listener.try_recv().is_err());
        }
    }
}
