//! The people allowed in the warren row (« Personnes autorisées à écrire au
//! lapin »), who write to the rabbit from a Nostr application: their
//! commands (`crate::commands`, as on Telegram), the ears (sent to the
//! warren, as if moved by hand), a text said aloud; and the rabbit's
//! answers, in the same private messages. New in 1.7: in 1.4 to 1.6 the
//! warren read these messages itself, and never answered.
//!
//! - [`postbox`]: their messages, their relays, the answers (pure); the
//!   rabbit as their commands see it is the one of every channel
//!   (`commands::world::RealRabbit`).
//!
//! The service runs while the warren row is on and somebody is allowed:
//! the relays of the row, plus a few of each person's (where she reads her
//! messages), with the key of the rabbit given to the hub by `main.rs`. An
//! answer goes to the relays of its person only (the rabbit's while hers
//! are unknown): the others never see who the rabbit writes to.
//! Two levels: the box « Peut redémarrer et éteindre le lapin » of each
//! person (`nabwarrend_human.admin`). Privacy: no text of a message nor of
//! an answer in the logs, nor in the database; the conversations (a
//! question waiting for its « OUI ») live in memory only. A stranger's
//! message (NIP-17: a NIP-04 one never comes in, see [`admit`]) is logged
//! with the beginning of her key, a line every ten minutes at most.
//!
//! The day before a message a person scheduled (`/programmer`), if its
//! voice is not ready, the service warns her ([`Session::warn`]).

pub mod postbox;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use nostr::prelude::*;
use tokio::sync::watch;
use tokio_postgres::Client;
use zeroize::Zeroizing;

use crate::commands::desk::Input;
use crate::commands::world::{Common, RealRabbit};
use crate::commands::{Channel, Desk, WARN_EVERY};
use crate::nabd::Nabd;
use crate::nostr_hub::letters::{Format, KIND_ENCRYPTED_DM, KIND_GIFT_WRAP, MAX_WRAP, People};
use crate::nostr_hub::profile::KIND_MESSAGE_RELAYS;
use crate::nostr_hub::{self, Admit, Hub, Incoming, RelayUrl, now};
use crate::services::{clock, data_path, wait_or_reload};
use postbox::{Person, Postbox};

/// The clock of the service: events lost, the clock gone back.
const TICK: Duration = Duration::from_secs(5);
/// A stored event refused for want of budget, or lost: the relays are
/// asked again for them after this long.
const ASK_AGAIN: Duration = Duration::from_secs(30);
/// The most tags of an event read (a list of relays has one a relay).
const MAX_TAGS: usize = 32;
/// A stranger is named in the log at most once in this long (her other
/// messages are counted in the next line).
const STRANGER_LOG_EVERY: Duration = Duration::from_secs(600);
/// The most strangers named in [`STRANGER_LOG_EVERY`]: the others are only
/// counted (throwaway keys by the hundred would fill the journal).
const STRANGERS_NAMED: usize = 8;
/// The characters of the key of a stranger in the log (`npub1` and seven
/// more): enough to know her again, not her whole key.
const STRANGER_KEY_CHARS: usize = 12;

/// The log of the messages of strangers: who wrote to the rabbit without
/// being allowed (to allow her, or not). A new key is named at once, so
/// that the person to allow is not hidden by another writing in a loop;
/// each key once in [`STRANGER_LOG_EVERY`], [`STRANGERS_NAMED`] at most.
#[derive(Debug, Default)]
struct StrangerLog {
    /// The keys named in the last [`STRANGER_LOG_EVERY`], and when.
    named: Vec<(PublicKey, Instant)>,
    /// The messages not logged since the previous line.
    others: u32,
}

impl StrangerLog {
    /// A message of the stranger `key` at `now`: Some(the others not
    /// logged since the previous line) if this one is logged.
    fn note(&mut self, key: &PublicKey, now: Instant) -> Option<u32> {
        self.named
            .retain(|(_, at)| now.saturating_duration_since(*at) < STRANGER_LOG_EVERY);
        if self.named.len() >= STRANGERS_NAMED || self.named.iter().any(|(named, _)| named == key) {
            self.others = self.others.saturating_add(1);
            return None;
        }
        self.named.push((*key, now));
        Some(std::mem::take(&mut self.others))
    }
}

/// The beginning of the key `key` for the log ([`STRANGER_KEY_CHARS`]).
fn key_start(key: &PublicKey) -> String {
    key.to_bech32()
        .map(|npub| npub.chars().take(STRANGER_KEY_CHARS).collect())
        .unwrap_or_default()
}

/// Whom the warning of a message scheduled by `asked_by` goes to: the
/// person of that key, if she is still allowed (removed since: nobody, her
/// message is said all the same).
fn warned(postbox: &Postbox, asked_by: &str) -> Option<PublicKey> {
    let key = asked_by.strip_prefix(Channel::Nostr.asked_by_prefix())?;
    let key = PublicKey::from_hex(key).ok()?;
    postbox.is_allowed(&key).then_some(key)
}

