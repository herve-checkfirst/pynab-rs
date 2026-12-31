//! The Nostr hub of nabz: the connections to the relays, shared by every
//! service of the rabbit that speaks Nostr (the warren first; the commands
//! and the notifications may follow). See `docs/nostr.md`.
//!
//! - [`Hub`]: one per process; the connections to the relays (one task per
//!   relay, [`relay`]), shared by the services;
//! - [`Client`]: what a service holds: its relays, its subscriptions, its
//!   publications, the events of its subscriptions;
//! - [`gate`]: replay, age, rate, signature, the budget of costly checks;
//! - [`letters`]: the private messages of the people a service allows;
//! - [`identity`]: the key of the rabbit; [`profile`]: what it says of
//!   itself (name, relays);
//! - [`auth`]: the answer to a relay that asks the rabbit to prove its key
//!   (NIP-42), with the key given by [`Hub::set_keys`] (by `main.rs`, at
//!   the start of nabz).
//! - [`Hub::publish_once`]: one event sent on a connection of its own, open
//!   only for it, without the links nor the key of the rabbit (the count of
//!   the rabbits, `crate::census`: a relay must not tie it to the rabbit).
//!
//! The hub connects to the relays its clients ask (at most [`MAX_RELAYS`],
//! the clients taken in the order of their [`RANKS`]), and to none without
//! a client. A relay gets the subscriptions and publications of the clients
//! that asked it only, always the subscriptions first (a publication may
//! wait for the answer of a subscription made before it). An event goes
//! back to the client of its subscription only, if that subscription was
//! sent to this relay, the event matches its filter, and the client takes
//! it (its [`Admit`], checked as it arrives). A client slower than its
//! relays loses events (counted: [`Client::take_lost`]) rather than
//! holding the connections.

mod auth;
pub(crate) mod gate;
pub(crate) mod identity;
pub(crate) mod letters;
pub(crate) mod profile;
mod relay;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::Result;
use nostr::prelude::*;
use tokio::sync::{broadcast, mpsc, watch};

pub use gate::Budget;
pub use nabpresence::warren::{MAX_RELAYS, RelayUrl};
#[cfg(test)]
pub use relay::MAX_MESSAGE;

/// The subscriptions of a client: id and filter.
pub type Subscriptions = BTreeMap<String, Filter>;

/// Does a client take this event (its kinds, their sizes, maybe their
/// authors)? Checked by the connection as the event arrives, before it
/// waits for the client: cheap, never a signature nor a decryption.
pub type Admit = Arc<dyn Fn(&Event) -> bool + Send + Sync>;

/// What a relay gives a client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incoming {
    Event(Box<Event>),
    /// The end of the stored events of this subscription: the relay has
    /// it (what is published from now on reaches it).
    Ready(String),
}

/// The clients of the hub, the first one first: beyond [`MAX_RELAYS`], the
/// relays of a client come before those of the clients after it. The warren
/// first (the relays its family shares); then the people (their messages)
/// and the message server (its doorbell), still to come. A client not in this
/// list comes after them, in the order of the names.
const RANKS: [&str; 3] = ["warren", "people", "doorbell"];

/// Where the client `name` comes among the clients ([`RANKS`]).
fn rank(name: &str) -> (usize, &str) {
    let place = RANKS
        .iter()
        .position(|ranked| *ranked == name)
        .unwrap_or(RANKS.len());
    (place, name)
}

/// The events waiting for a client (each up to [`MAX_MESSAGE`]): beyond,
/// they are lost (and counted).
const QUEUE: usize = 32;

/// A client as the hub knows it.
struct Registered {
    name: &'static str,
    /// Tells a client from the one it replaced (same name).
    generation: u64,
    relays: Vec<RelayUrl>,
    subscriptions: Subscriptions,
    /// Raised to ask every relay again for its subscriptions.
    round: u32,
    admit: Admit,
    sender: mpsc::Sender<Incoming>,
    /// Events lost since the client last looked (its queue was full).
    lost: Arc<AtomicBool>,
}

