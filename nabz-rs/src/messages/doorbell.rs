//! The doorbell of the message server: the server rings the rabbit, through
//! Nostr relays, as soon as a message or an announcement for it is ready,
//! and the rabbit polls at once instead of waiting for its next poll.
//!
//! At start, then every day, the rabbit gives the server its Nostr key
//! ([`voice::register_doorbell`]); the server returns its own key and its
//! relays (two at most). The client `doorbell` of the hub listens there
//! for the ephemeral events of kind [`KIND_DOORBELL`] of that key addressed
//! to the rabbit (`#p`). A ring says nothing but "go and look": its author,
//! recipient, age and signature checked, it only wakes the polls of the
//! message server, made with the token of the rabbit: the messages (at
//! most one poll every [`POLL_GAP`]) and the announcements being waited
//! for (the texts of [`super::Speaker`]). The regular poll stays the fallback: a ring lost
//! (relay away, older server) costs a delay, nothing more.
//!
//! While the doorbell is heard, the regular poll is spaced out to
//! [`nabvoices::DOORBELL_POLL_MINUTES`] at most often ([`Follower::trusted`]):
//! not while no relay is connected, nor after a regular poll found a message
//! the doorbell did not ring for ([`Follower::missed`]), until the next ring.
//! Each time a relay of the doorbell hears its subscription again (a
//! connection), the messages are polled once (at most every [`BACK_GAP`]):
//! the rings lost while it was away are caught up.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

use nostr::prelude::*;
use tokio::sync::watch;
use tokio::time::Instant;

use crate::nostr_hub::gate::Gate;
use crate::nostr_hub::{Aborting, Admit, Client, Hub, Incoming, RelayUrl, Subscriptions, now};
use crate::voice::{self, Doorbell, Enrolment};

/// The kind of a ring: ephemeral (never stored by the relays), empty.
pub const KIND_DOORBELL: u16 = 20936;
/// The key is given again, and the doorbell read again, this often…
const RENEW: Duration = Duration::from_secs(24 * 3600);
/// … or this long after a failure (server unreachable, unexpected answer).
const RETRY: Duration = Duration::from_secs(3600);
/// On rings, the messages are polled at most once in this time.
pub const POLL_GAP: Duration = Duration::from_secs(5);
/// A relay that hears the subscription again (at each connection) wakes a
/// poll at most this often: a relay that repeats it polls no more often than
/// the shortest interval of the card.
const BACK_GAP: Duration = Duration::from_secs(60);
/// The name of the client of the hub.
const CLIENT: &str = "doorbell";
/// The id of the subscription (`doorbell:rings` on the relays).
const SUBSCRIPTION: &str = "rings";

/// The rings, for every waiter of the process: the poll of the messages
/// and the texts being said ([`super::Speaker`]).
static RINGS: LazyLock<watch::Sender<()>> = LazyLock::new(|| watch::channel(()).0);

/// Hears the rings to come (not those before).
pub fn rings() -> watch::Receiver<()> {
    RINGS.subscribe()
}

/// Waits for a ring, then until [`POLL_GAP`] after `last_poll`.
pub async fn rung(rings: &mut watch::Receiver<()>, last_poll: Option<Instant>) {
    if rings.changed().await.is_err() {
        // No doorbell any more (tests only: the sender of the process lives on).
        std::future::pending::<()>().await;
    }
    if let Some(last) = last_poll {
        tokio::time::sleep_until(last + POLL_GAP).await;
    }
}

/// What the client takes, as it arrives: an empty ring of the server for
/// the rabbit (the filter of the subscription, checked again: a relay may
/// send anything).
fn admit(server: PublicKey, rabbit: PublicKey) -> Admit {
    let rabbit = rabbit.to_hex();
    Arc::new(move |event: &Event| {
        event.kind == Kind::from(KIND_DOORBELL)
            && event.pubkey == server
            && event.content.is_empty()
            && addressed_to(event, &rabbit)
    })
}

