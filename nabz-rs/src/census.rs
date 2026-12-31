//! The count of the rabbits (1.20): how many rabbits run nabz. Only once its
//! owner said yes (table `nabz_census`, migration 0028 of nabweb-rs: the
//! question is asked once by the interface; nothing goes before), once a
//! day, at an instant drawn at random, nabz sends a small public event to
//! the first two public relays of the warren's table (`nabwarrend_relay`,
//! read even with the warren off): « a rabbit of nabz », its version and
//! its board, nothing else.
//!
//! The event is signed with a key of the day, derived from the key of the
//! rabbit and the date by HMAC ([`day_keys`]): its public key is the
//! identifier of the day, which nobody without the key of the rabbit ties
//! to the rabbit nor to the day before. Replaceable (kind [`KIND`]): a
//! relay keeps one event per rabbit and per day, however often it was sent.
//! It goes on a connection of its own, never the hub's links, never with a
//! proof of the key ([`Hub::publish_once`]). Nothing is written on the SD
//! card. See `docs/envois.md`.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use hmac::digest::FixedOutput;
use hmac::{Hmac, KeyInit, Mac};
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use nostr::prelude::*;
use serde::Serialize;
use sha2::Sha256;
use tokio::sync::watch;
use tokio_postgres::Client;
use zeroize::Zeroizing;

use crate::commands::health;
use crate::nostr_hub::{Hub, RelayUrl};
use crate::services::clock;

/// The kind of the event: replaceable (10000-19999), beside those of the
/// warren (10934, 10935).
pub const KIND: u16 = 10937;
/// Its tag `t`, which the relays index: what the counters ask for.
pub const TAG: &str = "nabz-census";
/// What the HMAC of the key of the day takes before the date: this use of
/// the key of the rabbit, apart from its signatures.
const LABEL: &[u8] = b"nabz census v1 ";
/// The relays that support it (NIP-40) forget the event after this long.
const EXPIRATION_S: u64 = 15 * 86_400;
/// The relays the event goes to: one may fail without losing the day.
const RELAYS: usize = 2;
/// The sends of a day, the first one included.
const TRIES: u32 = 3;
/// The first send never comes sooner than this after the start…
const AFTER_START: SignedDuration = SignedDuration::from_secs(60);
/// … nor later than this before midnight (UTC), nor a send again.
const BEFORE_MIDNIGHT: SignedDuration = SignedDuration::from_secs(120);
/// A send again, after a failure: between 20 and 60 minutes later.
const RETRY_S: std::ops::RangeInclusive<i64> = 20 * 60..=60 * 60;

/// What the event says (in this order, the format of `docs/envois.md`).
#[derive(Serialize)]
struct Content<'a> {
    v: u8,
    version: &'a str,
    board: &'a str,
}

/// The owner said yes. Not answered yet, no, or no table (a database not
/// migrated yet): no.
pub async fn enabled(db: &Client) -> bool {
    let answer = db
        .query_opt("SELECT answer FROM nabz_census WHERE id = 1", &[])
        .await
        .and_then(|row| row.map(|row| row.try_get::<_, Option<bool>>(0)).transpose());
    match answer {
        Ok(answer) => answer.flatten() == Some(true),
        Err(error) => {
            tracing::warn!(%error, "nabz_census");
            false
        }
    }
}

/// The day of `at`, in UTC: the same for every rabbit, whatever its zone.
fn day_of(at: Timestamp) -> Date {
    at.to_zoned(TimeZone::UTC).date()
}

/// The midnight (UTC) that ends the day of `now`.
fn next_midnight(now: Timestamp) -> Timestamp {
    day_of(now)
        .tomorrow()
        .and_then(|tomorrow| tomorrow.to_zoned(TimeZone::UTC))
        .map_or(Timestamp::MAX, |midnight| midnight.timestamp())
}

