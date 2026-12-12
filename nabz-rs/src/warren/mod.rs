//! Warren (« Garenne », new in nabz): rabbits married into families move
//! their ears together, through the Nostr protocol, without any account
//! (`docs/garenne.md`, `docs/protocole-garenne.md`). The Mastodon
//! marriage of pynab stays as it is, beside it.
//!
//! - [`protocol`]: the messages and their envelope;
//! - [`pairing`]: the code of four words that exchanges the keys once;
//! - [`family`]: the core of the service: what the rabbit does with each
//!   event and gesture (pure);
//! - [`humans`]: what the people allowed in the row ask in their messages;
//! - [`rabbit`]: the packets sent to nabd.
//!
//! The relays, the gate of the events, the messages of the people and the
//! key of the rabbit are the Nostr hub's (`crate::nostr_hub`, shared with
//! the other services). This module runs the warren: the settings of the
//! row (tables nabwarrend_*, migration 0006_warren of nabweb-rs), its
//! client of the hub, and the gestures of the rabbit (ears moved by hand,
//! head pressed) from the main connection to nabd. Privacy: no content of
//! the messages in the logs, nor in the database beyond the members and
//! the last ears.

pub mod family;
pub mod humans;
#[cfg(test)]
mod integration;
pub mod pairing;
pub mod protocol;
pub mod rabbit;
#[cfg(test)]
mod vectors;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use jiff::Timestamp as Moment;
use nostr::prelude::*;
use tokio::sync::{broadcast, mpsc, watch};
use tokio_postgres::Client;
use zeroize::Zeroizing;

use crate::nabd::{Event as NabdEvent, Nabd};
use crate::nostr_hub::letters::{KIND_ENCRYPTED_DM, People};
use crate::nostr_hub::{self, Admit, Hub, Incoming, RelayUrl, identity};
use crate::services::{clock, data_path, wait_or_reload};
use family::{Effect, Family, Output, PairingEnd, Role};
use protocol::{Entry, Members};

/// The clock of the pairing and of the count of relays.
const TICK: Duration = Duration::from_secs(5);
/// A text said aloud waits this long for the voice of the server.
const SAY_WAIT: Duration = Duration::from_secs(60);
/// The clock jumped (moved this much more or less than the time spent):
/// the state is signed and published again with the right date.
const CLOCK_JUMP: Duration = Duration::from_secs(60);
/// A stored event refused for want of budget, or lost: the relays are
/// asked again for them after this long.
const ASK_AGAIN: Duration = Duration::from_secs(30);

/// What the warren takes from the relays, checked as it arrives: its kinds
/// within their sizes, and a NIP-04 message from a person allowed only (a
/// stranger's never waits in the queue).
fn admit(people: People) -> Admit {
    Arc::new(move |event| {
        protocol::worth_reading(event)
            && (event.kind != Kind::from(KIND_ENCRYPTED_DM) || people.contains(&event.pubkey))
    })
}

/// Seconds since 1970.
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

/// The settings of the row (Debug without the code of a pairing).
#[derive(Clone, PartialEq, Eq)]
struct Settings {
    enabled: bool,
    name: String,
    speak_messages: bool,
    /// The pairing asked by the row: role and code (until its end).
    pairing: Option<(Role, String, u64)>,
    leave_requested: bool,
    relays: Vec<RelayUrl>,
    humans: BTreeSet<PublicKey>,
}

impl std::fmt::Debug for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Settings")
            .field("enabled", &self.enabled)
            .field("name", &self.name)
            .field("speak_messages", &self.speak_messages)
            .field(
                "pairing",
                &self
                    .pairing
                    .as_ref()
                    .map(|(role, _, expires)| (role, "…", expires)),
            )
            .field("leave_requested", &self.leave_requested)
            .field("relays", &self.relays.len())
            .field("humans", &self.humans.len())
            .finish()
    }
}

