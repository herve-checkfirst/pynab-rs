//! Warren (« Garenne », new in nabz): rabbits married into families move
//! their ears together, through the Nostr protocol, without any account
//! (`docs/garenne.md`, `docs/protocole-garenne.md`). The Mastodon
//! marriage of pynab stays as it is, beside it.
//!
//! - [`protocol`]: the messages and their envelope;
//! - [`pairing`]: the code of four words that exchanges the keys once;
//! - [`family`]: the core of the service: what the rabbit does with each
//!   event and gesture (pure);
//! - [`rabbit`]: the packets sent to nabd.
//!
//! The relays, the gate of the events and the key of the rabbit are the
//! Nostr hub's (`crate::nostr_hub`, shared with the other services). The
//! messages of the people allowed in the row are read by `crate::people`
//! (since 1.7), which sends here the ears they ask, and since 1.15 their
//! gifts to the family ([`Ask`]). This module runs the
//! warren: the settings of the row (tables nabwarrend_*, migration
//! 0006_warren of nabweb-rs), its client of the hub, the profile of the
//! rabbit while somebody is allowed, and the gestures of the rabbit (ears
//! moved by hand, head pressed) from the main connection to nabd; since
//! 1.16, what this rabbit shares with the family ([`share`]: a request of
//! the NFC tags page, `share_request`) and what the family offers it
//! (`nabwarrend_offer`, for a person there to put on a tag). Privacy: no
//! content of the messages in the logs, nor in the database beyond the
//! members, the last ears and the offers waiting.

pub mod family;
#[cfg(test)]
mod integration;
pub mod pairing;
pub mod protocol;
pub mod rabbit;
pub mod share;
#[cfg(test)]
mod vectors;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use jiff::Timestamp as Moment;
use nostr::prelude::*;
use tokio::sync::{broadcast, mpsc, watch};
use tokio_postgres::Client;

use crate::nabd::{Event as NabdEvent, Nabd};
use crate::nostr_hub::{self, Admit, Hub, Incoming, RelayUrl, identity, now};
use crate::services::{clock, data_path, wait_or_reload};
use family::{Effect, Family, Output, PairingEnd, Role};
use protocol::{Entry, Members, Offer, Signal};
use share::{NotShared, Shared};

/// The clock of the pairing and of the count of relays.
const TICK: Duration = Duration::from_secs(5);
/// The clock jumped (moved this much more or less than the time spent):
/// the state is signed and published again with the right date.
const CLOCK_JUMP: Duration = Duration::from_secs(60);
/// A stored event refused for want of budget, or lost: the relays are
/// asked again for them after this long.
const ASK_AGAIN: Duration = Duration::from_secs(30);

/// The asks not yet done by the warren: beyond, the oldest go.
const ASKS: usize = 4;
/// A gift (or an offer) to a member waits this long after the last one:
/// the rule of the rabbit that receives it (`protocol::GIFT_EVERY_SECS`),
/// with room for the time on the way. Sooner, it would be dropped there
/// without a word: the person is told to wait instead.
pub const GIFT_EVERY: Duration = Duration::from_secs(protocol::GIFT_EVERY_SECS + 5);
/// A request of the NFC tags page (share_request) older than this is not
/// sent any more (the warren was off, the page gave up waiting).
const SHARE_REQUEST_SECS: u64 = 60;

/// What a person allowed (`crate::people`) asks of the warren.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// The ears to these positions, as if moved by hand (the family
    /// follows).
    Ears(u8, u8),
    /// A gift to a member (None: to every other member).
    Gift(protocol::Signal, Option<PublicKey>),
}

/// The asks of the people allowed (`crate::people`), for the warren: done
/// while a session of the warren runs (its row on, the clock set). One for
/// nabz, made by `main.rs`; cheap to clone.
#[derive(Debug, Clone)]
pub struct Asks {
    asked: broadcast::Sender<Ask>,
    listened: Arc<AtomicBool>,
    /// When the last gift went to each member (the commands and the NFC
    /// tags page together).
    given: Arc<Mutex<HashMap<PublicKey, Instant>>>,
    /// The other members of the family, as the session of the warren knows
    /// them: the one source of the recipients of a gift ([`Asks::book`]).
    others: Arc<Mutex<Vec<PublicKey>>>,
}