/// The clients, in the order of their [`rank`].
type Clients = Vec<Registered>;

/// A replaceable event of a client, sent again at each connection.
struct Replaceable {
    name: &'static str,
    kind: u16,
    message: Arc<String>,
}

/// A publication of a client, for the relays it asked (all of them, or
/// those of `only`).
#[derive(Clone)]
struct Publication {
    name: &'static str,
    message: Arc<String>,
    only: Option<Arc<[RelayUrl]>>,
}

/// A task stopped when dropped (a connection, a task of a service).
pub(crate) struct Aborting(pub(crate) tokio::task::JoinHandle<()>);

impl Drop for Aborting {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// What the hub, its clients and (for the channels) its links share.
struct Shared {
    tls: Arc<rustls::ClientConfig>,
    /// The TLS of [`Hub::publish_once`]: that of the links, without the
    /// resumption of sessions (see [`relay::without_resumption`]).
    once_tls: Arc<rustls::ClientConfig>,
    publications: broadcast::Sender<Publication>,
    clients: watch::Sender<Clients>,
    replaceables: watch::Sender<Vec<Replaceable>>,
    /// The key of the rabbit, for the relays that ask it (NIP-42).
    keys: watch::Sender<Option<Keys>>,
    budget: Budget,
    links: Mutex<Links>,
}

/// A link running.
struct Running {
    url: RelayUrl,
    /// Raised by the link while its relay is connected.
    connected: Arc<AtomicBool>,
    _task: Aborting,
}

/// The links running, and the numbers handed out.
#[derive(Default)]
struct Links {
    running: Vec<Running>,
    /// The generation of the last client made.
    generation: u64,
    /// The number of the last link (for the logs).
    number: usize,
}

/// Seconds since 1970: the dates of Nostr.
pub(crate) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The Nostr hub of the rabbit: cheap to clone, no connection until a
/// client asks for relays.
#[derive(Clone)]
pub struct Hub(Arc<Shared>);

impl Hub {
    pub fn new() -> Result<Hub> {
        let (publications, _) = broadcast::channel(64);
        let tls = relay::tls_config()?;
        Ok(Hub(Arc::new(Shared {
            once_tls: relay::without_resumption(&tls),
            tls,
            publications,
            clients: watch::channel(Clients::new()).0,
            replaceables: watch::channel(Vec::new()).0,
            keys: watch::channel(None).0,
            budget: Budget::default(),
            links: Mutex::new(Links::default()),
        })))
    }

    /// The client of the service `name` (no `:` in it: the ids of its
    /// subscriptions are `<name>:<id>`); a client of the same name before
    /// (the service started again) is replaced, and changes nothing any
    /// more.
    pub fn client(&self, name: &'static str, admit: Admit) -> Client {
        debug_assert!(!name.contains(':'), "{name}");
        let (sender, received) = mpsc::channel(QUEUE);
        let generation = {
            let mut links = lock(&self.0.links);
            links.generation += 1;
            links.generation
        };
        let lost = Arc::new(AtomicBool::new(false));
        self.0.replaceables.send_if_modified(|all| {
            let before = all.len();
            all.retain(|replaceable| replaceable.name != name);
            all.len() != before
        });
        self.0.clients.send_modify(|clients| {
            clients.retain(|client| client.name != name);
            let at = clients.partition_point(|client| rank(client.name) < rank(name));
            clients.insert(
                at,
                Registered {
                    name,
                    generation,
                    relays: Vec::new(),
                    subscriptions: Subscriptions::new(),
                    round: 0,
                    admit,
                    sender,
                    lost: Arc::clone(&lost),
                },
            );
        });
        self.0.sync_links();
        Client {
            name,
            generation,
            shared: Arc::clone(&self.0),
            received,
            lost,
        }
    }