/// What the service takes from the relays, checked as it arrives: the
/// gift wraps within their size (anyone's: a throwaway key), the NIP-04
/// messages and the lists of relays of the people allowed only (a
/// stranger's never waits in the queue).
pub(crate) fn admit(people: People) -> Admit {
    Arc::new(move |event| {
        event.tags.len() <= MAX_TAGS
            && event.content.len() <= MAX_WRAP
            && match event.kind.as_u16() {
                KIND_GIFT_WRAP => true,
                KIND_ENCRYPTED_DM | KIND_MESSAGE_RELAYS => people.contains(&event.pubkey),
                _ => false,
            }
    })
}

/// The settings of the warren row this service reads.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Settings {
    enabled: bool,
    speak_messages: bool,
    relays: Vec<RelayUrl>,
    people: BTreeMap<PublicKey, Person>,
}

impl Settings {
    /// Is there anything to do (the row on, somebody allowed)?
    fn active(&self) -> bool {
        self.enabled && !self.people.is_empty()
    }
}

async fn settings(db: &Client) -> Result<Settings> {
    let row = db
        .query_one(
            "SELECT enabled, speak_messages FROM nabwarrend_config WHERE id = 1",
            &[],
        )
        .await?;
    let people = db
        .query(
            "SELECT public_key, admin, dm_format FROM nabwarrend_human",
            &[],
        )
        .await?
        .iter()
        .filter_map(|row| {
            let key = PublicKey::from_hex(row.try_get::<_, &str>(0).ok()?).ok()?;
            let format = Format::from_name(row.try_get(2).ok()?).unwrap_or(Format::Nip17);
            Some((
                key,
                Person {
                    admin: row.try_get(1).ok()?,
                    format,
                },
            ))
        })
        .collect();
    Ok(Settings {
        enabled: row.try_get(0)?,
        speak_messages: row.try_get(1)?,
        relays: crate::warren::relays(db).await?,
        people,
    })
}

/// The service while the row has it run.
struct Session {
    postbox: Postbox,
    world: RealRabbit,
    nostr: nostr_hub::Client,
    settings: Settings,
    /// The relays are asked again for the stored events at this time.
    ask_again_at: Option<Instant>,
    strangers: StrangerLog,
}

impl Session {
    fn open(mut world: RealRabbit, hub: &Hub, keys: Keys, settings: Settings) -> Session {
        let started = now();
        let mut postbox = Postbox::new(keys, started, hub.budget());
        postbox.set_people(settings.people.clone(), started);
        let nostr = hub.client("people", admit(postbox.people()));
        nostr.subscribe(postbox.subscriptions());
        nostr.set_relays(postbox.relays(&settings.relays));
        world.says_texts = settings.speak_messages;
        Session {
            postbox,
            world,
            nostr,
            settings,
            ask_again_at: None,
            strangers: StrangerLog::default(),
        }
    }

    /// The settings changed.
    fn update(&mut self, settings: Settings, desk: &mut Desk<PublicKey>) {
        if settings.people != self.settings.people {
            self.postbox.set_people(settings.people.clone(), now());
            let postbox = &self.postbox;
            desk.retain(|key| postbox.is_allowed(key));
            self.nostr.subscribe(self.postbox.subscriptions());
        }
        self.world.says_texts = settings.speak_messages;
        self.settings = settings;
        self.nostr
            .set_relays(self.postbox.relays(&self.settings.relays));
    }

    async fn received(&mut self, event: &Event, desk: &mut Desk<PublicKey>) -> Result<()> {
        match self.postbox.received(event, now()) {
            Ok(Some(letter)) => {
                if self.postbox.learn_format(&letter.author, letter.format) {
                    self.world
                        .db
                        .execute(
                            "UPDATE nabwarrend_human SET dm_format = $1 \
                             WHERE public_key = $2 AND dm_format <> $1",
                            &[&letter.format.as_str(), &letter.author.to_hex()],
                        )
                        .await?;
                }
                let admin = self.postbox.is_admin(&letter.author);
                let text = Zeroizing::new(letter.text);
                let reply = desk
                    .handle(&mut self.world, &letter.author, admin, Input::Text(&text))
                    .await;
                if let Some(reply) = reply {
                    self.send(&letter.author, &Zeroizing::new(reply.nostr_text()));
                }
            }
            // The relays of a person: connected from now on.
            Ok(None) => self
                .nostr
                .set_relays(self.postbox.relays(&self.settings.relays)),
            Err(refusal) => {
                if refusal == nostr_hub::gate::Refusal::Flood {
                    self.ask_again_at
                        .get_or_insert_with(|| Instant::now() + ASK_AGAIN);
                }
                match self.postbox.take_stranger() {
                    Some(sender) => {
                        if let Some(others) = self.strangers.note(&sender, Instant::now()) {
                            tracing::info!(
                                sender = %key_start(&sender),
                                others,
                                "people: message ignored: unknown sender"
                            );
                        }
                    }
                    None => tracing::debug!(?refusal, "people: event refused"),
                }
            }
        }
        Ok(())
    }

