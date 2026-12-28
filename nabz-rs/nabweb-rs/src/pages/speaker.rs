//! Row of the Bluetooth speaker on the Services page (new in 1.15, issue
//! #4): a phone paired with the rabbit plays its music through it. Off by
//! default. See docs/enceinte-bluetooth.md.
//!
//! - Turning on and off go through `sudo -n` with the exact rules of
//!   `nabweb.sudoers`: on, `nabz-enceinte-allumer.service` (which installs
//!   BlueALSA the first time, then enables the bluetoothd of the speaker);
//!   off, `systemctl disable --now` of that bluetoothd. Its log
//!   ([`Settings::speaker_log`]) ends with a code the card translates.
//! - The phones, the pairing window and forgetting a phone go through BlueZ
//!   on the system bus (`busctl`, as nabweb: the D-Bus policy of nabz,
//!   nabz-enceinte-dbus.conf). The card opens the window (pairable, then
//!   discoverable); nabz does the rest (the bottom LED blue, the agent that
//!   accepts the first phone, the sound, closing the window).
//! - The card loads itself again while its state is about to change
//!   (`data-card-refresh`), and says each new state in a sentence
//!   (`data-card-said`) that nabz.js announces (screen readers).
//! - Privacy: the names of the phones are read from BlueZ for the card
//!   only, never kept nor logged.
//!
//! [`Settings::speaker_log`]: nabweb_settings::Settings::speaker_log

use std::sync::Arc;
use std::time::Duration;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::response::Response;
use nabpresence::protocol::{
    SPEAKER_ADAPTER as ADAPTER, SPEAKER_DEVICE_PREFIX as PHONE_PREFIX, SPEAKER_PHONES,
    SPEAKER_WINDOW_S,
};
use serde::Deserialize;
use serde_json::Value;

use crate::app::{App, AppError, html};
use crate::auth::Session;
use crate::commands::{SPEAKER_OFF, SPEAKER_ON, error_tail, output_of, status_of};
use crate::i18n::{Html, Lang};
use crate::pages::upgrade::read_log;
use crate::units::{Unit, unit_state};

/// The bluetoothd of the speaker (BlueALSA follows it).
const BLUETOOTHD: &str = "nabz-enceinte-bluetoothd.service";
/// The turning on (a oneshot: `activating` while it runs).
const TURN_ON: &str = "nabz-enceinte-allumer.service";
const BUS_WAIT: Duration = Duration::from_secs(10);
const ACTION_WAIT: Duration = Duration::from_secs(30);
/// The card is loaded again this often while it says a state about to
/// change (turning on, the window open).
const REFRESH_S: u32 = 5;

/// Whether the speaker is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Power {
    Off,
    /// `enceinte.sh allumer` runs (BlueALSA installed the first time).
    TurningOn,
    On,
    /// Enabled, but bluetoothd does not run (failed, or restarting).
    Broken,
    /// An older package, without the units of the speaker.
    Missing,
    /// systemctl did not answer.
    Unknown,
}

impl Power {
    /// On, or meant to be (enabled): Turn off is offered.
    pub fn can_turn_off(self) -> bool {
        matches!(self, Power::On | Power::Broken)
    }
}

/// From the state of the bluetoothd of the speaker, and whether the turning
/// on runs (pure: tested without systemd).
pub fn power(bluetoothd: Unit, turning_on: bool) -> Power {
    match bluetoothd {
        _ if turning_on => Power::TurningOn,
        Unit::Installed { running: true, .. } => Power::On,
        Unit::Installed { enabled: true, .. } => Power::Broken,
        Unit::Installed { .. } => Power::Off,
        Unit::Missing => Power::Missing,
        Unit::Unknown => Power::Unknown,
    }
}

/// Why the last turning on failed: the code of the last line of the log of
/// `enceinte.sh allumer` (`échec CODE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The Bluetooth of nabz not prepared (activer-bluetooth.sh).
    Bluetooth,
    /// No chip (hci0).
    Chip,
    /// No package bluez-alsa-utils in this system (Raspbian 11).
    System,
    /// apt failed (the Internet?).
    Installation,
    /// bluetoothd does not start, or a code unknown to this version.
    Start,
}

pub fn parse_failure(last_line: &str) -> Option<Failure> {
    let code = last_line.trim().strip_prefix("échec ")?;
    Some(match code {
        "bluetooth" => Failure::Bluetooth,
        "puce" => Failure::Chip,
        "systeme" => Failure::System,
        "installation" => Failure::Installation,
        _ => Failure::Start,
    })
}

