//! The alerts of the rabbit to its people (new in 1.15): written, in the
//! same private messages as the answers, to the people of the warren row
//! whose box « Reçoit les alertes » is ticked, for the alerts ticked in the
//! row. Each event is told once: a version once (`alerted_release`), a
//! service once while it keeps failing (`services::supervise`; by the title
//! of its row, as on the Services page), the air of
//! the room once each time the rabbit says it (`climate`). Nothing private
//! beyond what is needed: no figure, no address, no name of a person.
//!
//! The other services tell them ([`crate::happenings`], the channel the
//! webhook of the automations hears too); the service of the people sends
//! them, while it runs (the row on, somebody allowed): told when it does
//! not, an alert is lost, as nobody would read it. With no
//! relay connected, an alert waits ([`Pending`]); the services that failed
//! meanwhile are told in one message.

use std::time::{Duration, Instant};

use nabclient::climate::Air;

use crate::happenings::Happening;

/// The alerts waiting for a relay: beyond, the oldest go.
const RAISED: usize = 8;
/// An alert waits this long at most for a relay.
pub const WAIT_AT_MOST: Duration = Duration::from_secs(3600);

/// What a failing service lets do from afar, with the remote help on, to
/// a person who may restart the rabbit: restart one of its services
/// (`/relancer`, which lists them), and send its last errors to the person
/// who helps (`/journal`); then where the remote help is told.
const REMOTE_HELP: &str = "Avec l'aide à distance : /relancer relance un de ses services (si tu \
     as le droit de redémarrer le lapin) ; /journal donne ses dernières erreurs, à envoyer à qui \
     t'aide.\nAide : \
     https://github.com/herve-checkfirst/pynab-rs/blob/main/docs/garenne.md#laide-%C3%A0-distance";

/// An alert of the rabbit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Alert {
    /// A newer version of nabz is published.
    Release(String),
    /// These services of nabz keep failing: the titles of their rows (in
    /// French, as on the Services page: `main.rs`), one at least.
    Failing(Vec<&'static str>),
    /// The air of the room, as the rabbit just said it (Room row).
    Room(Air),
}

/// The alerts ticked in the warren row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ticked {
    pub upgrade: bool,
    pub failure: bool,
    pub room: bool,
}

impl Alert {
    /// The alert of `happening`, if it is one: never a return home (private).
    pub fn of(happening: Happening) -> Option<Alert> {
        match happening {
            Happening::Failing(row) => Some(Alert::Failing(vec![row])),
            Happening::RoomAlert(air) => Some(Alert::Room(air)),
            // Written by Telegram, to the accounts that asked for it.
            Happening::WelcomeHome | Happening::Rain(_) => None,
        }
    }

    /// Is it one of the alerts `ticked`?
    pub fn ticked(&self, ticked: Ticked) -> bool {
        match self {
            Alert::Release(_) => ticked.upgrade,
            Alert::Failing(_) => ticked.failure,
            Alert::Room(_) => ticked.room,
        }
    }

    /// What the rabbit writes (in French, as its answers); None: nothing
    /// to say (a pleasant air).
    pub fn text(&self) -> Option<String> {
        match self {
            Alert::Release(version) => Some(format!(
                "🆕 Une nouvelle version de nabz est disponible : {version}. Pour l'installer : \
                 page Système de l'interface du lapin."
            )),
            Alert::Failing(rows) => {
                let named: Vec<String> = rows.iter().map(|row| format!("« {row} »")).collect();
                let (rows, does) = match named.as_slice() {
                    [] => return None,
                    [one] => (
                        format!("La ligne {one}"),
                        "s'arrête sans cesse. Elle repart toute seule",
                    ),
                    [first @ .., last] => (
                        format!("Les lignes {} et {last}", first.join(", ")),
                        "s'arrêtent sans cesse. Elles repartent toutes seules",
                    ),
                };
                Some(format!(
                    "⚠️ {rows} du lapin {does} ; si ça dure, redémarre le lapin.\n{REMOTE_HELP}"
                ))
            }
            Alert::Room(air) => air.alert(true).map(|said| format!("🌡️ Pièce : {said}")),
        }
    }
}

/// The alerts waiting for a relay connected, the oldest first; each waits
/// [`WAIT_AT_MOST`], [`RAISED`] at most.
#[derive(Debug, Default)]
pub struct Pending(Vec<(Alert, Instant)>);

impl Pending {
    pub fn push(&mut self, alert: Alert, now: Instant) {
        if self.0.iter().any(|(waiting, _)| *waiting == alert) {
            return;
        }
        if self.0.len() >= RAISED {
            self.0.remove(0);
        }
        self.0.push((alert, now));
    }