/// The key of the day `day` of the rabbit `rabbit`: HMAC-SHA256 of
/// [`LABEL`] and the date, keyed with its secret. None: not a valid key (a
/// chance of about 2^-128: the day is skipped).
pub fn day_keys(rabbit: &Keys, day: Date) -> Option<Keys> {
    let mut mac = Hmac::<Sha256>::new_from_slice(rabbit.secret_key().as_secret_bytes()).ok()?;
    mac.update(LABEL);
    mac.update(day.to_string().as_bytes());
    let mut seed = Zeroizing::new([0u8; 32]);
    // Straight into `seed`, wiped when dropped: no other copy of it here.
    FixedOutput::finalize_into(mac, (&mut *seed).into());
    SecretKey::from_slice(seed.as_slice()).ok().map(Keys::new)
}

/// The event of the rabbit `rabbit` sent at `at`, signed with the key of
/// its day: one instant for the date, the key, `created_at` and the
/// expiration (a midnight while sending changes nothing in it).
pub fn event(rabbit: &Keys, at: Timestamp, version: &str, board: &str) -> Result<Event> {
    let keys = day_keys(rabbit, day_of(at)).context("no key for this day")?;
    let created = nostr::types::Timestamp::from_secs(u64::try_from(at.as_second())?);
    let content = serde_json::to_string(&Content {
        v: 1,
        version,
        board,
    })?;
    Ok(EventBuilder::new(Kind::from(KIND), content)
        .tags([Tag::hashtag(TAG), Tag::expiration(created + EXPIRATION_S)])
        .custom_created_at(created)
        .finalize(&keys)?)
}

/// The board, as the event says it, from its model in the device tree.
fn board_of(model: Option<&str>) -> &'static str {
    match model {
        Some(model) if model.starts_with("Raspberry Pi Zero 2 W") => "zero-2-w",
        Some(model) if model.starts_with("Raspberry Pi Zero W") => "zero-w",
        _ => "other",
    }
}