/// Is `rabbit` (its key in hexadecimal) the one recipient of `event` (a
/// single tag `p`)? Compared as text: no key read, cheap.
fn addressed_to(event: &Event, rabbit: &str) -> bool {
    let mut recipients = event
        .tags
        .iter()
        .filter(|tag| tag.kind() == "p")
        .map(Tag::content);
    recipients.next() == Some(Some(rabbit)) && recipients.next().is_none()
}

/// What the listener heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Heard {
    /// A ring of the server, checked.
    Ring,
    /// A relay has the subscription again (it was away, or just connected):
    /// a ring may have been lost meanwhile.
    Back,
}

/// The client `doorbell` of the hub, on the relays of a doorbell.
struct Listener {
    client: Client,
    gate: Gate,
    /// When the last [`Heard::Back`] was given.
    back: Option<Instant>,
}

impl Listener {
    fn new(hub: &Hub, rabbit: PublicKey, doorbell: &Doorbell) -> Listener {
        let client = hub.client(CLIENT, admit(doorbell.server, rabbit));
        client.subscribe(Subscriptions::from([(
            SUBSCRIPTION.to_owned(),
            Filter::new()
                .kind(Kind::from(KIND_DOORBELL))
                .author(doorbell.server)
                .pubkey(rabbit),
        )]));
        client.set_relays(doorbell.relays.clone());
        Listener {
            client,
            gate: Gate::new(hub.budget()),
            back: None,
        }
    }

    /// The next ring that passes the gate (age, replay, signature), or the
    /// subscription heard again by a relay (at most every [`BACK_GAP`]);
    /// None: the client was replaced.
    async fn heard(&mut self) -> Option<Heard> {
        loop {
            match self.client.recv().await? {
                Incoming::Event(event) => {
                    if self.gate.admit(&event, now(), true, 1).is_ok() {
                        return Some(Heard::Ring);
                    }
                }
                Incoming::Ready(_) => {
                    if self.back.is_none_or(|back| back.elapsed() >= BACK_GAP) {
                        self.back = Some(Instant::now());
                        return Some(Heard::Back);
                    }
                }
            }
        }
    }
}

/// The state of a doorbell, for the poll ([`Follower::trusted`]).
#[derive(Debug, Default)]
struct Health {
    /// The relays of the doorbell listened to (none: not listened to).
    relays: Mutex<Vec<RelayUrl>>,
    /// A regular poll found a message no ring announced (reset at a ring).
    missed: AtomicBool,
}

impl Health {
    fn listened_on(&self, relays: Option<Vec<RelayUrl>>) {
        *self.relays.lock().unwrap_or_else(PoisonError::into_inner) = relays.unwrap_or_default();
    }