    /// Writes `text` to `person`, on her relays: whether it was (not
    /// beyond the answers of the hour).
    fn send(&mut self, person: &PublicKey, text: &str) -> bool {
        match self.postbox.answer(person, text, now()) {
            Some(answer) => {
                self.nostr.publish_on(
                    &answer,
                    &self.postbox.relays_for(person, &self.settings.relays),
                );
                true
            }
            None => {
                tracing::debug!("people: an answer was not sent (too many)");
                false
            }
        }
    }

    /// Warns the people whose scheduled message has no voice ready the day
    /// before (`scheduled::warnings_due`), the voices in `folder`: a
    /// warning not sent (too many answers this hour) is tried again later;
    /// to a person removed since, none.
    async fn warn(&mut self, folder: &Path) {
        let db = Arc::clone(&self.world.db);
        let zone = crate::services::rabbit_zone();
        let prefix = Channel::Nostr.asked_by_prefix();
        for warning in
            crate::scheduled::warnings_due(&db, prefix, jiff::Timestamp::now(), folder).await
        {
            let id = warning.message.id;
            let done = match warned(&self.postbox, &warning.asked_by) {
                Some(person) => {
                    let text = crate::commands::warning(&warning.message, &zone);
                    let sent = self.send(&person, &Zeroizing::new(text));
                    if sent {
                        tracing::info!(id, "people: warning sent");
                    } else {
                        tracing::info!(id, "people: warning not sent, tried again later");
                    }
                    sent
                }
                None => {
                    tracing::debug!(id, "people: warning: person removed");
                    true
                }
            };
            if done {
                crate::scheduled::warned(&db, id).await;
            }
        }
    }

    fn tick(&mut self, started: u64) {
        // The clock went back before the start: the subscriptions with it.
        let now = now();
        if now < started {
            self.postbox.clock_back(now);
            self.nostr.subscribe(self.postbox.subscriptions());
        }
        if self.nostr.take_lost() {
            self.ask_again_at
                .get_or_insert_with(|| Instant::now() + ASK_AGAIN);
        }
        if self.ask_again_at.is_some_and(|at| Instant::now() >= at) {
            self.ask_again_at = None;
            self.nostr.ask_again();
        }
    }

    /// Runs until the row stops the service (Ok).
    async fn run(
        &mut self,
        desk: &mut Desk<PublicKey>,
        reload: &mut watch::Receiver<()>,
    ) -> Result<()> {
        let started = now();
        let mut tick = tokio::time::interval(TICK);
        let mut warn = tokio::time::interval(WARN_EVERY);
        warn.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let voices = data_path(nabvoices::VOICES_DIR);
        loop {
            tokio::select! {
                received = self.nostr.recv() => match received {
                    Some(Incoming::Event(event)) => self.received(&event, desk).await?,
                    Some(Incoming::Ready(_)) => {}
                    None => bail!("relays stopped"),
                },
                _ = tick.tick() => self.tick(started),
                _ = warn.tick() => self.warn(&voices).await,
                changed = reload.changed() => {
                    changed?;
                    let settings = settings(&self.world.db).await?;
                    if !settings.active() {
                        return Ok(());
                    }
                    self.update(settings, desk);
                }
            }
        }
    }
}

/// The service: idle while the warren row is off or nobody is allowed;
/// else reads the messages of the people allowed and answers them. The
/// conversations outlive a session (the row switched off and on), not
/// nabz.
pub async fn run(
    db: Arc<Client>,
    nabd: Arc<Nabd>,
    nabd_state: watch::Receiver<Option<String>>,
    hub: Hub,
    common: Common,
    mut reload: watch::Receiver<()>,
) -> Result<()> {
    let mut desk = Desk::new(Channel::Nostr);
    loop {
        let current = settings(&db).await?;
        if !current.active() {
            wait_or_reload(&mut reload, None).await?;
            continue;
        }
        // The dates of the messages need the time of the network.
        if !clock::synchronized_since_boot()
            && !clock::wait_synchronized(&mut reload, clock::synchronized_since_boot).await?
        {
            continue;
        }
        let Some(keys) = hub.keys() else {
            tracing::warn!("people: no key of the rabbit");
            wait_or_reload(&mut reload, None).await?;
            continue;
        };
        let rabbit = RealRabbit::new(
            Arc::clone(&db),
            Arc::clone(&nabd),
            nabd_state.clone(),
            common.clone(),
        )?;
        let mut session = Session::open(rabbit, &hub, keys, current);
        let postbox = &session.postbox;
        desk.retain(|key| postbox.is_allowed(key));
        tracing::info!(people = session.settings.people.len(), "people started");
        session.run(&mut desk, &mut reload).await?;
        tracing::info!("people stopped");
    }
}

#[cfg(test)]
mod tests;