/// Why a gift is not asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotGiven {
    /// No session of the warren hears it.
    NotReady,
    /// The member asked is not (or no longer) of the family, or the family
    /// has nobody else.
    Stranger,
    /// This member had a gift less than [`GIFT_EVERY`] ago.
    Waiting(PublicKey),
}

/// The asks are heard while this lives (a session of the warren).
struct Listening(Arc<AtomicBool>);

impl Drop for Listening {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

impl Asks {
    pub fn new() -> Asks {
        Asks {
            asked: broadcast::channel(ASKS).0,
            listened: Arc::new(AtomicBool::new(false)),
            given: Arc::default(),
            others: Arc::default(),
        }
    }

    /// The other members of the family, set by the session of the warren
    /// at each change.
    fn set_others(&self, others: Vec<PublicKey>) {
        *self.others.lock().unwrap_or_else(PoisonError::into_inner) = others;
    }

    /// Books a gift to `to` (None: every other member): the members it
    /// goes to, unless one of them had one less than [`GIFT_EVERY`] ago
    /// (the gift would be dropped there: nothing is booked).
    pub fn book(&self, to: Option<PublicKey>) -> Result<Vec<PublicKey>, NotGiven> {
        let others = self
            .others
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let recipients = match to {
            Some(key) if others.contains(&key) => vec![key],
            Some(_) => return Err(NotGiven::Stranger),
            None => others,
        };
        if recipients.is_empty() {
            return Err(NotGiven::Stranger);
        }
        self.book_at(&recipients, Instant::now())
            .map_err(NotGiven::Waiting)?;
        Ok(recipients)
    }

    /// Gives back what [`Asks::book`] booked for a gift that did not go.
    fn unbook(&self, recipients: &[PublicKey]) {
        self.given
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|key, _| !recipients.contains(key));
    }

    fn book_at(&self, recipients: &[PublicKey], now: Instant) -> Result<(), PublicKey> {
        let mut given = self.given.lock().unwrap_or_else(PoisonError::into_inner);
        given.retain(|_, at| now.saturating_duration_since(*at) < GIFT_EVERY);
        if let Some(waiting) = recipients.iter().find(|key| given.contains_key(key)) {
            return Err(*waiting);
        }
        given.extend(recipients.iter().map(|key| (*key, now)));
        Ok(())
    }

    /// Asks the gift `signal` for `to` (None: every other member), booked
    /// ([`Asks::book`]) only if it is asked.
    pub fn gift(&self, signal: protocol::Signal, to: Option<PublicKey>) -> Result<(), NotGiven> {
        if !self.listened.load(Ordering::Relaxed) {
            return Err(NotGiven::NotReady);
        }
        let recipients = self.book(to)?;
        if self.ask(Ask::Gift(signal, to)) {
            Ok(())
        } else {
            self.unbook(&recipients);
            Err(NotGiven::NotReady)
        }
    }

    /// Asks `ask`; false if no session of the warren hears it.
    pub fn ask(&self, ask: Ask) -> bool {
        self.listened.load(Ordering::Relaxed) && self.asked.send(ask).is_ok()
    }

    /// The asks from now on, heard while the guard lives.
    fn listen(&self) -> (broadcast::Receiver<Ask>, Listening) {
        let asked = self.asked.subscribe();
        self.listened.store(true, Ordering::Relaxed);
        (asked, Listening(Arc::clone(&self.listened)))
    }
}

