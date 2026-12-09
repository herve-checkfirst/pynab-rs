//! MQTT and Home Assistant (pynab #423, #453): the rabbit on the user's
//! broker, as a device that Home Assistant discovers by itself.
//!
//! One long-lived connection (rumqttc, MQTT 3.1.1), clean session (no
//! command waits on the broker while the rabbit is away), keep-alive 30 s,
//! Last Will `offline` on `B/availability`. TLS by default (rustls, ring),
//! with webpki's roots or a CA given in the card. The settings are the card
//! MQTT (table nabmqttd_config of nabweb-rs); a reload (SIGUSR1, any card)
//! starts a new connection only if they changed, after `offline` and a
//! clean disconnection.
//!
//! The connection is driven by its own task (`drive`): an attempt is never
//! cut by an event of nabd, and its waits between attempts block nothing.
//! The session publishes only while connected: at each connection, it
//! subscribes, says `online`, sends the discovery and the state.
//!
//! nabz listens to `B/+/set` only; every command is one of a closed list
//! (`topics::Command`), checked before anything reaches nabd: no payload is
//! ever relayed as it is. See `topics` for the topics.

pub mod topics;

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use rumqttc::{
    AsyncClient, Event as MqttEvent, EventLoop, LastWill, MqttOptions, Outgoing, Packet, QoS,
    Transport,
};
use serde_json::json;
use tokio::sync::{Semaphore, broadcast, mpsc, watch};
use tokio::time::Instant;
use tokio_postgres::Client;

use crate::choreographies::Library;
use crate::nabd::{Event, Nabd};
use crate::services::wait_or_reload;
use topics::{Command, MAX_BASE_TOPIC, MAX_DISCOVERY_PREFIX, Publication, Side, Topics};

const KEEP_ALIVE: Duration = Duration::from_secs(30);
/// Waits between two connection attempts: doubled from the first to the
/// last; back to the first once a connection held STABLE.
const RETRY_FIRST: Duration = Duration::from_secs(2);
const RETRY_LAST: Duration = Duration::from_secs(120);
const STABLE: Duration = Duration::from_secs(60);
/// Commands are small; a text to say is the largest (topics::MAX_PAYLOAD).
const MAX_INCOMING: usize = 16 * 1024;
const MAX_OUTGOING: usize = 64 * 1024;
/// Requests waiting for the connection task.
const REQUESTS: usize = 32;
/// How often the options of the selects are looked at: the saved
/// choreographies and the podcasts with an episode.
const SELECTS_EVERY: Duration = Duration::from_secs(300);
/// A text to say waits this long for its synthesis; one at a time.
const SAY_WAIT: Duration = Duration::from_secs(120);
/// At a clean disconnection: `offline` and DISCONNECT sent within this.
const CLOSING: Duration = Duration::from_secs(3);
const EXPIRATION_MINUTES: i64 = 10;

/// The card MQTT.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub tls: bool,
    /// PEM of the CA of the broker (empty: webpki's roots).
    pub ca: String,
    pub username: String,
    pub password: String,
    /// Empty: `nabz/<host name>-<6 hex>`.
    pub base_topic: String,
    pub discovery: bool,
    pub discovery_prefix: String,
    /// The command `reboot` is obeyed (off by default).
    pub allow_reboot: bool,
}

async fn settings(db: &Client) -> Result<Settings> {
    let row = db
        .query_opt(
            "SELECT enabled, host, port, tls, ca, username, password, base_topic, discovery, \
             discovery_prefix, allow_reboot FROM nabmqttd_config WHERE id = 1",
            &[],
        )
        .await?;
    let Some(row) = row else {
        return Ok(Settings::default());
    };
    let port: i32 = row.try_get(2)?;
    Ok(Settings {
        enabled: row.try_get(0)?,
        host: row.try_get(1)?,
        port: u16::try_from(port).unwrap_or(0),
        tls: row.try_get(3)?,
        ca: row.try_get(4)?,
        username: row.try_get(5)?,
        password: row.try_get(6)?,
        base_topic: row.try_get(7)?,
        discovery: row.try_get(8)?,
        discovery_prefix: row.try_get(9)?,
        allow_reboot: row.try_get(10)?,
    })
}