impl Failure {
    /// What to do, in everyday words (msgid).
    fn message(self) -> &'static str {
        match self {
            Failure::Bluetooth => {
                "The Bluetooth of the rabbit is not installed. Ask the person who installed the rabbit for help: it is done once, on the rabbit itself."
            }
            Failure::Chip => {
                "The Bluetooth of the rabbit does not answer. Restart the rabbit (System page), then try again."
            }
            Failure::System => {
                "The system of this rabbit is too old for the speaker: it needs Raspbian 13 (Trixie). Ask the person who installed the rabbit for help."
            }
            Failure::Installation => {
                "The rabbit could not install what the speaker needs. Check that it is connected to the Internet, then try again."
            }
            Failure::Start => {
                "The speaker does not start. Restart the rabbit (System page), then try again."
            }
        }
    }
}

/// A paired phone, for the card only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phone {
    /// Its object in BlueZ (the button Forget sends it back).
    pub path: String,
    /// The name it gave (or its address, if it gave none: BlueZ's Alias).
    pub name: String,
    pub connected: bool,
}

/// What BlueZ says, for the card.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bluetooth {
    /// The name the phones see (Alias of the adapter).
    pub name: String,
    /// The pairing window is open.
    pub discoverable: bool,
    /// Sorted by name.
    pub phones: Vec<Phone>,
}

/// The value of a variant of `busctl --json`: `{"type": "b", "data": true}`.
fn variant<'a>(properties: &'a Value, key: &str) -> Option<&'a Value> {
    properties.get(key)?.get("data")
}

/// The answer of `busctl --json=short call org.bluez /
/// org.freedesktop.DBus.ObjectManager GetManagedObjects` (pure: tested
/// without D-Bus). None if it is not that.
pub fn parse_objects(json: &str) -> Option<Bluetooth> {
    let answer: Value = serde_json::from_str(json).ok()?;
    let objects = answer.get("data")?.get(0)?.as_object()?;
    let adapter = objects.get(ADAPTER)?.get("org.bluez.Adapter1")?;
    let mut phones: Vec<Phone> = objects
        .iter()
        // A phone, not one of its own objects (its player…).
        .filter(|(path, _)| {
            path.strip_prefix(PHONE_PREFIX)
                .is_some_and(|rest| !rest.contains('/'))
        })
        .filter_map(|(path, interfaces)| {
            let device = interfaces.get("org.bluez.Device1")?;
            variant(device, "Paired")?.as_bool()?.then(|| Phone {
                path: path.clone(),
                name: variant(device, "Alias")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                connected: variant(device, "Connected")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            })
        })
        .collect();
    phones.sort_by_key(|phone| phone.name.to_lowercase());
    Some(Bluetooth {
        name: variant(adapter, "Alias")?.as_str()?.to_owned(),
        discoverable: variant(adapter, "Discoverable")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        phones,
    })
}

/// What BlueZ says now, None if it cannot be read.
async fn bluetooth(app: &App) -> Option<Bluetooth> {
    let busctl = app.settings.busctl.to_string_lossy();
    let json = output_of(
        &[
            &busctl,
            "--system",
            "--json=short",
            "call",
            "org.bluez",
            "/",
            "org.freedesktop.DBus.ObjectManager",
            "GetManagedObjects",
        ],
        BUS_WAIT,
    )
    .await;
    parse_objects(&json)
}

/// A property of the adapter set (busctl, as nabweb).
async fn set_adapter(app: &App, property: &str, value: bool) -> bool {
    let busctl = app.settings.busctl.to_string_lossy();
    status_of(
        &[
            &busctl,
            "--system",
            "set-property",
            "org.bluez",
            ADAPTER,
            "org.bluez.Adapter1",
            property,
            "b",
            if value { "true" } else { "false" },
        ],
        BUS_WAIT,
    )
    .await
        == 0
}

/// A button of the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    On,
    Off,
    /// The pairing window opened, for [`SPEAKER_WINDOW_S`].
    Pair,
    /// The phone `id` forgotten: it must be paired again.
    Forget,
}

/// The form of a button (its CSRF token is checked before).
#[derive(Debug, Deserialize)]
pub struct ActionForm {
    action: Action,
    /// The phone, for Forget.
    id: Option<String>,
}

/// Whether the window may be opened: on, closed, fewer than four phones.
pub fn can_pair(power: Power, bluetooth: Option<&Bluetooth>) -> bool {
    power == Power::On
        && bluetooth.is_some_and(|b| !b.discoverable && b.phones.len() < SPEAKER_PHONES)
}

#[derive(Template)]
#[template(path = "speaker/settings.html")]
struct Settings {
    lang: Lang,
    csrf_token: String,
    power: Power,
    failure: Option<Failure>,
    bluetooth: Option<Bluetooth>,
    can_pair: bool,
    full: bool,
    refresh: Option<u32>,
    window_minutes: String,
    /// The sentence of [`said`], ready (the window: its minutes and name),
    /// and whether it says a failure.
    said: Option<Html>,
    said_bad: bool,
    /// The answer of the action just done, if it failed.
    error: Option<Html>,
}

