//! Non-regression of the warren on the wire: events written by nabz 1.4.0
//! (`vecteurs-1.4.0.json`, fixed test keys, fixed dates) are read again by
//! the code of today, and what it writes in the same scenario must be the
//! same once decrypted: kinds, authors, dates, tags and clear contents (the
//! ciphertexts differ: NIP-44 draws a nonce each time). A rabbit of today
//! marries and talks with a rabbit of 1.4.0. Since 1.7, the messages of
//! the people are read by `crate::people` (its post box), which asks the
//! warren for the ears: the same events and effects, from both services.
//!
//! The file was written once by 1.4.0 (`NABZ_VECTEURS=ecrire cargo test -p
//! nabz -- --ignored ecrire_vecteurs`); never written again by a later
//! version. The keys are throwaway test keys (bytes 0x11, 0x22, 0x33),
//! never a rabbit's.

use std::collections::BTreeMap;

use anyhow::{Context, Result, anyhow, ensure};
use nostr::nips::nip44;
use nostr::prelude::*;
use serde_json::{Value, json};

use super::family::{Family, Output, Role};
use super::pairing;
use super::protocol::Members;
use crate::nostr_hub::identity;
use crate::nostr_hub::letters::{self, Format};
use crate::nostr_hub::{Budget, Subscriptions};
use crate::people::postbox::{Person, Postbox};

/// The date of the scenario (s).
const NOW: u64 = 1_800_000_000;
const CODE: &str = "carotte-lune-violon-tambour";
const FILE: &str = "src/warren/vecteurs-1.4.0.json";

fn test_keys(byte: u8) -> Result<Keys> {
    Ok(Keys::new(SecretKey::from_slice(&[byte; 32])?))
}

/// Every key of the scenario: Anis, Bao, Léa (a person), the code.
struct Cast {
    anis: Keys,
    bao: Keys,
    lea: Keys,
    code: Keys,
}

impl Cast {
    fn new() -> Result<Cast> {
        Ok(Cast {
            anis: test_keys(0x11)?,
            bao: test_keys(0x22)?,
            lea: test_keys(0x33)?,
            code: pairing::rendezvous(CODE)?,
        })
    }

    fn secret_of(&self, public: &PublicKey) -> Option<&SecretKey> {
        [&self.anis, &self.bao, &self.lea, &self.code]
            .into_iter()
            .find(|keys| keys.public_key() == *public)
            .map(Keys::secret_key)
    }
}

/// `event` once decrypted with the nostr crate alone (not with the code
/// under test): kind, author, date, tags, and its clear content for each
/// reader.
fn normal(cast: &Cast, event: &Event) -> Result<Value> {
    let clear = match event.kind.as_u16() {
        // The envelope of the members: one ciphertext per reader.
        10934 | 20934 => {
            let envelope: BTreeMap<String, String> = serde_json::from_str(&event.content)?;
            let mut clear = BTreeMap::new();
            for (reader, secret) in envelope {
                let public = PublicKey::from_hex(&reader)?;
                let key = cast.secret_of(&public).context("unknown reader")?;
                clear.insert(reader, nip44::decrypt(key, &event.pubkey, &secret)?);
            }
            json!(clear)
        }
        // The pairing: from the key of the code to itself.
        20935 => {
            let key = cast.secret_of(&event.pubkey).context("not the code")?;
            json!(nip44::decrypt(key, &event.pubkey, &event.content)?)
        }
        // A person's message: the seal, then the rumor.
        1059 => {
            let reader = event.tags.public_keys().next().context("no reader")?;
            let key = cast.secret_of(&reader).context("unknown reader")?;
            let seal = Event::from_json(nip44::decrypt(key, &event.pubkey, &event.content)?)?;
            let rumor: Value =
                serde_json::from_str(&nip44::decrypt(key, &seal.pubkey, &seal.content)?)?;
            json!({"seal": {"kind": seal.kind.as_u16(), "author": seal.pubkey.to_hex()}, "rumor": rumor})
        }
        other => return Err(anyhow!("kind {other}")),
    };
    Ok(json!({
        "kind": event.kind.as_u16(),
        "author": event.pubkey.to_hex(),
        "created_at": event.created_at.as_secs(),
        "tags": serde_json::to_value(&event.tags)?,
        "clear": clear,
    }))
}

/// The scenario, written (`recorded`: None) or replayed with the events of
/// 1.4.0 as what each rabbit receives.
struct Run<'a> {
    cast: &'a Cast,
    recorded: Option<&'a Value>,
    events: BTreeMap<String, Value>,
    effects: BTreeMap<String, Value>,
}