    /// The key the rabbit proves to a relay that asks it (NIP-42): without
    /// it, such a relay is not answered.
    pub fn set_keys(&self, keys: &Keys) {
        self.0.keys.send_replace(Some(keys.clone()));
    }

    /// The key of the rabbit given by [`Hub::set_keys`] (by `main.rs`, at the
    /// start of nabz; None: its file could not be read), for the services
    /// that sign or are addressed with it.
    pub fn keys(&self) -> Option<Keys> {
        self.0.keys.borrow().clone()
    }

    /// Sends `event` to `url` on a connection of its own, opened and closed
    /// for it: never the links of the clients, never an answer to a relay
    /// that asks the rabbit to prove its key, never a TLS session resumed
    /// (which would tie it to another connection of the rabbit). Ok: the relay took it; an
    /// error says why not (the connection, a refusal, no answer in time).
    pub async fn publish_once(&self, url: &RelayUrl, event: &Event) -> Result<()> {
        relay::publish_once(url, &self.0.once_tls, event).await
    }

    /// The budget of costly checks, shared by the gates of every service.
    pub fn budget(&self) -> Budget {
        self.0.budget.clone()
    }

    /// How many relays are connected now (of every service).
    #[cfg(test)]
    pub fn connected(&self) -> usize {
        self.0.connected(|_| true)
    }

    /// How many of `relays` are connected now (those of one service: a
    /// relay of another one says nothing of it).
    pub fn connected_to(&self, relays: &[RelayUrl]) -> usize {
        self.0.connected(|url| relays.contains(url))
    }
}

impl Shared {
    /// How many relays connected now are `counted`.
    fn connected(&self, counted: impl Fn(&RelayUrl) -> bool) -> usize {
        lock(&self.links)
            .running
            .iter()
            .filter(|link| link.connected.load(Ordering::Relaxed) && counted(&link.url))
            .count()
    }

    /// Runs a link for each relay asked, and only for them: at most
    /// [`MAX_RELAYS`], the clients taken in the order of their [`rank`]
    /// (the same relays whatever the order they started in).
    fn sync_links(&self) {
        let mut wanted: Vec<RelayUrl> = Vec::new();
        let mut dropped = 0;
        for url in self
            .clients
            .borrow()
            .iter()
            .flat_map(|client| &client.relays)
        {
            if wanted.contains(url) {
                continue;
            }
            if wanted.len() < MAX_RELAYS {
                wanted.push(url.clone());
            } else {
                dropped += 1;
            }
        }
        if dropped > 0 {
            tracing::warn!(dropped, "nostr hub: relays beyond the {MAX_RELAYS} kept");
        }
        let mut links = lock(&self.links);
        links.running.retain(|link| wanted.contains(&link.url));
        for url in wanted {
            if links.running.iter().any(|link| link.url == url) {
                continue;
            }
            links.number += 1;
            let connected = Arc::new(AtomicBool::new(false));
            let link = relay::Link {
                number: links.number,
                url: url.clone(),
                tls: Arc::clone(&self.tls),
                publications: self.publications.subscribe(),
                clients: self.clients.subscribe(),
                replaceables: self.replaceables.subscribe(),
                connected: Arc::clone(&connected),
                keys: self.keys.subscribe(),
            };
            links.running.push(Running {
                url,
                connected,
                _task: Aborting(tokio::spawn(link.run())),
            });
        }
    }
}

/// A service on Nostr.
pub struct Client {
    name: &'static str,
    generation: u64,
    shared: Arc<Shared>,
    received: mpsc::Receiver<Incoming>,
    lost: Arc<AtomicBool>,
}

impl Client {
    /// Changes the hub's entry of this client with `change` (true: it
    /// changed), unless the client was replaced; returns whether it did.
    fn change(&self, change: impl FnOnce(&mut Registered) -> bool) -> bool {
        let (name, generation) = (self.name, self.generation);
        self.shared.clients.send_if_modified(|clients| {
            clients
                .iter_mut()
                .find(|client| (client.name, client.generation) == (name, generation))
                .is_some_and(change)
        })
    }