/// What the card says of a state, for those who do not see it change (the
/// toast of nabz.js, read by screen readers), and whether it is a failure:
/// a sentence of the card itself. Phones paired or not at the end of a
/// window are said by nabz.js (it sees the list change).
pub fn said(
    power: Power,
    failure: Option<Failure>,
    bluetooth: Option<&Bluetooth>,
) -> Option<(&'static str, bool)> {
    if let Some(failure) = failure {
        return Some((failure.message(), true));
    }
    match (power, bluetooth) {
        (Power::TurningOn, _) => Some((TURNING_ON, false)),
        (Power::Off, _) => Some(("The speaker is off.", false)),
        (Power::Broken, _) => Some((Failure::Start.message(), true)),
        (Power::On, None) => Some((SILENT, true)),
        (Power::On, Some(bluetooth)) if bluetooth.discoverable => Some((WINDOW_OPEN, false)),
        (Power::On, Some(_)) => Some(("The speaker is on.", false)),
        (Power::Missing | Power::Unknown, _) => None,
    }
}

/// What the card says while the speaker turns on.
const TURNING_ON: &str = "Turning on… The first time, the rabbit installs what it needs from the Internet: it takes a few minutes.";
/// BlueZ silent, the speaker on (the card tries again by itself).
const SILENT: &str = "The Bluetooth of the rabbit does not answer for now: this row tries again by itself. If it lasts more than two minutes, restart the rabbit (System page).";
/// The window open (blocktrans: minutes, name).
const WINDOW_OPEN: &str = "Pairing open for %(minutes)s minutes: on the phone, open the Bluetooth settings and choose “%(name)s”. The bottom LED of the rabbit is blue meanwhile; a sound says when it is done.";

/// The state of the speaker, read now.
async fn state(app: &App) -> (Power, Option<Failure>, Option<Bluetooth>) {
    let systemctl = app.settings.systemctl.to_string_lossy();
    let turning_on = output_of(&[&systemctl, "is-active", TURN_ON], BUS_WAIT).await == "activating";
    let power = power(
        unit_state(&app.settings.systemctl, BLUETOOTHD).await,
        turning_on,
    );
    let failure = match power {
        Power::Off | Power::Broken => {
            let log = read_log(&app.settings.speaker_log).await;
            parse_failure(log.lines().last().unwrap_or_default())
        }
        _ => None,
    };
    let bluetooth = match power {
        Power::On => bluetooth(app).await,
        _ => None,
    };
    (power, failure, bluetooth)
}

async fn render(app: &App, session: &Session, error: Option<Html>) -> Result<Response, AppError> {
    let card = app.card(session).await?;
    let (power, failure, bluetooth) = state(app).await;
    let lang = card.lang;
    let window_minutes = (SPEAKER_WINDOW_S / 60).to_string();
    let (said, said_bad) = match said(power, failure, bluetooth.as_ref()) {
        Some((msgid, bad)) => {
            let name = bluetooth.as_ref().map_or("", |b| b.name.as_str());
            let values = [("minutes", window_minutes.as_str()), ("name", name)];
            (Some(lang.blocktrans(msgid, values)), bad)
        }
        None => (None, false),
    };
    let settings = Settings {
        lang,
        csrf_token: card.csrf_token,
        can_pair: can_pair(power, bluetooth.as_ref()),
        full: bluetooth
            .as_ref()
            .is_some_and(|b| b.phones.len() >= SPEAKER_PHONES),
        refresh: refreshes(power, bluetooth.as_ref()).then_some(REFRESH_S),
        window_minutes,
        said,
        said_bad,
        power,
        failure,
        bluetooth,
        error,
    };
    html(&settings, &card.locale)
}

/// Whether the card loads itself again: its state is about to change (the
/// speaker turning on, the window open, BlueZ silent while it starts).
pub fn refreshes(power: Power, bluetooth: Option<&Bluetooth>) -> bool {
    match power {
        Power::TurningOn => true,
        Power::On => bluetooth.is_none_or(|b| b.discoverable),
        _ => false,
    }
}

/// GET: the card.
pub async fn settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    render(&app, &session, None).await
}

/// Runs a privileged command of the card; its error, if it failed.
async fn privileged(app: &App, command: &[&str]) -> Option<String> {
    match app.privileged.output(command, None, ACTION_WAIT).await {
        Ok(output) if output.status.success() => None,
        Ok(output) => Some(error_tail(&output.stderr)),
        Err(error) => Some(format!("{error:#}")),
    }
}