async fn settings(db: &Client) -> Result<Settings> {
    let row = db
        .query_one(
            "SELECT enabled, name, speak_messages, pairing_role, pairing_code, \
             pairing_expires, leave_requested FROM nabwarrend_config WHERE id = 1",
            &[],
        )
        .await
        .context("reading nabwarrend_config")?;
    let role: String = row.try_get(3)?;
    let code: String = row.try_get(4)?;
    let expires: Option<Moment> = row.try_get(5)?;
    let pairing = match (role.as_str(), expires) {
        ("propose" | "accept", Some(expires)) if pairing::well_formed(&code) => {
            let role = if role == "propose" {
                Role::Propose
            } else {
                Role::Accept
            };
            Some((role, code, u64::try_from(expires.as_second()).unwrap_or(0)))
        }
        _ => None,
    };
    let mut relays: Vec<RelayUrl> = db
        .query("SELECT url FROM nabwarrend_relay ORDER BY id", &[])
        .await?
        .iter()
        .filter_map(|row| row.try_get::<_, String>(0).ok())
        .filter_map(|url| RelayUrl::parse(&url))
        .collect();
    if relays.len() > nostr_hub::MAX_RELAYS {
        // The row keeps at most this many: never seen but by hand.
        tracing::warn!(
            dropped = relays.len() - nostr_hub::MAX_RELAYS,
            "warren: relays beyond the {} first not used",
            nostr_hub::MAX_RELAYS
        );
        relays.truncate(nostr_hub::MAX_RELAYS);
    }
    let humans = db
        .query("SELECT public_key FROM nabwarrend_human", &[])
        .await?
        .iter()
        .filter_map(|row| row.try_get::<_, String>(0).ok())
        .filter_map(|key| PublicKey::from_hex(&key).ok())
        .collect();
    Ok(Settings {
        enabled: row.try_get(0)?,
        name: row.try_get(1)?,
        speak_messages: row.try_get(2)?,
        pairing,
        leave_requested: row.try_get(6)?,
        relays,
        humans,
    })
}

async fn load_members(db: &Client) -> Result<Members> {
    let mut members = Members::new();
    for row in db
        .query(
            "SELECT public_key, name, present, changed_at FROM nabwarrend_member",
            &[],
        )
        .await?
    {
        let Ok(key) = PublicKey::from_hex(&row.try_get::<_, String>(0)?) else {
            continue;
        };
        let at: i64 = row.try_get(3)?;
        members.set(
            key,
            Entry {
                name: row.try_get(1)?,
                present: row.try_get(2)?,
                at: u64::try_from(at).unwrap_or(0),
            },
        );
    }
    Ok(members)
}

async fn save_members(db: &Client, members: &Members) -> Result<()> {
    let (mut keys, mut names, mut present, mut at) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (key, entry) in members.entries() {
        keys.push(key.to_hex());
        names.push(entry.name.clone());
        present.push(entry.present);
        at.push(i64::try_from(entry.at).unwrap_or(i64::MAX));
    }
    db.execute(
        "INSERT INTO nabwarrend_member (public_key, name, present, changed_at) \
         SELECT * FROM unnest($1::text[], $2::text[], $3::boolean[], $4::bigint[]) \
         ON CONFLICT (public_key) DO UPDATE SET name = EXCLUDED.name, \
         present = EXCLUDED.present, changed_at = EXCLUDED.changed_at",
        &[&keys, &names, &present, &at],
    )
    .await?;
    db.execute(
        "DELETE FROM nabwarrend_member WHERE public_key <> ALL($1::text[])",
        &[&keys],
    )
    .await?;
    Ok(())
}

/// The last ears (and when they moved, ms), and when the last state was
/// signed (s).
async fn load_ears(db: &Client) -> Result<((Option<(u8, u8)>, u64), u64)> {
    let row = db
        .query_one(
            "SELECT ears_left, ears_right, ears_at, state_at FROM nabwarrend_config WHERE id = 1",
            &[],
        )
        .await?;
    let ear = |value: Option<i16>| value.and_then(|v| u8::try_from(v).ok());
    let ears = ear(row.try_get(0)?).zip(ear(row.try_get(1)?));
    let number = |index| {
        row.try_get::<_, i64>(index)
            .map(|n| u64::try_from(n).unwrap_or(0))
    };
    Ok(((ears, number(2)?), number(3)?))
}

