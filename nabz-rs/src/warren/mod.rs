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
//! (`nabwarrend_offer`, for a person there to put on a tag); since 1.17,
//! the marriage: the records received, the lineage, the crushes, the roles
//! and the requests of the row (« Ne plus l'attendre »…), and the meadow
//! time ([`crate::sun`]). Privacy: no content of the messages in the logs,
//! nor in the database beyond the members, the last ears, the offers
//! waiting and what the marriage keeps (migration 0022).

#[cfg(test)]
mod compat_1_16;
pub mod crush;
pub mod family;
#[cfg(test)]
mod integration;
pub mod kin;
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

use crush::Crush;
use kin::KinRow;
use nabpresence::warren::{FamilyRole, Intent, MAX_KIN, MAX_RECORD, MAX_RECORDS};

use crate::nabd::{Event as NabdEvent, Nabd};
use crate::nostr_hub::{self, Admit, Hub, Incoming, RelayUrl, identity, now};
use crate::services::{clock, data_path, wait_or_reload};
use family::{Effect, Family, Output, PairingEnd, Role};
use protocol::{Entry, Members, Offer, Signal, key_of};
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
/// The meeting at the meadow is sent this long at most after the meadow
/// time, at random, each evening: its hour does not say the city
/// (docs/garenne.md, « Au fond du pré »).
const MEADOW_JITTER: jiff::SignedDuration = jiff::SignedDuration::from_mins(30);
/// A meeting this late (the loop held up) is not sent: the next evening's.
const MEADOW_LATE: jiff::SignedDuration = jiff::SignedDuration::from_mins(10);

/// The next meeting at the meadow after `now`: the meadow time
/// ([`crate::sun::next_meadow`]) moved by `jitter`; none while the clock
/// is not `synchronized` (a Pi without a battery starts at the hour it
/// stopped, or in 1970: the meeting would go in the morning).
fn next_meeting(
    now: Moment,
    place: Option<(f64, f64)>,
    zone: &jiff::tz::TimeZone,
    synchronized: bool,
    jitter: jiff::SignedDuration,
) -> Option<Moment> {
    if !synchronized {
        return None;
    }
    crate::sun::next_meadow(now, place, zone)?
        .checked_add(jitter)
        .ok()
}

/// What the tick does with the meeting planned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Meeting {
    /// Its time has not come.
    Later,
    /// Its time: sent.
    Now,
    /// More than [`MEADOW_LATE`] ago: not sent, the next one planned.
    Missed,
}

/// The meeting planned `at`, seen at `now`.
fn meeting_due(at: Moment, now: Moment) -> Meeting {
    if now < at {
        Meeting::Later
    } else if now.duration_since(at) > MEADOW_LATE {
        Meeting::Missed
    } else {
        Meeting::Now
    }
}

/// What a person allowed (`crate::people`) asks of the warren.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// The ears to these positions, as if moved by hand (the family
    /// follows).
    Ears(u8, u8),
    /// A gift to a member (None: to every other member).
    Gift(protocol::Signal, Option<PublicKey>),
}

/// The asks of the people allowed (`crate::people`), and since 1.20 the
/// greeting of the Rabbit Day (`crate::birthdays`), for the warren: done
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
    /// What the code given makes (1.17, `pairing_intent`).
    intent: Intent,
    /// The requests of the row about the marriage (1.17): « Changer le
    /// nom », the wedding date corrected (ms), « Ne plus l'attendre », «
    /// Laisser passer ce béguin ».
    requests: Vec<Request>,
    /// Married on Mastodon, or being married there (1.17,
    /// [`nabpresence::warren::SQL_ON_MASTODON`]): one spouse only.
    married_on_mastodon: bool,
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
            .field("intent", &self.intent)
            .field("requests", &self.requests.len())
            .field("married_on_mastodon", &self.married_on_mastodon)
            .finish_non_exhaustive()
    }
}

