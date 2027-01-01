//! The events of the rabbit sent to the automation: one POST of JSON per
//! event, to the address of the row, signed.
//!
//! The body: `{"event": …, "id": <16 hexadecimal digits, drawn for each
//! event>, "rabbit": <host name>, "time": <Unix seconds>, "value": …}`
//! (`value` and `app` only for the events that have one, see [`Event`]),
//! its keys in alphabetical order, without spaces. The headers:
//! - `X-Nabz-Timestamp`: the time of the body, in Unix seconds;
//! - `X-Nabz-Signature`: `sha256=` and the HMAC-SHA256 (hexadecimal) of
//!   `<timestamp>.<body>`, keyed with the secret of the row.
//!
//! The automation computes the same HMAC and refuses a body whose time is
//! more than 5 minutes away from its own (a replay later than that); to
//! drop a replay within these 5 minutes, it keeps the `id`s it has seen.
//!
//! Bounded: at most [`QUEUE`] events wait (the others are dropped), each
//! one sent once, within [`SEND_WITHIN`], never again: a slow or absent
//! automation holds nothing up. The logs name the host of the address and
//! the answer only, never the event (a return home is private).
//!
//! What became of the last send, a test included, is written in the row
//! (`sent_at`, `sent_outcome`, `sent_status`, migration 0024), for the card
//! to say it. The button « Send a test » of the card writes
//! `test_asked_at` and reloads the services: an event `test` goes at once,
//! and its `test_answered_at`, `test_outcome` and `test_status` tell the
//! card what became of it (not of an event sent meanwhile).

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, bail};
use hmac::{Hmac, KeyInit, Mac};
use jiff::Timestamp;
use nabweb_settings::automations::Sent;
use serde_json::{Value, json};
use sha2::Sha256;
use tokio::sync::{broadcast, mpsc, watch};
use tokio_postgres::Client;

use super::Settings;
use crate::happenings::{Happening, Happenings};
use crate::mqtt::topics::{BUTTON_EVENTS, tag_id};
use crate::nabd::{self, Nabd};
use crate::services::tags::url_host;
use crate::services::wait_or_reload;

/// Events waiting to be sent; beyond them, dropped.
pub const QUEUE: usize = 8;
/// An event is sent within this, or never.
pub use nabweb_settings::automations::SEND_WITHIN;
/// The row unreadable: read again after this.
const RETRY: Duration = Duration::from_secs(120);

/// The headers of the signature.
pub const TIMESTAMP_HEADER: &str = "X-Nabz-Timestamp";
pub const SIGNATURE_HEADER: &str = "X-Nabz-Signature";

/// An event for the automation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The head button: `click`, `double_click`, `click_and_hold`.
    Button(String),
    /// A tag on the nose: its identifier (the same as on MQTT, never its
    /// uid) and its application.
    Tag {
        id: String,
        app: String,
    },
    /// A gesture of the accelerometer: `tilt_left`, `tap`…
    Gesture(String),
    /// Somebody came home (Welcome home).
    WelcomeHome,
    /// An alert of the Room: `too_dry` or `too_humid`.
    RoomAlert(&'static str),
    /// The rabbit fell asleep, or woke up.
    Asleep,
    Awake,
    /// The button « Send a test » of the card.
    Test,
}