async fn set_waiting_clock(db: &Client, waiting: bool) -> Result<()> {
    db.execute(
        "UPDATE nabwarrend_config SET waiting_clock = $1 WHERE id = 1 AND waiting_clock <> $1",
        &[&waiting],
    )
    .await?;
    Ok(())
}

/// The end of a pairing, for the row; the code is erased.
async fn end_pairing(db: &Client, end: Option<PairingEnd>) -> Result<()> {
    let state = match end {
        Some(PairingEnd::Done) => "done",
        Some(PairingEnd::Expired) => "expired",
        Some(PairingEnd::Full) => "full",
        Some(PairingEnd::Busy) => "busy",
        Some(PairingEnd::Failed) => "failed",
        None => "none",
    };
    db.execute(
        "UPDATE nabwarrend_config SET pairing_role = 'none', pairing_code = '', \
         pairing_expires = NULL, pairing_state = $1 WHERE id = 1",
        &[&state],
    )
    .await?;
    Ok(())
}

/// The warren while the row enables it.
struct Session {
    db: Arc<Client>,
    nabd: Arc<Nabd>,
    family: Family,
    /// The warren on Nostr: its relays, subscriptions, publications.
    nostr: nostr_hub::Client,
    settings: Settings,
    /// The pairing asked by the row (started, or its key being derived):
    /// role, code, end (s).
    pairing: Option<(Role, String, u64)>,
    /// The keys of the codes, derived away from the loop, one at a time
    /// (Argon2id: seconds and 8 MiB each): a result for a code no longer
    /// asked is dropped, and the code asked meanwhile derived then.
    derived_sender: mpsc::Sender<Derived>,
    derived: mpsc::Receiver<Derived>,
    deriving: bool,
    /// The texts to say aloud, one after the other (a few at most).
    speaker: mpsc::Sender<String>,
    _speaking: Aborting,
    connected: Option<usize>,
    /// The last tick: monotonic and wall clock (ms), to see the clock jump.
    last_tick: (Instant, u64),
    /// The relays are asked again for the stored events at this time (some
    /// refused for want of budget, or lost).
    ask_again_at: Option<Instant>,
    profile: Profile,
}

/// What the rabbit says of itself (`nostr_hub::profile`), for the
/// applications of the people allowed (Damus…): never while nobody is
/// allowed; taken back (empty) when nobody is any more; its date only
/// grows (relays keep the latest of a replaceable kind).
#[derive(Debug, Default)]
struct Profile {
    /// Published (or taken back) during this session, last signed at
    /// this date (s).
    at: Option<u64>,
}

impl Profile {
    /// The events to publish for `settings` at `now` (none: nothing to say).
    fn events(&mut self, keys: &Keys, settings: &Settings, now: u64) -> Vec<Event> {
        let people = !settings.humans.is_empty();
        if !people && self.at.is_none() {
            return Vec::new();
        }
        let at = self.at.map_or(now, |last| now.max(last.saturating_add(1)));
        self.at = Some(at);
        if people {
            nostr_hub::profile::events(keys, &settings.name, &settings.relays, at)
        } else {
            nostr_hub::profile::withdrawn(keys, at)
        }
    }

    fn published(&self) -> bool {
        self.at.is_some()
    }
}

/// The key of a code: role, code, key (or why not).
type Derived = (Role, String, Result<Keys>);

/// A task stopped with the session.
struct Aborting(tokio::task::JoinHandle<()>);

