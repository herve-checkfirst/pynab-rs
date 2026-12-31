//! The connection to one Nostr relay: its own WebSocket (tokio-tungstenite
//! over our rustls, as MQTT: ring and webpki's roots), reconnected after a
//! wait that doubles up to [`MAX_WAIT`], and reset once a connection lived
//! [`STEADY`]. It sends the subscriptions of the clients that asked this
//! relay (again at each connection, and when they change), their
//! publications and their replaceable events, always in that order; it
//! gives each event and each end of stored events to the client of its
//! subscription, if that subscription was sent here and the event matches
//! it, without ever waiting for the client (a client too slow loses the
//! event: the pings go on). A relay that asks the rabbit to prove its key
//! (NIP-42) is answered ([`super::auth`]). A relay that fails changes
//! nothing for the others. Nothing of what goes through is logged: only
//! the relay's number and what went wrong.
//!
//! [`publish_once`] sends one event on a connection of its own, without
//! the hub's links nor the key of the rabbit (the count of the rabbits).

use std::collections::BTreeSet;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use futures_util::{SinkExt, StreamExt};
use nostr::prelude::*;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{broadcast, watch};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use super::auth::{Again, Auth};
use super::{Clients, Incoming, Publication, RelayUrl, Replaceable};

/// First wait before reconnecting; doubled at each failure…
const FIRST_WAIT: Duration = Duration::from_secs(2);
/// … up to this.
pub const MAX_WAIT: Duration = Duration::from_secs(300);
/// A connection that lived this long resets the wait.
const STEADY: Duration = Duration::from_secs(60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// A ping after this long without anything received…
pub(super) const PING_AFTER: Duration = Duration::from_secs(60);
/// … and the connection is given up after this long without anything.
pub(super) const SILENCE: Duration = Duration::from_secs(150);
/// The largest WebSocket message: the largest event of a service, a state
/// of a full family of the warren encrypted for each member, is under
/// 64 Kio (warren/protocol.rs, `full_state_fits`).
pub const MAX_MESSAGE: usize = 80 * 1024;
/// The read buffer of a connection (tungstenite reserves 128 Kio by
/// default, for each relay: too much for the Pi; a message larger than it
/// is read in several turns).
const READ_BUFFER: usize = 16 * 1024;

/// The subscriptions sent to a relay, by their id (`<client>:<id>`): the
/// filter, and the round of the client (raised: asked again).
type Sent = std::collections::BTreeMap<String, (Filter, u32)>;

/// The replaceable events sent to a relay: client, kind, the message.
type Replaced = Vec<(&'static str, u16, Arc<String>)>;

/// The address of `url` for the handshake (the port always written).
fn request(url: &RelayUrl) -> String {
    let scheme = if url.secure { "wss" } else { "ws" };
    format!("{scheme}://{}:{}{}", url.host, url.port, url.path)
}

/// TLS of the relays: webpki's roots, ring, as MQTT.
pub fn tls_config() -> Result<Arc<rustls::ClientConfig>> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    Ok(Arc::new(
        rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()?
            .with_root_certificates(roots)
            .with_no_client_auth(),
    ))
}

/// `tls` without the resumption of its sessions (no ticket, no session id
/// given back): a connection made with it is not tied by the relay to
/// another one, neither of the hub's links nor of another day.
pub fn without_resumption(tls: &rustls::ClientConfig) -> Arc<rustls::ClientConfig> {
    let mut once = tls.clone();
    once.resumption = rustls::client::Resumption::disabled();
    Arc::new(once)
}

pub(super) trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

/// A TCP connection to `url`, in TLS for `wss://`.
async fn connect(url: &RelayUrl, tls: &Arc<rustls::ClientConfig>) -> Result<Pin<Box<dyn Io>>> {
    let tcp = tokio::net::TcpStream::connect((url.host.as_str(), url.port))
        .await
        .context("connection")?;
    if !url.secure {
        return Ok(Box::pin(tcp));
    }
    let name = rustls::pki_types::ServerName::try_from(url.host.clone()).context("relay name")?;
    let tls = tokio_rustls::TlsConnector::from(Arc::clone(tls))
        .connect(name, tcp)
        .await
        .context("TLS")?;
    Ok(Box::pin(tls))
}

/// One relay, in its task (stopped by the hub).
pub(super) struct Link {
    pub number: usize,
    pub url: RelayUrl,
    pub tls: Arc<rustls::ClientConfig>,
    pub publications: broadcast::Receiver<Publication>,
    pub clients: watch::Receiver<Clients>,
    pub replaceables: watch::Receiver<Vec<Replaceable>>,
    /// Raised while the relay is connected.
    pub connected: Arc<AtomicBool>,
    pub keys: watch::Receiver<Option<Keys>>,
}

/// What a message of the relay asks of the connection.
#[derive(Debug, PartialEq, Eq)]
enum Asked {
    /// To answer this challenge (NIP-42).
    Challenge(String),
    /// To send again what was refused before the authentication.
    Again(Again),
}

impl Link {
    pub async fn run(mut self) {
        let mut wait = FIRST_WAIT;
        loop {
            let start = Instant::now();
            if let Err(error) = self.session().await {
                tracing::debug!(relay = self.number, "relay: {error:#}");
            }
            if start.elapsed() >= STEADY {
                wait = FIRST_WAIT;
            }
            // ±20 %: rabbits restarted together do not come back together.
            let jitter = wait.mul_f64(0.8 + 0.4 * fastrand::f64());
            tokio::time::sleep(jitter).await;
            wait = (wait * 2).min(MAX_WAIT);
        }
    }

    /// One connection, until it fails or goes silent.
    async fn session(&mut self) -> Result<()> {
        // What is published from now on goes once connected (the older
        // publications, made while no relay was there, are lost).
        self.publications = self.publications.resubscribe();
        let mut socket = open(&self.url, &self.tls).await?;
        self.connected.store(true, Ordering::Relaxed);
        let _connected = Connected(Arc::clone(&self.connected));
        // Subscriptions and replaceables at once, then the publications.
        let mut sent = Sent::new();
        update(&mut socket, &mut sent, self.subscriptions()).await?;
        let mut replaced = Replaced::new();
        replace(&mut socket, &mut replaced, self.replaceables()).await?;
        let mut auth = Auth::default();
        let mut last_heard = Instant::now();
        let mut ping = tokio::time::interval_at(Instant::now() + PING_AFTER, PING_AFTER);
        loop {
            tokio::select! {
                // In this order: the subscriptions, then the publications
                // (a request waits for its answer), then the replaceables.
                biased;
                changed = self.clients.changed() => {
                    changed?;
                    update(&mut socket, &mut sent, self.subscriptions()).await?;
                    // A client that asks this relay from now on: its
                    // replaceables too.
                    replace(&mut socket, &mut replaced, self.replaceables()).await?;
                }
                publication = self.publications.recv() => match publication {
                    Ok(publication) => {
                        if self.takes(&publication) {
                            socket.send(Message::text(publication.message.as_str())).await?;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(lost)) => {
                        tracing::debug!(relay = self.number, lost, "relay: publications lost");
                    }
                    Err(broadcast::error::RecvError::Closed) => return Ok(()),
                },
                changed = self.replaceables.changed() => {
                    changed?;
                    replace(&mut socket, &mut replaced, self.replaceables()).await?;
                }
                message = socket.next() => {
                    let message = message.context("closed by the relay")??;
                    last_heard = Instant::now();
                    match message {
                        Message::Text(text) => {
                            match self.handle(text.as_str(), &sent, &mut auth) {
                                Some(Asked::Challenge(challenge)) => {
                                    self.authenticate(&mut socket, &mut auth, &challenge).await?;
                                }
                                Some(Asked::Again(again)) => {
                                    self.again(&mut socket, &sent, &mut replaced, &again).await?;
                                }
                                None => {}
                            }
                        }
                        Message::Close(_) => bail!("closed by the relay"),
                        _ => {}
                    }
                }
                () = sleep_until(auth.deadline()) => {
                    if let Some(again) = auth.waited() {
                        self.again(&mut socket, &sent, &mut replaced, &again).await?;
                    }
                }
                _ = ping.tick() => {
                    if last_heard.elapsed() >= SILENCE {
                        bail!("silent relay");
                    }
                    socket.send(Message::Ping(Vec::new().into())).await?;
                }
            }
        }
    }

    /// Answers the `challenge` of the relay with the key of the rabbit (if
    /// given, and the challenge within bounds).
    async fn authenticate<S>(&self, socket: &mut S, auth: &mut Auth, challenge: &str) -> Result<()>
    where
        S: futures_util::Sink<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin,
    {
        let keys = self.keys.borrow().clone();
        match keys.and_then(|keys| auth.answer(&keys, &self.url, challenge)) {
            Some(answer) => {
                let message = ClientMessage::auth(answer).as_json();
                socket.send(Message::text(message)).await?;
            }
            None => tracing::debug!(relay = self.number, "relay: authentication not answered"),
        }
        Ok(())
    }

    /// Sends again what the relay refused for lack of authentication.
    async fn again<S>(
        &mut self,
        socket: &mut S,
        sent: &Sent,
        replaced: &mut Replaced,
        again: &Again,
    ) -> Result<()>
    where
        S: futures_util::Sink<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin,
    {
        send_again(socket, sent, &again.subscriptions).await?;
        if again.replaceables {
            replaced.clear();
            replace(socket, replaced, self.replaceables()).await?;
        }
        Ok(())
    }

    /// Is `publication` for this relay: asked by its client, and among
    /// the relays it is meant for?
    fn takes(&self, publication: &Publication) -> bool {
        publication
            .only
            .as_ref()
            .is_none_or(|only| only.contains(&self.url))
            && self
                .clients
                .borrow()
                .iter()
                .any(|client| client.name == publication.name && client.relays.contains(&self.url))
    }

    /// The subscriptions of the clients that asked this relay, their ids
    /// prefixed with the client's name.
    fn subscriptions(&mut self) -> Sent {
        let mut all = Sent::new();
        for client in self
            .clients
            .borrow_and_update()
            .iter()
            .filter(|client| client.relays.contains(&self.url))
        {
            for (id, filter) in &client.subscriptions {
                all.insert(
                    format!("{}:{id}", client.name),
                    (filter.clone(), client.round),
                );
            }
        }
        all
    }

    /// The replaceable events of the clients that asked this relay.
    fn replaceables(&mut self) -> Replaced {
        let asked: Vec<&'static str> = self
            .clients
            .borrow()
            .iter()
            .filter(|client| client.relays.contains(&self.url))
            .map(|client| client.name)
            .collect();
        self.replaceables
            .borrow_and_update()
            .iter()
            .filter(|replaceable| asked.contains(&replaceable.name))
            .map(|replaceable| {
                (
                    replaceable.name,
                    replaceable.kind,
                    Arc::clone(&replaceable.message),
                )
            })
            .collect()
    }

    /// A message of the relay: an event or an end of stored events goes to
    /// the client of its subscription, if that subscription was `sent`
    /// here, the event matches it and the client takes it; never waiting
    /// for the client. The authentication (NIP-42) goes to `auth`, which
    /// says what to do. The rest (answers, notices, a subscription gone)
    /// only counts for the logs.
    fn handle(&self, text: &str, sent: &Sent, auth: &mut Auth) -> Option<Asked> {
        let (id, event) = match RelayMessage::from_json(text) {
            Ok(RelayMessage::Event {
                subscription_id,
                event,
            }) => (subscription_id.into_owned(), Some(event.into_owned())),
            Ok(RelayMessage::EndOfStoredEvents(id)) => (id.into_owned(), None),
            Ok(RelayMessage::Auth { challenge }) => {
                return Some(Asked::Challenge(challenge.into_owned()));
            }
            other => {
                match &other {
                    Ok(RelayMessage::Ok {
                        event_id,
                        status,
                        message,
                    }) => {
                        if let Some(again) = auth.ok(*event_id, *status, message) {
                            return Some(Asked::Again(again));
                        }
                    }
                    Ok(RelayMessage::Closed {
                        subscription_id,
                        message,
                    }) => {
                        let id = subscription_id.as_str();
                        if let Some(again) = auth.closed(id, sent.contains_key(id), message) {
                            return Some(Asked::Again(again));
                        }
                    }
                    _ => {}
                }
                Link::note(self.number, other);
                return None;
            }
        };
        let id = id.as_str();
        let Some((filter, _)) = sent.get(id) else {
            tracing::debug!(
                relay = self.number,
                "relay: event of a subscription not asked"
            );
            return None;
        };
        if let Some(event) = &event
            && !filter.match_event(event, MatchEventOptions::new())
        {
            tracing::debug!(relay = self.number, "relay: event out of its subscription");
            return None;
        }
        let (name, own) = id.split_once(':')?;
        let clients = self.clients.borrow();
        let client = clients.iter().find(|client| client.name == name)?;
        let incoming = match event {
            Some(event) if (client.admit)(&event) => Incoming::Event(Box::new(event)),
            Some(_) => return None,
            None => Incoming::Ready(own.to_owned()),
        };
        match client.sender.try_send(incoming) {
            // The client gone meanwhile: nobody to give it to.
            Ok(()) | Err(TrySendError::Closed(_)) => {}
            Err(TrySendError::Full(_)) => {
                client.lost.store(true, Ordering::Relaxed);
                tracing::debug!(
                    relay = self.number,
                    client = name,
                    "relay: event lost, client too slow"
                );
            }
        }
        None
    }

    /// What a relay said that no client takes, for the logs.
    fn note<E>(number: usize, message: Result<RelayMessage<'_>, E>) {
        match message {
            Ok(RelayMessage::Ok { status: false, .. }) => {
                tracing::debug!(relay = number, "relay refused an event");
            }
            Ok(RelayMessage::Closed { .. }) => {
                tracing::debug!(relay = number, "relay closed a subscription");
            }
            Ok(_) => {}
            Err(_) => tracing::debug!(relay = number, "unreadable message from a relay"),
        }
    }
}

/// Until `deadline`, or forever without one.
async fn sleep_until(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

/// Keeps the flag of the connection raised while it lives.
struct Connected(Arc<AtomicBool>);

impl Drop for Connected {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

/// Sends the subscriptions that changed or are asked again (REQ: a new
/// filter replaces the one of the same id) and closes those gone (CLOSE).
async fn update<S>(socket: &mut S, sent: &mut Sent, wanted: Sent) -> Result<()>
where
    S: futures_util::Sink<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin,
{
    for id in sent.keys() {
        if !wanted.contains_key(id) {
            let close = ClientMessage::close(SubscriptionId::new(id.as_str())).as_json();
            socket.send(Message::text(close)).await?;
        }
    }
    for (id, asked) in &wanted {
        if sent.get(id) != Some(asked) {
            let request =
                ClientMessage::req(SubscriptionId::new(id.as_str()), vec![asked.0.clone()])
                    .as_json();
            socket.send(Message::text(request)).await?;
        }
    }
    *sent = wanted;
    Ok(())
}

/// Sends again the subscriptions `ids` still wanted (closed by the relay
/// before the authentication).
async fn send_again<S>(socket: &mut S, sent: &Sent, ids: &BTreeSet<String>) -> Result<()>
where
    S: futures_util::Sink<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin,
{
    for (id, (filter, _)) in sent.iter().filter(|(id, _)| ids.contains(*id)) {
        let request =
            ClientMessage::req(SubscriptionId::new(id.as_str()), vec![filter.clone()]).as_json();
        socket.send(Message::text(request)).await?;
    }
    Ok(())
}

/// Sends the replaceable events published since the last time.
async fn replace<S>(socket: &mut S, sent: &mut Replaced, wanted: Replaced) -> Result<()>
where
    S: futures_util::Sink<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin,
{
    for (name, kind, message) in &wanted {
        let old = sent.iter().find(|(of, its, _)| (of, its) == (name, kind));
        if old.is_none_or(|(_, _, old)| !Arc::ptr_eq(old, message)) {
            socket.send(Message::text(message.as_str())).await?;
        }
    }
    *sent = wanted;
    Ok(())
}

/// A WebSocket to a relay.
pub(super) type Socket = tokio_tungstenite::WebSocketStream<Pin<Box<dyn Io>>>;

/// A WebSocket to `url`: the connection, then the handshake, each within
/// [`CONNECT_TIMEOUT`]; its messages bounded by [`MAX_MESSAGE`]. Shared by
/// the links of the hub, [`publish_once`] and the trial of public relays.
pub(super) async fn open(url: &RelayUrl, tls: &Arc<rustls::ClientConfig>) -> Result<Socket> {
    let stream = tokio::time::timeout(CONNECT_TIMEOUT, connect(url, tls))
        .await
        .context("connection timeout")??;
    let config = WebSocketConfig::default()
        .read_buffer_size(READ_BUFFER)
        .max_message_size(Some(MAX_MESSAGE))
        .max_frame_size(Some(MAX_MESSAGE));
    let (socket, _) = tokio::time::timeout(
        CONNECT_TIMEOUT,
        tokio_tungstenite::client_async_with_config(request(url), stream, Some(config)),
    )
    .await
    .context("handshake timeout")?
    .context("WebSocket")?;
    Ok(socket)
}

/// How long [`publish_once`] waits for the answer of the relay.
pub(super) const OK_WAIT: Duration = Duration::from_secs(10);
/// The longest reason of a refusal kept for the logs.
const MAX_REASON: usize = 100;

/// Sends `event` to `url` on a WebSocket of its own, opened and closed here
/// (never one of the links: nothing ties it to their subscriptions nor to
/// the key of the rabbit), and waits [`OK_WAIT`] for the `OK` of this
/// event. Never answers a challenge (NIP-42): nothing is proved. Ok: the
/// relay took it; an error says why not (the connection, a refusal with
/// its reason, bounded, or no answer in time). The rest of what the relay
/// says (AUTH, NOTICE…) is read and dropped, never logged.
pub(super) async fn publish_once(
    url: &RelayUrl,
    tls: &Arc<rustls::ClientConfig>,
    event: &Event,
) -> Result<()> {
    let mut socket = open(url, tls).await?;
    socket
        .send(Message::text(ClientMessage::event(event.clone()).as_json()))
        .await?;
    let answer = tokio::time::timeout(OK_WAIT, ok_of(&mut socket, event.id)).await;
    // Closed in any case; a relay already gone changes nothing.
    let _ = socket.close(None).await;
    match answer.context("no answer from the relay")?? {
        (true, _) => Ok(()),
        (false, reason) => {
            let reason: String = reason.chars().take(MAX_REASON).collect();
            bail!("refused: {reason:?}")
        }
    }
}

/// The answer of the relay to the event `id`: accepted, and its reason.
async fn ok_of(socket: &mut Socket, id: EventId) -> Result<(bool, String)> {
    while let Some(message) = socket.next().await {
        let Message::Text(text) = message? else {
            continue;
        };
        if let Ok(RelayMessage::Ok {
            event_id,
            status,
            message,
        }) = RelayMessage::from_json(text.as_str())
            && event_id == id
        {
            return Ok((status, message.into_owned()));
        }
    }
    bail!("closed by the relay")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handshake_address() {
        let local = RelayUrl::parse("ws://relais:7777/nostr").unwrap_or_else(|| unreachable!());
        assert_eq!(request(&local), "ws://relais:7777/nostr");
        let public = RelayUrl::parse("wss://relay.example.org").unwrap_or_else(|| unreachable!());
        assert_eq!(request(&public), "wss://relay.example.org:443/");
    }
}
