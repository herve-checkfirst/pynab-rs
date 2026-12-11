//! The connections to the Nostr relays: one task per relay, each with its
//! own WebSocket (tokio-tungstenite over our rustls, as MQTT: ring and
//! webpki's roots), reconnected after a wait that doubles up to
//! [`MAX_WAIT`], and reset once a connection lived [`STEADY`].
//!
//! Every relay gets the same subscriptions (sent again at each connection
//! and when they change) and the same publications, always in that order:
//! a subscription goes before a publication that waits for its answer.
//! The events received from all of them (of the kinds of the warren, not
//! larger than it reads) go to one channel, with the ends of the stored
//! events; the warren drops the events already seen (the same event comes
//! from each relay). A relay that fails changes nothing for the others.
//! Nothing of what goes through is logged: only the relay's number and
//! what went wrong.

use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use futures_util::{SinkExt, StreamExt};
use nostr::prelude::*;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{broadcast, mpsc, watch};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use super::protocol;

/// First wait before reconnecting; doubled at each failure…
const FIRST_WAIT: Duration = Duration::from_secs(2);
/// … up to this.
pub const MAX_WAIT: Duration = Duration::from_secs(300);
/// A connection that lived this long resets the wait.
const STEADY: Duration = Duration::from_secs(60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// A ping after this long without anything received…
const PING_AFTER: Duration = Duration::from_secs(60);
/// … and the connection is given up after this long without anything.
const SILENCE: Duration = Duration::from_secs(150);
/// The largest WebSocket message: a state of a full family, encrypted for
/// each member, is under 64 Kio (protocol.rs, `full_state_fits`).
pub const MAX_MESSAGE: usize = 80 * 1024;
/// The events waiting for the warren (each up to [`MAX_MESSAGE`]): beyond,
/// a relay waits.
const QUEUE: usize = 32;
pub use nabpresence::warren::{MAX_RELAYS, RelayUrl};

/// The address of `url` for the handshake (the port always written).
fn request(url: &RelayUrl) -> String {
    let scheme = if url.secure { "wss" } else { "ws" };
    format!("{scheme}://{}:{}{}", url.host, url.port, url.path)
}

/// The subscriptions of the warren: id and filter.
pub type Subscriptions = BTreeMap<String, Filter>;

/// What a relay gives the warren.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incoming {
    Event(Box<Event>),
    /// The end of the stored events of this subscription: the relay has
    /// it (what is published from now on reaches it).
    Ready(String),
}

/// The relays, seen from the warren.
pub struct Relays {
    publications: broadcast::Sender<Arc<String>>,
    subscriptions: watch::Sender<Subscriptions>,
    /// The last state of the rabbit, published again at each connection.
    state: watch::Sender<Option<Arc<String>>>,
    connected: Arc<AtomicUsize>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
    /// Keeps the channel of the events open, even without any relay.
    _received: mpsc::Sender<Incoming>,
}

impl Drop for Relays {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

impl Relays {
    /// Connects to `urls` (each in its own task) with `tls`; the events
    /// received come through the returned channel.
    pub fn start(
        urls: Vec<RelayUrl>,
        tls: Arc<rustls::ClientConfig>,
    ) -> (Relays, mpsc::Receiver<Incoming>) {
        let (publications, _) = broadcast::channel(64);
        let (subscriptions, _) = watch::channel(Subscriptions::new());
        let (state, _) = watch::channel(None);
        let (received_sender, received) = mpsc::channel(QUEUE);
        let connected = Arc::new(AtomicUsize::new(0));
        let tasks = urls
            .into_iter()
            .take(MAX_RELAYS)
            .enumerate()
            .map(|(number, url)| {
                let link = Link {
                    number,
                    url,
                    tls: Arc::clone(&tls),
                    publications: publications.subscribe(),
                    subscriptions: subscriptions.subscribe(),
                    state: state.subscribe(),
                    received: received_sender.clone(),
                    connected: Arc::clone(&connected),
                };
                tokio::spawn(link.run())
            })
            .collect();
        (
            Relays {
                publications,
                subscriptions,
                state,
                connected,
                tasks,
                _received: received_sender,
            },
            received,
        )
    }