impl Drop for Aborting {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// The texts waiting to be said: beyond, a text is not said.
const SAY_QUEUE: usize = 4;

/// Says the texts of `texts` with the voice of the messages, one after the
/// other; nothing of them in the logs.
async fn speak(
    db: Arc<Client>,
    nabd: Arc<Nabd>,
    http: reqwest::Client,
    mut texts: mpsc::Receiver<String>,
) {
    while let Some(text) = texts.recv().await {
        let text = Zeroizing::new(text);
        if let Err(error) = crate::messages::say_text(&db, &nabd, &http, &text, SAY_WAIT).await {
            tracing::info!("warren: a message was not said ({})", error.root_cause());
        }
    }
}

impl Session {
    /// The session of the warren of `keys`, for the row `current` (applied
    /// by the first [`Session::update`]).
    async fn open(
        db: &Arc<Client>,
        nabd: &Arc<Nabd>,
        hub: &Hub,
        keys: Keys,
        current: &Settings,
    ) -> Result<Session> {
        db.execute(
            "UPDATE nabwarrend_config SET public_key = $1 WHERE id = 1 AND public_key <> $1",
            &[&keys.public_key().to_hex()],
        )
        .await?;
        let (ears, last_state) = load_ears(db).await?;
        let family = Family::new(
            keys,
            current.name.clone(),
            load_members(db).await?,
            ears,
            last_state,
            now(),
            hub.budget(),
        );
        hub.set_keys(family.keys());
        let nostr = hub.client("warren", admit(family.people()));
        let (derived_sender, derived) = mpsc::channel(4);
        let http = crate::voice::http_client()?;
        let (speaker, texts) = mpsc::channel(SAY_QUEUE);
        let speaking = Aborting(tokio::spawn(speak(
            Arc::clone(db),
            Arc::clone(nabd),
            http,
            texts,
        )));
        let session = Session {
            db: Arc::clone(db),
            nabd: Arc::clone(nabd),
            family,
            nostr,
            // Empty: everything of the row is applied by the first update.
            settings: Settings {
                enabled: true,
                name: current.name.clone(),
                speak_messages: current.speak_messages,
                pairing: None,
                leave_requested: false,
                relays: Vec::new(),
                humans: BTreeSet::new(),
            },
            pairing: None,
            derived_sender,
            derived,
            deriving: false,
            speaker,
            _speaking: speaking,
            connected: None,
            last_tick: (Instant::now(), now_ms()),
            ask_again_at: None,
            profile: Profile::default(),
        };
        save_members(db, session.family.members()).await?;
        Ok(session)
    }

    async fn apply(&mut self, output: Output) -> Result<()> {
        for event in &output.publish {
            self.nostr.publish(event);
        }
        if let Some(state) = &output.state {
            self.nostr.publish_replaceable(state);
            let made = i64::try_from(state.created_at.as_secs()).unwrap_or(i64::MAX);
            self.db
                .execute(
                    "UPDATE nabwarrend_config SET state_at = $1 WHERE id = 1",
                    &[&made],
                )
                .await?;
        }
        for refusal in &output.refused {
            tracing::debug!(?refusal, "warren: event refused");
        }
        if output.ask_again {
            self.ask_again_later();
        }
        for effect in output.effects {
            if let Effect::Say(text) = &effect {
                self.say(text.clone());
                continue;
            }
            for packet in rabbit::packets(&effect)? {
                self.nabd.send(&packet).await?;
            }
        }
        if output.members_changed {
            save_members(&self.db, self.family.members()).await?;
            self.resubscribe();
        }
        if output.ears_changed {
            let (ears, at) = self.family.ears();
            let (left, right) = ears.map_or((None, None), |(l, r)| {
                (Some(i16::from(l)), Some(i16::from(r)))
            });
            self.db
                .execute(
                    "UPDATE nabwarrend_config SET ears_left = $1, ears_right = $2, ears_at = $3 WHERE id = 1",
                    &[&left, &right, &i64::try_from(at).unwrap_or(i64::MAX)],
                )
                .await?;
        }
        if let Some(end) = output.pairing_end {
            end_pairing(&self.db, Some(end)).await?;
            self.pairing = None;
            self.resubscribe();
        }
        Ok(())
    }

    /// Asks the relays again for the stored events a little later (not at
    /// once: the budget refills meanwhile).
    fn ask_again_later(&mut self) {
        self.ask_again_at
            .get_or_insert_with(|| Instant::now() + ASK_AGAIN);
    }