/// POST `action=on|off|pair|forget` (`id`: the phone, for forget): runs it
/// if the card offers it in the current state (nothing otherwise), then
/// answers the card again, with what failed. A phone to forget must be one
/// of the phones paired now: nothing else of the request reaches BlueZ.
pub async fn act(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(ActionForm { action, id }): Form<ActionForm>,
) -> Result<Response, AppError> {
    let lang = app.card(&session).await?.lang;
    let error = {
        let _one_at_a_time = app.unit_actions.lock().await;
        let (power, _, bluetooth) = state(&app).await;
        match action {
            Action::On if matches!(power, Power::Off | Power::Broken) => {
                privileged(&app, SPEAKER_ON).await.map(|error| {
                    tracing::warn!("speaker: turning on: {error}");
                    Html(lang.t(NOT_SWITCHED).to_owned())
                })
            }
            Action::Off if power.can_turn_off() => {
                privileged(&app, SPEAKER_OFF).await.map(|error| {
                    tracing::warn!("speaker: turning off: {error}");
                    Html(lang.t(NOT_SWITCHED).to_owned())
                })
            }
            Action::Pair if can_pair(power, bluetooth.as_ref()) => {
                // Pairable first: a phone that sees the rabbit can pair.
                // Discoverable refused: not left pairable either.
                let opened = set_adapter(&app, "Pairable", true).await
                    && (set_adapter(&app, "Discoverable", true).await
                        || !set_adapter(&app, "Pairable", false).await);
                (!opened).then(|| {
                    tracing::warn!("speaker: the pairing window not opened");
                    Html(lang.t(NOT_DONE).to_owned())
                })
            }
            Action::Forget => {
                let known = bluetooth.as_ref().and_then(|b| {
                    b.phones
                        .iter()
                        .find(|phone| Some(&phone.path) == id.as_ref())
                });
                match known {
                    Some(phone) if forget(&app, &phone.path).await => None,
                    Some(_) => {
                        tracing::warn!("speaker: a phone not forgotten");
                        Some(Html(lang.t(NOT_DONE).to_owned()))
                    }
                    // Already gone (another page), or not a phone.
                    None => None,
                }
            }
            _ => None,
        }
    };
    render(&app, &session, error).await
}

/// What the card says when BlueZ refused or did not answer.
const NOT_DONE: &str = "The Bluetooth of the rabbit did not answer. Try again in a moment.";
/// What the card says when turning on or off failed (the error itself goes
/// to the log only).
const NOT_SWITCHED: &str = "The speaker could not be turned on (or off). Restart the rabbit (System page), then try again.";