impl Run<'_> {
    /// Keeps `fresh` (made now) as `name`; returns the event to deliver:
    /// the one of 1.4.0 when replaying.
    fn event(&mut self, name: &str, fresh: Event) -> Result<Event> {
        self.events.insert(
            name.to_owned(),
            json!({"raw": serde_json::from_str::<Value>(&fresh.as_json())?, "normal": normal(self.cast, &fresh)?}),
        );
        match self.recorded {
            None => Ok(fresh),
            Some(recorded) => {
                let raw = &recorded["events"][name]["raw"];
                Ok(Event::from_json(raw.to_string())?)
            }
        }
    }

    fn effects(&mut self, name: &str, output: &Output) {
        let effects: Vec<String> = output.effects.iter().map(|e| format!("{e:?}")).collect();
        self.effects.insert(name.to_owned(), json!(effects));
    }
}

fn only(events: &[Event], what: &str) -> Result<Event> {
    ensure!(events.len() == 1, "{what}: {} events", events.len());
    Ok(events[0].clone())
}

fn state(output: &Output, what: &str) -> Result<Event> {
    output
        .state
        .clone()
        .with_context(|| format!("{what}: no state"))
}

/// The text of a letter, opened by the post box.
fn opened(people: &mut Postbox, letter: &Event, now: u64) -> Result<String> {
    let letter = people
        .received(letter, now)
        .map_err(|refusal| anyhow!("{refusal:?}"))?
        .context("not a letter")?;
    Ok(letter.text)
}

fn scenario(recorded: Option<&Value>) -> Result<Value> {
    let cast = Cast::new()?;
    let mut run = Run {
        cast: &cast,
        recorded,
        events: BTreeMap::new(),
        effects: BTreeMap::new(),
    };
    let rabbit = |keys: &Keys, name: &str| {
        Family::new(
            keys.clone(),
            name.to_owned(),
            Members::new(),
            (None, 0),
            0,
            NOW,
            Budget::default(),
        )
    };
    let (mut anis, mut bao) = (rabbit(&cast.anis, "Anis"), rabbit(&cast.bao, "Bao"));

    // Marriage: Anis gives the code, Bao types it.
    anis.start_pairing(Role::Propose, cast.code.clone(), NOW + 600, NOW);
    bao.start_pairing(Role::Accept, cast.code.clone(), NOW + 600, NOW);
    let join = bao.pairing_ready(NOW);
    let join = run.event("join", only(&join.publish, "join")?)?;
    let welcomed = anis.received(&join, NOW + 1);
    run.effects("anis_join", &welcomed);
    let welcome = run.event("welcome", only(&welcomed.publish, "welcome")?)?;
    let state_anis = run.event("state_anis_married", state(&welcomed, "anis")?)?;
    let married = bao.received(&welcome, NOW + 2);
    run.effects("bao_welcome", &married);
    let state_bao = run.event("state_bao_married", state(&married, "bao")?)?;
    let read = bao.received(&state_anis, NOW + 3);
    run.effects("bao_state_anis", &read);
    let read = anis.received(&state_bao, NOW + 3);
    run.effects("anis_state_bao", &read);

    // Ears of Anis, then a wink of Bao.
    let moved = anis.ears_moved(3, 9, (NOW + 4) * 1000);
    let ears = run.event("state_anis_ears", state(&moved, "ears")?)?;
    let read = bao.received(&ears, NOW + 5);
    run.effects("bao_ears", &read);
    let pressed = bao.pressed((NOW + 6) * 1000);
    let wink = run.event("wink_bao", only(&pressed.publish, "wink")?)?;
    let read = anis.received(&wink, NOW + 6);
    run.effects("anis_wink", &read);

    // Léa writes to Anis: ears, then a text (read by the people of Anis,
    // the ears moved by its warren).
    let mut people = Postbox::new(cast.anis.clone(), NOW, Budget::default());
    people.set_people(
        BTreeMap::from([(
            cast.lea.public_key(),
            Person {
                admin: false,
                alerts: false,
                format: Format::Nip17,
            },
        )]),
        NOW,
    );
    let letter = letters::wrap(
        &cast.lea,
        &cast.anis.public_key(),
        "/oreilles 2 14",
        NOW + 7,
    )?;
    let letter = run.event("letter_ears", letter)?;
    let read = opened(&mut people, &letter, NOW + 8)?;
    ensure!(read == "/oreilles 2 14", "letter_ears: {read}");
    let read = anis.ears_asked(2, 14, (NOW + 8) * 1000);
    run.effects("anis_letter_ears", &read);
    let ears = run.event("state_anis_letter", state(&read, "letter")?)?;
    let read = bao.received(&ears, NOW + 9);
    run.effects("bao_letter_ears", &read);
    let letter = letters::wrap(&cast.lea, &cast.anis.public_key(), "Bonne nuit", NOW + 9)?;
    let letter = run.event("letter_text", letter)?;
    let read = opened(&mut people, &letter, NOW + 10)?;
    // What the people do with a text (`commands::Desk`): a wink, then
    // the text said; written as the effects of 1.4.0 were.
    run.effects.insert(
        "anis_letter_text".to_owned(),
        json!(["Wink", format!("Say({read:?})")]),
    );

    // What Anis asks the relays (its warren and its people).
    let mut asked: Subscriptions = anis.subscriptions();
    asked.extend(people.subscriptions());
    let subscriptions: BTreeMap<String, Value> = asked
        .into_iter()
        .map(|(id, filter)| Ok((id, serde_json::from_str(&filter.as_json())?)))
        .collect::<Result<_>>()?;

    // Bao leaves.
    let left = bao.leave(NOW + 11);
    run.effects("bao_leave", &left);
    let farewell = run.event("state_bao_leave", state(&left, "leave")?)?;
    let read = anis.received(&farewell, NOW + 12);
    run.effects("anis_farewell", &read);

    Ok(json!({
        "note": "Written by nabz 1.4.0 (test keys, never a rabbit's): see vectors.rs.",
        "rendezvous": cast.code.public_key().to_hex(),
        "key_file": format!("{}\n", cast.anis.secret_key().to_secret_hex()),
        "key_public": cast.anis.public_key().to_hex(),
        "events": run.events,
        "effects": run.effects,
        "subscriptions": subscriptions,
    }))
}