/// Who the rabbit is on MQTT, derived from /etc/machine-id (never published
/// as it is) or, without it, from the host name.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Identity {
    /// `nabz_<12 hex>`: the client id and the device of Home Assistant.
    device_id: String,
    host: String,
    /// The secret the tag identifiers are derived from.
    tag_salt: String,
}

impl Identity {
    fn read() -> Identity {
        let machine = std::fs::read_to_string("/etc/machine-id").unwrap_or_default();
        let host = std::fs::read_to_string("/etc/hostname").unwrap_or_default();
        Identity::of(machine.trim(), host.trim())
    }

    fn of(machine: &str, host: &str) -> Identity {
        let host = if host.is_empty() { "nabaztag" } else { host }.to_owned();
        let seed = if machine.is_empty() {
            host.as_str()
        } else {
            machine
        };
        Identity {
            device_id: format!("nabz_{}", topics::digest(&["nabz-mqtt", seed], 12)),
            tag_salt: topics::digest(&["nabz-tags", seed], 32),
            host,
        }
    }

    /// The base topic by default: the host name, and 6 hex of the device id
    /// (two rabbits named alike do not share their topics).
    fn default_base(&self) -> String {
        let id = &self.device_id;
        let suffix = id.get(id.len().saturating_sub(6)..).unwrap_or_default();
        format!("nabz/{}-{suffix}", topic_level(&self.host))
    }
}

/// A name as one topic level: lower case letters, digits, `-` and `_`.
fn topic_level(name: &str) -> String {
    let level: String = name
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if level.is_empty() {
        "nabaztag".to_owned()
    } else {
        level
    }
}

/// The topics of these settings; None if a connection cannot be made with
/// them (disabled, no broker, port 0, a topic that the card should have
/// refused).
fn topics_of(settings: &Settings, identity: &Identity) -> Option<Topics> {
    if !settings.enabled || settings.host.is_empty() || settings.port == 0 {
        return None;
    }
    let base = if settings.base_topic.is_empty() {
        identity.default_base()
    } else {
        settings.base_topic.clone()
    };
    let prefix = if settings.discovery_prefix.is_empty() {
        "homeassistant".to_owned()
    } else {
        settings.discovery_prefix.clone()
    };
    let valid = topics::valid_topic(&base, MAX_BASE_TOPIC)
        && topics::valid_topic(&prefix, MAX_DISCOVERY_PREFIX);
    if !valid {
        tracing::warn!(base, prefix, "MQTT: invalid topic in the settings");
    }
    valid.then(|| Topics {
        base,
        discovery_prefix: prefix,
        device_id: identity.device_id.clone(),
        tag_salt: identity.tag_salt.clone(),
    })
}