async fn settings(db: &Client) -> Result<Settings> {
    let row = db
        .query_one(
            &format!(
                "SELECT enabled, name, pairing_role, pairing_code, pairing_expires, \
                 leave_requested, EXISTS (SELECT 1 FROM nabwarrend_human), share_request, \
                 share_asked, pairing_intent, family_name_request, wed_at_request, \
                 forget_request, let_pass_request, {} \
                 FROM nabwarrend_config WHERE id = 1",
                nabpresence::warren::SQL_ON_MASTODON
            ),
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
        intent: Intent::from_name(&row.try_get::<_, String>(9)?).unwrap_or_default(),
        requests: [
            Some(protocol::kept_name(&row.try_get::<_, String>(10)?))
                .filter(|name| !name.is_empty())
                .map(Request::FamilyName),
            row.try_get::<_, Option<i64>>(11)?.map(Request::WedAt),
            key_of(&row.try_get::<_, String>(12)?).map(Request::Forget),
            key_of(&row.try_get::<_, String>(13)?).map(Request::LetPass),
        ]
        .into_iter()
        .flatten()
        .collect(),
        married_on_mastodon: row.try_get(14)?,
    })
}

/// Clears the request `done` of the row once done (or refused: a name or
/// a date not of a couple), unless the row wrote another one meanwhile:
/// that one stays, for the next reading.
async fn clear_request(db: &Client, done: &Request) -> Result<()> {
    match done {
        Request::FamilyName(name) => {
            db.execute(
                "UPDATE nabwarrend_config SET family_name_request = '' \
                 WHERE id = 1 AND family_name_request = $1",
                &[name],
            )
            .await?
        }
        Request::WedAt(at) => {
            db.execute(
                "UPDATE nabwarrend_config SET wed_at_request = NULL \
                 WHERE id = 1 AND wed_at_request = $1",
                &[at],
            )
            .await?
        }
        Request::Forget(key) => {
            db.execute(
                "UPDATE nabwarrend_config SET forget_request = '' \
                 WHERE id = 1 AND forget_request = $1",
                &[&key.to_hex()],
            )
            .await?
        }
        Request::LetPass(key) => {
            db.execute(
                "UPDATE nabwarrend_config SET let_pass_request = '' \
                 WHERE id = 1 AND let_pass_request = $1",
                &[&key.to_hex()],
            )
            .await?
        }
    };
    Ok(())
}

/// A request of the row about the marriage (1.17), read then cleared.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Request {
    /// « Changer le nom » (`family_name_request`).
    FamilyName(String),
    /// The wedding date corrected (`wed_at_request`, ms; before 1970,
    /// refused).
    WedAt(i64),
    /// « Ne plus l'attendre » (`forget_request`): a silent member.
    Forget(PublicKey),
    /// « Laisser passer ce béguin » (`let_pass_request`).
    LetPass(PublicKey),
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
        let Some(key) = key_of(&row.try_get::<_, String>(0)?) else {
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

/// Another rabbit of the family, as saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relative {
    pub key: PublicKey,
    pub name: String,
    /// Seen from this rabbit (1.17; [`FamilyRole::Member`] in a simple
    /// family).
    pub role: FamilyRole,
}

/// The family of this rabbit as saved (1.17): what the commands, the
/// birthdays (the anniversary of the wedding) and Mastodon (one spouse
/// only) read of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Household {
    /// The name of this rabbit in the warren.
    pub name: String,
    /// Its family name (empty: none yet, a simple family).
    pub family_name: String,
    /// The wedding in the warren (ms; [`nabpresence::warren::SQL_WARREN_WEDDING`]):
    /// None without a couple.
    pub wed_at: Option<u64>,
    /// The other rabbits of the family, by name: those a person may send a
    /// gift to (`crate::commands`).
    pub others: Vec<Relative>,
}