    /// Is this client the current one of its name?
    fn current(&self) -> bool {
        self.shared
            .clients
            .borrow()
            .iter()
            .any(|client| (client.name, client.generation) == (self.name, self.generation))
    }

    /// The relays of this service from now on (the hub connects to those
    /// of every service).
    pub fn set_relays(&self, urls: Vec<RelayUrl>) {
        if self.change(|mine| {
            let changed = mine.relays != urls;
            mine.relays = urls;
            changed
        }) {
            self.shared.sync_links();
        }
    }

    /// The subscriptions of this service from now on, on each of its
    /// relays (a relay is not asked again for those that did not change).
    pub fn subscribe(&self, subscriptions: Subscriptions) {
        self.change(|mine| {
            let changed = mine.subscriptions != subscriptions;
            mine.subscriptions = subscriptions;
            changed
        });
    }

    /// Asks each relay again for every subscription of this service (a
    /// stored event refused for want of budget, or lost, comes back).
    pub fn ask_again(&self) {
        self.change(|mine| {
            mine.round = mine.round.wrapping_add(1);
            true
        });
    }

    /// Sends `event` to the relays of this service connected now (an
    /// ephemeral one is lost for a relay away).
    pub fn publish(&self, event: &Event) {
        self.send(event, None);
    }

    /// Sends `event` to those of `relays` that this service asked and that
    /// are connected now: the others never see it (an answer to a person
    /// goes to her relays only).
    pub fn publish_on(&self, event: &Event, relays: &[RelayUrl]) {
        self.send(event, Some(relays.into()));
    }

    fn send(&self, event: &Event, only: Option<Arc<[RelayUrl]>>) {
        if !self.current() {
            return;
        }
        let message = Arc::new(ClientMessage::event(event.clone()).as_json());
        // No relay connected: nobody to send it to.
        let _ = self.shared.publications.send(Publication {
            name: self.name,
            message,
            only,
        });
    }

    /// Publishes the replaceable `event` now, and again at each connection
    /// (the last one of its kind for this service).
    pub fn publish_replaceable(&self, event: &Event) {
        if !self.current() {
            return;
        }
        let (name, kind) = (self.name, event.kind.as_u16());
        let message = Arc::new(ClientMessage::event(event.clone()).as_json());
        self.shared.replaceables.send_modify(|all| {
            match all
                .iter_mut()
                .find(|replaceable| (replaceable.name, replaceable.kind) == (name, kind))
            {
                Some(last) => last.message = message,
                None => all.push(Replaceable {
                    name,
                    kind,
                    message,
                }),
            }
        });
    }

    /// The next event of a subscription of this service (None: replaced
    /// by a client of the same name).
    pub async fn recv(&mut self) -> Option<Incoming> {
        self.received.recv().await
    }

    #[cfg(test)]
    pub fn try_recv(&mut self) -> Option<Incoming> {
        self.received.try_recv().ok()
    }

    /// Were events lost since the last call (this service too slow for its
    /// relays)? Then [`Client::ask_again`] brings the stored ones back.
    pub fn take_lost(&self) -> bool {
        self.lost.swap(false, Ordering::Relaxed)
    }

    /// How many relays the hub has connected now (of every service).
    pub fn connected(&self) -> usize {
        self.shared.connected(|_| true)
    }
}

impl Drop for Client {
    /// Takes away the subscriptions, replaceables and relays of this
    /// client, unless it was replaced.
    fn drop(&mut self) {
        let (name, generation) = (self.name, self.generation);
        let mine = self.shared.clients.send_if_modified(|clients| {
            let before = clients.len();
            clients.retain(|client| (client.name, client.generation) != (name, generation));
            clients.len() != before
        });
        if mine {
            self.shared.replaceables.send_if_modified(|all| {
                let before = all.len();
                all.retain(|replaceable| replaceable.name != name);
                all.len() != before
            });
            self.shared.sync_links();
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