impl Event {
    /// The event of nabd, if the automation gets one (a change of state:
    /// from `before`).
    pub fn of_nabd(event: &nabd::Event, before: Option<&str>, tag_salt: &str) -> Option<Event> {
        match event {
            nabd::Event::Button(kind) if BUTTON_EVENTS.contains(&kind.as_str()) => {
                Some(Event::Button(kind.clone()))
            }
            nabd::Event::Rfid { app, uid, .. } => Some(Event::Tag {
                id: tag_id(tag_salt, uid),
                app: app.clone(),
            }),
            nabd::Event::Gesture(name)
                if nabclient::gestures::GESTURES.contains(&name.as_str()) =>
            {
                Some(Event::Gesture(name.clone()))
            }
            // The first state known is not a change.
            nabd::Event::State(state) => match (before?, state.as_str()) {
                (before, "asleep") if before != "asleep" => Some(Event::Asleep),
                ("asleep", now) if now != "asleep" => Some(Event::Awake),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn of_happening(happening: Happening) -> Option<Event> {
        use nabclient::climate::Air;
        match happening {
            Happening::WelcomeHome => Some(Event::WelcomeHome),
            Happening::RoomAlert(Air::Dry) => Some(Event::RoomAlert("too_dry")),
            Happening::RoomAlert(Air::Humid) => Some(Event::RoomAlert("too_humid")),
            Happening::RoomAlert(Air::Pleasant) => None,
            // For the people alerted only; for the Telegram accounts that
            // asked for it.
            Happening::Failing(_) | Happening::Rain(_) => None,
        }
    }

    /// The body sent, `rabbit` being the host name, `time` Unix seconds,
    /// `id` that of this event only.
    pub fn body(&self, id: &str, rabbit: &str, time: i64) -> String {
        let (name, value, app) = match self {
            Event::Button(kind) => ("button", Some(kind.as_str()), None),
            Event::Tag { id, app } => ("tag", Some(id.as_str()), Some(app.as_str())),
            Event::Gesture(name) => ("gesture", Some(name.as_str()), None),
            Event::WelcomeHome => ("welcome_home", None, None),
            Event::RoomAlert(air) => ("room_alert", Some(*air), None),
            Event::Asleep => ("asleep", None, None),
            Event::Awake => ("awake", None, None),
            Event::Test => ("test", None, None),
        };
        let mut body = json!({"event": name, "id": id, "rabbit": rabbit, "time": time});
        if let Some(value) = value {
            body["value"] = Value::from(value);
        }
        if let Some(app) = app {
            body["app"] = Value::from(app);
        }
        body.to_string()
    }
}

/// The HMAC-SHA256 (hexadecimal) of `<time>.<body>`, keyed with `secret`.
pub fn sign(secret: &str, time: i64, body: &str) -> String {
    // Any length of key is accepted by HMAC.
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else {
        return String::new();
    };
    mac.update(time.to_string().as_bytes());
    mac.update(b".");
    mac.update(body.as_bytes());
    nabweb_settings::secret::hex(&mac.finalize().into_bytes())
}

/// The identifier of an event: 8 bytes of the system's generator, in
/// hexadecimal (empty if the generator fails: the event still goes).
fn event_id() -> String {
    let mut bytes = [0u8; 8];
    match getrandom::fill(&mut bytes) {
        Ok(()) => nabweb_settings::secret::hex(&bytes),
        Err(_) => String::new(),
    }
}

/// Where the events go, and the key of their signature.
#[derive(Clone, PartialEq, Eq)]
pub struct Target {
    pub url: reqwest::Url,
    pub secret: String,
}

/// Without the secret, which a log must never show.
impl std::fmt::Debug for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Target")
            .field("url", &self.url.as_str())
            .field("secret", &super::hidden(&self.secret))
            .finish()
    }
}

impl Target {
    /// The target of the row; None if nothing is to be sent (off, no
    /// address, no secret, an address that is not http(s) or that is the
    /// rabbit itself: the card refuses them).
    pub fn of(settings: &Settings) -> Option<Target> {
        if !settings.enabled
            || settings.webhook_url.is_empty()
            || settings.webhook_secret.is_empty()
        {
            return None;
        }
        let url = reqwest::Url::parse(&settings.webhook_url).ok()?;
        if !matches!(url.scheme(), "http" | "https") || crate::http::is_rabbit_literal(&url) {
            tracing::warn!(
                host = url_host(&settings.webhook_url),
                "automations: webhook address refused"
            );
            return None;
        }
        Some(Target {
            url,
            secret: settings.webhook_secret.clone(),
        })
    }
}

/// An event waiting to be sent: its body, made at `time` (Unix seconds),
/// and, for a test, the request of the card it answers.
#[derive(Debug)]
struct Pending {
    time: i64,
    body: String,
    test: Option<Timestamp>,
}

/// The events waiting to be sent.
#[derive(Debug)]
pub struct Queue(mpsc::Sender<Pending>);

impl Queue {
    /// Adds a body made at `time`, `test` the request of the card for a
    /// test; false if the queue is full (dropped).
    pub fn push(&self, time: i64, body: String, test: Option<Timestamp>) -> bool {
        self.0.try_send(Pending { time, body, test }).is_ok()
    }
}

/// A send done: what became of it, and the request of the card for a test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Delivery {
    pub outcome: Sent,
    /// The HTTP status of the answer, if there was one.
    pub status: Option<u16>,
    pub test: Option<Timestamp>,
}