/// TLS of the connection: the CA of the card, else webpki's roots (in the
/// binary, as for reqwest). The certificate of the broker is always
/// checked.
fn tls_config(ca: &str) -> Result<rustls::ClientConfig> {
    use rustls::pki_types::{CertificateDer, pem::PemObject};
    let mut roots = rustls::RootCertStore::empty();
    if ca.trim().is_empty() {
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    } else {
        for certificate in CertificateDer::pem_slice_iter(ca.as_bytes()) {
            roots.add(certificate.context("CA of the card")?)?;
        }
        anyhow::ensure!(!roots.is_empty(), "no certificate in the CA of the card");
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    Ok(rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth())
}

fn options(settings: &Settings, topics: &Topics) -> Result<MqttOptions> {
    let mut options = MqttOptions::new(&topics.device_id, &settings.host, settings.port);
    options.set_keep_alive(KEEP_ALIVE);
    options.set_clean_session(true);
    options.set_max_packet_size(MAX_INCOMING, MAX_OUTGOING);
    options.set_last_will(LastWill::new(
        topics.availability(),
        "offline",
        QoS::AtLeastOnce,
        true,
    ));
    if !settings.username.is_empty() {
        options.set_credentials(&settings.username, &settings.password);
    }
    if settings.tls {
        let config = tls_config(&settings.ca)?;
        options.set_transport(Transport::tls_with_config(
            rumqttc::TlsConfiguration::Rustls(Arc::new(config)),
        ));
    }
    Ok(options)
}

/// What the connection task tells the session.
#[derive(Debug)]
enum Message {
    Connected,
    Disconnected,
    Publish {
        topic: String,
        payload: Vec<u8>,
        retained: bool,
    },
}

/// Drives the connection: polls rumqttc (which reconnects at the next poll
/// after an error), waits between attempts, and hands the session what
/// matters. Ends when the session is gone or after the clean disconnection.
async fn drive(mut eventloop: EventLoop, session: mpsc::Sender<Message>) {
    let mut retry = RETRY_FIRST;
    let mut connected_at: Option<Instant> = None;
    loop {
        let message = match eventloop.poll().await {
            Ok(MqttEvent::Incoming(Packet::ConnAck(_))) => {
                tracing::info!("MQTT: connected");
                connected_at = Some(Instant::now());
                Message::Connected
            }
            Ok(MqttEvent::Incoming(Packet::Publish(publish))) => Message::Publish {
                topic: publish.topic,
                payload: publish.payload.to_vec(),
                retained: publish.retain,
            },
            Ok(MqttEvent::Outgoing(Outgoing::Disconnect)) => return,
            Ok(_) => continue,
            Err(error) => {
                // A refused login or a bad certificate does not fix itself:
                // logged at each attempt, at a slower and slower pace; a
                // broker that drops the connection at once is not retried
                // every 2 s.
                tracing::warn!(%error, "MQTT: connection");
                if connected_at.take().is_some_and(|at| at.elapsed() >= STABLE) {
                    retry = RETRY_FIRST;
                }
                if session.send(Message::Disconnected).await.is_err() {
                    return;
                }
                tokio::time::sleep(retry).await;
                retry = (retry * 2).min(RETRY_LAST);
                continue;
            }
        };
        if session.send(message).await.is_err() {
            return;
        }
    }
}

/// Runs until nabz stops: connected while the card says so.
pub async fn run(
    db: Arc<Client>,
    nabd: Arc<Nabd>,
    nabd_state: watch::Receiver<Option<String>>,
    mut reload: watch::Receiver<()>,
) -> Result<()> {
    let identity = Identity::read();
    let http = crate::voice::http_client()?;
    // One text said at a time, across reconnections.
    let saying = Arc::new(Semaphore::new(1));
    loop {
        let settings = match settings(&db).await {
            Ok(settings) => settings,
            Err(error) => {
                tracing::warn!(%error, "MQTT settings unreadable");
                wait_or_reload(&mut reload, Some(RETRY_LAST)).await?;
                continue;
            }
        };
        let Some(topics) = topics_of(&settings, &identity) else {
            wait_or_reload(&mut reload, None).await?;
            continue;
        };
        let options = match options(&settings, &topics) {
            Ok(options) => options,
            Err(error) => {
                // A CA that does not parse: until the card changes.
                tracing::warn!(error = format!("{error:#}"), "MQTT settings");
                wait_or_reload(&mut reload, None).await?;
                continue;
            }
        };
        tracing::info!(host = settings.host, base = topics.base, "MQTT: connecting");
        let (client, eventloop) = AsyncClient::new(options, REQUESTS);
        let (messages_sender, messages) = mpsc::channel(REQUESTS);
        let connection = tokio::spawn(drive(eventloop, messages_sender));
        let session = Session {
            db: Arc::clone(&db),
            nabd: Arc::clone(&nabd),
            nabd_state: nabd_state.clone(),
            topics,
            settings: settings.clone(),
            name: identity.host.clone(),
            http: http.clone(),
            saying: Arc::clone(&saying),
        };
        // The session handles the reloads itself, between two messages: a
        // command is never cut in the middle.
        let outcome = session.run(&client, messages, &mut reload).await;
        session.close(&client, connection).await;
        if let Err(error) = outcome {
            tracing::warn!(error = format!("{error:#}"), "MQTT");
            wait_or_reload(&mut reload, Some(RETRY_LAST)).await?;
        }
    }
}

struct Session {
    db: Arc<Client>,
    nabd: Arc<Nabd>,
    nabd_state: watch::Receiver<Option<String>>,
    topics: Topics,
    settings: Settings,
    /// Name of the device in Home Assistant (the host name).
    name: String,
    http: reqwest::Client,
    /// One text said at a time.
    saying: Arc<Semaphore>,
}

impl Session {
    /// Runs until the settings change (Ok), or until nabd, the connection
    /// task or the reloads are gone (an error).
    async fn run(
        &self,
        client: &AsyncClient,
        mut messages: mpsc::Receiver<Message>,
        reload: &mut watch::Receiver<()>,
    ) -> Result<()> {
        let mut events = self.nabd.events();
        let mut online = false;
        let mut choreographies: Vec<String> = Vec::new();
        let mut podcasts: Vec<String> = Vec::new();
        let mut look_again = tokio::time::interval(SELECTS_EVERY);
        loop {
            tokio::select! {
                message = messages.recv() => match message.context("MQTT connection task ended")? {
                    Message::Connected => {
                        online = true;
                        self.connected(client, &choreographies, &podcasts).await;
                    }
                    Message::Disconnected => online = false,
                    Message::Publish { topic, payload, retained } => {
                        if topic == self.topics.ha_status() {
                            if payload == b"online" && online {
                                self.discover(client, &choreographies, &podcasts);
                            }
                        } else if let Some(command) = self.topics.command(&topic, &payload, retained) {
                            self.perform(client, command).await;
                        } else {
                            tracing::debug!(topic, "MQTT: ignored");
                        }
                    }
                },
                event = events.recv() => match event {
                    // Nothing queued while away: the state is sent again at
                    // the next connection.
                    Ok(event) if online => self.publish_all(client, &self.topics.publications(&event)),
                    Ok(_) => {}
                    Err(broadcast::error::RecvError::Lagged(lost)) => {
                        tracing::warn!(lost, "MQTT: events of nabd lost");
                    }
                    Err(broadcast::error::RecvError::Closed) => anyhow::bail!("nabd gone"),
                },
                changed = reload.changed() => {
                    changed?;
                    // Another card saved: the same settings keep the
                    // connection.
                    match settings(&self.db).await {
                        Ok(new) if new == self.settings => {}
                        _ => return Ok(()),
                    }
                }
                _ = look_again.tick() => {
                    let names: Vec<String> =
                        Library::default().saved().await.into_iter().map(|(name, _)| name).collect();
                    // The feeds unreadable for a while: the select stays
                    // as it was rather than disappear.
                    let episodes: Vec<String> = match crate::actions::podcasts(&self.db).await {
                        Ok(feeds) => feeds.into_iter().map(|(_, name)| name).collect(),
                        Err(_) => podcasts.clone(),
                    };
                    if names != choreographies || episodes != podcasts {
                        choreographies = names;
                        podcasts = episodes;
                        if online {
                            self.discover(client, &choreographies, &podcasts);
                        }
                    }
                }
            }
        }
    }

    /// `offline`, then a clean disconnection (the broker keeps the Will for
    /// an unexpected loss), then the connection task is stopped.
    async fn close(&self, client: &AsyncClient, connection: tokio::task::JoinHandle<()>) {
        let closing = async {
            let _ = client
                .publish(
                    self.topics.availability(),
                    QoS::AtLeastOnce,
                    true,
                    "offline",
                )
                .await;
            let _ = client.disconnect().await;
        };
        let _ = tokio::time::timeout(CLOSING, closing).await;
        let _ = tokio::time::timeout(CLOSING, async {
            while !connection.is_finished() {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await;
        connection.abort();
    }

    fn publish_all(&self, client: &AsyncClient, publications: &[Publication]) {
        for publication in publications {
            let sent = client.try_publish(
                &publication.topic,
                QoS::AtLeastOnce,
                publication.retained,
                publication.payload.as_bytes().to_vec(),
            );
            if let Err(error) = sent {
                tracing::debug!(%error, topic = publication.topic, "MQTT: not published");
            }
        }
    }

    /// At each connection (clean session): subscriptions, online, the
    /// discovery and the current state.
    async fn connected(
        &self,
        client: &AsyncClient,
        choreographies: &[String],
        podcasts: &[String],
    ) {
        for filter in [self.topics.commands_filter(), self.topics.ha_status()] {
            if let Err(error) = client.subscribe(&filter, QoS::AtLeastOnce).await {
                tracing::warn!(%error, filter, "MQTT: subscription");
            }
        }
        let online = client
            .publish(self.topics.availability(), QoS::AtLeastOnce, true, "online")
            .await;
        if let Err(error) = online {
            tracing::warn!(%error, "MQTT: online");
        }
        self.discover(client, choreographies, podcasts);
        let state = self.nabd_state.borrow().clone();
        if let Some(state) = state {
            self.publish_all(client, &self.topics.publications(&Event::State(state)));
        }
    }

    fn discover(&self, client: &AsyncClient, choreographies: &[String], podcasts: &[String]) {
        if !self.settings.discovery {
            return;
        }
        let config = self.topics.discovery_config(
            &self.name,
            env!("CARGO_PKG_VERSION"),
            choreographies,
            podcasts,
            self.settings.allow_reboot,
        );
        self.publish_all(
            client,
            &[Publication {
                topic: self.topics.discovery(),
                payload: config.to_string(),
                retained: true,
            }],
        );
    }

    async fn perform(&self, client: &AsyncClient, command: Command) {
        tracing::info!(?command, "MQTT command");
        let expiration = crate::services::expires_in(EXPIRATION_MINUTES);
        let library = Library::default();
        let packet = match command {
            Command::Sleep(asleep) => {
                crate::actions::override_schedule(&self.db, asleep).await;
                Some(crate::actions::sleep_packet(asleep))
            }
            Command::Ear(side, position) => {
                // nabd moves the ears in the idle state only, and tells only
                // the ears moved by hand: the position asked is the new
                // state, if the rabbit is idle.
                let idle = self.nabd_state.borrow().as_deref() == Some("idle");
                if idle {
                    self.publish_all(client, &[self.topics.ear_state(side, position)]);
                    Some(match side {
                        Side::Left => json!({"type": "ears", "left": position}),
                        Side::Right => json!({"type": "ears", "right": position}),
                    })
                } else {
                    tracing::warn!("MQTT: the ears move only when the rabbit is idle");
                    None
                }
            }
            Command::Choreography(name) => {
                let packet = crate::actions::dance(&library, &name, &expiration).await;
                if packet.is_none() {
                    tracing::warn!(name, "MQTT: no saved choreography of this name");
                }
                packet
            }
            Command::Taichi => Some(crate::actions::taichi(&library, &expiration).await),
            Command::Mood => Some(crate::actions::mood(&library, &expiration).await),
            Command::Weather => {
                if let Err(refusal) = crate::actions::say_weather(&self.db, &self.nabd).await {
                    tracing::warn!(?refusal, "MQTT: weather");
                }
                None
            }
            Command::Reboot if self.settings.allow_reboot => {
                Some(crate::actions::shutdown_packet("reboot"))
            }
            Command::Reboot => {
                tracing::warn!("MQTT: reboot not allowed by the MQTT row");
                None
            }
            Command::Podcast(name) => crate::actions::podcast_named(&self.db, &name, &expiration)
                .await
                .inspect_err(|refusal| tracing::warn!(?refusal, name, "MQTT: podcast"))
                .ok(),
            Command::Say(text) => {
                self.say(text);
                None
            }
        };
        if let Some(packet) = packet
            && let Err(error) = self.nabd.send(&packet).await
        {
            tracing::error!(%error, "MQTT: sending to nabd");
        }
    }

    /// Says a text with the voice of the message server (the rabbit must be
    /// enrolled), in the background: one at a time, the others ignored.
    fn say(&self, text: String) {
        let Ok(permit) = Arc::clone(&self.saying).try_acquire_owned() else {
            tracing::warn!("MQTT: a text is already being said, this one is ignored");
            return;
        };
        let db = Arc::clone(&self.db);
        let nabd = Arc::clone(&self.nabd);
        let http = self.http.clone();
        tokio::spawn(async move {
            let _permit = permit;
            if let Err(error) = crate::messages::say_text(&db, &nabd, &http, &text, SAY_WAIT).await
            {
                tracing::warn!(error = format!("{error:#}"), "MQTT: say");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity() -> Identity {
        Identity::of("0123456789abcdef0123456789abcdef", "Nabaztag")
    }

    #[test]
    fn identities() {
        let rabbit = identity();
        assert!(rabbit.device_id.starts_with("nabz_") && rabbit.device_id.len() == 17);
        // The machine id itself is never published.
        assert!(!rabbit.device_id.contains("0123456789ab"));
        assert_ne!(rabbit.tag_salt, rabbit.device_id);
        // Same host name, another machine: other topics.
        let other = Identity::of("fedcba9876543210fedcba9876543210", "Nabaztag");
        assert_ne!(rabbit.default_base(), other.default_base());
        assert!(rabbit.default_base().starts_with("nabz/nabaztag-"));
        // No machine id: from the host name.
        assert_eq!(Identity::of("", "").host, "nabaztag");
    }

    #[test]
    fn topics_of_the_settings() {
        let rabbit = identity();
        let mut settings = Settings {
            enabled: true,
            host: "broker".to_owned(),
            port: 8883,
            ..Settings::default()
        };
        let topics = topics_of(&settings, &rabbit);
        assert_eq!(
            topics.as_ref().map(|t| t.base.clone()),
            Some(rabbit.default_base())
        );
        assert_eq!(
            topics.as_ref().map(|t| t.discovery_prefix.as_str()),
            Some("homeassistant")
        );
        settings.base_topic = "maison/salon/lapin".to_owned();
        settings.discovery_prefix = "ha".to_owned();
        let topics = topics_of(&settings, &rabbit);
        assert_eq!(
            topics.map(|t| t.base),
            Some("maison/salon/lapin".to_owned())
        );
        for unusable in [
            Settings {
                base_topic: "maison/#".to_owned(),
                ..settings.clone()
            },
            Settings {
                discovery_prefix: "a".repeat(65),
                ..settings.clone()
            },
            Settings {
                port: 0,
                ..settings.clone()
            },
            Settings {
                host: String::new(),
                ..settings.clone()
            },
            Settings {
                enabled: false,
                ..settings.clone()
            },
        ] {
            assert_eq!(topics_of(&unusable, &rabbit), None, "{unusable:?}");
        }
    }

    #[test]
    fn levels() {
        assert_eq!(topic_level("Nabaztag"), "nabaztag");
        assert_eq!(topic_level("Lapin de Léa"), "lapin_de_l_a");
        assert_eq!(topic_level(""), "nabaztag");
    }

    #[test]
    fn tls() {
        assert!(tls_config("").is_ok());
        assert!(tls_config("pas un certificat").is_err());
        // Well formed PEM, but not a certificate.
        assert!(
            tls_config("-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n").is_err()
        );
    }
}