/// The phone at `path` forgotten (RemoveDevice: its pairing erased).
async fn forget(app: &App, path: &str) -> bool {
    let busctl = app.settings.busctl.to_string_lossy();
    status_of(
        &[
            &busctl,
            "--system",
            "call",
            "org.bluez",
            ADAPTER,
            "org.bluez.Adapter1",
            "RemoveDevice",
            "o",
            path,
        ],
        BUS_WAIT,
    )
    .await
        == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_text};
    use crate::fake_tools::executable;
    use crate::units::tests::{MISSING, RUNNING, STOPPED, STOPPED_ENABLED};
    use std::path::Path;

    const ALICE: &str = "/org/bluez/hci0/dev_00_00_5E_00_53_01";
    const BRUNO: &str = "/org/bluez/hci0/dev_00_00_5E_00_53_02";

    /// The answer of busctl for an adapter and its phones (path, name,
    /// paired, connected).
    fn objects(discoverable: bool, phones: &[(&str, &str, bool, bool)]) -> String {
        let mut objects = serde_json::Map::new();
        objects.insert(
            ADAPTER.to_owned(),
            serde_json::json!({"org.bluez.Adapter1": {
                "Alias": {"type": "s", "data": "Nabaztag"},
                "Discoverable": {"type": "b", "data": discoverable},
                "Pairable": {"type": "b", "data": discoverable},
            }}),
        );
        for (path, name, paired, connected) in phones {
            objects.insert(
                (*path).to_owned(),
                serde_json::json!({"org.bluez.Device1": {
                    "Alias": {"type": "s", "data": name},
                    "Paired": {"type": "b", "data": paired},
                    "Connected": {"type": "b", "data": connected},
                }}),
            );
        }
        serde_json::json!({"type": "a{oa{sa{sv}}}", "data": [objects]}).to_string()
    }

    #[test]
    fn etats_de_l_enceinte() {
        let installed = |running, enabled| Unit::Installed { running, enabled };
        assert_eq!(power(installed(false, false), false), Power::Off);
        assert_eq!(power(installed(true, true), false), Power::On);
        assert_eq!(power(installed(false, true), false), Power::Broken);
        // Turning on, whatever bluetoothd says meanwhile.
        assert_eq!(power(installed(false, false), true), Power::TurningOn);
        assert_eq!(power(installed(true, true), true), Power::TurningOn);
        assert_eq!(power(Unit::Missing, false), Power::Missing);
        assert_eq!(power(Unit::Unknown, false), Power::Unknown);
        assert!(Power::On.can_turn_off() && Power::Broken.can_turn_off());
        assert!(!Power::Off.can_turn_off() && !Power::TurningOn.can_turn_off());
    }

    /// The card loads itself again while its state is about to change: the
    /// turning on, the window, and BlueZ silent (the speaker on).
    #[test]
    fn speaker_bluetooth_muet_se_recharge() {
        let closed = Bluetooth::default();
        let open = Bluetooth {
            discoverable: true,
            ..Bluetooth::default()
        };
        assert!(refreshes(Power::TurningOn, None));
        assert!(refreshes(Power::On, None));
        assert!(refreshes(Power::On, Some(&open)));
        assert!(!refreshes(Power::On, Some(&closed)));
        for power in [Power::Off, Power::Broken, Power::Missing, Power::Unknown] {
            assert!(!refreshes(power, None), "{power:?}");
        }
    }

    /// Each state says itself in a sentence (in French too), a failure as
    /// one.
    #[test]
    fn etats_dits() {
        let closed = Bluetooth::default();
        let open = Bluetooth {
            discoverable: true,
            ..Bluetooth::default()
        };
        assert_eq!(
            said(Power::TurningOn, None, None),
            Some((TURNING_ON, false))
        );
        assert_eq!(
            said(Power::Off, Some(Failure::System), None),
            Some((Failure::System.message(), true))
        );
        assert_eq!(said(Power::On, None, None), Some((SILENT, true)));
        assert_eq!(
            said(Power::On, None, Some(&open)),
            Some((WINDOW_OPEN, false))
        );
        assert_eq!(said(Power::Missing, None, None), None);
        let mut sentences = vec![NOT_DONE, NOT_SWITCHED, TURNING_ON, SILENT, WINDOW_OPEN];
        for (power, bluetooth) in [
            (Power::Off, None),
            (Power::Broken, None),
            (Power::On, Some(&closed)),
        ] {
            let (sentence, _) = said(power, None, bluetooth).unwrap_or_default();
            sentences.push(sentence);
        }
        for failure in [
            Failure::Bluetooth,
            Failure::Chip,
            Failure::System,
            Failure::Installation,
            Failure::Start,
        ] {
            sentences.push(failure.message());
        }
        for sentence in sentences {
            assert!(crate::i18n::has_french(sentence), "{sentence}");
        }
    }

    #[test]
    fn codes_du_journal() {
        assert_eq!(parse_failure("échec bluetooth"), Some(Failure::Bluetooth));
        assert_eq!(parse_failure("échec puce\n"), Some(Failure::Chip));
        assert_eq!(parse_failure("échec systeme"), Some(Failure::System));
        assert_eq!(
            parse_failure("échec installation"),
            Some(Failure::Installation)
        );
        assert_eq!(parse_failure("échec demarrage"), Some(Failure::Start));
        // A code of a later version: said as not starting.
        assert_eq!(parse_failure("échec autre"), Some(Failure::Start));
        assert_eq!(parse_failure("fini"), None);
        assert_eq!(parse_failure("démarrage"), None);
        assert_eq!(parse_failure(""), None);
    }

    #[test]
    fn telephones_lus_de_bluez() {
        let json = objects(
            false,
            &[
                (BRUNO, "Téléphone de Bruno", true, true),
                (ALICE, "alice", true, false),
                // Seen, not paired.
                (
                    "/org/bluez/hci0/dev_00_00_5E_00_53_03",
                    "Voisin",
                    false,
                    false,
                ),
            ],
        );
        let bluetooth = parse_objects(&json);
        assert_eq!(
            bluetooth,
            Some(Bluetooth {
                name: "Nabaztag".to_owned(),
                discoverable: false,
                phones: vec![
                    Phone {
                        path: ALICE.to_owned(),
                        name: "alice".to_owned(),
                        connected: false
                    },
                    Phone {
                        path: BRUNO.to_owned(),
                        name: "Téléphone de Bruno".to_owned(),
                        connected: true
                    },
                ],
            })
        );
        // The objects of a phone (its player), another adapter: not phones.
        let mut answer: Value = serde_json::from_str(&json).unwrap_or_default();
        if let Some(map) = answer["data"][0].as_object_mut() {
            map.insert(
                format!("{ALICE}/player0"),
                serde_json::json!({"org.bluez.Device1": {"Paired": {"type": "b", "data": true}}}),
            );
            map.insert(
                "/org/bluez/hci1/dev_00_00_5E_00_53_04".to_owned(),
                serde_json::json!({"org.bluez.Device1": {"Paired": {"type": "b", "data": true}}}),
            );
        }
        let more = parse_objects(&answer.to_string());
        assert_eq!(more.map(|b| b.phones.len()), Some(2));
        // Not an answer of BlueZ.
        assert_eq!(parse_objects(""), None);
        assert_eq!(parse_objects("{\"type\": \"s\", \"data\": [\"x\"]}"), None);
        assert_eq!(
            parse_objects(&serde_json::json!({"data": [{}]}).to_string()),
            None
        );
    }

    /// The window: only on, closed, with fewer than four phones (a fifth
    /// one is refused).
    #[test]
    fn fenetre_proposee() {
        let phones = |count: usize| Bluetooth {
            name: "Nabaztag".to_owned(),
            discoverable: false,
            phones: (0..count)
                .map(|n| Phone {
                    path: format!("{PHONE_PREFIX}00_00_5E_00_53_0{n}"),
                    name: format!("{n}"),
                    connected: false,
                })
                .collect(),
        };
        assert!(can_pair(Power::On, Some(&phones(0))));
        assert!(can_pair(Power::On, Some(&phones(3))));
        assert!(!can_pair(Power::On, Some(&phones(4))));
        let open = Bluetooth {
            discoverable: true,
            ..phones(1)
        };
        assert!(!can_pair(Power::On, Some(&open)));
        assert!(!can_pair(Power::On, None));
        for power in [Power::Off, Power::TurningOn, Power::Broken, Power::Missing] {
            assert!(!can_pair(power, Some(&phones(0))), "{power:?}");
        }
    }

    #[test]
    fn commandes_exactes() -> anyhow::Result<()> {
        assert_eq!(
            SPEAKER_ON.join(" "),
            "/bin/systemctl start --no-block nabz-enceinte-allumer.service"
        );
        assert_eq!(
            SPEAKER_OFF.join(" "),
            "/bin/systemctl disable --now nabz-enceinte-bluetoothd.service"
        );
        let rules =
            std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("nabweb.sudoers"))?;
        for command in [SPEAKER_ON, SPEAKER_OFF] {
            let rule = format!("nabweb ALL=(root) NOPASSWD: {}", command.join(" "));
            assert!(rules.lines().any(|line| line == rule), "{rule}");
        }
        let action = |text: &str| serde_json::from_str::<Action>(text).ok();
        assert_eq!(action("\"on\""), Some(Action::On));
        assert_eq!(action("\"forget\""), Some(Action::Forget));
        assert_eq!(action("\"remove\""), None);
        Ok(())
    }

    /// A fake systemctl (the state of bluetoothd in `state`, the turning on
    /// running while `turning` exists), a fake sudo (each command in
    /// `sudo.log`, the state changed as systemd would) and a fake busctl
    /// (each command in `busctl.log`; the objects of BlueZ in
    /// `objects.json`; refused while `busctl-fails` exists).
    fn fake(directory: &Path, state: &str, json: &str) -> anyhow::Result<()> {
        std::fs::write(directory.join("state"), state)?;
        std::fs::write(directory.join("objects.json"), json)?;
        let dir = directory.display();
        executable(
            &directory.join("systemctl"),
            &format!(
                "#!/bin/sh\n\
                 case \"$*\" in\n\
                 'show --property=LoadState --property=ActiveState --property=UnitFileState \
                 nabz-enceinte-bluetoothd.service') cat '{dir}/state';;\n\
                 'is-active nabz-enceinte-allumer.service') \
                 if [ -e '{dir}/turning' ]; then echo activating; else echo inactive; exit 3; fi;;\n\
                 *) exit 1;;\n\
                 esac\n"
            ),
        )?;
        executable(
            &directory.join("sudo"),
            &format!(
                "#!/bin/sh\n\
                 echo \"$*\" >> '{dir}/sudo.log'\n\
                 case \"$*\" in\n\
                 '/bin/systemctl start --no-block nabz-enceinte-allumer.service') touch '{dir}/turning';;\n\
                 '/bin/systemctl disable --now nabz-enceinte-bluetoothd.service') printf '{STOPPED}' > '{dir}/state';;\n\
                 *) echo \"sudo: not allowed: $*\" >&2; exit 1;;\n\
                 esac\n"
            ),
        )?;
        executable(
            &directory.join("busctl"),
            &format!(
                "#!/bin/sh\n\
                 echo \"$*\" >> '{dir}/busctl.log'\n\
                 [ -e '{dir}/busctl-fails' ] && exit 1\n\
                 case \"$*\" in\n\
                 *GetManagedObjects) cat '{dir}/objects.json';;\n\
                 esac\n"
            ),
        )?;
        Ok(())
    }

    fn adjust(directory: &Path) -> impl FnOnce(&mut nabweb_settings::Settings) {
        let directory = directory.to_owned();
        move |settings| {
            settings.systemctl = directory.join("systemctl");
            settings.busctl = directory.join("busctl");
            settings.speaker_log = directory.join("enceinte.log");
            settings.sudo = vec![directory.join("sudo").to_string_lossy().into_owned()];
        }
    }

    fn log(directory: &Path, name: &str) -> String {
        std::fs::read_to_string(directory.join(name)).unwrap_or_default()
    }

    async fn english(directory: &Path) -> anyhow::Result<TestApp> {
        let test = TestApp::with_database(adjust(directory)).await?;
        crate::db::set_locale(&*test.app.db.client().await?, "en_US").await?;
        Ok(test)
    }

    async fn card(test: &TestApp) -> anyhow::Result<String> {
        body_text(test.get("/nabspeaker/settings").await?).await
    }

    async fn act(test: &TestApp, fields: &[(&str, &str)]) -> anyhow::Result<String> {
        body_text(test.post_form("/nabspeaker/settings", fields).await?).await
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn etats_de_la_carte() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let dir = directory.path();
        fake(dir, STOPPED, &objects(false, &[]))?;
        let test = english(dir).await?;

        let off = card(&test).await?;
        assert!(off.contains("data-action=\"on\""), "{off}");
        assert!(!off.contains("data-action=\"off\""), "{off}");
        assert!(!off.contains("data-card-refresh"), "{off}");
        assert!(off.contains("a few minutes"), "{off}");

        // The last turning on failed: said in everyday words.
        std::fs::write(
            dir.join("enceinte.log"),
            "allumage\ninstallation de BlueALSA\néchec systeme\n",
        )?;
        let failed = card(&test).await?;
        assert!(failed.contains("needs Raspbian 13 (Trixie)"), "{failed}");
        // Said to screen readers too, as a failure.
        assert!(
            failed.contains("data-card-said=\"The system of this rabbit"),
            "{failed}"
        );
        assert!(failed.contains("data-card-said-bad"), "{failed}");
        assert!(failed.contains("data-action=\"on\""), "{failed}");

        std::fs::write(dir.join("turning"), "")?;
        let turning = card(&test).await?;
        assert!(turning.contains("data-card-refresh=\"5\""), "{turning}");
        assert!(turning.contains("Turning on"), "{turning}");
        assert!(!turning.contains("data-action"), "{turning}");
        assert!(!turning.contains("needs Raspbian"), "{turning}");
        // The state in the summary: never « off » while it turns on.
        assert!(
            turning.contains("<span class=\"tag\">turning on…</span>"),
            "{turning}"
        );
        assert!(!turning.contains(">off<"), "{turning}");
        std::fs::remove_file(dir.join("turning"))?;

        std::fs::write(dir.join("state"), RUNNING)?;
        std::fs::write(
            dir.join("objects.json"),
            objects(false, &[(ALICE, "<Alice>", true, true)]),
        )?;
        let on = card(&test).await?;
        assert!(on.contains("“Nabaztag”"), "{on}");
        assert!(on.contains("data-action=\"pair\""), "{on}");
        assert!(on.contains("data-action=\"off\""), "{on}");
        // The name of the phone, escaped; its object for Forget.
        assert!(
            on.contains("&#60;Alice&#62;") && !on.contains("<Alice>"),
            "{on}"
        );
        assert!(on.contains(&format!("data-id=\"{ALICE}\"")), "{on}");
        assert!(on.contains("connected"), "{on}");
        assert!(!on.contains("data-card-refresh"), "{on}");
        assert!(on.contains("data-card-said=\"The speaker is on.\""), "{on}");
        assert!(!on.contains("data-card-said-bad"), "{on}");
        // The name, for the toast that says a phone paired.
        assert!(on.contains("data-name=\"&#60;Alice&#62;\""), "{on}");

        // The window open: said, the card follows it.
        std::fs::write(dir.join("objects.json"), objects(true, &[]))?;
        let open = card(&test).await?;
        assert!(open.contains("Pairing open for 2 minutes"), "{open}");
        assert!(open.contains("data-card-refresh=\"5\""), "{open}");
        assert!(!open.contains("data-action=\"pair\""), "{open}");
        assert!(open.contains("No phone paired yet."), "{open}");
        assert!(
            open.contains("data-said-paired=\"Phone paired: %(name)s.\""),
            "{open}"
        );

        // Four phones: no window, said why.
        let four: Vec<String> = (1..=4)
            .map(|n| format!("{PHONE_PREFIX}00_00_5E_00_53_0{n}"))
            .collect();
        let phones: Vec<(&str, &str, bool, bool)> = four
            .iter()
            .map(|path| (path.as_str(), "x", true, false))
            .collect();
        std::fs::write(dir.join("objects.json"), objects(false, &phones))?;
        let full = card(&test).await?;
        assert!(!full.contains("data-action=\"pair\""), "{full}");
        assert!(full.contains("Four phones are paired"), "{full}");

        // BlueZ silent: said, Turn off still offered.
        std::fs::write(dir.join("busctl-fails"), "")?;
        let silent = card(&test).await?;
        assert!(silent.contains("does not answer for now"), "{silent}");
        assert!(silent.contains("data-action=\"off\""), "{silent}");
        // It tries again by itself (no row to open again).
        assert!(silent.contains("data-card-refresh=\"5\""), "{silent}");
        std::fs::remove_file(dir.join("busctl-fails"))?;

        // Enabled, not running.
        std::fs::write(dir.join("state"), STOPPED_ENABLED)?;
        std::fs::remove_file(dir.join("enceinte.log"))?;
        let broken = card(&test).await?;
        assert!(broken.contains("The speaker does not start."), "{broken}");
        assert!(
            broken.contains("<span class=\"tag bad\">broken</span>"),
            "{broken}"
        );
        assert!(broken.contains("data-action=\"on\"") && broken.contains("data-action=\"off\""));

        std::fs::write(dir.join("state"), MISSING)?;
        let missing = card(&test).await?;
        assert!(
            missing.contains("update nabz first (System page)"),
            "{missing}"
        );
        assert!(
            missing.contains(">missing</span>") && !missing.contains("—"),
            "{missing}"
        );
        assert!(!missing.contains("data-action"), "{missing}");

        // In French.
        crate::db::set_locale(&*test.app.db.client().await?, "fr_FR").await?;
        std::fs::write(dir.join("state"), STOPPED)?;
        let french = card(&test).await?;
        assert!(french.contains("Enceinte Bluetooth"), "{french}");
        assert!(french.contains("Allumer"), "{french}");
        assert!(
            french.contains("data-card-said=\"L'enceinte est éteinte.\""),
            "{french}"
        );
        assert_eq!(log(dir, "sudo.log"), "");
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn actions_de_la_carte() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let dir = directory.path();
        fake(
            dir,
            STOPPED,
            &objects(false, &[(ALICE, "Alice", true, false)]),
        )?;
        let test = english(dir).await?;

        // Off: neither pairing nor forgetting reaches BlueZ.
        act(&test, &[("action", "pair")]).await?;
        act(&test, &[("action", "forget"), ("id", ALICE)]).await?;
        act(&test, &[("action", "off")]).await?;
        assert_eq!(log(dir, "busctl.log"), "");
        assert_eq!(log(dir, "sudo.log"), "");

        let turning = act(&test, &[("action", "on")]).await?;
        assert_eq!(
            log(dir, "sudo.log"),
            "/bin/systemctl start --no-block nabz-enceinte-allumer.service\n"
        );
        assert!(turning.contains("Turning on"), "{turning}");
        // Turning on: not again.
        act(&test, &[("action", "on")]).await?;
        assert_eq!(log(dir, "sudo.log").lines().count(), 1);
        std::fs::remove_file(dir.join("turning"))?;

        std::fs::write(dir.join("state"), RUNNING)?;
        std::fs::remove_file(dir.join("busctl.log")).ok();
        act(&test, &[("action", "pair")]).await?;
        let calls = log(dir, "busctl.log");
        let set: Vec<&str> = calls
            .lines()
            .filter(|l| l.contains("set-property"))
            .collect();
        assert_eq!(
            set,
            [
                "--system set-property org.bluez /org/bluez/hci0 org.bluez.Adapter1 Pairable b true",
                "--system set-property org.bluez /org/bluez/hci0 org.bluez.Adapter1 Discoverable b true",
            ]
        );

        // Discoverable refused: not left pairable (a window without the blue
        // LED), and said.
        std::fs::remove_file(dir.join("busctl.log"))?;
        let script = std::fs::read_to_string(dir.join("busctl"))?;
        executable(
            &dir.join("busctl"),
            &script.replace(
                "*GetManagedObjects)",
                "*'Discoverable b true') exit 1;;\n*GetManagedObjects)",
            ),
        )?;
        let refused = act(&test, &[("action", "pair")]).await?;
        assert!(refused.contains("did not answer. Try again"), "{refused}");
        assert!(
            log(dir, "busctl.log")
                .lines()
                .any(|l| l.ends_with("Adapter1 Pairable b false")),
            "{}",
            log(dir, "busctl.log")
        );
        executable(&dir.join("busctl"), &script)?;

        // Forget: only a phone paired now.
        std::fs::remove_file(dir.join("busctl.log"))?;
        for id in [
            BRUNO,
            "/org/bluez/hci0",
            "/org/bluez/hci0/dev_00_00_5E_00_53_01/player0",
            "",
        ] {
            act(&test, &[("action", "forget"), ("id", id)]).await?;
        }
        act(&test, &[("action", "forget")]).await?;
        assert!(!log(dir, "busctl.log").contains("RemoveDevice"));
        act(&test, &[("action", "forget"), ("id", ALICE)]).await?;
        assert!(log(dir, "busctl.log").lines().any(|line| line
            == format!(
                "--system call org.bluez /org/bluez/hci0 org.bluez.Adapter1 RemoveDevice o {ALICE}"
            )));

        // BlueZ refuses: said.
        std::fs::write(
            dir.join("objects.json"),
            objects(false, &[(ALICE, "Alice", true, false)]),
        )?;
        let script = std::fs::read_to_string(dir.join("busctl"))?;
        executable(
            &dir.join("busctl"),
            &script.replace(
                "*GetManagedObjects)",
                "*RemoveDevice*) exit 1;;\n*GetManagedObjects)",
            ),
        )?;
        let refused = act(&test, &[("action", "forget"), ("id", ALICE)]).await?;
        assert!(refused.contains("did not answer. Try again"), "{refused}");

        let off = act(&test, &[("action", "off")]).await?;
        assert!(log(dir, "sudo.log")
            .lines()
            .any(|line| line == "/bin/systemctl disable --now nabz-enceinte-bluetoothd.service"));
        assert!(off.contains("data-action=\"on\""), "{off}");
        Ok(())
    }
}