/// Starts the sender of `target`: the queue to fill, what became of each
/// send, and its task (aborted when the settings change).
pub fn start(
    client: reqwest::Client,
    target: Target,
) -> (Queue, mpsc::Receiver<Delivery>, tokio::task::JoinHandle<()>) {
    let (queue, bodies) = mpsc::channel(QUEUE);
    let (delivered, deliveries) = mpsc::channel(QUEUE);
    let task = tokio::spawn(deliver(client, target, bodies, delivered));
    (Queue(queue), deliveries, task)
}

/// Sends each body once, one after the other, and tells what became of it.
async fn deliver(
    client: reqwest::Client,
    target: Target,
    mut bodies: mpsc::Receiver<Pending>,
    delivered: mpsc::Sender<Delivery>,
) {
    let host = target.url.host_str().unwrap_or_default().to_owned();
    while let Some(Pending { time, body, test }) = bodies.recv().await {
        let signature = sign(&target.secret, time, &body);
        let sent = client
            .post(target.url.clone())
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header(TIMESTAMP_HEADER, time.to_string())
            .header(SIGNATURE_HEADER, format!("sha256={signature}"))
            .body(body)
            .send()
            .await;
        let (outcome, status) = match sent {
            Ok(answer) if answer.status().is_success() => {
                tracing::debug!(host, status = %answer.status(), "automations: event sent");
                (Sent::Received, Some(answer.status().as_u16()))
            }
            Ok(answer) => {
                tracing::warn!(host, status = %answer.status(), "automations: event refused");
                (Sent::Refused, Some(answer.status().as_u16()))
            }
            Err(error) => {
                tracing::warn!(
                    host,
                    timeout = error.is_timeout(),
                    "automations: webhook unreachable"
                );
                let outcome = if error.is_timeout() {
                    Sent::Late
                } else {
                    Sent::Unreachable
                };
                (outcome, None)
            }
        };
        // Full only if nabz no longer writes them down: the send is done
        // all the same.
        let _ = delivered.try_send(Delivery {
            outcome,
            status,
            test,
        });
    }
}

/// Writes down the last send in the row, for the card; a test also as
/// the answer to its request.
async fn note(db: &Client, delivery: Delivery) {
    let status = delivery.status.map(i32::from);
    let outcome = delivery.outcome.word();
    let noted = match delivery.test {
        None => {
            db.execute(
                "UPDATE nabautomationsd_config SET sent_at = now(), sent_outcome = $1, \
                 sent_status = $2 WHERE id = 1",
                &[&outcome, &status],
            )
            .await
        }
        Some(asked) => {
            db.execute(
                "UPDATE nabautomationsd_config SET sent_at = now(), sent_outcome = $1, \
                 sent_status = $2, test_answered_at = $3, test_outcome = $1, \
                 test_status = $2 WHERE id = 1",
                &[&outcome, &status, &asked],
            )
            .await
        }
    };
    if let Err(error) = noted {
        tracing::warn!(%error, "automations: last send not written down");
    }
}

/// The test asked by the card and not sent yet, if recent
/// ([`crate::services::card_request`]; `served`: the last one put in the
/// queue, not answered yet). The row unreadable: none, told in the log.
async fn test_request(db: &Client, served: Option<Timestamp>) -> Option<Timestamp> {
    match crate::services::card_request(
        db,
        "nabautomationsd_config",
        "test_asked_at",
        "test_answered_at",
    )
    .await
    {
        Ok(asked) => asked.filter(|asked| Some(*asked) != served),
        Err(error) => {
            tracing::warn!(%error, "automations: test request unreadable");
            None
        }
    }
}