/// What the warren takes from the relays, checked as it arrives: its kinds
/// within their sizes.
fn admit() -> Admit {
    Arc::new(protocol::worth_reading)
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
    /// The pairing asked by the row: role and code (until its end).
    pairing: Option<(Role, String, u64)>,
    leave_requested: bool,
    relays: Vec<RelayUrl>,
    /// Somebody is allowed to write to the rabbit: its profile is
    /// published.
    people: bool,
    /// What the NFC tags page asks to share (JSON: `type`, `ref`, `to`;
    /// empty: nothing), and when it asked it (s).
    share_request: String,
    share_asked: Option<Moment>,
}

impl std::fmt::Debug for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Settings")
            .field("enabled", &self.enabled)
            .field("name", &self.name)
            .field(
                "pairing",
                &self
                    .pairing
                    .as_ref()
                    .map(|(role, _, expires)| (role, "…", expires)),
            )
            .field("leave_requested", &self.leave_requested)
            .field("relays", &self.relays.len())
            .field("people", &self.people)
            .field("share_request", &!self.share_request.is_empty())
            .finish()
    }
}

async fn settings(db: &Client) -> Result<Settings> {
    let row = db
        .query_one(
            "SELECT enabled, name, pairing_role, pairing_code, pairing_expires, leave_requested, \
             EXISTS (SELECT 1 FROM nabwarrend_human), share_request, share_asked \
             FROM nabwarrend_config WHERE id = 1",
            &[],
        )
        .await
        .context("reading nabwarrend_config")?;
    let role: String = row.try_get(2)?;
    let code: String = row.try_get(3)?;
    let expires: Option<Moment> = row.try_get(4)?;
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
    Ok(Settings {
        enabled: row.try_get(0)?,
        name: row.try_get(1)?,
        pairing,
        leave_requested: row.try_get(5)?,
        relays: relays(db).await?,
        people: row.try_get(6)?,
        share_request: row.try_get(7)?,
        share_asked: row.try_get(8)?,
    })
}

/// The relays of the row (also those of the people's messages,
/// `crate::people`).
pub async fn relays(db: &Client) -> Result<Vec<RelayUrl>> {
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
    Ok(relays)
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
                name: protocol::kept_name(&row.try_get::<_, String>(1)?),
                present: row.try_get(2)?,
                at: u64::try_from(at).unwrap_or(0),
            },
        );
    }
    Ok(members)
}

/// The other rabbits of the family, as saved (key, name), by name: those a
/// person may send a gift to (`crate::commands`).
pub async fn family(db: &Client) -> Result<Vec<(PublicKey, String)>> {
    let own: String = db
        .query_one("SELECT public_key FROM nabwarrend_config WHERE id = 1", &[])
        .await?
        .try_get(0)?;
    let members = load_members(db).await?;
    let mut family: Vec<(PublicKey, String)> = match PublicKey::from_hex(&own) {
        Ok(me) => members
            .others(&me)
            .into_iter()
            .filter_map(|key| Some((key, members.get(&key)?.name.clone())))
            .collect(),
        // No key yet: the warren never ran, no family.
        Err(_) => Vec::new(),
    };
    family.sort_by(|(a, x), (b, y)| (x, a).cmp(&(y, b)));
    Ok(family)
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
    // The offers of a rabbit no longer in the family go with it.
    let present: Vec<String> = members.admitted().iter().map(PublicKey::to_hex).collect();
    db.execute(
        "DELETE FROM nabwarrend_offer WHERE sender::text <> ALL($1::text[])",
        &[&present],
    )
    .await?;
    Ok(())
}

/// Keeps what `sender` offers, for a person there (the NFC tags page);
/// true if it is new (the same offer of the same member is kept once).
/// [`nabpresence::warren::MAX_OFFERS`] at most: beyond, the oldest go.
async fn save_offer(db: &Client, sender: &PublicKey, offer: &Offer) -> Result<bool> {
    let payload = protocol::offer_payload(offer).context("offer too long to be kept")?;
    let added = db
        .execute(
            "INSERT INTO nabwarrend_offer (sender, payload) VALUES ($1, $2) \
             ON CONFLICT (sender, md5(payload)) DO NOTHING",
            &[&sender.to_hex(), &payload],
        )
        .await?;
    db.execute(
        &format!(
            "DELETE FROM nabwarrend_offer WHERE id NOT IN \
             (SELECT id FROM nabwarrend_offer ORDER BY id DESC LIMIT {})",
            nabpresence::warren::MAX_OFFERS
        ),
        &[],
    )
    .await?;
    Ok(added > 0)
}