    /// The alerts to send now, those waited too long forgotten; the
    /// services failing in one alert (where the first was), each once.
    pub fn take(&mut self, now: Instant) -> Vec<Alert> {
        let mut taken: Vec<Alert> = Vec::new();
        let mut failing: Option<usize> = None;
        for (alert, at) in std::mem::take(&mut self.0) {
            if now.saturating_duration_since(at) >= WAIT_AT_MOST {
                continue;
            }
            match (alert, failing.and_then(|index| taken.get_mut(index))) {
                (Alert::Failing(rows), Some(Alert::Failing(all))) => {
                    for row in rows {
                        if !all.contains(&row) {
                            all.push(row);
                        }
                    }
                }
                (alert, _) => {
                    if matches!(alert, Alert::Failing(_)) {
                        failing = Some(taken.len());
                    }
                    taken.push(alert);
                }
            }
        }
        taken
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_alert_has_its_box() {
        let none = Ticked::default();
        let all = Ticked {
            upgrade: true,
            failure: true,
            room: true,
        };
        for alert in [
            Alert::Release("1.15.0".to_owned()),
            Alert::Failing(vec!["Météo"]),
            Alert::Room(Air::Dry),
        ] {
            assert!(!alert.ticked(none) && alert.ticked(all), "{alert:?}");
        }
        let room_only = Ticked {
            room: true,
            ..Ticked::default()
        };
        assert!(Alert::Room(Air::Humid).ticked(room_only));
        assert!(!Alert::Failing(vec!["Météo"]).ticked(room_only));
    }

    /// Nothing private: the version, the name of the service, the side of
    /// the air; never a figure.
    #[test]
    fn texts_say_what_is_needed() {
        let text = Alert::Release("1.15.0".to_owned())
            .text()
            .unwrap_or_default();
        assert!(text.contains("1.15.0") && text.contains("page Système"));
        let text = Alert::Room(Air::Dry).text().unwrap_or_default();
        assert_eq!(text, "🌡️ Pièce : L'air est trop sec.");
        assert!(!text.chars().any(|c| c.is_ascii_digit()));
        assert_eq!(Alert::Room(Air::Pleasant).text(), None);
        assert_eq!(
            Alert::Failing(vec!["Météo"]).text().unwrap_or_default(),
            "⚠️ La ligne « Météo » du lapin s'arrête sans cesse. Elle repart toute seule ; si ça \
             dure, redémarre le lapin.\n\
             Avec l'aide à distance : /relancer relance un de ses services (si tu as le droit de \
             redémarrer le lapin) ; /journal donne ses dernières erreurs, à envoyer à qui t'aide.\n\
             Aide : https://github.com/herve-checkfirst/pynab-rs/blob/main/docs/garenne.md#laide-%C3%A0-distance"
        );
        assert!(
            Alert::Failing(vec!["Météo", "Mastodon", "Garenne"])
                .text()
                .is_some_and(|text| text.starts_with(
                    "⚠️ Les lignes « Météo », « Mastodon » et « Garenne » du lapin s'arrêtent \
                     sans cesse. Elles repartent toutes seules ;"
                ))
        );
        assert_eq!(Alert::Failing(Vec::new()).text(), None);
    }

    /// The link of a failing service leads to its section of the docs.
    #[test]
    fn remote_help_link_leads_to_its_section() {
        let docs = include_str!("../../../docs/garenne.md");
        assert!(docs.contains("\n## L'aide à distance\n"));
        assert!(REMOTE_HELP.ends_with("/docs/garenne.md#laide-%C3%A0-distance"));
    }

    /// A failing service and the air of the room are alerts; a return
    /// home is not (private).
    #[test]
    fn alerts_of_the_happenings() {
        assert_eq!(
            Alert::of(Happening::Failing("Météo")),
            Some(Alert::Failing(vec!["Météo"]))
        );
        assert_eq!(
            Alert::of(Happening::RoomAlert(Air::Dry)),
            Some(Alert::Room(Air::Dry))
        );
        assert_eq!(Alert::of(Happening::WelcomeHome), None);
    }

    /// No relay: an alert waits, once, an hour at most, eight at most.
    #[test]
    fn alerts_wait_for_a_relay() {
        let start = Instant::now();
        let mut pending = Pending::default();
        pending.push(Alert::Failing(vec!["Météo"]), start);
        pending.push(Alert::Failing(vec!["Météo"]), start);
        assert_eq!(pending.take(start), vec![Alert::Failing(vec!["Météo"])]);
        assert!(pending.is_empty());
        pending.push(Alert::Room(Air::Dry), start);
        assert!(pending.take(start + WAIT_AT_MOST).is_empty());
        let names = ["a", "b", "c", "d", "e", "f", "g", "h", "i"];
        for name in names {
            pending.push(Alert::Failing(vec![name]), start);
        }
        // Eight kept, the oldest gone; told in one message.
        assert_eq!(
            pending.take(start),
            vec![Alert::Failing(names[1..].to_vec())]
        );
    }

    /// After a cut, the services failing meanwhile are told together,
    /// each once, where the first was; the other alerts apart.
    #[test]
    fn failing_told_together() {
        let start = Instant::now();
        let mut pending = Pending::default();
        pending.push(Alert::Room(Air::Dry), start);
        pending.push(Alert::Failing(vec!["Météo"]), start);
        pending.push(Alert::Release("1.15.1".to_owned()), start);
        pending.push(Alert::Failing(vec!["Mastodon"]), start);
        pending.push(Alert::Failing(vec!["Météo", "Garenne"]), start);
        assert_eq!(
            pending.take(start),
            vec![
                Alert::Room(Air::Dry),
                Alert::Failing(vec!["Météo", "Mastodon", "Garenne"]),
                Alert::Release("1.15.1".to_owned()),
            ]
        );
    }
}