/// Sends the events while the row says so, until nabz stops.
pub async fn run(
    db: Arc<Client>,
    nabd: Arc<Nabd>,
    state: watch::Receiver<Option<String>>,
    happenings: Happenings,
    mut reload: watch::Receiver<()>,
) -> Result<()> {
    let identity = crate::mqtt::Identity::read();
    let client = crate::http::to_the_owner(SEND_WITHIN)?;
    // The last test put in a queue: never sent twice.
    let mut served = None;
    loop {
        let settings = match super::settings(&db).await {
            Ok(settings) => settings,
            Err(error) => {
                tracing::warn!(%error, "automations: row unreadable");
                wait_or_reload(&mut reload, Some(RETRY)).await?;
                continue;
            }
        };
        let Some(target) = Target::of(&settings) else {
            wait_or_reload(&mut reload, None).await?;
            continue;
        };
        let mut events = nabd.events();
        let mut ours = happenings.subscribe();
        let mut before = state.borrow().clone();
        let (queue, mut deliveries, sender) = start(client.clone(), target.clone());
        // A test asked before the target was (re)read.
        let mut test = test_request(&db, served).await;
        let outcome = async {
            loop {
                if let Some(asked) = test.take() {
                    let time = jiff::Timestamp::now().as_second();
                    let body = Event::Test.body(&event_id(), &identity.host, time);
                    if queue.push(time, body, Some(asked)) {
                        served = Some(asked);
                    } else {
                        tracing::warn!("automations: {QUEUE} events already wait, test dropped");
                    }
                }
                let event = tokio::select! {
                    event = events.recv() => match event {
                        Ok(event) => {
                            let ours = Event::of_nabd(&event, before.as_deref(), &identity.tag_salt);
                            if let nabd::Event::State(now) = event {
                                before = Some(now);
                            }
                            ours
                        }
                        Err(broadcast::error::RecvError::Lagged(lost)) => {
                            tracing::warn!(lost, "automations: events of nabd lost");
                            None
                        }
                        Err(broadcast::error::RecvError::Closed) => bail!("nabd gone"),
                    },
                    happening = ours.recv() => match happening {
                        Ok(happening) => Event::of_happening(happening),
                        Err(broadcast::error::RecvError::Lagged(_)) => None,
                        Err(broadcast::error::RecvError::Closed) => bail!("no more happenings"),
                    },
                    Some(delivery) = deliveries.recv() => {
                        note(&db, delivery).await;
                        None
                    }
                    changed = reload.changed() => {
                        changed?;
                        // Another card saved, or the button « Send a test »:
                        // the same target keeps the sender and the events
                        // waiting.
                        match super::settings(&db).await {
                            Ok(new) if Target::of(&new).as_ref() == Some(&target) => {
                                test = test_request(&db, served).await;
                                None
                            }
                            _ => return Ok(()),
                        }
                    }
                };
                if let Some(event) = event {
                    let time = jiff::Timestamp::now().as_second();
                    if !queue.push(time, event.body(&event_id(), &identity.host, time), None) {
                        tracing::warn!("automations: {QUEUE} events already wait, one dropped");
                    }
                }
            }
        }
        .await;
        sender.abort();
        // Ended: what it sent before is written down; a test still waiting
        // in its queue went with it, asked again of the new target.
        let _ = sender.await;
        while let Ok(delivery) = deliveries.try_recv() {
            note(&db, delivery).await;
        }
        served = None;
        outcome?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// What the automation checks (docs/automatisations.md): the signature
    /// of `<timestamp>.<body>`, and a time within 5 minutes of its own.
    fn verified(secret: &str, timestamp: &str, signature: &str, body: &str, now: i64) -> bool {
        let Ok(time) = timestamp.parse::<i64>() else {
            return false;
        };
        let expected = format!("sha256={}", sign(secret, time, body));
        (now - time).abs() <= 300 && crate::services::same_secret(&expected, signature)
    }

    #[test]
    fn signatures() {
        let body =
            Event::Button("click".to_owned()).body("0123456789abcdef", "nabaztag", 1_800_000_000);
        let signature = format!("sha256={}", sign("secret", 1_800_000_000, &body));
        // The value Python computes (hmac.new(b"key", b"0.The quick brown
        // fox", hashlib.sha256)): any automation computes the same.
        assert_eq!(
            sign("key", 0, "The quick brown fox"),
            "10c3ae5bdd0fd5c9ad60a05ea4051bb529622def626c0d64295951b2039454ed"
        );
        assert_eq!(signature.len(), "sha256=".len() + 64);
        // Good.
        assert!(verified(
            "secret",
            "1800000000",
            &signature,
            &body,
            1_800_000_010
        ));
        // Bad: another secret, another body, another time, nothing.
        assert!(!verified(
            "other",
            "1800000000",
            &signature,
            &body,
            1_800_000_010
        ));
        let other_body = body.replace("click", "double_click");
        assert!(!verified(
            "secret",
            "1800000000",
            &signature,
            &other_body,
            1_800_000_010
        ));
        assert!(!verified(
            "secret",
            "1800000001",
            &signature,
            &body,
            1_800_000_010
        ));
        assert!(!verified("secret", "1800000000", "", &body, 1_800_000_010));
        assert!(!verified("secret", "x", &signature, &body, 1_800_000_010));
        // Replayed later than 5 minutes: refused, though well signed.
        assert!(!verified(
            "secret",
            "1800000000",
            &signature,
            &body,
            1_800_000_301
        ));
        assert!(!verified(
            "secret",
            "1800000000",
            &signature,
            &body,
            1_799_999_699
        ));
    }

    #[test]
    fn bodies() {
        let parsed = |event: Event| -> Value {
            serde_json::from_str(&event.body("0123456789abcdef", "nabaztag", 1_800_000_000))
                .unwrap_or_default()
        };
        assert_eq!(
            parsed(Event::Button("click".to_owned())),
            json!({"event": "button", "id": "0123456789abcdef", "value": "click",
                   "rabbit": "nabaztag", "time": 1_800_000_000})
        );
        assert_eq!(
            parsed(Event::Tag {
                id: "0123456789abcdef".to_owned(),
                app: "nabradio".to_owned()
            }),
            json!({"event": "tag", "id": "0123456789abcdef", "value": "0123456789abcdef",
                   "app": "nabradio", "rabbit": "nabaztag", "time": 1_800_000_000})
        );
        assert_eq!(
            parsed(Event::WelcomeHome),
            json!({"event": "welcome_home", "id": "0123456789abcdef", "rabbit": "nabaztag",
                   "time": 1_800_000_000})
        );
        assert_eq!(parsed(Event::RoomAlert("too_dry"))["value"], "too_dry");
        assert_eq!(parsed(Event::Asleep)["event"], "asleep");
        assert_eq!(parsed(Event::Awake)["event"], "awake");
        assert_eq!(parsed(Event::Gesture("tap".to_owned()))["value"], "tap");
        // The body as it is written (docs/automatisations.md): keys in
        // alphabetical order, without spaces.
        assert_eq!(
            Event::Button("click".to_owned()).body("0123456789abcdef", "nabaztag", 1_800_000_000),
            r#"{"event":"button","id":"0123456789abcdef","rabbit":"nabaztag","time":1800000000,"value":"click"}"#
        );
        let id = event_id();
        assert_eq!(id.len(), 16);
        assert!(id.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(id, event_id());
    }

    /// The workflow of n8n checks the signature over the body read then
    /// written again (`JSON.stringify`): it must come out the same, for
    /// every event, texts of every alphabet included.
    #[test]
    fn bodies_survive_a_reparse() -> anyhow::Result<()> {
        for event in [
            Event::Button("click_and_hold".to_owned()),
            Event::Tag {
                id: "0123456789abcdef".to_owned(),
                app: "nabradio".to_owned(),
            },
            Event::Gesture("tilt_left".to_owned()),
            Event::WelcomeHome,
            Event::RoomAlert("too_humid"),
            Event::Asleep,
            Event::Awake,
        ] {
            let body = event.body(&event_id(), "lapin-élise", 1_800_000_000);
            let again = serde_json::to_string(&serde_json::from_str::<Value>(&body)?)?;
            assert_eq!(again, body);
        }
        Ok(())
    }

    /// The workflows of docs/n8n: JSON, placeholders only for the secrets,
    /// the signature checked over `<timestamp>.<body>`, the address of the
    /// rabbit as api.rs serves it.
    #[test]
    fn n8n_examples_are_clean() -> anyhow::Result<()> {
        let press = include_str!("../../../docs/n8n/appui-sur-la-tete.json");
        let mail = include_str!("../../../docs/n8n/annoncer-un-e-mail.json");
        for workflow in [press, mail] {
            serde_json::from_str::<Value>(workflow)?;
            for line in workflow.lines().filter(|line| line.contains("Bearer ")) {
                assert!(line.contains("Bearer COLLEZ_ICI_"), "{line}");
            }
        }
        assert!(press.contains("COLLEZ_ICI_LE_SECRET_DU_LAPIN"));
        assert!(press.contains("x-nabz-timestamp'] + '.' + JSON.stringify($json.body)"));
        assert!(mail.contains(&format!("{}\"", super::super::api::PATH)));
        Ok(())
    }

    /// Neither the settings nor the target show the secret, nor the hash
    /// of the token, in a log.
    #[test]
    fn debug_hides_secrets() -> anyhow::Result<()> {
        let settings = Settings {
            webhook_secret: "s3cr3t".to_owned(),
            token_hash: "h4sh".to_owned(),
            webhook_url: "https://n8n.example.org/webhook/x".to_owned(),
            enabled: true,
            ..Settings::default()
        };
        let target = Target::of(&settings).ok_or_else(|| anyhow::anyhow!("no target"))?;
        for shown in [format!("{settings:?}"), format!("{target:?}")] {
            assert!(
                !shown.contains("s3cr3t") && !shown.contains("h4sh"),
                "{shown}"
            );
            assert!(shown.contains("n8n.example.org"), "{shown}");
        }
        Ok(())
    }

    #[test]
    fn events_of_nabd() {
        let of = |event: nabd::Event, before: Option<&str>| Event::of_nabd(&event, before, "sel");
        assert_eq!(
            of(nabd::Event::Button("double_click".to_owned()), None),
            Some(Event::Button("double_click".to_owned()))
        );
        // down and up are not events of the automation.
        assert_eq!(of(nabd::Event::Button("down".to_owned()), None), None);
        let tag = of(
            nabd::Event::Rfid {
                app: "nabradio".to_owned(),
                uid: "d0:02".to_owned(),
                data: Some("secret".to_owned()),
            },
            None,
        );
        // The same identifier as MQTT; neither the uid nor the data.
        assert_eq!(
            tag,
            Some(Event::Tag {
                id: tag_id("sel", "d0:02"),
                app: "nabradio".to_owned()
            })
        );
        let body = tag.map(|tag| tag.body("", "n", 0)).unwrap_or_default();
        assert!(
            !body.contains("d0:02") && !body.contains("secret"),
            "{body}"
        );
        assert_eq!(
            of(nabd::Event::Gesture("tilt_left".to_owned()), None),
            Some(Event::Gesture("tilt_left".to_owned()))
        );
        assert_eq!(of(nabd::Event::Gesture("unknown".to_owned()), None), None);
        let state = |now: &str| nabd::Event::State(now.to_owned());
        assert_eq!(of(state("asleep"), Some("idle")), Some(Event::Asleep));
        assert_eq!(of(state("idle"), Some("asleep")), Some(Event::Awake));
        assert_eq!(of(state("playing"), Some("asleep")), Some(Event::Awake));
        assert_eq!(of(state("asleep"), Some("asleep")), None);
        assert_eq!(of(state("playing"), Some("idle")), None);
        // The first state known: not a change.
        assert_eq!(of(state("asleep"), None), None);
        assert_eq!(
            Event::of_happening(Happening::RoomAlert(nabclient::climate::Air::Humid)),
            Some(Event::RoomAlert("too_humid"))
        );
        // A service failing: for the people alerted, not the automations.
        assert_eq!(Event::of_happening(Happening::Failing("Météo")), None);
    }

    #[test]
    fn targets() {
        let settings = |enabled: bool, url: &str, secret: &str| Settings {
            enabled,
            webhook_url: url.to_owned(),
            webhook_secret: secret.to_owned(),
            ..Settings::default()
        };
        let url = "http://192.0.2.10:5678/webhook/lapin";
        assert!(Target::of(&settings(true, url, "s")).is_some());
        assert!(Target::of(&settings(true, "https://n8n.example.org/webhook/x", "s")).is_some());
        for refused in [
            settings(false, url, "s"),
            settings(true, "", "s"),
            settings(true, url, ""),
            settings(true, "ftp://192.0.2.10/x", "s"),
            settings(true, "http://127.0.0.1/api/command", "s"),
            settings(true, "http://[::1]/", "s"),
            settings(true, "pas une adresse", "s"),
        ] {
            assert_eq!(Target::of(&refused), None, "{refused:?}");
        }
    }

    /// An automation that never answers: the events beyond the queue are
    /// dropped at once, nothing waits for it; each request ends within
    /// SEND_WITHIN, told late.
    #[tokio::test]
    async fn a_slow_webhook_holds_nothing_up() -> anyhow::Result<()> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        // Accepts and never answers.
        tokio::spawn(async move {
            let mut kept = Vec::new();
            while let Ok((socket, _)) = listener.accept().await {
                kept.push(socket);
            }
            drop(kept);
        });
        let target = Target {
            url: reqwest::Url::parse(&format!("http://{address}/webhook"))?,
            secret: "s".to_owned(),
        };
        // The test server is on 127.0.0.1: a plain client, the same bounds.
        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(300))
            .build()?;
        let (queue, mut deliveries, sender) = start(client, target);
        let started = std::time::Instant::now();
        let pushed = (0..100)
            .filter(|_| queue.push(0, "{}".to_owned(), None))
            .count();
        assert!(started.elapsed() < Duration::from_millis(100));
        assert_eq!(pushed, QUEUE);
        // Each one given up after its time (a request that hung would keep
        // the others waiting): the queue empties by itself, without any new
        // attempt.
        tokio::time::sleep(Duration::from_millis(300 * (QUEUE as u64 + 3))).await;
        let pushed = (0..100)
            .filter(|_| queue.push(0, "{}".to_owned(), None))
            .count();
        assert_eq!(pushed, QUEUE);
        sender.abort();
        let mut late = 0;
        while let Ok(delivery) = deliveries.try_recv() {
            assert_eq!(
                delivery,
                Delivery {
                    outcome: Sent::Late,
                    status: None,
                    test: None
                }
            );
            late += 1;
        }
        assert!(late >= QUEUE, "{late}");
        Ok(())
    }

    /// An automation that answers `answer` to one request: its address,
    /// and the request it received.
    async fn automation(
        answer: &'static [u8],
    ) -> anyhow::Result<(std::net::SocketAddr, tokio::sync::oneshot::Receiver<String>)> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let (received, request) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let mut bytes = Vec::new();
            let mut buffer = [0u8; 4096];
            // The headers, then the body of its Content-Length.
            loop {
                let Ok(read) = socket.read(&mut buffer).await else {
                    return;
                };
                if read == 0 {
                    break;
                }
                bytes.extend_from_slice(&buffer[..read]);
                let text = String::from_utf8_lossy(&bytes).to_string();
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let length = head
                        .lines()
                        .find_map(|line| line.strip_prefix("content-length: "))
                        .and_then(|length| length.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    if body.len() >= length {
                        break;
                    }
                }
            }
            let _ = socket.write_all(answer).await;
            let _ = received.send(String::from_utf8_lossy(&bytes).to_string());
        });
        Ok((address, request))
    }

    /// The request as an automation receives it: POST, JSON, the two
    /// headers, a signature it can check; told sent, with the request of
    /// the card it answers.
    #[tokio::test]
    async fn requests_are_signed() -> anyhow::Result<()> {
        let (address, request) =
            automation(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n").await?;
        let target = Target {
            url: reqwest::Url::parse(&format!("http://{address}/webhook/lapin"))?,
            secret: "le secret".to_owned(),
        };
        let (queue, mut deliveries, sender) = start(reqwest::Client::new(), target);
        let body = Event::WelcomeHome.body("0123456789abcdef", "nabaztag", 1_800_000_000);
        let asked = Timestamp::from_second(1_800_000_000)?;
        assert!(queue.push(1_800_000_000, body.clone(), Some(asked)));
        let request = tokio::time::timeout(Duration::from_secs(5), request).await??;
        let delivery = tokio::time::timeout(Duration::from_secs(5), deliveries.recv()).await?;
        sender.abort();
        assert_eq!(
            delivery,
            Some(Delivery {
                outcome: Sent::Received,
                status: Some(200),
                test: Some(asked)
            })
        );
        let (head, sent) = request.split_once("\r\n\r\n").unwrap_or_default();
        assert!(head.starts_with("POST /webhook/lapin HTTP/1.1"), "{head}");
        assert!(head.contains("content-type: application/json"), "{head}");
        let header = |name: &str| {
            head.lines()
                .find_map(|line| line.strip_prefix(&format!("{}: ", name.to_lowercase())))
                .unwrap_or_default()
                .to_owned()
        };
        assert_eq!(sent, body);
        assert!(verified(
            "le secret",
            &header(TIMESTAMP_HEADER),
            &header(SIGNATURE_HEADER),
            sent,
            1_800_000_060
        ));
        Ok(())
    }

    /// An automation that answers with an error, an address where nothing
    /// listens: each told as it is, for the card.
    #[tokio::test]
    async fn refusals_and_absences_told() -> anyhow::Result<()> {
        let (address, _request) =
            automation(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n").await?;
        // Bound then let go: nothing listens there any more.
        let nobody = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await?
            .local_addr()?;
        for (address, outcome, status) in [
            (address, Sent::Refused, Some(404)),
            (nobody, Sent::Unreachable, None),
        ] {
            let target = Target {
                url: reqwest::Url::parse(&format!("http://{address}/webhook"))?,
                secret: "s".to_owned(),
            };
            let (queue, mut deliveries, sender) = start(reqwest::Client::new(), target);
            assert!(queue.push(0, Event::Test.body("", "n", 0), None));
            let delivery = tokio::time::timeout(Duration::from_secs(5), deliveries.recv()).await?;
            sender.abort();
            assert_eq!(
                delivery,
                Some(Delivery {
                    outcome,
                    status,
                    test: None
                }),
                "{address}"
            );
        }
        Ok(())
    }

    /// The test of the card: asked once, put in a queue once, written down
    /// with the last send; never while the row is off, nor once too old.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
    async fn last_send_and_tests_postgres() -> Result<()> {
        let db = crate::testdb::scratch_database("nabz_envois_automatisations").await?;
        let row = || async {
            let row = db
                .query_one(
                    "SELECT sent_at IS NOT NULL, sent_outcome::text, sent_status, \
                     test_answered_at IS NOT DISTINCT FROM test_asked_at \
                     FROM nabautomationsd_config",
                    &[],
                )
                .await?;
            Ok::<_, anyhow::Error>((
                row.try_get::<_, bool>(0)?,
                row.try_get::<_, String>(1)?,
                row.try_get::<_, Option<i32>>(2)?,
                row.try_get::<_, bool>(3)?,
            ))
        };
        // Never sent, nothing asked.
        assert_eq!(row().await?, (false, "none".to_owned(), None, true));
        assert_eq!(test_request(&db, None).await, None);
        // Asked, the row off: not served.
        db.execute(
            "UPDATE nabautomationsd_config SET test_asked_at = now()",
            &[],
        )
        .await?;
        assert_eq!(test_request(&db, None).await, None);
        db.execute("UPDATE nabautomationsd_config SET enabled = true", &[])
            .await?;
        let asked = test_request(&db, None).await;
        assert!(asked.is_some());
        // In a queue already: not twice.
        assert_eq!(test_request(&db, asked).await, None);
        // Refused by the automation: written down, the test answered.
        note(
            &db,
            Delivery {
                outcome: Sent::Refused,
                status: Some(500),
                test: asked,
            },
        )
        .await;
        assert_eq!(row().await?, (true, "refused".to_owned(), Some(500), true));
        assert_eq!(test_request(&db, None).await, None);
        // An event, later: the last send, the test still answered.
        for (outcome, status) in [
            (Sent::Received, Some(204)),
            (Sent::Unreachable, None),
            (Sent::Late, None),
        ] {
            note(
                &db,
                Delivery {
                    outcome,
                    status,
                    test: None,
                },
            )
            .await;
            assert_eq!(
                row().await?,
                (true, outcome.word().to_owned(), status.map(i32::from), true)
            );
        }
        // Too old: the card no longer waits.
        let older = nabweb_settings::CARD_REQUEST_VALIDITY.as_secs_f64() + 1.0;
        db.execute(
            "UPDATE nabautomationsd_config SET test_asked_at = now() - make_interval(secs => $1)",
            &[&older],
        )
        .await?;
        assert_eq!(test_request(&db, None).await, None);
        Ok(())
    }

    /// The answer to a test is its own: an event sent after it (a return
    /// home) changes the last send, not what the card says of the test.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
    async fn essai_pas_confondu_avec_un_evenement() -> Result<()> {
        let db = crate::testdb::scratch_database("nabz_essai_automatisations").await?;
        let asked: Timestamp = db
            .query_one(
                "UPDATE nabautomationsd_config SET enabled = true, test_asked_at = now() \
                 RETURNING test_asked_at",
                &[],
            )
            .await?
            .try_get(0)?;
        let test = || async {
            let row = db
                .query_one(
                    "SELECT test_answered_at IS NOT DISTINCT FROM test_asked_at, \
                     test_outcome::text, test_status FROM nabautomationsd_config",
                    &[],
                )
                .await?;
            Ok::<_, anyhow::Error>((
                row.try_get::<_, bool>(0)?,
                row.try_get::<_, Option<String>>(1)?,
                row.try_get::<_, Option<i32>>(2)?,
            ))
        };
        // Not answered yet: nothing to say of it.
        assert_eq!(test().await?, (false, None, None));
        let refused = Delivery {
            outcome: Sent::Refused,
            status: Some(404),
            test: Some(asked),
        };
        note(&db, refused).await;
        let event = Delivery {
            outcome: Sent::Received,
            status: Some(200),
            test: None,
        };
        note(&db, event).await;
        assert_eq!(test().await?, (true, Some("refused".to_owned()), Some(404)));
        let last: String = db
            .query_one("SELECT sent_outcome::text FROM nabautomationsd_config", &[])
            .await?
            .try_get(0)?;
        assert_eq!(last, "received");
        Ok(())
    }
}