    /// The profile of the rabbit and its relays (see [`Profile`]),
    /// published again at each connection.
    fn publish_profile(&mut self) {
        for event in self
            .profile
            .events(self.family.keys(), &self.settings, now())
        {
            self.nostr.publish_replaceable(&event);
        }
    }

    fn resubscribe(&self) {
        self.nostr.subscribe(self.family.subscriptions());
    }

    /// Says a person's text with the voice of the messages, if the row
    /// allows it, after the texts waiting; nothing of it in the logs.
    fn say(&self, text: String) {
        if self.settings.speak_messages && self.speaker.try_send(text).is_err() {
            tracing::info!("warren: a message was not said (too many at once)");
        }
    }

    /// Derives the key of the code asked, away from the loop.
    fn derive(&mut self) {
        let Some((role, code, _)) = self.pairing.clone() else {
            return;
        };
        self.deriving = true;
        let sender = self.derived_sender.clone();
        tokio::task::spawn_blocking(move || {
            let keys = pairing::rendezvous(&code);
            let _ = sender.blocking_send((role, code, keys));
        });
    }

    /// The settings changed (or at start): applied without dropping what
    /// lives (relays, pairing) unless it changed.
    async fn update(&mut self, settings: Settings) -> Result<()> {
        let profile_changed = settings.relays != self.settings.relays
            || settings.name != self.settings.name
            || settings.humans.is_empty() != self.settings.humans.is_empty();
        if settings.relays != self.settings.relays {
            self.nostr.set_relays(settings.relays.clone());
            self.resubscribe();
            let state = self.family.start(now());
            self.apply(state).await?;
        }
        if settings.humans != self.settings.humans {
            self.family.set_humans(settings.humans.clone());
            self.resubscribe();
        }
        let rename = self.family.rename(settings.name.clone(), now());
        self.apply(rename).await?;
        if settings.leave_requested {
            let left = self.family.leave(now());
            self.apply(left).await?;
            self.db
                .execute(
                    "UPDATE nabwarrend_config SET leave_requested = false WHERE id = 1",
                    &[],
                )
                .await?;
            self.resubscribe();
        }
        let same = |a: &Option<(Role, String, u64)>, b: &Option<(Role, String, u64)>| {
            a.as_ref().map(|(role, code, _)| (role, code)) == b.as_ref().map(|(r, c, _)| (r, c))
        };
        if !same(&settings.pairing, &self.pairing) {
            self.family.cancel_pairing();
            self.pairing.clone_from(&settings.pairing);
            if !self.deriving {
                self.derive();
            }
            self.resubscribe();
        }
        self.settings = settings;
        if profile_changed {
            self.publish_profile();
        }
        Ok(())
    }

    /// The key of a code is ready.
    async fn derived(&mut self, (role, code, keys): Derived) -> Result<()> {
        self.deriving = false;
        let Some((_, _, expires)) = self
            .pairing
            .clone()
            .filter(|(wanted, asked, _)| (*wanted, asked.as_str()) == (role, code.as_str()))
        else {
            // Another code asked meanwhile: its turn.
            self.derive();
            return Ok(());
        };
        match keys {
            Ok(keys) => {
                let output = self.family.start_pairing(role, keys, expires, now());
                self.resubscribe();
                self.apply(output).await
            }
            Err(error) => {
                tracing::warn!("warren: pairing code not usable ({error})");
                self.pairing = None;
                end_pairing(&self.db, Some(PairingEnd::Failed)).await
            }
        }
    }