/// Writes what became of the request of the NFC tags page read in
/// `settings`, and clears it, unless the page wrote another one meanwhile:
/// that one stays, for the next reading (its SIGUSR1).
async fn answer_share(db: &Client, settings: &Settings, state: &str) -> Result<()> {
    db.execute(
        "UPDATE nabwarrend_config SET share_request = '', share_asked = NULL, \
         share_state = $1 WHERE id = 1 AND share_request = $2 \
         AND share_asked IS NOT DISTINCT FROM $3",
        &[&state, &settings.share_request, &settings.share_asked],
    )
    .await?;
    Ok(())
}

/// A request of the NFC tags page (`share_request`).
#[derive(Debug, serde::Deserialize)]
struct ShareRequest {
    #[serde(rename = "type")]
    kind: String,
    #[serde(rename = "ref")]
    reference: String,
    /// A member (hexadecimal), or `all`.
    to: String,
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
    connected: Option<usize>,
    /// The last tick: monotonic and wall clock (ms), to see the clock jump.
    last_tick: (Instant, u64),
    /// The relays are asked again for the stored events at this time (some
    /// refused for want of budget, or lost).
    ask_again_at: Option<Instant>,
    profile: Profile,
    /// The gifts given lately (shared with the commands).
    asks: Asks,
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
        if !settings.people && self.at.is_none() {
            return Vec::new();
        }
        let at = self.at.map_or(now, |last| now.max(last.saturating_add(1)));
        self.at = Some(at);
        if settings.people {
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

impl Session {
    /// The session of the warren of `keys`, for the row `current` (applied
    /// by the first [`Session::update`]).
    async fn open(
        db: &Arc<Client>,
        nabd: &Arc<Nabd>,
        hub: &Hub,
        asks: &Asks,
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
        let nostr = hub.client("warren", admit());
        let (derived_sender, derived) = mpsc::channel(4);
        let session = Session {
            db: Arc::clone(db),
            nabd: Arc::clone(nabd),
            family,
            nostr,
            // Empty: everything of the row is applied by the first update.
            settings: Settings {
                enabled: true,
                name: current.name.clone(),
                pairing: None,
                leave_requested: false,
                relays: Vec::new(),
                people: false,
                share_request: String::new(),
                share_asked: None,
            },
            pairing: None,
            derived_sender,
            derived,
            deriving: false,
            connected: None,
            last_tick: (Instant::now(), now_ms()),
            ask_again_at: None,
            profile: Profile::default(),
            asks: asks.clone(),
        };
        save_members(db, session.family.members()).await?;
        asks.set_others(session.family.others());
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
        let mut effects = output.effects;
        for (sender, offer) in &output.offers {
            // An offer not kept is lost, the warren goes on: a member
            // cannot bring it down.
            match save_offer(&self.db, sender, offer).await {
                Ok(true) => {
                    tracing::info!(kind = offer.kind(), "warren: offer of a member kept");
                    // Said by the wink of the family: no sound, nothing at
                    // the wakeup (the command expires, as every effect).
                    effects.push(Effect::Wink);
                }
                Ok(false) => {}
                Err(error) => {
                    tracing::warn!(error = format!("{error:#}"), "warren: offer not kept");
                }
            }
        }
        for effect in effects {
            for packet in rabbit::packets(&effect)? {
                self.nabd.send(&packet).await?;
            }
        }
        if output.members_changed {
            save_members(&self.db, self.family.members()).await?;
            self.asks.set_others(self.family.others());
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
            || settings.people != self.settings.people;
        if settings.relays != self.settings.relays {
            self.nostr.set_relays(settings.relays.clone());
            self.resubscribe();
            let state = self.family.start(now());
            self.apply(state).await?;
        }
        let rename = self.family.rename(settings.name.clone(), now());
        self.apply(rename).await?;
        if settings.leave_requested {
            let left = self.family.leave(now());
            self.apply(left).await?;
            // What the family shared goes with it (1.16).
            self.db
                .batch_execute(
                    "UPDATE nabwarrend_config SET leave_requested = false WHERE id = 1; \
                     DELETE FROM nabwarrend_offer",
                )
                .await?;
            self.resubscribe();
        }
        if !settings.share_request.is_empty() {
            let state = self
                .share(&settings.share_request, settings.share_asked)
                .await?;
            answer_share(&self.db, &settings, state).await?;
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

    /// Shares what the NFC tags page asked (`request`, at `asked`), as the
    /// command `/partager` does; what became of it, for the row
    /// (`share_state`).
    async fn share(&mut self, request: &str, asked: Option<Moment>) -> Result<&'static str> {
        let asked = asked.map_or(0, |asked| u64::try_from(asked.as_second()).unwrap_or(0));
        if asked.saturating_add(SHARE_REQUEST_SECS) < now() {
            return Ok("none");
        }
        let Some((shared, to)) =
            serde_json::from_str::<ShareRequest>(request)
                .ok()
                .and_then(|request| {
                    let to = match request.to.as_str() {
                        "all" => None,
                        key => Some(PublicKey::from_hex(key).ok()?),
                    };
                    Some((Shared::parse(&request.kind, &request.reference)?, to))
                })
        else {
            return Ok(NotShared::Missing.state());
        };
        let library = crate::choreographies::Library::default();
        let offer = match share::offer(&self.db, &library, &shared).await? {
            Ok(offer) => offer,
            Err(refusal) => return Ok(refusal.state()),
        };
        match self.asks.book(to) {
            Ok(_) => {}
            Err(NotGiven::Stranger) => return Ok("stranger"),
            Err(NotGiven::Waiting(_) | NotGiven::NotReady) => return Ok("wait"),
        }
        let output = self.family.give(&Signal::Offer(offer), to, now());
        self.apply(output).await?;
        tracing::info!(
            kind = shared.kind().name(),
            "warren: shared from the NFC tags page"
        );
        Ok("sent")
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

    /// What a person allowed asked (`crate::people`).
    async fn asked(&mut self, ask: Ask) -> Result<()> {
        let output = match ask {
            Ask::Ears(left, right) => self.family.ears_asked(left, right, now_ms()),
            Ask::Gift(signal, to) => self.family.give(&signal, to, now()),
        };
        self.apply(output).await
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
        asks: &mut broadcast::Receiver<Ask>,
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
                asked = asks.recv() => match asked {
                    Ok(asked) => self.asked(asked).await?,
                    // Asked too often: the last ones only.
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    // The sender lives in `Asks`: never closed.
                    Err(broadcast::error::RecvError::Closed) => bail!("asks: closed"),
                },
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
/// relays of the row with the key of the rabbit. `asks`: what the people
/// allowed ask (`crate::people`), heard during a session only.
pub async fn run(
    db: Arc<Client>,
    nabd: Arc<Nabd>,
    hub: Hub,
    asks: Asks,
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
        let mut session = Session::open(&db, &nabd, &hub, &asks, keys, &current).await?;
        session.update(current).await?;
        tracing::info!(
            relays = session.settings.relays.len(),
            members = session.family.members().present_count(),
            "warren started"
        );
        // The gestures and the asks from now on (none made while the
        // warren was off).
        let mut events = nabd.events();
        let (mut asked, _listening) = asks.listen();
        session.run(&mut events, &mut asked, &mut reload).await?;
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

    use crate::nostr_hub::Aborting;

    /// What a person asks is heard during a session of the warren only:
    /// before it, and after it, it is refused (the person told so).
    #[test]
    fn asks_heard_during_a_session_only() {
        let asks = Asks::new();
        assert!(!asks.ask(Ask::Ears(4, 12)));
        {
            let (mut asked, _listening) = asks.listen();
            assert!(asks.clone().ask(Ask::Ears(4, 12)));
            assert_eq!(asked.try_recv(), Ok(Ask::Ears(4, 12)));
            let gift = Ask::Gift(protocol::Signal::Thinking, None);
            assert!(asks.ask(gift.clone()));
            assert_eq!(asked.try_recv(), Ok(gift));
        }
        assert!(!asks.ask(Ask::Gift(protocol::Signal::Thinking, None)));
    }

    /// A gift to a member waits GIFT_EVERY after the last one to her
    /// (whoever asked it), to everyone if one of them had one; the others
    /// are free.
    #[test]
    fn gifts_booked_a_minute_apart() {
        let asks = Asks::new();
        let (bao, carol) = (Keys::generate().public_key(), Keys::generate().public_key());
        let start = Instant::now();
        assert_eq!(asks.book_at(&[bao], start), Ok(()));
        assert_eq!(
            asks.clone()
                .book_at(&[bao], start + GIFT_EVERY - Duration::from_secs(1)),
            Err(bao)
        );
        // To the whole family: refused for Bao, nothing booked for Carol.
        assert_eq!(asks.book_at(&[carol, bao], start), Err(bao));
        assert_eq!(asks.book_at(&[carol], start), Ok(()));
        assert_eq!(asks.book_at(&[bao, carol], start + GIFT_EVERY), Ok(()));
        assert!(GIFT_EVERY > Duration::from_secs(protocol::GIFT_EVERY_SECS));
    }

    /// The recipients come from the family the session knows; a gift that
    /// is not asked (no session hears it) books nothing: a second try at
    /// once is not told to wait.
    #[test]
    fn gift_not_booked_when_not_asked() {
        let asks = Asks::new();
        let (bao, carol) = (Keys::generate().public_key(), Keys::generate().public_key());
        assert_eq!(asks.book(None), Err(NotGiven::Stranger));
        asks.set_others(vec![bao]);
        assert_eq!(asks.book(Some(carol)), Err(NotGiven::Stranger));
        let gift = || asks.gift(protocol::Signal::Thinking, Some(bao));
        assert_eq!(gift(), Err(NotGiven::NotReady));
        {
            // Heard by a session whose receiver is gone: not asked.
            let (asked, _listening) = asks.listen();
            drop(asked);
            assert_eq!(gift(), Err(NotGiven::NotReady));
            assert_eq!(gift(), Err(NotGiven::NotReady));
            let (_asked, _listening) = asks.listen();
            assert_eq!(gift(), Ok(()));
            assert_eq!(gift(), Err(NotGiven::Waiting(bao)));
        }
        assert_eq!(asks.book(None), Err(NotGiven::Waiting(bao)));
    }

    /// The settings of a row: `name`, somebody allowed or not.
    fn sample(name: &str, people: bool) -> Settings {
        Settings {
            enabled: true,
            name: name.to_owned(),
            pairing: None,
            leave_requested: false,
            relays: vec![RelayUrl::parse("wss://nos.lol").unwrap_or_else(|| unreachable!())],
            people,
            share_request: String::new(),
            share_asked: None,
        }
    }

    /// Nobody allowed: no profile at all.
    #[test]
    fn profile_without_people_not_published() {
        let mut profile = Profile::default();
        assert!(
            profile
                .events(&Keys::generate(), &sample("Anis", false), 1_800_000_000)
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
        for (name, people, at) in [
            ("Anis", true, now),
            ("Bao", true, now),
            ("Carol", true, now - 120),
            ("Carol", false, now - 119),
        ] {
            let events = profile.events(&keys, &sample(name, people), at);
            assert_eq!(events.len(), 3);
            let date = events[0].created_at.as_secs();
            assert!(date > last, "{date} after {last}");
            last = date;
        }
        // Taken back: an empty profile.
        let events = profile.events(&keys, &sample("Carol", false), now);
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
        let mut session = Session::open(
            &db,
            &Arc::new(nabd),
            &hub,
            &Asks::new(),
            Keys::generate(),
            &current,
        )
        .await?;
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
        // The family a gift may go to (1.15): none before the key of the
        // rabbit, then the others present, never the rabbit itself.
        assert!(family(&db).await?.is_empty());
        let own = keys.public_key().to_hex();
        db.execute("UPDATE nabwarrend_config SET public_key = $1", &[&own])
            .await?;
        assert_eq!(family(&db).await?, [(other, "Bao".to_owned())]);
        db.execute("UPDATE nabwarrend_config SET public_key = ''", &[])
            .await?;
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
        // The offers (1.16): eight at most, the newest; the same twice kept
        // once; one too long to be kept refused, the table left as it was.
        let leo = Keys::generate().public_key();
        let radio = |number: usize| Offer::Radio {
            name: format!("FIP {number}"),
            url: format!("https://radio.example.org/{number}.mp3"),
        };
        for number in 0..9 {
            let sender = if number % 2 == 0 { &leo } else { &other };
            assert!(save_offer(&db, sender, &radio(number)).await?);
        }
        assert!(!save_offer(&db, &other, &radio(7)).await?);
        let long = Offer::Radio {
            name: "FIP".to_owned(),
            url: format!(
                "https://radio.example.org/{}",
                "a".repeat(protocol::MAX_SIGNAL)
            ),
        };
        assert!(save_offer(&db, &leo, &long).await.is_err());
        let kept = || async {
            db.query("SELECT payload FROM nabwarrend_offer ORDER BY id", &[])
                .await?
                .iter()
                .map(|row| row.try_get::<_, String>(0))
                .collect::<Result<Vec<_>, _>>()
                .map_err(anyhow::Error::from)
        };
        let payloads = kept().await?;
        assert_eq!(payloads.len(), nabpresence::warren::MAX_OFFERS);
        assert!(payloads[0].contains("FIP 1") && payloads[7].contains("FIP 8"));
        // Leo is not of the family: his offers go.
        save_members(&db, &fewer).await?;
        assert!(
            kept()
                .await?
                .iter()
                .all(|payload| !payload.contains("FIP 2"))
        );
        assert_eq!(kept().await?.len(), 4);
        // A request of the NFC tags page written again while nabz read the
        // one before: the new one stays, for its own reading.
        let request_a = r#"{"type":"radio","ref":"1","to":"all"}"#;
        db.execute(
            "UPDATE nabwarrend_config SET share_request = $1, share_asked = now()",
            &[&request_a],
        )
        .await?;
        let read_a = settings(&db).await?;
        db.execute(
            "UPDATE nabwarrend_config SET share_request = $1, share_asked = now() + interval '1 second', \
             share_state = 'waiting'",
            &[&r#"{"type":"radio","ref":"2","to":"all"}"#],
        )
        .await?;
        answer_share(&db, &read_a, "sent").await?;
        let read_b = settings(&db).await?;
        assert!(read_b.share_request.contains(r#""ref":"2""#));
        let state = || async {
            db.query_one("SELECT share_state FROM nabwarrend_config", &[])
                .await?
                .try_get::<_, String>(0)
                .map_err(anyhow::Error::from)
        };
        assert_eq!(state().await?, "waiting");
        answer_share(&db, &read_b, "wait").await?;
        assert!(settings(&db).await?.share_request.is_empty());
        assert_eq!(state().await?, "wait");
        set_waiting_clock(&db, true).await?;
        let waiting: bool = db
            .query_one("SELECT waiting_clock FROM nabwarrend_config", &[])
            .await?
            .try_get(0)?;
        assert!(waiting);
        Ok(())
    }
}