    /// How many relays of the doorbell are connected now (those of the
    /// other services say nothing of the doorbell).
    fn connected(&self, hub: &Hub) -> usize {
        hub.connected_to(&self.relays.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// The doorbell of the server the rabbit is enrolled on: gives the key,
/// listens to the relays, calls `ring` at each ring; renewed every
/// [`RENEW`]. A server without a doorbell: nothing but a check a day.
async fn run(
    hub: Hub,
    rabbit: PublicKey,
    http: reqwest::Client,
    enrolment: Enrolment,
    health: Arc<Health>,
    ring: impl Fn(),
) {
    let mut listening: Option<(Doorbell, Listener)> = None;
    loop {
        let wait = match voice::register_doorbell(&http, &enrolment, &rabbit).await {
            Ok(Some(doorbell)) => {
                if listening
                    .as_ref()
                    .is_none_or(|(current, _)| *current != doorbell)
                {
                    tracing::info!(relays = doorbell.relays.len(), "messages: doorbell on");
                    let listener = Listener::new(&hub, rabbit, &doorbell);
                    listening = Some((doorbell, listener));
                }
                RENEW
            }
            Ok(None) => {
                if listening.take().is_some() {
                    tracing::info!("messages: doorbell off");
                }
                RENEW
            }
            Err(error) => {
                // The doorbell heard so far stays until the next try.
                tracing::info!(%error, "messages: doorbell not renewed");
                RETRY
            }
        };
        listen(&mut listening, &health, Instant::now() + wait, &ring).await;
    }
}

/// Calls `ring` at each ring heard until `deadline` (and when a relay hears
/// the subscription again). A client replaced (another one of the same
/// name in the hub) is let go: the doorbell is asked again [`RETRY`]
/// after, not at the `deadline` of a day.
async fn listen(
    listening: &mut Option<(Doorbell, Listener)>,
    health: &Health,
    mut deadline: Instant,
    ring: &impl Fn(),
) {
    loop {
        health.listened_on(
            listening
                .as_ref()
                .map(|(doorbell, _)| doorbell.relays.clone()),
        );
        let Some((_, listener)) = listening.as_mut() else {
            tokio::time::sleep_until(deadline).await;
            return;
        };
        let heard = tokio::select! {
            heard = listener.heard() => heard,
            () = tokio::time::sleep_until(deadline) => return,
        };
        match heard {
            Some(Heard::Ring) => {
                if health.missed.swap(false, Ordering::Relaxed) {
                    tracing::info!("messages: doorbell heard again, regular poll spaced out");
                }
                ring();
            }
            Some(Heard::Back) => ring(),
            None => {
                tracing::info!("messages: doorbell client replaced");
                *listening = None;
                deadline = deadline.min(Instant::now() + RETRY);
            }
        }
    }
}

/// Follows the enrolment of the rabbit: the doorbell of its server, none
/// while it is not enrolled (nor without the key of the rabbit).
#[derive(Default)]
pub struct Follower {
    /// The server and the token of the doorbell running.
    server: Option<(String, String)>,
    task: Option<Aborting>,
    /// The state of the doorbell running (a new one for each).
    health: Arc<Health>,
}

impl Follower {
    pub fn follow(&mut self, hub: &Hub, http: &reqwest::Client, enrolment: &Enrolment) {
        let wanted = enrolment
            .enrolled()
            .then(|| (enrolment.server_url.clone(), enrolment.token.clone()));
        if wanted == self.server {
            return;
        }
        self.task = None;
        self.server = wanted;
        self.health = Arc::default();
        // Without its key (said by main.rs), the rabbit only polls.
        let (Some(_), Some(keys)) = (&self.server, hub.keys()) else {
            return;
        };
        self.task = Some(Aborting(tokio::spawn(run(
            hub.clone(),
            keys.public_key(),
            http.clone(),
            enrolment.clone(),
            Arc::clone(&self.health),
            || {
                RINGS.send_replace(());
            },
        ))));
    }

    /// Can the regular poll be spaced out? The doorbell is listened to, a
    /// relay of the doorbell is connected, and no regular poll found a
    /// message it did not ring for since its last ring.
    pub fn trusted(&self, hub: &Hub) -> bool {
        self.task.is_some()
            && !self.health.missed.load(Ordering::Relaxed)
            && self.health.connected(hub) > 0
    }

    /// A regular poll found a message: if the doorbell was trusted, it
    /// missed it (relay away, server unable to ring), and the poll goes
    /// back to the interval of the card until the next ring.
    pub fn missed(&self, hub: &Hub) {
        if self.trusted(hub) {
            self.health.missed.store(true, Ordering::Relaxed);
            tracing::info!("messages: a message came without a ring, regular poll as set");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use anyhow::{Context, Result, ensure};

    use super::*;
    use crate::nostr_hub::Budget;
    use crate::nostr_hub::gate::{COSTLY_BURST, MAX_PER_MINUTE};
    use crate::nostr_hub::tests::FakeRelay;

    /// The vector signed by the message server in Python (nabz-voix).
    const VECTOR: &str = include_str!("../../../nabz-voix/tests/vecteur-sonnette.json");

    /// The ring made by `nostr.py` is read and checked here: same id,
    /// signature, kind, author and recipient.
    #[test]
    fn ring_of_the_python_server_is_verified() -> Result<()> {
        let vector: serde_json::Value = serde_json::from_str(VECTOR)?;
        let event = Event::from_json(vector["evenement"].to_string())?;
        event.verify()?;
        let server = Keys::parse(vector["cle_secrete_serveur"].as_str().context("key")?)?;
        let rabbit = PublicKey::from_hex(vector["cle_lapin"].as_str().context("rabbit")?)?;
        assert_eq!(event.pubkey, server.public_key());
        assert_eq!(event.kind, Kind::from(KIND_DOORBELL));
        assert_eq!(event.tags.public_keys().collect::<Vec<_>>(), [rabbit]);
        assert!(admit(server.public_key(), rabbit)(&event));
        let made = vector["cree_le"].as_u64().context("date")?;
        assert_eq!(event.created_at.as_secs(), made);
        let mut gate = Gate::default();
        assert!(gate.admit(&event, made, true, 1).is_ok());
        // The same event, its content changed: its id is no longer its own.
        let mut changed: serde_json::Value = vector["evenement"].clone();
        changed["content"] = "x".into();
        let changed = Event::from_json(changed.to_string())?;
        assert!(changed.verify().is_err());
        Ok(())
    }

    /// A ring of `server` for `rabbit`, made now.
    fn ring_of(server: &Keys, rabbit: PublicKey) -> Result<Event> {
        Ok(EventBuilder::new(Kind::from(KIND_DOORBELL), "")
            .tag(Tag::public_key(rabbit))
            .finalize(server)?)
    }

    fn event_message(event: &Event) -> String {
        format!(r#"["EVENT","{CLIENT}:{SUBSCRIPTION}",{}]"#, event.as_json())
    }

    /// The doorbell asked on the fake relay: its subscription heard.
    async fn listening(relay: &mut FakeRelay, rabbit: PublicKey, server: PublicKey) -> Result<()> {
        assert_eq!(relay.next().await?, "+");
        let request = relay.next().await?;
        ensure!(
            request.starts_with(r#"["REQ","doorbell:rings",{"#),
            "{request}"
        );
        ensure!(request.contains("\"kinds\":[20936]"), "{request}");
        ensure!(request.contains(&server.to_hex()), "{request}");
        ensure!(request.contains(&rabbit.to_hex()), "{request}");
        Ok(())
    }

    /// A ring of the server wakes the poll; a ring of another author, one
    /// forged, one old, one with a content, one for another rabbit or for
    /// two wake nothing.
    #[tokio::test]
    async fn only_the_rings_of_the_server_wake() -> Result<()> {
        let mut relay = FakeRelay::start(usize::MAX).await?;
        let hub = Hub::new()?;
        let (rabbit, server, stranger) = (Keys::generate(), Keys::generate(), Keys::generate());
        let doorbell = Doorbell {
            server: server.public_key(),
            relays: vec![relay.url.clone()],
        };
        let mut listener = Listener::new(&hub, rabbit.public_key(), &doorbell);
        listening(&mut relay, rabbit.public_key(), server.public_key()).await?;
        let mut forged: serde_json::Value =
            serde_json::from_str(&ring_of(&server, rabbit.public_key())?.as_json())?;
        let old = EventBuilder::new(Kind::from(KIND_DOORBELL), "")
            .tag(Tag::public_key(rabbit.public_key()))
            .custom_created_at(Timestamp::from_secs(now() - 3600))
            .finalize(&server)?;
        let talkative = EventBuilder::new(Kind::from(KIND_DOORBELL), "coucou")
            .tag(Tag::public_key(rabbit.public_key()))
            .finalize(&server)?;
        // A signature of the server, but of another event.
        forged["sig"] = talkative.sig.to_string().into();
        let for_two = EventBuilder::new(Kind::from(KIND_DOORBELL), "")
            .tag(Tag::public_key(stranger.public_key()))
            .tag(Tag::public_key(rabbit.public_key()))
            .finalize(&server)?;
        for refused in [
            event_message(&ring_of(&stranger, rabbit.public_key())?),
            format!(r#"["EVENT","{CLIENT}:{SUBSCRIPTION}",{forged}]"#),
            event_message(&old),
            event_message(&talkative),
            event_message(&ring_of(&server, stranger.public_key())?),
            event_message(&for_two),
        ] {
            relay.say.send(refused)?;
        }
        let quiet = tokio::time::timeout(Duration::from_millis(500), listener.heard()).await;
        assert!(quiet.is_err(), "woken by a ring refused");
        let good = ring_of(&server, rabbit.public_key())?;
        relay.say.send(event_message(&good))?;
        let heard = tokio::time::timeout(Duration::from_secs(10), listener.heard())
            .await?
            .context("replaced")?;
        assert_eq!(heard, Heard::Ring);
        // The same ring again (another relay, a replay): nothing.
        relay.say.send(event_message(&good))?;
        let again = tokio::time::timeout(Duration::from_millis(500), listener.heard()).await;
        assert!(again.is_err(), "woken twice by one ring");
        Ok(())
    }

    /// Rings forged in the name of the server (its key is public: a right
    /// id, a wrong signature) cost the budget shared by the hub no more
    /// than the rate of the server; the true ring passes the next minute.
    #[test]
    fn forged_rings_do_not_drain_shared_budget() -> Result<()> {
        let (server, rabbit) = (Keys::generate(), Keys::generate().public_key());
        let budget = Budget::default();
        let mut gate = Gate::new(budget.clone());
        // The start of a minute.
        let now = 1_800_000_000;
        let other = ring_of(&server, Keys::generate().public_key())?;
        for index in 0..100 {
            let mut forged = EventBuilder::new(Kind::from(KIND_DOORBELL), "")
                .tag(Tag::public_key(rabbit))
                .custom_created_at(Timestamp::from_secs(now - index))
                .finalize(&server)?;
            forged.sig = other.sig;
            assert!(gate.admit(&forged, now, true, 1).is_err());
        }
        assert_eq!(budget.left(), COSTLY_BURST - MAX_PER_MINUTE);
        let genuine = EventBuilder::new(Kind::from(KIND_DOORBELL), "")
            .tag(Tag::public_key(rabbit))
            .custom_created_at(Timestamp::from_secs(now + 60))
            .finalize(&server)?;
        assert_eq!(gate.admit(&genuine, now + 60, true, 1), Ok(()));
        Ok(())
    }

    /// The client of the doorbell replaced in the hub: let go, and the
    /// doorbell asked again after RETRY, not a day later (paused time).
    #[tokio::test]
    async fn listener_replaced_is_listened_again() -> Result<()> {
        tokio::time::pause();
        let hub = Hub::new()?;
        let (rabbit, server) = (Keys::generate().public_key(), Keys::generate().public_key());
        let nowhere = RelayUrl::parse("ws://127.0.0.1:9").context("url")?;
        let doorbell = Doorbell {
            server,
            relays: vec![nowhere.clone()],
        };
        let listener = Listener::new(&hub, rabbit, &doorbell);
        let mut listening = Some((doorbell, listener));
        let _other = hub.client(CLIENT, Arc::new(|_: &Event| false));
        let start = Instant::now();
        let health = Health::default();
        health.listened_on(Some(vec![nowhere]));
        listen(&mut listening, &health, start + RENEW, &|| {
            unreachable!("rung")
        })
        .await;
        assert!(listening.is_none());
        assert!(health.relays.lock().is_ok_and(|relays| relays.is_empty()));
        let waited = start.elapsed();
        assert!(
            waited >= RETRY && waited < RETRY + Duration::from_secs(1),
            "{waited:?}"
        );
        Ok(())
    }

    /// Answers each request with the doorbell of `server` on `relay`.
    async fn doorbell_server(server: &Keys, relay: &RelayUrl) -> Result<String> {
        let body =
            serde_json::json!({"cle": server.public_key().to_hex(), "relais": [relay.to_string()]})
                .to_string();
        crate::http::tests::serve_answer(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .into_bytes(),
        )
        .await
    }

    fn enrolment(url: &str) -> Enrolment {
        Enrolment {
            server_url: url.trim_end_matches('/').to_owned(),
            token: "jeton".to_owned(),
            rabbit_name: "Lapinou".to_owned(),
        }
    }

    /// The whole doorbell: the key given to the server, its relay heard,
    /// a ring rings.
    #[tokio::test]
    async fn the_server_rings_the_rabbit() -> Result<()> {
        let mut relay = FakeRelay::start(usize::MAX).await?;
        let hub = Hub::new()?;
        let (rabbit, server) = (Keys::generate(), Keys::generate());
        let url = doorbell_server(&server, &relay.url).await?;
        let rings = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&rings);
        let _task = Aborting(tokio::spawn(run(
            hub.clone(),
            rabbit.public_key(),
            voice::http_client()?,
            enrolment(&url),
            Arc::default(),
            move || {
                counted.fetch_add(1, Ordering::Relaxed);
            },
        )));
        listening(&mut relay, rabbit.public_key(), server.public_key()).await?;
        relay
            .say
            .send(event_message(&ring_of(&server, rabbit.public_key())?))?;
        let deadline = Instant::now() + Duration::from_secs(10);
        while rings.load(Ordering::Relaxed) == 0 {
            ensure!(Instant::now() < deadline, "no ring");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        Ok(())
    }

    /// An older server (404): no client, no relay, no ring.
    #[tokio::test]
    async fn older_server_no_doorbell() -> Result<()> {
        let hub = Hub::new()?;
        let url = crate::http::tests::serve_answer(
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
        )
        .await?;
        let task = tokio::spawn(run(
            hub.clone(),
            Keys::generate().public_key(),
            voice::http_client()?,
            enrolment(&url),
            Arc::default(),
            || unreachable!("rung"),
        ));
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(!task.is_finished());
        assert_eq!(hub.connected(), 0);
        task.abort();
        Ok(())
    }

    /// Rings wake the poll at most once every POLL_GAP (paused time).
    #[tokio::test]
    async fn at_most_one_poll_every_gap() {
        tokio::time::pause();
        let (sender, mut rings) = watch::channel(());
        let last_poll = Instant::now();
        sender.send_replace(());
        rung(&mut rings, Some(last_poll)).await;
        assert!(last_poll.elapsed() >= POLL_GAP);
        // A ring long after the last poll: at once.
        sender.send_replace(());
        let start = Instant::now();
        rung(&mut rings, Some(last_poll)).await;
        assert_eq!(start.elapsed(), Duration::ZERO);
        // Many rings meanwhile are one.
        for _ in 0..10 {
            sender.send_replace(());
        }
        rung(&mut rings, None).await;
        let one_more = tokio::time::timeout(Duration::from_secs(60), rung(&mut rings, None)).await;
        assert!(one_more.is_err());
    }

    /// The doorbell follows the enrolment: none before, one once enrolled,
    /// a new one on another server, none after.
    #[tokio::test]
    async fn follower_follows_the_enrolment() -> Result<()> {
        let hub = Hub::new()?;
        hub.set_keys(&Keys::generate());
        let http = voice::http_client()?;
        let mut follower = Follower::default();
        follower.follow(&hub, &http, &Enrolment::default());
        assert!(follower.task.is_none());
        let url = crate::http::tests::serve_answer(
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_vec(),
        )
        .await?;
        follower.follow(&hub, &http, &enrolment(&url));
        assert!(follower.task.is_some());
        let server = |follower: &Follower| follower.server.as_ref().map(|(url, _)| url.clone());
        assert_eq!(
            server(&follower).as_deref(),
            Some(url.trim_end_matches('/'))
        );
        // Nothing listens there: refused at once, retried in an hour.
        follower.follow(&hub, &http, &enrolment("http://127.0.0.1:9"));
        assert_eq!(server(&follower).as_deref(), Some("http://127.0.0.1:9"));
        assert!(follower.task.is_some());
        follower.follow(&hub, &http, &Enrolment::default());
        assert!(follower.task.is_none() && follower.server.is_none());
        Ok(())
    }

    /// A relay that hears the subscription again (EOSE, at each
    /// connection) wakes a poll, but at most once every BACK_GAP: a relay
    /// that repeats it costs no more polls.
    #[tokio::test]
    async fn a_relay_back_wakes_one_poll() -> Result<()> {
        let mut relay = FakeRelay::start(usize::MAX).await?;
        let hub = Hub::new()?;
        let (rabbit, server) = (Keys::generate(), Keys::generate());
        let doorbell = Doorbell {
            server: server.public_key(),
            relays: vec![relay.url.clone()],
        };
        let mut listener = Listener::new(&hub, rabbit.public_key(), &doorbell);
        listening(&mut relay, rabbit.public_key(), server.public_key()).await?;
        let back = format!(r#"["EOSE","{CLIENT}:{SUBSCRIPTION}"]"#);
        relay.say.send(back.clone())?;
        let heard = tokio::time::timeout(Duration::from_secs(10), listener.heard())
            .await?
            .context("replaced")?;
        assert_eq!(heard, Heard::Back);
        relay.say.send(back)?;
        let again = tokio::time::timeout(Duration::from_millis(500), listener.heard()).await;
        assert!(again.is_err(), "woken twice within BACK_GAP");
        // A ring still passes.
        relay
            .say
            .send(event_message(&ring_of(&server, rabbit.public_key())?))?;
        let heard = tokio::time::timeout(Duration::from_secs(10), listener.heard())
            .await?
            .context("replaced")?;
        assert_eq!(heard, Heard::Ring);
        Ok(())
    }

    /// Waits (10 s at most) until the doorbell followed is trusted or not.
    async fn until_trusted(follower: &Follower, hub: &Hub, trusted: bool) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(10);
        while follower.trusted(hub) != trusted {
            ensure!(Instant::now() < deadline, "never trusted = {trusted}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        Ok(())
    }

    /// The regular poll is spaced out only while the doorbell is heard: its
    /// relay connected; not after a message came without a ring, until the
    /// next ring.
    #[tokio::test]
    async fn trust_follows_the_rings() -> Result<()> {
        let mut relay = FakeRelay::start(usize::MAX).await?;
        let hub = Hub::new()?;
        let (rabbit, server) = (Keys::generate(), Keys::generate());
        hub.set_keys(&rabbit);
        let url = doorbell_server(&server, &relay.url).await?;
        let mut follower = Follower::default();
        assert!(!follower.trusted(&hub));
        follower.follow(&hub, &voice::http_client()?, &enrolment(&url));
        listening(&mut relay, rabbit.public_key(), server.public_key()).await?;
        until_trusted(&follower, &hub, true).await?;
        follower.missed(&hub);
        assert!(!follower.trusted(&hub));
        relay
            .say
            .send(event_message(&ring_of(&server, rabbit.public_key())?))?;
        until_trusted(&follower, &hub, true).await?;
        Ok(())
    }

    /// The relay of the doorbell unreachable: the doorbell is listened to,
    /// but none of its relays is connected (only one of another service);
    /// the regular poll stays as set.
    #[tokio::test]
    async fn relay_unreachable_poll_as_set() -> Result<()> {
        let hub = Hub::new()?;
        let warren_relay = FakeRelay::start(usize::MAX).await?;
        let warren = hub.client("warren", Arc::new(|_: &Event| true));
        warren.set_relays(vec![warren_relay.url.clone()]);
        let (rabbit, server) = (Keys::generate(), Keys::generate());
        hub.set_keys(&rabbit);
        let nowhere = RelayUrl::parse("ws://127.0.0.1:9").context("url")?;
        let url = doorbell_server(&server, &nowhere).await?;
        let mut follower = Follower::default();
        follower.follow(&hub, &voice::http_client()?, &enrolment(&url));
        let deadline = Instant::now() + Duration::from_secs(10);
        while follower
            .health
            .relays
            .lock()
            .is_ok_and(|relays| relays.is_empty())
        {
            ensure!(Instant::now() < deadline, "doorbell never listened to");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        while hub.connected() == 0 {
            ensure!(
                Instant::now() < deadline,
                "the relay of the warren never connected"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(hub.connected(), 1);
        assert!(!follower.trusted(&hub));
        Ok(())
    }
}