    async fn tick(&mut self) -> Result<()> {
        let output = self.family.tick(now());
        self.apply(output).await?;
        // The clock jumped (a correction of the network time): the state
        // again, dated right.
        let (instant, wall) = self.last_tick;
        let (spent, moved) = (instant.elapsed(), now_ms().abs_diff(wall));
        self.last_tick = (Instant::now(), now_ms());
        if u128::from(moved).abs_diff(spent.as_millis()) > CLOCK_JUMP.as_millis() {
            tracing::info!("warren: the clock jumped, state published again");
            let output = self.family.start(now());
            self.apply(output).await?;
            // Back before the start: the subscriptions move back with it.
            self.resubscribe();
            if self.profile.published() {
                self.publish_profile();
            }
        }
        if self.nostr.take_lost() {
            tracing::debug!("warren: events lost, relays to ask again");
            self.ask_again_later();
        }
        if self.ask_again_at.is_some_and(|at| Instant::now() >= at) {
            self.ask_again_at = None;
            self.nostr.ask_again();
        }
        let connected = self.nostr.connected();
        if self.connected != Some(connected) {
            self.connected = Some(connected);
            self.db
                .execute(
                    "UPDATE nabwarrend_config SET relays_connected = $1 WHERE id = 1",
                    &[&i32::try_from(connected).unwrap_or(0)],
                )
                .await?;
        }
        Ok(())
    }

    async fn gesture(&mut self, event: NabdEvent) -> Result<()> {
        let output = match event {
            NabdEvent::Ears { left, right } => {
                let (Ok(left), Ok(right)) = (u8::try_from(left), u8::try_from(right)) else {
                    return Ok(());
                };
                if left > protocol::MAX_EAR || right > protocol::MAX_EAR {
                    return Ok(());
                }
                self.family.ears_moved(left, right, now_ms())
            }
            NabdEvent::Button(button) if button == "click" => self.family.pressed(now_ms()),
            _ => return Ok(()),
        };
        self.apply(output).await
    }