/// The version the event says: that of this program if it is the one
/// installed (`/opt/nabz/VERSION`), else `dev` (a program put by hand, a
/// branch not published): a trial never counts for a published version.
fn version_of(binary: &'static str, installed: Option<&str>) -> &'static str {
    if installed.map(str::trim) == Some(binary) {
        binary
    } else {
        "dev"
    }
}

/// The instant of the first send of the day of `now`, drawn at random
/// between [`AFTER_START`] from now and [`BEFORE_MIDNIGHT`] (UTC); None:
/// too late for today.
fn draw(now: Timestamp, rng: &mut fastrand::Rng) -> Option<Timestamp> {
    let first = now.checked_add(AFTER_START).ok()?;
    let last = next_midnight(now).checked_sub(BEFORE_MIDNIGHT).ok()?;
    let span = last.as_second().checked_sub(first.as_second())?;
    if span < 0 {
        return None;
    }
    first
        .checked_add(SignedDuration::from_secs(rng.i64(0..=span)))
        .ok()
}

/// The instant of a send again after a failure at `now`, in [`RETRY_S`];
/// None: it would come too close to midnight (UTC).
fn retry_at(now: Timestamp, rng: &mut fastrand::Rng) -> Option<Timestamp> {
    let at = now
        .checked_add(SignedDuration::from_secs(rng.i64(RETRY_S)))
        .ok()?;
    let last = next_midnight(now).checked_sub(BEFORE_MIDNIGHT).ok()?;
    (at <= last).then_some(at)
}

/// The relays of the count: the first [`RELAYS`] public ones of the table
/// (none of the house: it would not be counted); none, nothing is sent.
fn chosen(relays: &[RelayUrl]) -> Vec<RelayUrl> {
    relays
        .iter()
        .filter(|url| !url.of_the_house())
        .take(RELAYS)
        .cloned()
        .collect()
}

/// Sends `event` to each of `relays` at once: true if one at least took it.
/// A relay that failed is logged by its number, with why.
async fn send(hub: &Hub, relays: &[RelayUrl], event: &Event) -> bool {
    let mut sends = tokio::task::JoinSet::new();
    for (index, url) in relays.iter().enumerate() {
        let (hub, url, event) = (hub.clone(), url.clone(), event.clone());
        sends.spawn(async move { (index + 1, hub.publish_once(&url, &event).await) });
    }
    let mut taken = false;
    while let Some(sent) = sends.join_next().await {
        match sent {
            Ok((_, Ok(()))) => taken = true,
            Ok((relay, Err(error))) => tracing::debug!(relay, "census: {error:#}"),
            Err(error) => tracing::debug!("census: {error}"),
        }
    }
    taken
}

/// The count of this rabbit: what it says of itself, and where it reads
/// the answer of its owner, its key and its relays.
struct Census {
    db: Arc<Client>,
    hub: Hub,
    version: &'static str,
    board: &'static str,
    /// The relays of the count among those of the table: [`chosen`] (the
    /// tests: the fake relays, which are of the house).
    pick: fn(&[RelayUrl]) -> Vec<RelayUrl>,
}

impl Census {
    /// The event to send at `now` and its relays; None when nothing goes:
    /// no yes of the owner (read now, before anything else: no key made, no
    /// address asked), no key of the rabbit, no public relay, or the table
    /// of the relays not read (logged: the service goes on).
    async fn prepare(&self, now: Timestamp) -> Option<(Event, Vec<RelayUrl>)> {
        if !enabled(&self.db).await {
            return None;
        }
        let Some(rabbit) = self.hub.keys() else {
            tracing::debug!("census: no key of the rabbit");
            return None;
        };
        let relays = match crate::warren::relays(&self.db).await {
            Ok(relays) => (self.pick)(&relays),
            Err(error) => {
                tracing::warn!("census: nabwarrend_relay: {error:#}");
                return None;
            }
        };
        if relays.is_empty() {
            tracing::debug!("census: no public relay");
            return None;
        }
        match event(&rabbit, now, self.version, self.board) {
            Ok(event) => Some((event, relays)),
            Err(error) => {
                tracing::debug!("census: {error:#}");
                None
            }
        }
    }

    /// The count of the day of `at` (UTC), first at `at`, by the wall clock
    /// `now`. Nothing to send yet (no yes, no key, no relay): asked again at
    /// an instant drawn in the rest of the day, so that a yes given after
    /// `at` still counts today. Sent, but no relay took it: again later,
    /// [`TRIES`] sends in all. Once the day is over (a long sleep, a clock
    /// set again), nothing more: the next one is drawn.
    async fn count(&self, mut at: Timestamp, now: impl Fn() -> Timestamp, rng: &mut fastrand::Rng) {
        let day = day_of(at);
        let mut tries = 0;
        loop {
            clock::sleep_until_wall(at, &now).await;
            let woken = now();
            if day_of(woken) != day {
                return;
            }
            let next = match self.prepare(woken).await {
                None => draw(woken, rng),
                Some((event, relays)) => {
                    if send(&self.hub, &relays, &event).await {
                        tracing::info!("census: counted today");
                        return;
                    }
                    tries += 1;
                    if tries < TRIES {
                        retry_at(now(), rng)
                    } else {
                        None
                    }
                }
            };
            let Some(next) = next else {
                if tries > 0 {
                    tracing::info!("census: not counted today (no relay took it)");
                }
                return;
            };
            at = next;
        }
    }

    /// Counts the rabbit each day, by the wall clock `now`: an instant drawn
    /// in the rest of the day, then at midnight (UTC) the next day. Never
    /// returns.
    async fn days(&self, now: impl Fn() -> Timestamp, rng: &mut fastrand::Rng) {
        loop {
            let today = now();
            if let Some(at) = draw(today, rng) {
                self.count(at, &now, rng).await;
            }
            clock::sleep_until_wall(next_midnight(today), &now).await;
        }
    }
}

/// Counts the rabbit once a day, once its clock is right (the date of the
/// key, the instant drawn), with the yes of its owner read before each
/// send (no reload needed).
pub async fn run(db: Arc<Client>, hub: Hub, mut reload: watch::Receiver<()>) -> Result<()> {
    while !clock::wait_synchronized(&mut reload, clock::synchronized_since_boot).await? {}
    let (version, board) = tokio::task::spawn_blocking(|| {
        let root = Path::new("/");
        (
            version_of(
                env!("CARGO_PKG_VERSION"),
                health::installed_version(root).as_deref(),
            ),
            board_of(health::board(root).as_deref()),
        )
    })
    .await?;
    let census = Census {
        db,
        hub,
        version,
        board,
        pick: chosen,
    };
    census.days(Timestamp::now, &mut fastrand::Rng::new()).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nostr_hub::tests::FakeRelay;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap_or_else(|_| unreachable!("{text}"))
    }

    fn day(text: &str) -> Date {
        text.parse().unwrap_or_else(|_| unreachable!("{text}"))
    }

    fn a_rabbit() -> Keys {
        Keys::parse(&"7f".repeat(32)).unwrap_or_else(|_| unreachable!())
    }

    /// The key of the day: HMAC-SHA256 of the label and the date, keyed
    /// with the secret of the rabbit (the values of Python's `hmac`); the
    /// same all the day, another the next day, another for another rabbit,
    /// never the key of the rabbit.
    #[test]
    fn keys_of_the_days() -> Result<()> {
        let rabbit = a_rabbit();
        let monday = day_keys(&rabbit, day("2027-01-04")).context("key")?;
        assert_eq!(
            monday.secret_key().to_secret_hex(),
            "9a46929dfba3a2581e3ab3e4354cb89cfa312e049dc83038011ae7f5cee2edc8"
        );
        let tuesday = day_keys(&rabbit, day("2027-01-05")).context("key")?;
        assert_eq!(
            tuesday.secret_key().to_secret_hex(),
            "66f86c863bc95f13f8ca32c3990b0a6764d9322bfdae2221a4ec13a11694ed12"
        );
        let other = day_keys(&Keys::generate(), day("2027-01-04")).context("key")?;
        assert_ne!(monday.public_key(), other.public_key());
        assert_ne!(monday.public_key(), rabbit.public_key());
        // Two rabbits restored from one backup: one key, counted as one.
        let clone = day_keys(&a_rabbit(), day("2027-01-04")).context("key")?;
        assert_eq!(monday.public_key(), clone.public_key());
        Ok(())
    }

    /// The event exactly: its kind, its tags, its content byte for byte,
    /// signed by the key of its day; one second either side of midnight,
    /// two days, two keys, each event its own.
    #[test]
    fn the_event() -> Result<()> {
        let rabbit = a_rabbit();
        let sent = event(&rabbit, at("2027-01-04T23:59:59Z"), "1.20.0", "zero-w")?;
        sent.verify()?;
        assert_eq!(sent.kind, Kind::from(10937));
        assert_eq!(
            sent.content,
            r#"{"v":1,"version":"1.20.0","board":"zero-w"}"#
        );
        let created = at("2027-01-04T23:59:59Z").as_second();
        assert_eq!(i64::try_from(sent.created_at.as_secs())?, created);
        let tags: Vec<Vec<String>> = sent
            .tags
            .iter()
            .map(|tag| tag.as_slice().to_vec())
            .collect();
        assert_eq!(
            tags,
            [
                vec!["t".to_owned(), "nabz-census".to_owned()],
                vec!["expiration".to_owned(), (created + 1_296_000).to_string()],
            ]
        );
        let monday = day_keys(&rabbit, day("2027-01-04")).context("key")?;
        assert_eq!(sent.pubkey, monday.public_key());
        let after = event(&rabbit, at("2027-01-05T00:00:00Z"), "1.20.0", "zero-w")?;
        let tuesday = day_keys(&rabbit, day("2027-01-05")).context("key")?;
        assert_eq!(after.pubkey, tuesday.public_key());
        // Far under the bounds of the relays and of the counters.
        assert!(ClientMessage::event(sent).as_json().len() < 600);
        Ok(())
    }

    #[test]
    fn boards() {
        assert_eq!(board_of(Some("Raspberry Pi Zero 2 W Rev 1.0")), "zero-2-w");
        assert_eq!(board_of(Some("Raspberry Pi Zero W Rev 1.1")), "zero-w");
        assert_eq!(board_of(Some("Raspberry Pi 3 Model B Rev 1.2")), "other");
        assert_eq!(board_of(Some("Raspberry Pi Zero Rev 1.3")), "other");
        // A PC: no device tree.
        assert_eq!(board_of(None), "other");
    }

    #[test]
    fn versions() {
        assert_eq!(version_of("1.20.0", Some("1.20.0")), "1.20.0");
        assert_eq!(version_of("1.20.0", Some("1.20.0\r\n")), "1.20.0");
        assert_eq!(version_of("1.20.0", Some("1.19.0")), "dev");
        assert_eq!(version_of("1.20.0", Some("")), "dev");
        assert_eq!(version_of("1.20.0", None), "dev");
    }

    /// The instant drawn: in the day, a minute after now at the soonest,
    /// two minutes before midnight at the latest; none too late.
    #[test]
    fn instants_drawn() {
        let mut rng = fastrand::Rng::with_seed(7);
        let now = at("2027-01-04T10:00:00Z");
        let (first, last) = (at("2027-01-04T10:01:00Z"), at("2027-01-04T23:58:00Z"));
        for _ in 0..1000 {
            let drawn = draw(now, &mut rng).unwrap_or_else(|| unreachable!());
            assert!(first <= drawn && drawn <= last, "{drawn}");
        }
        // The window down to one instant, then empty.
        assert_eq!(
            draw(at("2027-01-04T23:57:00Z"), &mut rng),
            Some(at("2027-01-04T23:58:00Z"))
        );
        assert_eq!(draw(at("2027-01-04T23:57:01Z"), &mut rng), None);
        assert_eq!(draw(at("2027-01-04T23:59:59Z"), &mut rng), None);
        // Just after midnight: the whole new day.
        assert!(draw(at("2027-01-05T00:00:00Z"), &mut rng).is_some());
        assert_eq!(
            next_midnight(at("2027-01-04T23:59:59Z")),
            at("2027-01-05T00:00:00Z")
        );
        assert_eq!(
            next_midnight(at("2027-01-05T00:00:00Z")),
            at("2027-01-06T00:00:00Z")
        );
        // The day of the instant drawn is the day the event says (UTC).
        assert_eq!(day_of(at("2027-01-04T23:30:00-05:00")), day("2027-01-05"));
    }

    /// A send again comes 20 to 60 minutes later, never too near midnight.
    #[test]
    fn sends_again() {
        let mut rng = fastrand::Rng::with_seed(7);
        for _ in 0..1000 {
            let now = at("2027-01-04T12:00:00Z");
            let again = retry_at(now, &mut rng).unwrap_or_else(|| unreachable!());
            assert!(at("2027-01-04T12:20:00Z") <= again && again <= at("2027-01-04T13:00:00Z"));
        }
        assert_eq!(retry_at(at("2027-01-04T23:38:01Z"), &mut rng), None);
    }

    /// The first two public relays, in the order of the table: none of the
    /// house; none at all, nothing.
    #[test]
    fn relays_chosen() {
        let urls = |list: &[&str]| -> Vec<RelayUrl> {
            list.iter().filter_map(|url| RelayUrl::parse(url)).collect()
        };
        assert_eq!(
            chosen(&urls(&[
                "ws://relais.local:7777",
                "wss://nos.lol",
                "wss://relay.example.org",
                "wss://nostr.mom"
            ])),
            urls(&["wss://nos.lol", "wss://relay.example.org"])
        );
        assert_eq!(chosen(&urls(&["wss://nos.lol"])), urls(&["wss://nos.lol"]));
        assert!(chosen(&urls(&["ws://relais.local:7777", "wss://192.0.2.1.local"])).is_empty());
        assert!(chosen(&[]).is_empty());
    }

    /// Both relays at once: one that takes the event is enough; both that
    /// refuse, the send failed.
    #[tokio::test]
    async fn one_relay_is_enough() -> Result<()> {
        let (mut a, mut b) = (
            FakeRelay::start(usize::MAX).await?,
            FakeRelay::start(usize::MAX).await?,
        );
        let hub = Hub::new()?;
        let relays = vec![a.url.clone(), b.url.clone()];
        let sent = event(&a_rabbit(), Timestamp::now(), "dev", "other")?;
        for taken in [[false, true], [false, false]] {
            let answers = async {
                for (relay, taken) in [(&mut a, taken[0]), (&mut b, taken[1])] {
                    assert_eq!(relay.next().await?, "+");
                    assert!(relay.next().await?.contains(&sent.id.to_hex()));
                    relay.say.send(format!(
                        r#"["OK","{}",{taken},"blocked: not here"]"#,
                        sent.id
                    ))?;
                }
                anyhow::Ok(())
            };
            let (result, answered) = tokio::join!(send(&hub, &relays, &sent), answers);
            answered?;
            assert_eq!(result, taken.contains(&true));
            for relay in [&mut a, &mut b] {
                assert_eq!(relay.next().await?, "");
            }
        }
        Ok(())
    }

    /// Nothing without the yes of the owner: not answered (the default of a
    /// new database), no, no table. Yes: the event of now for the first two
    /// public relays of the table (those of 0006, never reached here); none
    /// with only a relay of the house, nor without the key of the rabbit.
    #[tokio::test]
    #[ignore = "PostgreSQL: nabweb-rs/test-web.sh"]
    async fn nothing_without_a_yes_postgres() -> Result<()> {
        let db = Arc::new(crate::testdb::scratch_database("nabz_census").await?);
        let hub = Hub::new()?;
        let rabbit = Keys::generate();
        hub.set_keys(&rabbit);
        let census = Census {
            db: Arc::clone(&db),
            hub,
            version: "1.20.0",
            board: "zero-w",
            pick: chosen,
        };
        let now = Timestamp::now();
        assert!(!enabled(&db).await);
        assert!(census.prepare(now).await.is_none());
        db.execute("UPDATE nabz_census SET answer = false", &[])
            .await?;
        assert!(census.prepare(now).await.is_none());
        db.execute("UPDATE nabz_census SET answer = true", &[])
            .await?;
        assert!(enabled(&db).await);
        let (sent, relays) = census.prepare(now).await.context("nothing to send")?;
        let names: Vec<String> = relays.iter().map(ToString::to_string).collect();
        assert_eq!(names, ["wss://nos.lol", "wss://relay.primal.net"]);
        // The same event (its id covers key, instant, tags and content); the
        // signatures differ, BIP-340 draws a fresh nonce each time.
        assert_eq!(sent.id, event(&rabbit, now, "1.20.0", "zero-w")?.id);
        sent.verify()?;
        let without_key = Census {
            db: Arc::clone(&db),
            hub: Hub::new()?,
            version: "1.20.0",
            board: "zero-w",
            pick: chosen,
        };
        assert!(without_key.prepare(now).await.is_none());
        db.batch_execute(
            "DELETE FROM nabwarrend_relay; \
             INSERT INTO nabwarrend_relay (url) VALUES ('ws://relais.local:7777')",
        )
        .await?;
        assert!(census.prepare(now).await.is_none());
        db.execute("DELETE FROM nabz_census", &[]).await?;
        assert!(!enabled(&db).await);
        db.execute("DROP TABLE nabz_census", &[]).await?;
        assert!(!enabled(&db).await);
        Ok(())
    }

    /// A wall clock in paused time: `start`, then the time of tokio, put
    /// forward by `jump` (a clock set again).
    struct Wall {
        start: Timestamp,
        since: tokio::time::Instant,
        jump: std::cell::Cell<SignedDuration>,
    }

    impl Wall {
        fn starting(start: &str) -> Wall {
            Wall {
                start: at(start),
                since: tokio::time::Instant::now(),
                jump: std::cell::Cell::new(SignedDuration::ZERO),
            }
        }

        fn now(&self) -> Timestamp {
            self.start
                .checked_add(self.since.elapsed())
                .and_then(|now| now.checked_add(self.jump.get()))
                .unwrap_or(Timestamp::MAX)
        }
    }

    /// The count of a rabbit, in the scratch database `name`, to `relay`
    /// alone; its owner said yes.
    async fn counting(name: &str, relay: &FakeRelay) -> Result<Census> {
        let db = Arc::new(crate::testdb::scratch_database(name).await?);
        db.batch_execute("UPDATE nabz_census SET answer = true; DELETE FROM nabwarrend_relay")
            .await?;
        db.execute(
            "INSERT INTO nabwarrend_relay (url) VALUES ($1)",
            &[&relay.url.to_string()],
        )
        .await?;
        let hub = Hub::new()?;
        hub.set_keys(&a_rabbit());
        Ok(Census {
            db,
            hub,
            version: "1.20.0",
            board: "zero-w",
            pick: |relays| relays.to_vec(),
        })
    }

    /// The next event sent to `relay` (the connection and the close before
    /// it passed over), answered `taken`; None: the relay stopped.
    async fn answered(relay: &mut FakeRelay, taken: bool) -> Option<Event> {
        while let Some(text) = relay.wait().await {
            if let Ok(ClientMessage::Event(event)) = ClientMessage::from_json(&text) {
                let ok = format!(r#"["OK","{}",{taken},"blocked: not today"]"#, event.id);
                relay.say.send(ok).ok()?;
                return Some(event.into_owned());
            }
        }
        None
    }

    /// No connection more to `relay` (time paused: the wait of
    /// [`FakeRelay::next`] is over at once).
    async fn no_more_connection(relay: &mut FakeRelay) {
        while let Ok(text) = relay.next().await {
            assert_ne!(text, "+", "one connection more");
        }
    }

    /// The count of a day, `relay` answering `answers` in turn (then
    /// nothing); the events sent.
    async fn count_answered(
        census: &Census,
        wall: &Wall,
        relay: &mut FakeRelay,
        answers: &[bool],
    ) -> Vec<Event> {
        let mut events = Vec::new();
        let script = async {
            for taken in answers {
                events.extend(answered(relay, *taken).await);
            }
            std::future::pending::<()>().await;
        };
        let mut rng = fastrand::Rng::with_seed(7);
        tokio::select! {
            () = census.count(at("2027-01-04T10:30:00Z"), || wall.now(), &mut rng) => {}
            () = script => {}
        }
        events
    }

    /// Refused twice, taken the third time: three sends of the same event
    /// of the day, 20 to 60 minutes apart; refused three times, given up.
    /// No connection after either.
    #[tokio::test(start_paused = true)]
    #[ignore = "PostgreSQL: nabweb-rs/test-web.sh"]
    async fn sends_again_then_gives_up_postgres() -> Result<()> {
        let mut relay = FakeRelay::start(usize::MAX).await?;
        let census = counting("nabz_census_tries", &relay).await?;
        let monday = day_keys(&a_rabbit(), day("2027-01-04")).context("key")?;
        for answers in [[false, false, true], [false, false, false]] {
            let wall = Wall::starting("2027-01-04T10:00:00Z");
            let events = count_answered(&census, &wall, &mut relay, &answers).await;
            assert_eq!(events.len(), 3);
            assert!(events.iter().all(|sent| sent.pubkey == monday.public_key()));
            assert_eq!(
                events[0].created_at.as_secs(),
                at("2027-01-04T10:30:00Z").as_second().cast_unsigned()
            );
            for pair in events.windows(2) {
                let apart = pair[1].created_at.as_secs() - pair[0].created_at.as_secs();
                assert!((20 * 60..=60 * 60 + 60).contains(&apart), "{apart}");
            }
            no_more_connection(&mut relay).await;
        }
        Ok(())
    }

    /// The answer turned to no after a refusal: no connection any more that
    /// day. The day over while waiting for a send again (a clock set
    /// again): nothing sent.
    #[tokio::test(start_paused = true)]
    #[ignore = "PostgreSQL: nabweb-rs/test-web.sh"]
    async fn stops_on_a_no_or_a_new_day_postgres() -> Result<()> {
        let mut relay = FakeRelay::start(usize::MAX).await?;
        let census = counting("nabz_census_stops", &relay).await?;
        let mut rng = fastrand::Rng::with_seed(7);
        for no in [true, false] {
            let wall = Wall::starting("2027-01-04T10:00:00Z");
            let mut events = Vec::new();
            let script = async {
                events.extend(answered(&mut relay, false).await);
                if no {
                    census
                        .db
                        .execute("UPDATE nabz_census SET answer = false", &[])
                        .await?;
                } else {
                    wall.jump.set(SignedDuration::from_hours(24));
                }
                std::future::pending::<()>().await;
                anyhow::Ok(())
            };
            tokio::select! {
                () = census.count(at("2027-01-04T10:30:00Z"), || wall.now(), &mut rng) => {}
                done = script => done?,
            }
            assert_eq!(events.len(), 1);
            no_more_connection(&mut relay).await;
            census
                .db
                .execute("UPDATE nabz_census SET answer = true", &[])
                .await?;
        }
        Ok(())
    }

    /// A yes given after the instant drawn still counts that day; the table
    /// of the relays gone (a passing error): nothing sent, the count over
    /// at the end of the day all the same.
    #[tokio::test(start_paused = true)]
    #[ignore = "PostgreSQL: nabweb-rs/test-web.sh"]
    async fn a_late_yes_and_a_missing_table_postgres() -> Result<()> {
        let mut relay = FakeRelay::start(usize::MAX).await?;
        let census = counting("nabz_census_late", &relay).await?;
        census
            .db
            .execute("UPDATE nabz_census SET answer = NULL", &[])
            .await?;
        let wall = Wall::starting("2027-01-04T10:00:00Z");
        let mut events = Vec::new();
        let script = async {
            // By minutes: time paused moves to the next timer whenever the
            // runtime waits for PostgreSQL, so one timer of an hour would
            // pass during the check of 10:30 itself.
            while wall.now() < at("2027-01-04T11:00:00Z") {
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            }
            census
                .db
                .execute("UPDATE nabz_census SET answer = true", &[])
                .await?;
            events.extend(answered(&mut relay, true).await);
            std::future::pending::<()>().await;
            anyhow::Ok(())
        };
        let mut rng = fastrand::Rng::with_seed(7);
        tokio::select! {
            () = census.count(at("2027-01-04T10:30:00Z"), || wall.now(), &mut rng) => {}
            done = script => done?,
        }
        assert_eq!(events.len(), 1);
        let sent = events[0].created_at.as_secs();
        // Not at 10:30 (not answered then): at an instant drawn after it.
        assert!(sent > at("2027-01-04T10:30:00Z").as_second().cast_unsigned());
        assert!(sent < at("2027-01-05T00:00:00Z").as_second().cast_unsigned());
        no_more_connection(&mut relay).await;
        census
            .db
            .execute("DROP TABLE nabwarrend_relay", &[])
            .await?;
        assert!(census.prepare(wall.now()).await.is_none());
        let wall = Wall::starting("2027-01-05T10:00:00Z");
        census
            .count(at("2027-01-05T10:30:00Z"), || wall.now(), &mut rng)
            .await;
        assert_eq!(day_of(wall.now()), day("2027-01-05"));
        no_more_connection(&mut relay).await;
        Ok(())
    }

    /// Day after day: one send a day (UTC), at an instant of its own, with
    /// the key of its day; none the day the service starts too late (two
    /// minutes before midnight).
    #[tokio::test(start_paused = true)]
    #[ignore = "PostgreSQL: nabweb-rs/test-web.sh"]
    async fn once_a_day_postgres() -> Result<()> {
        let mut relay = FakeRelay::start(usize::MAX).await?;
        let census = counting("nabz_census_days", &relay).await?;
        let wall = Wall::starting("2027-01-04T23:57:30Z");
        let mut events = Vec::new();
        let script = async {
            for _ in 0..3 {
                events.extend(answered(&mut relay, true).await);
            }
        };
        let mut rng = fastrand::Rng::with_seed(7);
        tokio::select! {
            () = census.days(|| wall.now(), &mut rng) => {}
            () = script => {}
        }
        let days: Vec<Date> = events
            .iter()
            .map(|sent| {
                let created = i64::try_from(sent.created_at.as_secs()).unwrap_or(i64::MAX);
                day_of(Timestamp::from_second(created).unwrap_or(Timestamp::MAX))
            })
            .collect();
        assert_eq!(
            days,
            [day("2027-01-05"), day("2027-01-06"), day("2027-01-07")]
        );
        for (sent, date) in events.iter().zip(days) {
            let keys = day_keys(&a_rabbit(), date).context("key")?;
            assert_eq!(sent.pubkey, keys.public_key());
        }
        Ok(())
    }
}