/// The family of this rabbit, as saved ([`Household`]).
pub async fn household(db: &Client) -> Result<Household> {
    let row = db
        .query_one(
            "SELECT public_key, name, family_name FROM nabwarrend_config WHERE id = 1",
            &[],
        )
        .await?;
    let wed_at = db
        .query_opt(nabpresence::warren::SQL_WARREN_WEDDING, &[])
        .await?
        .and_then(|row| u64::try_from(row.try_get::<_, i64>(1).ok()?).ok());
    let own: String = row.try_get(0)?;
    let members = load_members(db).await?;
    let roles: HashMap<String, FamilyRole> = db
        .query("SELECT public_key, role FROM nabwarrend_member", &[])
        .await?
        .iter()
        .filter_map(|row| {
            let role = FamilyRole::from_name(&row.try_get::<_, String>(1).ok()?)?;
            Some((row.try_get::<_, String>(0).ok()?, role))
        })
        .collect();
    let mut others: Vec<Relative> = match key_of(&own) {
        Some(me) => members
            .others(&me)
            .into_iter()
            .filter_map(|key| {
                Some(Relative {
                    key,
                    name: members.get(&key)?.name.clone(),
                    role: roles.get(&key.to_hex()).copied().unwrap_or_default(),
                })
            })
            .collect(),
        // No key yet: the warren never ran, no family.
        None => Vec::new(),
    };
    others.sort_by(|a, b| (&a.name, a.key).cmp(&(&b.name, b.key)));
    Ok(Household {
        name: row.try_get(1)?,
        family_name: row.try_get(2)?,
        wed_at,
        others,
    })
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

/// The records received (1.17, `nabwarrend_record`), this rabbit's own
/// among them: author, clear content, signed at (s; ms in the table).
async fn load_records(db: &Client) -> Result<Vec<(PublicKey, String, u64)>> {
    Ok(db
        .query(
            "SELECT public_key, payload, signed_at FROM nabwarrend_record",
            &[],
        )
        .await?
        .iter()
        .filter_map(|row| {
            let key = key_of(&row.try_get::<_, String>(0).ok()?)?;
            let signed_at = u64::try_from(row.try_get::<_, i64>(2).ok()?).ok()? / 1000;
            Some((key, row.try_get(1).ok()?, signed_at))
        })
        .collect())
}

/// Replaces the records kept by `records` ([`MAX_RECORDS`] at most, each
/// [`MAX_RECORD`] bytes at most: beyond, not kept), in one statement.
async fn save_records(db: &Client, records: &[(PublicKey, String, u64)]) -> Result<()> {
    let kept: Vec<&(PublicKey, String, u64)> = records
        .iter()
        .filter(|(_, payload, _)| payload.len() <= MAX_RECORD)
        .take(MAX_RECORDS)
        .collect();
    let keys: Vec<String> = kept.iter().map(|(key, _, _)| key.to_hex()).collect();
    let payloads: Vec<&str> = kept
        .iter()
        .map(|(_, payload, _)| payload.as_str())
        .collect();
    let signed: Vec<i64> = kept
        .iter()
        .map(|(_, _, at)| bigint(at.saturating_mul(1000)))
        .collect();
    db.execute(
        "WITH gone AS (DELETE FROM nabwarrend_record WHERE public_key <> ALL($1::text[])) \
         INSERT INTO nabwarrend_record (public_key, payload, signed_at) \
         SELECT * FROM unnest($1::text[], $2::text[], $3::bigint[]) \
         ON CONFLICT (public_key) DO UPDATE SET payload = EXCLUDED.payload, \
         signed_at = EXCLUDED.signed_at",
        &[&keys, &payloads, &signed],
    )
    .await?;
    Ok(())
}

/// A number of the warren (s, ms) for a bigint column.
fn bigint(number: u64) -> i64 {
    i64::try_from(number).unwrap_or(i64::MAX)
}

/// A date of the crushes (s) for its column (ms).
fn crush_ms(at: u64) -> i64 {
    bigint(at.saturating_mul(1000))
}

/// The crushes kept (1.17, `nabwarrend_crush`).
async fn load_crushes(db: &Client) -> Result<Vec<Crush>> {
    // The columns in ms, the crushes in s.
    let second = |at: Option<i64>| at.and_then(|at| u64::try_from(at / 1000).ok());
    Ok(db
        .query(
            "SELECT public_key, name, family_name, since, last_meadow, passed_at \
             FROM nabwarrend_crush",
            &[],
        )
        .await?
        .iter()
        .filter_map(|row| {
            Some(Crush {
                key: key_of(&row.try_get::<_, String>(0).ok()?)?,
                name: protocol::kept_name(&row.try_get::<_, String>(1).ok()?),
                family_name: protocol::kept_name(&row.try_get::<_, String>(2).ok()?),
                since: second(row.try_get(3).ok()?)?,
                last_meadow: second(row.try_get(4).ok()?),
                passed_at: second(row.try_get(5).ok()?),
            })
        })
        .collect())
}

/// Replaces the crushes kept by `crushes`.
async fn save_crushes(db: &Client, crushes: &[Crush]) -> Result<()> {
    let keys: Vec<String> = crushes.iter().map(|crush| crush.key.to_hex()).collect();
    let names: Vec<String> = crushes
        .iter()
        .map(|crush| protocol::kept_name(&crush.name))
        .collect();
    let families: Vec<String> = crushes
        .iter()
        .map(|crush| protocol::kept_name(&crush.family_name))
        .collect();
    let since: Vec<i64> = crushes.iter().map(|crush| crush_ms(crush.since)).collect();
    let met: Vec<Option<i64>> = crushes
        .iter()
        .map(|crush| crush.last_meadow.map(crush_ms))
        .collect();
    let passed: Vec<Option<i64>> = crushes
        .iter()
        .map(|crush| crush.passed_at.map(crush_ms))
        .collect();
    db.execute(
        "WITH gone AS (DELETE FROM nabwarrend_crush WHERE public_key <> ALL($1::text[])) \
         INSERT INTO nabwarrend_crush (public_key, name, family_name, since, last_meadow, passed_at) \
         SELECT * FROM unnest($1::text[], $2::text[], $3::text[], $4::bigint[], \
         $5::bigint[], $6::bigint[]) \
         ON CONFLICT (public_key) DO UPDATE SET name = EXCLUDED.name, \
         family_name = EXCLUDED.family_name, since = EXCLUDED.since, \
         last_meadow = EXCLUDED.last_meadow, passed_at = EXCLUDED.passed_at",
        &[&keys, &names, &families, &since, &met, &passed],
    )
    .await?;
    Ok(())
}

/// Replaces the lineage kept by `lineage` ([`MAX_KIN`] rows at most).
async fn save_lineage(db: &Client, lineage: &[KinRow]) -> Result<()> {
    let rows = &lineage[..lineage.len().min(MAX_KIN)];
    let column = |field: fn(&KinRow) -> &str| -> Vec<String> {
        rows.iter()
            .map(|row| protocol::kept_name(field(row)))
            .collect()
    };
    let relations: Vec<&str> = rows.iter().map(|row| row.relation.as_str()).collect();
    let keys: Vec<Option<String>> = rows
        .iter()
        .map(|row| row.key.map(|key| key.to_hex()))
        .collect();
    let left: Vec<bool> = rows.iter().map(|row| row.left_burrow).collect();
    let at: Vec<i64> = rows.iter().map(|row| bigint(row.at)).collect();
    db.execute(
        "WITH gone AS (DELETE FROM nabwarrend_kin) INSERT INTO nabwarrend_kin \
         (relation, public_key, name, family_name, partner, via, left_burrow, at) \
         SELECT * FROM unnest($1::text[], $2::text[], $3::text[], $4::text[], $5::text[], \
         $6::text[], $7::boolean[], $8::bigint[])",
        &[
            &relations,
            &keys,
            &column(|row| &row.name),
            &column(|row| &row.family_name),
            &column(|row| &row.partner),
            &column(|row| &row.via),
            &left,
            &at,
        ],
    )
    .await?;
    Ok(())
}

/// Saves the couple of `family`: the family name and when it was written,
/// the wedding date, the roles of the members (1.17).
async fn save_family(db: &Client, family: &Family) -> Result<()> {
    let (name, at) = family.family_name().map_or((String::new(), 0), |name| {
        (protocol::kept_name(&name.text), name.at)
    });
    db.execute(
        "UPDATE nabwarrend_config SET family_name = $1, family_name_at = $2, wed_at = $3 \
         WHERE id = 1",
        &[&name, &bigint(at), &family.wed_at().map(bigint)],
    )
    .await?;
    let (keys, roles): (Vec<String>, Vec<&str>) = family
        .roles()
        .into_iter()
        .map(|(key, role)| (key.to_hex(), role.as_str()))
        .unzip();
    db.execute(
        "UPDATE nabwarrend_member SET role = COALESCE((SELECT u.r FROM \
         unnest($1::text[], $2::text[]) AS u (k, r) WHERE u.k = public_key LIMIT 1), '')",
        &[&keys, &roles],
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

/// The end of a pairing, for the row; the code is erased, and what it
/// made back to « Demander en mariage » (a code given later by a 1.16,
/// which does not write `pairing_intent`, is a code of the family).
async fn end_pairing(db: &Client, end: Option<PairingEnd>) -> Result<()> {
    let state = match end {
        Some(PairingEnd::Done) => "done",
        Some(PairingEnd::Expired) => "expired",
        Some(PairingEnd::Full) => "full",
        Some(PairingEnd::Busy) => "busy",
        Some(PairingEnd::Failed) => "failed",
        Some(PairingEnd::Born) => "born",
        Some(PairingEnd::Crush) => "crush",
        Some(PairingEnd::Adoption) => "adoption",
        Some(PairingEnd::Married) => "married",
        Some(PairingEnd::Kin) => "kin",
        Some(PairingEnd::Crushes) => "crushes",
        Some(PairingEnd::Old) => "old",
        None => "none",
    };
    db.execute(
        "UPDATE nabwarrend_config SET pairing_role = 'none', pairing_code = '', \
         pairing_expires = NULL, pairing_state = $1, pairing_intent = 'marry' WHERE id = 1",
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
    /// The city of the Weather row, for the meadow time (1.17).
    place: Option<(f64, f64)>,
    /// The next meadow time: the meetings sent to the crushes (1.17).
    meadow_at: Option<Moment>,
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
        let mut family = Family::new(
            keys,
            current.name.clone(),
            load_members(db).await?,
            ears,
            last_state,
            now(),
            hub.budget(),
        );
        // What the marriage keeps (1.17), before the first state.
        family.restore_records(load_records(db).await?);
        family.restore_crushes(load_crushes(db).await?);
        family.set_married_on_mastodon(current.married_on_mastodon);
        family.set_french(crate::db::french(db).await?);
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
                intent: Intent::default(),
                requests: Vec::new(),
                married_on_mastodon: false,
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
            place: crate::services::info::weather::place(db).await?,
            meadow_at: None,
        };
        save_members(db, session.family.members()).await?;
        // The tables of the marriage as the family reads them now (a
        // lineage, roles written by an older version or by hand).
        session.save_marriage().await?;
        asks.set_others(session.family.others());
        Ok(session)
    }

    /// Does this rabbit celebrate the Rabbit Day too (its card), to play
    /// the greeting of its family? Not when its setting cannot be read:
    /// the greeting is only a bonus.
    async fn celebrates_rabbit_day(&self) -> bool {
        match crate::birthdays::rabbit_day::setting(&self.db).await {
            Ok(setting) => setting.enabled,
            Err(error) => {
                tracing::warn!(error = format!("{error:#}"), "warren: rabbit day not read");
                false
            }
        }
    }

    async fn apply(&mut self, output: Output) -> Result<()> {
        for event in &output.publish {
            self.nostr.publish(event);
        }
        if let Some(record) = &output.record {
            self.nostr.publish_replaceable(record);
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
            if effect == Effect::RabbitDay && !self.celebrates_rabbit_day().await {
                continue;
            }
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
        if output.records_changed {
            save_records(&self.db, &self.family.records()).await?;
        }
        if output.family_changed {
            save_family(&self.db, &self.family).await?;
        }
        if output.lineage_changed {
            save_lineage(&self.db, &self.family.lineage()).await?;
            self.resubscribe();
        }
        if output.crushes_changed {
            save_crushes(&self.db, self.family.crushes()).await?;
        }
        if let Some(end) = output.pairing_end {
            end_pairing(&self.db, Some(end)).await?;
            self.pairing = None;
            self.resubscribe();
        }
        Ok(())
    }

    /// Saves every table of the marriage (1.17) as the family has it.
    async fn save_marriage(&self) -> Result<()> {
        save_records(&self.db, &self.family.records()).await?;
        save_family(&self.db, &self.family).await?;
        save_lineage(&self.db, &self.family.lineage()).await?;
        save_crushes(&self.db, self.family.crushes()).await
    }

    /// The requests of the row about the marriage (1.17), each cleared
    /// once read: what the family refuses (a name or a date without a
    /// couple, a date to come) leaves the family as it is, and the row
    /// shows it.
    async fn marriage_asked(&mut self, settings: &Settings) -> Result<()> {
        self.family
            .set_married_on_mastodon(settings.married_on_mastodon);
        for request in &settings.requests {
            let output = match request {
                Request::FamilyName(name) => self.family.set_family_name(name.clone(), now()),
                Request::WedAt(at) => match u64::try_from(*at) {
                    Ok(at) => self.family.set_wed_at(at, now()),
                    Err(_) => Output::default(),
                },
                Request::Forget(key) => self.family.forget(*key, now()),
                Request::LetPass(key) => self.family.let_pass(*key, now()),
            };
            self.apply(output).await?;
            clear_request(&self.db, request).await?;
        }
        Ok(())
    }

    /// Plans the next meeting at the meadow (1.17, [`next_meeting`]), in
    /// the zone of the rabbit; none while the clock is not synchronized
    /// (the tick plans it once it is).
    fn plan_meadow(&mut self) {
        let jitter = jiff::SignedDuration::from_secs(fastrand::i64(0..=MEADOW_JITTER.as_secs()));
        self.meadow_at = next_meeting(
            Moment::now(),
            self.place,
            &crate::services::rabbit_zone(),
            clock::synchronized_since_boot(),
            jitter,
        );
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
        self.marriage_asked(&settings).await?;
        // The city of the Weather row may have changed (its own SIGUSR1):
        // the meadow time planned again only then (not past tonight's).
        let place = crate::services::info::weather::place(&self.db).await?;
        if place != self.place || self.meadow_at.is_none() {
            self.place = place;
            self.plan_meadow();
        }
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
                        key => Some(key_of(key)?),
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
                // Mastodon may have married the rabbit since the last
                // reading of the row (its messages send no SIGUSR1).
                let married = settings(&self.db).await?.married_on_mastodon;
                self.family.set_married_on_mastodon(married);
                let output =
                    self.family
                        .start_pairing(role, self.settings.intent, keys, expires, now());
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
        // again, dated right; the meadow planned again before it is looked
        // at (a meeting planned by a wrong clock is not sent).
        let (instant, wall) = self.last_tick;
        let (spent, moved) = (instant.elapsed(), now_ms().abs_diff(wall));
        self.last_tick = (Instant::now(), now_ms());
        if u128::from(moved).abs_diff(spent.as_millis()) > CLOCK_JUMP.as_millis() {
            tracing::info!("warren: the clock jumped, state published again");
            let output = self.family.start(now());
            self.apply(output).await?;
            // Back before the start: the subscriptions move back with it.
            self.resubscribe();
            self.plan_meadow();
            if self.profile.published() {
                self.publish_profile();
            }
        }
        if self.meadow_at.is_none() {
            // The clock synchronized meanwhile, or the row changed.
            self.plan_meadow();
        }
        if let Some(at) = self.meadow_at {
            match meeting_due(at, Moment::now()) {
                Meeting::Later => {}
                Meeting::Now => {
                    let output = self.family.meadow(now());
                    self.apply(output).await?;
                    self.plan_meadow();
                }
                Meeting::Missed => {
                    tracing::info!("warren: meeting at the meadow missed, the next evening's");
                    self.plan_meadow();
                }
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
            intent: Intent::default(),
            requests: Vec::new(),
            married_on_mastodon: false,
        }
    }

    /// The meadow of an evening in Paris (19 h without a city).
    fn paris(time: &str) -> Moment {
        jiff::civil::DateTime::strptime("%Y-%m-%d %H:%M", time)
            .and_then(|time| time.to_zoned(jiff::tz::TimeZone::get("Europe/Paris")?))
            .map(|zoned| zoned.timestamp())
            .unwrap_or_else(|_| unreachable!())
    }

    /// The meadow is planned with a synchronized clock only, moved by its
    /// jitter; a meeting late (the clock set right after the plan, the
    /// loop held up) is missed, not sent in the morning.
    #[test]
    fn meeting_at_the_meadow() -> Result<()> {
        let zone = jiff::tz::TimeZone::get("Europe/Paris")?;
        let none = jiff::SignedDuration::ZERO;
        // Started with the clock of yesterday, before its synchronization.
        let yesterday = paris("2027-05-02 08:00");
        assert_eq!(next_meeting(yesterday, None, &zone, false, none), None);
        let planned = next_meeting(yesterday, None, &zone, true, none);
        assert_eq!(planned, Some(paris("2027-05-02 19:00")));
        // The clock set right the morning after: missed, then tonight's.
        let morning = paris("2027-05-03 09:00");
        assert_eq!(
            meeting_due(paris("2027-05-02 19:00"), morning),
            Meeting::Missed
        );
        let tonight = next_meeting(morning, None, &zone, true, MEADOW_JITTER);
        assert_eq!(tonight, Some(paris("2027-05-03 19:30")));
        let at = paris("2027-05-03 19:30");
        assert_eq!(meeting_due(at, paris("2027-05-03 19:29")), Meeting::Later);
        assert_eq!(meeting_due(at, at), Meeting::Now);
        assert_eq!(meeting_due(at, paris("2027-05-03 19:40")), Meeting::Now);
        assert_eq!(meeting_due(at, paris("2027-05-03 19:41")), Meeting::Missed);
        // Once sent, the next one is tomorrow's, the jitter past the
        // meadow time included.
        assert_eq!(
            next_meeting(paris("2027-05-03 19:31"), None, &zone, true, none),
            Some(paris("2027-05-04 19:00"))
        );
        Ok(())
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

    /// The greeting of the Rabbit Day received with the Day turned off (its
    /// card): nothing of it to nabd, the other effects still; turned on,
    /// its beat.
    #[tokio::test]
    #[ignore = "PostgreSQL: nabweb-rs/test-web.sh"]
    async fn rabbit_day_greeting_off_postgres() -> Result<()> {
        use tokio::io::AsyncBufReadExt;
        let db = Arc::new(crate::testdb::scratch_database("nabz_warren_jour_lapin").await?);
        let nabd_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = nabd_listener.local_addr()?.to_string();
        let (connected, accepted) =
            tokio::join!(Nabd::connect(&address, &[]), nabd_listener.accept());
        let (nabd, _state, _reader) = connected?;
        let mut sent = tokio::io::BufReader::new(accepted?.0).lines();
        async fn next_packet(
            sent: &mut tokio::io::Lines<tokio::io::BufReader<tokio::net::TcpStream>>,
        ) -> Result<serde_json::Value> {
            let line = tokio::time::timeout(Duration::from_secs(5), sent.next_line())
                .await??
                .context("nabd: closed")?;
            Ok(serde_json::from_str(&line)?)
        }
        let current = settings(&db).await?;
        let mut session = Session::open(
            &db,
            &Arc::new(nabd),
            &Hub::new()?,
            &Asks::new(),
            Keys::generate(),
            &current,
        )
        .await?;
        let output = |effects| Output {
            effects,
            ..Output::default()
        };
        db.batch_execute("UPDATE nabbirthdayd_rabbit_day SET enabled = false")
            .await?;
        session
            .apply(output(vec![Effect::RabbitDay, Effect::Wink]))
            .await?;
        let packet = next_packet(&mut sent).await?;
        assert_eq!(
            packet["sequence"][0]["choreography"],
            rabbit::wink().data_uri()?
        );
        db.batch_execute("UPDATE nabbirthdayd_rabbit_day SET enabled = true")
            .await?;
        session.apply(output(vec![Effect::RabbitDay])).await?;
        let packet = next_packet(&mut sent).await?;
        assert_eq!(
            packet["sequence"][0]["choreography"],
            rabbit::carrot_beat().data_uri()?
        );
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
        assert!(household(&db).await?.others.is_empty());
        let own = keys.public_key().to_hex();
        db.execute("UPDATE nabwarrend_config SET public_key = $1", &[&own])
            .await?;
        let bao = Relative {
            key: other,
            name: "Bao".to_owned(),
            role: FamilyRole::Member,
        };
        assert_eq!(household(&db).await?.others, std::slice::from_ref(&bao));
        // Married (1.17): the spouse, and the wedding; without a date, or
        // without a spouse, no couple.
        assert_eq!(household(&db).await?.wed_at, None);
        db.execute(
            "UPDATE nabwarrend_member SET role = 'spouse' WHERE public_key = $1",
            &[&other.to_hex()],
        )
        .await?;
        assert_eq!(household(&db).await?.wed_at, None);
        db.execute(
            "UPDATE nabwarrend_config SET wed_at = 1800000000000, family_name = 'des Carottes'",
            &[],
        )
        .await?;
        let wed = household(&db).await?;
        let spouse = Relative {
            role: FamilyRole::Spouse,
            ..bao
        };
        assert_eq!(wed.others, [spouse]);
        assert_eq!(wed.wed_at, Some(1_800_000_000_000));
        assert_eq!(wed.family_name, "des Carottes");
        db.batch_execute(
            "UPDATE nabwarrend_member SET role = ''; UPDATE nabwarrend_config SET wed_at = NULL",
        )
        .await?;
        db.execute("UPDATE nabwarrend_config SET public_key = ''", &[])
            .await?;
        db.execute(
            "UPDATE nabwarrend_config SET pairing_role = 'accept', pairing_intent = 'crush', \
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
                "SELECT pairing_role, pairing_code, pairing_state, pairing_intent \
                 FROM nabwarrend_config",
                &[],
            )
            .await?;
        // What the code made back to « Demander en mariage »: a code given
        // by a 1.16 afterwards is not a crush.
        assert_eq!(
            (
                row.try_get::<_, String>(0)?,
                row.try_get::<_, String>(1)?,
                row.try_get::<_, String>(2)?,
                row.try_get::<_, String>(3)?
            ),
            (
                "none".to_owned(),
                String::new(),
                "done".to_owned(),
                "marry".to_owned()
            )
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

    /// The tables of the marriage (1.17), written and read back: the
    /// records (one too long not kept, the last ones replacing), the
    /// crushes (dates in seconds, ms in the table), the lineage (bounded),
    /// the requests of the row cleared unless written again.
    #[tokio::test]
    #[ignore = "PostgreSQL: nabweb-rs/test-web.sh"]
    async fn marriage_tables_postgres() -> Result<()> {
        let db = crate::testdb::scratch_database("nabz_warren_marriage").await?;
        let (anis, bao) = (Keys::generate().public_key(), Keys::generate().public_key());
        let records = vec![
            (anis, r#"{"v":1}"#.to_owned(), 1_800_000_000),
            (bao, "x".repeat(MAX_RECORD + 1), 1_800_000_001),
        ];
        save_records(&db, &records).await?;
        assert_eq!(load_records(&db).await?, records[..1].to_vec());
        let signed: i64 = db
            .query_one("SELECT signed_at FROM nabwarrend_record", &[])
            .await?
            .try_get(0)?;
        assert_eq!(signed, 1_800_000_000_000);
        let again = vec![(bao, r#"{"v":1,"family":{}}"#.to_owned(), 1_800_000_002)];
        save_records(&db, &again).await?;
        assert_eq!(load_records(&db).await?, again);
        let crushes = vec![Crush {
            key: bao,
            name: "Noisette".to_owned(),
            family_name: "du Trèfle".to_owned(),
            since: 1_800_000_000,
            last_meadow: Some(1_800_003_600),
            passed_at: None,
        }];
        save_crushes(&db, &crushes).await?;
        assert_eq!(load_crushes(&db).await?, crushes);
        let since: i64 = db
            .query_one("SELECT since FROM nabwarrend_crush", &[])
            .await?
            .try_get(0)?;
        assert_eq!(since, 1_800_000_000_000);
        save_crushes(&db, &[]).await?;
        assert!(load_crushes(&db).await?.is_empty());
        let row = |name: &str| KinRow {
            relation: nabpresence::warren::Relation::Child,
            key: Some(anis),
            name: name.to_owned(),
            family_name: "des Carottes".to_owned(),
            partner: String::new(),
            via: String::new(),
            left_burrow: true,
            at: 1_800_000_000_000,
        };
        let lineage: Vec<KinRow> = (0..MAX_KIN + 3)
            .map(|n| row(&format!("Praline {n}")))
            .collect();
        save_lineage(&db, &lineage).await?;
        let count: i64 = db
            .query_one("SELECT count(*) FROM nabwarrend_kin WHERE left_burrow", &[])
            .await?
            .try_get(0)?;
        assert_eq!(count, i64::try_from(MAX_KIN)?);
        save_lineage(&db, &[]).await?;
        // The requests of the row: cleared once done, kept if another
        // one came meanwhile.
        db.execute(
            "UPDATE nabwarrend_config SET family_name_request = 'du Thym', \
             wed_at_request = 1800000000000, forget_request = $1, let_pass_request = $2",
            &[&anis.to_hex(), &bao.to_hex()],
        )
        .await?;
        let asked = settings(&db).await?;
        assert_eq!(
            asked.requests,
            [
                Request::FamilyName("du Thym".to_owned()),
                Request::WedAt(1_800_000_000_000),
                Request::Forget(anis),
                Request::LetPass(bao),
            ]
        );
        for done in [
            Request::FamilyName("du Thym".to_owned()),
            Request::WedAt(1_800_000_000_000),
            Request::Forget(bao),
            Request::LetPass(bao),
        ] {
            clear_request(&db, &done).await?;
        }
        let left = settings(&db).await?;
        assert_eq!(left.requests, [Request::Forget(anis)]);
        assert_eq!(left.intent, Intent::Marry);
        assert!(!left.married_on_mastodon);
        db.execute(
            "UPDATE nabmastodond_config SET spouse_pairing_state = 'proposed'",
            &[],
        )
        .await?;
        assert!(settings(&db).await?.married_on_mastodon);
        Ok(())
    }
}