#[test]
#[ignore = "written once by 1.4.0: NABZ_VECTEURS=ecrire"]
fn ecrire_vecteurs() -> Result<()> {
    ensure!(
        std::env::var("NABZ_VECTEURS").as_deref() == Ok("ecrire"),
        "NABZ_VECTEURS=ecrire"
    );
    let vectors = scenario(None)?;
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(FILE);
    std::fs::write(path, serde_json::to_string_pretty(&vectors)? + "\n")?;
    Ok(())
}

#[test]
fn vecteurs_1_4_0() -> Result<()> {
    let recorded: Value = serde_json::from_str(include_str!("vecteurs-1.4.0.json"))?;
    let cast = Cast::new()?;
    // The events of 1.4.0: valid, and read the same.
    let events = recorded["events"].as_object().context("events")?;
    ensure!(events.len() == 10, "{} events", events.len());
    for (name, recorded_event) in events {
        let event = Event::from_json(recorded_event["raw"].to_string())?;
        event
            .verify()
            .with_context(|| format!("{name}: signature"))?;
        ensure!(
            normal(&cast, &event)? == recorded_event["normal"],
            "{name}: read differently"
        );
    }
    // The code of today, fed with them: the same events, the same effects,
    // the same subscriptions.
    let replayed = scenario(Some(&recorded))?;
    // The letters are written by an application (random ids, throwaway
    // keys): only read.
    for (name, recorded_event) in events
        .iter()
        .filter(|(name, _)| !name.starts_with("letter_"))
    {
        ensure!(
            replayed["events"][name]["normal"] == recorded_event["normal"],
            "{name}: written differently:\n{}\n{}",
            replayed["events"][name]["normal"],
            recorded_event["normal"]
        );
    }
    // Each subscription of 1.4.0, the same; 1.5 adds only the messages of
    // Damus (NIP-04), 1.7 the relays of the people's messages (kind 10050):
    // between the rabbit and its relays, not on the wire between rabbits.
    let recorded_subscriptions = recorded["subscriptions"]
        .as_object()
        .context("subscriptions")?;
    let replayed_subscriptions = replayed["subscriptions"]
        .as_object()
        .context("subscriptions")?;
    for (id, filter) in recorded_subscriptions {
        ensure!(
            replayed_subscriptions.get(id) == Some(filter),
            "subscription {id}"
        );
    }
    let added: Vec<&String> = replayed_subscriptions
        .keys()
        .filter(|id| !recorded_subscriptions.contains_key(*id))
        .collect();
    ensure!(added == ["letters-nip04", "relays"], "{added:?}");
    // Its filter, fixed: the messages to Anis since its start (minus a
    // minute), never the people allowed.
    let nip04 = json!({
        "kinds": [4],
        "#p": [cast.anis.public_key().to_hex()],
        "since": NOW - 60,
        "limit": 50,
    });
    ensure!(
        replayed_subscriptions.get("letters-nip04") == Some(&nip04),
        "letters-nip04: {}",
        replayed_subscriptions["letters-nip04"]
    );
    for field in ["effects", "rendezvous", "key_public"] {
        ensure!(
            replayed[field] == recorded[field],
            "{field}:\n{}\n{}",
            replayed[field],
            recorded[field]
        );
    }
    // The key file of 1.4.0, read where it was.
    let folder = tempfile::tempdir()?;
    std::fs::write(
        folder.path().join("nostr.key"),
        recorded["key_file"].as_str().context("key_file")?,
    )?;
    let keys = identity::load_or_create(folder.path())?;
    ensure!(Value::from(keys.public_key().to_hex()) == recorded["key_public"]);
    Ok(())
}