    /// Sends `event` to every relay connected now (an ephemeral one is
    /// lost for a relay away).
    pub fn publish(&self, event: &Event) {
        let message = ClientMessage::event(event.clone()).as_json();
        // No relay connected: nobody to send it to.
        let _ = self.publications.send(Arc::new(message));
    }

    /// Publishes the state `event` now, and again at each connection.
    pub fn publish_state(&self, event: &Event) {
        let message = Arc::new(ClientMessage::event(event.clone()).as_json());
        self.state.send_replace(Some(message));
    }

    /// The subscriptions of every relay from now on.
    pub fn subscribe(&self, subscriptions: Subscriptions) {
        self.subscriptions.send_if_modified(|current| {
            let changed = *current != subscriptions;
            *current = subscriptions;
            changed
        });
    }

    /// How many relays are connected now.
    pub fn connected(&self) -> usize {
        self.connected.load(Ordering::Relaxed)
    }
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

trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

/// One relay.
struct Link {
    number: usize,
    url: RelayUrl,
    tls: Arc<rustls::ClientConfig>,
    publications: broadcast::Receiver<Arc<String>>,
    subscriptions: watch::Receiver<Subscriptions>,
    state: watch::Receiver<Option<Arc<String>>>,
    received: mpsc::Sender<Incoming>,
    connected: Arc<AtomicUsize>,
}

impl Link {
    async fn run(mut self) {
        let mut wait = FIRST_WAIT;
        loop {
            let start = Instant::now();
            if let Err(error) = self.session().await {
                tracing::debug!(relay = self.number, "relay: {error:#}");
            }
            if self.received.is_closed() {
                return;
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

    async fn connect(&self) -> Result<Pin<Box<dyn Io>>> {
        let tcp = tokio::net::TcpStream::connect((self.url.host.as_str(), self.url.port))
            .await
            .context("connection")?;
        if !self.url.secure {
            return Ok(Box::pin(tcp));
        }
        let name =
            rustls::pki_types::ServerName::try_from(self.url.host.clone()).context("relay name")?;
        let tls = tokio_rustls::TlsConnector::from(Arc::clone(&self.tls))
            .connect(name, tcp)
            .await
            .context("TLS")?;
        Ok(Box::pin(tls))
    }

    /// One connection, until it fails or goes silent.
    async fn session(&mut self) -> Result<()> {
        // What is published from now on goes once connected (the older
        // publications, made while no relay was there, are lost).
        self.publications = self.publications.resubscribe();
        let stream = tokio::time::timeout(CONNECT_TIMEOUT, self.connect())
            .await
            .context("connection timeout")??;
        let config = WebSocketConfig::default()
            .max_message_size(Some(MAX_MESSAGE))
            .max_frame_size(Some(MAX_MESSAGE));
        let (mut socket, _) = tokio::time::timeout(
            CONNECT_TIMEOUT,
            tokio_tungstenite::client_async_with_config(request(&self.url), stream, Some(config)),
        )
        .await
        .context("handshake timeout")?
        .context("WebSocket")?;
        self.connected.fetch_add(1, Ordering::Relaxed);
        let _connected = Connected(Arc::clone(&self.connected));
        // Subscriptions and state at once, then the publications.
        let mut sent = Subscriptions::new();
        let wanted = self.subscriptions.borrow_and_update().clone();
        update(&mut socket, &mut sent, wanted).await?;
        let state = self.state.borrow_and_update().clone();
        if let Some(state) = state {
            socket.send(Message::text(state.as_str())).await?;
        }
        let mut last_heard = Instant::now();
        let mut ping = tokio::time::interval_at(Instant::now() + PING_AFTER, PING_AFTER);
        loop {
            tokio::select! {
                // In this order: the subscriptions, then the publications
                // (a request waits for its answer), then the state.
                biased;
                changed = self.subscriptions.changed() => {
                    changed?;
                    let wanted = self.subscriptions.borrow_and_update().clone();
                    update(&mut socket, &mut sent, wanted).await?;
                }
                publication = self.publications.recv() => match publication {
                    Ok(message) => socket.send(Message::text(message.as_str())).await?,
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => return Ok(()),
                },
                changed = self.state.changed() => {
                    changed?;
                    let state = self.state.borrow_and_update().clone();
                    if let Some(state) = state {
                        socket.send(Message::text(state.as_str())).await?;
                    }
                }
                message = socket.next() => {
                    let message = message.context("closed by the relay")??;
                    last_heard = Instant::now();
                    match message {
                        Message::Text(text) => self.handle(text.as_str()).await?,
                        Message::Close(_) => bail!("closed by the relay"),
                        _ => {}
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

    /// A message of the relay: its events (those the warren reads) and
    /// the ends of the stored events go to the warren; the rest (answers,
    /// notices) only counts for the logs.
    async fn handle(&self, text: &str) -> Result<()> {
        let incoming = match RelayMessage::from_json(text) {
            Ok(RelayMessage::Event { event, .. }) if protocol::worth_reading(&event) => {
                Incoming::Event(Box::new(event.into_owned()))
            }
            Ok(RelayMessage::EndOfStoredEvents(id)) => Incoming::Ready(id.as_str().to_owned()),
            other => {
                Link::note(self.number, other);
                return Ok(());
            }
        };
        self.received
            .send(incoming)
            .await
            .context("warren stopped")?;
        Ok(())
    }

    /// What a relay said that the warren does not take, for the logs.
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

/// Counts the connection while it lives.
struct Connected(Arc<AtomicUsize>);

impl Drop for Connected {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Sends the subscriptions that changed (REQ: a new filter replaces the
/// one of the same id) and closes those gone (CLOSE).
async fn update<S>(socket: &mut S, sent: &mut Subscriptions, wanted: Subscriptions) -> Result<()>
where
    S: futures_util::Sink<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin,
{
    for id in sent.keys() {
        if !wanted.contains_key(id) {
            let close = ClientMessage::close(SubscriptionId::new(id.as_str())).as_json();
            socket.send(Message::text(close)).await?;
        }
    }
    for (id, filter) in &wanted {
        if sent.get(id) != Some(filter) {
            let request =
                ClientMessage::req(SubscriptionId::new(id.as_str()), vec![filter.clone()])
                    .as_json();
            socket.send(Message::text(request)).await?;
        }
    }
    *sent = wanted;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::ensure;

    #[test]
    fn handshake_address() {
        let local = RelayUrl::parse("ws://relais:7777/nostr").unwrap_or_else(|| unreachable!());
        assert_eq!(request(&local), "ws://relais:7777/nostr");
        let public = RelayUrl::parse("wss://relay.example.org").unwrap_or_else(|| unreachable!());
        assert_eq!(request(&public), "wss://relay.example.org:443/");
    }

    /// Tries public relays (NABZ_ESSAI_RELAIS, addresses separated by
    /// spaces) with throwaway keys and a few events: connection, an
    /// ephemeral event forwarded, a replaceable one kept, a gift wrap kept
    /// and given back. Prints the measures; never run by the suites.
    #[tokio::test]
    #[ignore = "Internet: NABZ_ESSAI_RELAIS=\"wss://… wss://…\""]
    async fn essai_relais_publics() -> Result<()> {
        let list = std::env::var("NABZ_ESSAI_RELAIS").unwrap_or_default();
        let tls = tls_config()?;
        for address in list.split_whitespace() {
            let url = RelayUrl::parse(address).context("address")?;
            let result = tokio::time::timeout(Duration::from_secs(60), essai(&url, &tls)).await;
            match result {
                Ok(Ok(report)) => println!("{address}: {report}"),
                Ok(Err(error)) => println!("{address}: ÉCHEC {error:#}"),
                Err(_) => println!("{address}: ÉCHEC délai dépassé"),
            }
        }
        Ok(())
    }

    async fn essai(url: &RelayUrl, tls: &Arc<rustls::ClientConfig>) -> Result<String> {
        use crate::warren::protocol::{KIND_GIFT_WRAP, KIND_SIGNAL, KIND_STATE};
        let link = |_: ()| Link {
            number: 0,
            url: url.clone(),
            tls: Arc::clone(tls),
            publications: broadcast::channel(1).1,
            subscriptions: watch::channel(Subscriptions::new()).1,
            state: watch::channel(None).1,
            received: mpsc::channel(1).0,
            connected: Arc::new(AtomicUsize::new(0)),
        };
        let start = Instant::now();
        let open = |link: Link| async move {
            let stream = link.connect().await?;
            let (socket, _) = tokio_tungstenite::client_async(request(&link.url), stream).await?;
            anyhow::Ok(socket)
        };
        let mut reader = open(link(())).await?;
        let connected_ms = start.elapsed().as_millis();
        let mut writer = open(link(())).await?;
        let (alice, bob) = (Keys::generate(), Keys::generate());
        let now = Timestamp::now();
        let request = ClientMessage::req(
            SubscriptionId::new("essai"),
            vec![
                Filter::new()
                    .kind(Kind::from(KIND_SIGNAL))
                    .pubkey(bob.public_key())
                    .since(now),
            ],
        );
        reader.send(Message::text(request.as_json())).await?;
        // EOSE of the subscription before publishing.
        while let Some(message) = reader.next().await {
            if message?.to_text()?.starts_with("[\"EOSE\"") {
                break;
            }
        }
        let signal = EventBuilder::new(Kind::from(KIND_SIGNAL), "essai éphémère")
            .tag(Tag::public_key(bob.public_key()))
            .finalize(&alice)?;
        let sent = Instant::now();
        writer
            .send(Message::text(
                ClientMessage::event(signal.clone()).as_json(),
            ))
            .await?;
        let mut answers = Vec::new();
        let forwarded = loop {
            tokio::select! {
                message = reader.next() => {
                    let text = message.context("closed")??.into_text()?.to_string();
                    if text.contains(&signal.id.to_hex()) {
                        break Some(sent.elapsed().as_millis());
                    }
                }
                message = writer.next() => {
                    answers.push(message.context("closed")??.into_text()?.to_string());
                }
                () = tokio::time::sleep(Duration::from_secs(10)) => break None,
            }
        };
        // A burst of ten (a hand playing with the ears): how many arrive?
        let mut burst = std::collections::HashSet::new();
        for index in 0..10 {
            let signal = EventBuilder::new(Kind::from(KIND_SIGNAL), format!("rafale {index}"))
                .tag(Tag::public_key(bob.public_key()))
                .finalize(&alice)?;
            burst.insert(signal.id.to_hex());
            writer
                .send(Message::text(ClientMessage::event(signal).as_json()))
                .await?;
        }
        let mut arrived = 0;
        let deadline = tokio::time::sleep(Duration::from_secs(10));
        tokio::pin!(deadline);
        while arrived < burst.len() {
            tokio::select! {
                message = reader.next() => {
                    let text = message.context("closed")??.into_text()?.to_string();
                    if burst.iter().any(|id| text.contains(id.as_str())) {
                        arrived += 1;
                    }
                }
                message = writer.next() => {
                    let text = message.context("closed")??.into_text()?.to_string();
                    if text.contains("false") {
                        answers.push(text);
                    }
                }
                () = &mut deadline => break,
            }
        }
        // Replaceable and gift wrap, then read back.
        let state = EventBuilder::new(Kind::from(KIND_STATE), "{}")
            .tag(Tag::public_key(bob.public_key()))
            .finalize(&alice)?;
        let wrap = EventBuilder::new(Kind::from(KIND_GIFT_WRAP), "essai")
            .tag(Tag::public_key(bob.public_key()))
            .finalize(&Keys::generate())?;
        for event in [&state, &wrap] {
            writer
                .send(Message::text(ClientMessage::event(event.clone()).as_json()))
                .await?;
            // Its OK (the answers of the burst may come first).
            while let Ok(Some(answer)) =
                tokio::time::timeout(Duration::from_secs(5), writer.next()).await
            {
                let text = answer?.into_text()?.to_string();
                if text.contains(&event.id.to_hex()) {
                    answers.push(text);
                    break;
                }
            }
        }
        let mut kept = Vec::new();
        for (name, filter) in [
            (
                "etat",
                Filter::new()
                    .kind(Kind::from(KIND_STATE))
                    .author(alice.public_key()),
            ),
            (
                "enveloppe",
                Filter::new()
                    .kind(Kind::from(KIND_GIFT_WRAP))
                    .pubkey(bob.public_key()),
            ),
        ] {
            let request = ClientMessage::req(SubscriptionId::new(name), vec![filter]);
            reader.send(Message::text(request.as_json())).await?;
            let mut found = false;
            while let Ok(Some(message)) =
                tokio::time::timeout(Duration::from_secs(5), reader.next()).await
            {
                let text = message?.into_text()?.to_string();
                if text.starts_with("[\"EVENT\"") {
                    found = true;
                } else if text.starts_with("[\"EOSE\"") || text.starts_with("[\"CLOSED\"") {
                    if !found && text.starts_with("[\"CLOSED\"") {
                        answers.push(text);
                    }
                    break;
                }
            }
            kept.push(format!("{name} {}", if found { "gardé" } else { "absent" }));
        }
        let answers: Vec<String> = answers
            .into_iter()
            .map(|a| a.chars().take(140).collect())
            .collect();
        Ok(format!(
            "connexion {connected_ms} ms ; éphémère {} ; rafale {arrived}/10 ; {} ; réponses {answers:?}",
            forwarded.map_or("NON transmis".to_owned(), |ms| format!(
                "transmis en {ms} ms"
            )),
            kept.join(", ")
        ))
    }

    /// A fake relay: accepts WebSockets one after the other, and tells
    /// what each one sends (`R` a subscription, `E` an event, `C` a close;
    /// a new connection: `+`); after `hang_up` messages, closes it.
    async fn fake_relay(
        hang_up: usize,
    ) -> Result<(
        RelayUrl,
        mpsc::UnboundedReceiver<char>,
        tokio::task::JoinHandle<Result<()>>,
    )> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = RelayUrl::parse(&format!("ws://127.0.0.1:{}", listener.local_addr()?.port()))
            .context("url")?;
        let (told, heard) = mpsc::unbounded_channel();
        let relay = tokio::spawn(async move {
            loop {
                let (tcp, _) = listener.accept().await?;
                let mut socket = tokio_tungstenite::accept_async(tcp).await?;
                told.send('+')?;
                let mut count = 0;
                while let Some(message) = socket.next().await {
                    let text = message?.into_text()?.to_string();
                    let what = match text.get(..5) {
                        Some("[\"REQ") => 'R',
                        Some("[\"EVE") => 'E',
                        Some("[\"CLO") => 'C',
                        _ => '?',
                    };
                    told.send(what)?;
                    count += 1;
                    if count == hang_up {
                        break;
                    }
                }
            }
        });
        Ok((url, heard, relay))
    }

    async fn next(heard: &mut mpsc::UnboundedReceiver<char>) -> Result<char> {
        tokio::time::timeout(Duration::from_secs(10), heard.recv())
            .await?
            .context("relay stopped")
    }

    /// A request of pairing waits for its answer: the subscription that
    /// changed always goes to the relay before the publication made after
    /// it, whatever the turn of the tasks.
    #[tokio::test]
    async fn subscriptions_sent_before_publications() -> Result<()> {
        let (url, mut heard, _relay) = fake_relay(usize::MAX).await?;
        let (relays, _received) = Relays::start(vec![url], tls_config()?);
        assert_eq!(next(&mut heard).await?, '+');
        let keys = Keys::generate();
        for index in 0..100 {
            relays.subscribe(Subscriptions::from([(
                "pairing".to_owned(),
                Filter::new()
                    .kind(Kind::from(20935))
                    .since(Timestamp::from_secs(index)),
            )]));
            relays
                .publish(&EventBuilder::new(Kind::from(20935), index.to_string()).finalize(&keys)?);
            let order = [next(&mut heard).await?, next(&mut heard).await?];
            assert_eq!(order, ['R', 'E'], "turn {index}");
        }
        Ok(())
    }

    /// The relay hangs up: the link comes back, sends its subscriptions
    /// and the state again.
    #[tokio::test]
    async fn reconnect_resends_req_and_state() -> Result<()> {
        let (url, mut heard, _relay) = fake_relay(2).await?;
        let (relays, _received) = Relays::start(vec![url], tls_config()?);
        let keys = Keys::generate();
        relays.subscribe(Subscriptions::from([(
            "states".to_owned(),
            Filter::new().kind(Kind::from(10934)),
        )]));
        relays.publish_state(&EventBuilder::new(Kind::from(10934), "état").finalize(&keys)?);
        for _ in 0..2 {
            let connection = [
                next(&mut heard).await?,
                next(&mut heard).await?,
                next(&mut heard).await?,
            ];
            assert_eq!(connection, ['+', 'R', 'E']);
        }
        Ok(())
    }

    /// A relay that says nothing more (not even to the pings) is given up
    /// (paused time: minutes in an instant).
    #[tokio::test]
    async fn silent_relay_is_dropped() -> Result<()> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = RelayUrl::parse(&format!("ws://127.0.0.1:{}", listener.local_addr()?.port()))
            .context("url")?;
        let _relay = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await?;
            let _socket = tokio_tungstenite::accept_async(tcp).await?;
            // Holds the connection, never reads it.
            std::future::pending::<()>().await;
            anyhow::Ok(())
        });
        let (relays, _received) = Relays::start(vec![url], tls_config()?);
        let deadline = Instant::now() + Duration::from_secs(10);
        while relays.connected() == 0 {
            ensure!(Instant::now() < deadline, "not connected");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        tokio::time::pause();
        let start = Instant::now();
        while relays.connected() == 1 {
            ensure!(start.elapsed() < SILENCE + PING_AFTER * 2, "kept");
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
        assert!(start.elapsed() >= SILENCE);
        Ok(())
    }

    /// A relay in a task: accepts one WebSocket, answers a REQ with one
    /// event, then echoes the events it is sent.
    #[tokio::test]
    async fn subscribes_receives_and_publishes() -> Result<()> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let keys = Keys::generate();
        let stored = EventBuilder::new(Kind::from(10934), "état").finalize(&keys)?;
        let stored_json = stored.as_json();
        let relay = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await?;
            let mut socket = tokio_tungstenite::accept_async(tcp).await?;
            let mut requests = Vec::new();
            while let Some(message) = socket.next().await {
                let text = message?.into_text()?.to_string();
                if text.starts_with("[\"REQ\"") {
                    requests.push(text);
                    let answer = format!("[\"EVENT\",\"states\",{stored_json}]");
                    socket.send(Message::text(answer)).await?;
                } else if let Some(event) = text.strip_prefix("[\"EVENT\",") {
                    let echo = format!("[\"EVENT\",\"signals\",{}", event);
                    socket.send(Message::text(echo)).await?;
                    break;
                }
            }
            anyhow::Ok(requests)
        });
        let url = RelayUrl::parse(&format!("ws://localhost:{port}")).context("url")?;
        let (relays, mut received) = Relays::start(vec![url], tls_config()?);
        relays.subscribe(Subscriptions::from([(
            "states".to_owned(),
            Filter::new()
                .kind(Kind::from(10934))
                .author(keys.public_key()),
        )]));
        let first = tokio::time::timeout(Duration::from_secs(10), received.recv())
            .await?
            .context("first event")?;
        assert_eq!(first, Incoming::Event(Box::new(stored)));
        assert_eq!(relays.connected(), 1);
        let signal = EventBuilder::new(Kind::from(20934), "oreilles").finalize(&keys)?;
        relays.publish(&signal);
        let echoed = tokio::time::timeout(Duration::from_secs(10), received.recv())
            .await?
            .context("echo")?;
        assert_eq!(echoed, Incoming::Event(Box::new(signal)));
        let requests = relay.await??;
        assert_eq!(requests.len(), 1);
        assert!(requests[0].contains("\"kinds\":[10934]"));
        Ok(())
    }
}