    /// Runs until the row disables the warren (Ok) or nabd goes away.
    async fn run(
        &mut self,
        events: &mut broadcast::Receiver<NabdEvent>,
        reload: &mut watch::Receiver<()>,
    ) -> Result<()> {
        let mut tick = tokio::time::interval(TICK);
        loop {
            tokio::select! {
                received = self.nostr.recv() => {
                    let output = match received {
                        Some(Incoming::Event(event)) => self.family.received(&event, now()),
                        Some(Incoming::Ready(id)) if id == family::PAIRING => {
                            self.family.pairing_ready(now())
                        }
                        Some(Incoming::Ready(_)) => continue,
                        None => bail!("relays stopped"),
                    };
                    self.apply(output).await?;
                }
                event = crate::nabd::next_event(events) => {
                    let Some(event) = event else { bail!("nabd stopped") };
                    self.gesture(event).await?;
                }
                derived = self.derived.recv() => {
                    // The sender lives in the session: never None.
                    if let Some(derived) = derived {
                        self.derived(derived).await?;
                    }
                }
                _ = tick.tick() => self.tick().await?,
                changed = reload.changed() => {
                    changed?;
                    let settings = settings(&self.db).await?;
                    if !settings.enabled {
                        return Ok(());
                    }
                    self.update(settings).await?;
                }
            }
        }
    }
}

/// The service: idle while the row disables it; else connected to the
/// relays of the row with the key of the rabbit.
pub async fn run(
    db: Arc<Client>,
    nabd: Arc<Nabd>,
    hub: Hub,
    mut reload: watch::Receiver<()>,
) -> Result<()> {
    loop {
        let current = settings(&db).await?;
        if !current.enabled {
            wait_or_reload(&mut reload, None).await?;
            continue;
        }
        if !clock::synchronized_since_boot() {
            set_waiting_clock(&db, true).await?;
            if !clock::wait_synchronized(&mut reload, clock::synchronized_since_boot).await? {
                continue;
            }
        }
        set_waiting_clock(&db, false).await?;
        // A file on the SD card (fsync): away from the loop.
        let key =
            tokio::task::spawn_blocking(|| identity::load_or_create(&data_path(identity::KEY_DIR)))
                .await?;
        let keys = match key {
            Ok(keys) => keys,
            Err(error) => {
                tracing::warn!("warren: no key ({error:#})");
                wait_or_reload(&mut reload, None).await?;
                continue;
            }
        };
        let mut session = Session::open(&db, &nabd, &hub, keys, &current).await?;
        session.update(current).await?;
        tracing::info!(
            relays = session.settings.relays.len(),
            members = session.family.members().present_count(),
            "warren started"
        );
        // The gestures from now on (none made while the warren was off).
        let mut events = nabd.events();
        session.run(&mut events, &mut reload).await?;
        db.execute(
            "UPDATE nabwarrend_config SET relays_connected = 0 WHERE id = 1",
            &[],
        )
        .await?;
        tracing::info!("warren stopped");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The settings of a row: `name`, `humans` people allowed.
    fn sample(name: &str, humans: usize) -> Settings {
        Settings {
            enabled: true,
            name: name.to_owned(),
            speak_messages: false,
            pairing: None,
            leave_requested: false,
            relays: vec![RelayUrl::parse("wss://nos.lol").unwrap_or_else(|| unreachable!())],
            humans: (0..humans).map(|_| Keys::generate().public_key()).collect(),
        }
    }

    /// Nobody allowed: no profile at all.
    #[test]
    fn profile_without_people_not_published() {
        let mut profile = Profile::default();
        assert!(
            profile
                .events(&Keys::generate(), &sample("Anis", 0), 1_800_000_000)
                .is_empty()
        );
        assert!(!profile.published());
    }

    /// Two renames in the same second, then the clock two minutes back,
    /// then nobody allowed any more (the profile taken back): the date of
    /// the profile only grows.
    #[test]
    fn profile_dates_only_grow() {
        let keys = Keys::generate();
        let mut profile = Profile::default();
        let now = 1_800_000_000;
        let mut last = 0;
        for (name, humans, at) in [
            ("Anis", 1, now),
            ("Bao", 1, now),
            ("Carol", 1, now - 120),
            ("Carol", 0, now - 119),
        ] {
            let events = profile.events(&keys, &sample(name, humans), at);
            assert_eq!(events.len(), 3);
            let date = events[0].created_at.as_secs();
            assert!(date > last, "{date} after {last}");
            last = date;
        }
        // Taken back: an empty profile.
        let events = profile.events(&keys, &sample("Carol", 0), now);
        assert_eq!(events[0].content, "{}");
    }

    /// The next event of `kind` a fake relay heard (10 s at most).
    async fn heard_kind(heard: &mut mpsc::UnboundedReceiver<String>, kind: u16) -> Result<Event> {
        loop {
            let text = tokio::time::timeout(Duration::from_secs(10), heard.recv())
                .await?
                .context("relay stopped")?;
            let message: serde_json::Value = serde_json::from_str(&text)?;
            if message[0] == "EVENT" && message[1]["kind"] == kind {
                return Ok(Event::from_json(message[1].to_string())?);
            }
        }
    }

    /// A session of the warren on its row and a fake relay of the house:
    /// the profile is published once a person is allowed, again with the
    /// new name, never naming a relay of the house, then taken back when
    /// nobody is allowed; its date only grows.
    #[tokio::test]
    #[ignore = "PostgreSQL: nabweb-rs/test-web.sh"]
    async fn warren_session_postgres() -> Result<()> {
        use futures_util::StreamExt;
        let db = Arc::new(crate::testdb::scratch_database("nabz_warren_session").await?);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let (told, mut heard) = mpsc::unbounded_channel::<String>();
        let _relay = Aborting(tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let Ok(mut socket) = tokio_tungstenite::accept_async(tcp).await else {
                    continue;
                };
                while let Some(Ok(message)) = socket.next().await {
                    if let Ok(text) = message.into_text() {
                        let _ = told.send(text.to_string());
                    }
                }
            }
        }));
        db.batch_execute(&format!(
            "DELETE FROM nabwarrend_relay; \
             INSERT INTO nabwarrend_relay (url) VALUES ('ws://127.0.0.1:{port}'); \
             UPDATE nabwarrend_config SET enabled = true, name = 'Anis'"
        ))
        .await?;
        db.execute(
            "INSERT INTO nabwarrend_human (name, public_key) VALUES ('Léa', $1)",
            &[&Keys::generate().public_key().to_hex()],
        )
        .await?;
        // A fake nabd: connected, never read.
        let nabd_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = nabd_listener.local_addr()?.to_string();
        let (connected, accepted) =
            tokio::join!(Nabd::connect(&address, &[]), nabd_listener.accept());
        let (nabd, _state, _reader) = connected?;
        let _fake = accepted?;
        let hub = Hub::new()?;
        let current = settings(&db).await?;
        let mut session =
            Session::open(&db, &Arc::new(nabd), &hub, Keys::generate(), &current).await?;
        session.update(current).await?;
        let profile = heard_kind(&mut heard, 0).await?;
        let content: serde_json::Value = serde_json::from_str(&profile.content)?;
        assert_eq!(content["name"], "Anis");
        let relays = heard_kind(&mut heard, 10002).await?;
        assert!(relays.tags.is_empty(), "a relay of the house named");
        assert!(heard_kind(&mut heard, 10050).await?.tags.is_empty());
        db.execute("UPDATE nabwarrend_config SET name = 'Bao'", &[])
            .await?;
        session.update(settings(&db).await?).await?;
        let renamed = heard_kind(&mut heard, 0).await?;
        let content: serde_json::Value = serde_json::from_str(&renamed.content)?;
        assert_eq!(content["name"], "Bao");
        assert!(renamed.created_at > profile.created_at);
        db.execute("DELETE FROM nabwarrend_human", &[]).await?;
        session.update(settings(&db).await?).await?;
        let withdrawn = heard_kind(&mut heard, 0).await?;
        assert_eq!(withdrawn.content, "{}");
        assert!(withdrawn.created_at > renamed.created_at);
        Ok(())
    }

    /// The tables of the row, read and written (PostgreSQL: test-web.sh).
    #[tokio::test]
    #[ignore = "PostgreSQL: nabweb-rs/test-web.sh"]
    async fn warren_tables_postgres() -> Result<()> {
        let db = crate::testdb::scratch_database("nabz_warren").await?;
        let current = settings(&db).await?;
        assert!(!current.enabled);
        assert_eq!(current.relays.len(), 3);
        assert!(current.pairing.is_none());
        let keys = Keys::generate();
        let other = Keys::generate().public_key();
        let mut members = Members::new();
        members.set(
            keys.public_key(),
            Entry {
                name: "Anis".to_owned(),
                present: true,
                at: 5,
            },
        );
        members.set(
            other,
            Entry {
                name: "Bao".to_owned(),
                present: false,
                at: 7,
            },
        );
        save_members(&db, &members).await?;
        assert_eq!(load_members(&db).await?, members);
        let mut fewer = Members::new();
        fewer.set(
            other,
            Entry {
                name: "Bao".to_owned(),
                present: true,
                at: 9,
            },
        );
        save_members(&db, &fewer).await?;
        assert_eq!(load_members(&db).await?, fewer);
        db.execute(
            "UPDATE nabwarrend_config SET pairing_role = 'accept', \
             pairing_code = 'carotte-lune-violon-tambour', pairing_expires = now() + interval '10 minutes' WHERE id = 1",
            &[],
        )
        .await?;
        let asked = settings(&db).await?;
        assert!(
            matches!(asked.pairing, Some((Role::Accept, ref code, _)) if code == "carotte-lune-violon-tambour")
        );
        end_pairing(&db, Some(PairingEnd::Done)).await?;
        let row = db
            .query_one(
                "SELECT pairing_role, pairing_code, pairing_state FROM nabwarrend_config",
                &[],
            )
            .await?;
        assert_eq!(
            (
                row.try_get::<_, String>(0)?,
                row.try_get::<_, String>(1)?,
                row.try_get::<_, String>(2)?
            ),
            ("none".to_owned(), String::new(), "done".to_owned())
        );
        assert_eq!(load_ears(&db).await?, ((None, 0), 0));
        set_waiting_clock(&db, true).await?;
        let waiting: bool = db
            .query_one("SELECT waiting_clock FROM nabwarrend_config", &[])
            .await?
            .try_get(0)?;
        assert!(waiting);
        Ok(())
    }
}
