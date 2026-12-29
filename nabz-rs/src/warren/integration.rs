//! Integration test of the warren: three rabbits in this process, each with
//! the real core of the service ([`Family`]) and its own Nostr hub ([`Hub`])
//! connected to a local Nostr relay (nabz-rs/test-garenne.sh starts it in
//! Docker, image pinned by digest, and gives its address in
//! NABZ_TEST_RELAIS). The nabd of each rabbit is a fake that keeps the
//! packets of the effects.
//!
//! A and B marry (a couple, its family name), C is born from B's code (a
//! lullaby for the three), ears of A on B and C, wink of C, a person's
//! message allowed and another refused (NIP-17, then NIP-04 as Damus
//! writes; read by the people of A, `crate::people`, beside its warren on
//! the same hub), B renames the family, C and D have a crush (their
//! meetings, then C lets it pass), C marries E and leaves the burrow (A
//! follows it in its lineage). The whole in a few seconds: each step waits
//! for what it needs (a subscription ready at the relay), never for a fixed
//! time; a request of pairing sent twice is a failure.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use nostr::prelude::*;
use serde_json::Value;
use tokio::time::Instant;

use nabpresence::warren::{FamilyRole, Intent, Relation};

use super::family::{self, CODE_SECS, Effect, Family, Output, Role};
use super::protocol::{KIND_PAIRING, Members};
use super::{pairing, rabbit};
use crate::nostr_hub::letters::{self, Format};
use crate::nostr_hub::{Client, Hub, Incoming, RelayUrl, now};
use crate::people::postbox::{Person, Postbox};

/// A rabbit: its warren, its relay, and what its fake nabd received.
struct Rabbit {
    family: Family,
    /// Its own hub (one per rabbit), and the warren's client on it.
    hub: Hub,
    nostr: Client,
    effects: Vec<Effect>,
    packets: Vec<Value>,
    /// The subscriptions the relay has (end of their stored events).
    ready: BTreeSet<String>,
    /// The pairing messages this rabbit sent.
    pairing_sent: usize,
}

impl Rabbit {
    fn new(name: &str, url: &RelayUrl) -> Result<Rabbit> {
        let hub = Hub::new()?;
        let mut family = Family::new(
            Keys::generate(),
            name.to_owned(),
            Members::new(),
            (None, 0),
            0,
            now(),
            hub.budget(),
        );
        family.set_join_every(1);
        let nostr = hub.client("warren", super::admit());
        nostr.set_relays(vec![url.clone()]);
        let rabbit = Rabbit {
            family,
            hub,
            nostr,
            effects: Vec::new(),
            packets: Vec::new(),
            ready: BTreeSet::new(),
            pairing_sent: 0,
        };
        rabbit.resubscribe();
        Ok(rabbit)
    }

    fn resubscribe(&self) {
        self.nostr.subscribe(self.family.subscriptions());
    }

    /// What the service does with an output (without the database).
    fn apply(&mut self, output: Output) -> Result<()> {
        for event in &output.publish {
            if event.kind == Kind::from(KIND_PAIRING) {
                self.pairing_sent += 1;
            }
            self.nostr.publish(event);
        }
        if let Some(state) = &output.state {
            self.nostr.publish_replaceable(state);
        }
        if let Some(record) = &output.record {
            self.nostr.publish_replaceable(record);
        }
        for effect in output.effects {
            self.packets.extend(rabbit::packets(&effect)?);
            self.effects.push(effect);
        }
        if output.members_changed || output.lineage_changed || output.pairing_end.is_some() {
            self.resubscribe();
        }
        Ok(())
    }

    /// Takes what came from the relay, and the clock.
    fn step(&mut self) -> Result<()> {
        while let Some(incoming) = self.nostr.try_recv() {
            let output = match incoming {
                Incoming::Event(event) => self.family.received(&event, now()),
                Incoming::Ready(id) => {
                    let pairing = id == family::PAIRING;
                    self.ready.insert(id);
                    if !pairing {
                        continue;
                    }
                    self.family.pairing_ready(now())
                }
            };
            self.apply(output)?;
        }
        let output = self.family.tick(now());
        self.apply(output)
    }

    /// Starts a pairing (Argon2id away from the loop, as the service).
    async fn pair(&mut self, role: Role, intent: Intent, code: &str) -> Result<()> {
        let code = code.to_owned();
        let keys = tokio::task::spawn_blocking(move || pairing::rendezvous(&code)).await??;
        self.ready.remove(family::PAIRING);
        self.pairing_sent = 0;
        let output = self
            .family
            .start_pairing(role, intent, keys, now() + CODE_SECS, now());
        self.resubscribe();
        self.apply(output)
    }
}

/// Runs the rabbits until `done` (at most 60 s).
async fn until(
    rabbits: &mut [&mut Rabbit],
    what: &str,
    done: impl Fn(&[&mut Rabbit]) -> bool,
) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        for rabbit in rabbits.iter_mut() {
            rabbit.step()?;
        }
        if done(rabbits) {
            return Ok(());
        }
        if Instant::now() > deadline {
            bail!("{what}: not reached in 60 s");
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Reads the people's client until `done` (its subscriptions ready, the
/// texts opened), 60 s at most.
async fn letters_until(
    mail: &mut Client,
    people: &mut Postbox,
    texts: &mut Vec<String>,
    done: impl Fn(&BTreeSet<String>, &[String]) -> bool,
) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut ready = BTreeSet::new();
    while !done(&ready, texts) {
        let left = deadline.saturating_duration_since(Instant::now());
        match tokio::time::timeout(left, mail.recv()).await {
            Ok(Some(Incoming::Event(event))) => {
                if let Ok(Some(letter)) = people.received(&event, now()) {
                    texts.push(letter.text);
                }
            }
            Ok(Some(Incoming::Ready(id))) => {
                ready.insert(id);
            }
            Ok(None) => bail!("people: client closed"),
            Err(_) => bail!("people: not reached in 60 s"),
        }
    }
    Ok(())
}

/// Prints a step done, with the time since the start.
fn done(start: Instant, what: &str) {
    println!("ok   {:>5} ms  {what}", start.elapsed().as_millis());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "local Nostr relay: nabz-rs/test-garenne.sh"]
async fn garenne_relais_local() -> Result<()> {
    let start = Instant::now();
    let address = std::env::var("NABZ_TEST_RELAIS").context("NABZ_TEST_RELAIS: test-garenne.sh")?;
    let url = RelayUrl::parse(&address).context("relay address")?;
    let (mut anis, mut bao, mut carol) = (
        Rabbit::new("Anis", &url)?,
        Rabbit::new("Bao", &url)?,
        Rabbit::new("Carol", &url)?,
    );
    let (mut dan, mut elio) = (Rabbit::new("Dan", &url)?, Rabbit::new("Elio", &url)?);
    until(
        &mut [&mut anis, &mut bao, &mut carol, &mut dan, &mut elio],
        "connected",
        |r| r.iter().all(|rabbit| rabbit.nostr.connected() == 1),
    )
    .await?;
    done(start, "cinq lapins connectés au relais");

    // The code is given by A (its subscription ready), then typed on B.
    anis.pair(Role::Propose, Intent::Marry, "carotte-lune-violon-tambour")
        .await?;
    until(&mut [&mut anis], "A's code ready", |r| {
        r[0].ready.contains(family::PAIRING)
    })
    .await?;
    bao.pair(Role::Accept, Intent::Marry, "carotte-lune-violon-tambour")
        .await?;
    until(&mut [&mut anis, &mut bao], "A and B a couple", |r| {
        r[0].role(r[1]) == Some(FamilyRole::Spouse) && r[1].role(r[0]) == Some(FamilyRole::Spouse)
    })
    .await?;
    ensure!(anis.effects.contains(&Effect::Ceremony) && bao.effects.contains(&Effect::Ceremony));
    ensure!(
        bao.pairing_sent == 1,
        "one request of B, sent once its subscription was ready ({})",
        bao.pairing_sent
    );
    let name = anis.family_name().context("a family name drawn")?;
    ensure!(
        bao.family_name().as_ref() == Some(&name),
        "one name for the couple"
    );
    done(
        start,
        "A demande B en mariage : un couple, cérémonie des deux côtés, un seul nom de famille",
    );

    bao.pair(Role::Propose, Intent::Kit, "pomme-lune-violon-tambour")
        .await?;
    until(&mut [&mut bao], "B's code ready", |r| {
        r[0].ready.contains(family::PAIRING)
    })
    .await?;
    carol
        .pair(Role::Accept, Intent::Marry, "pomme-lune-violon-tambour")
        .await?;
    until(
        &mut [&mut anis, &mut bao, &mut carol],
        "a kit for the couple",
        |r| {
            r[0].role(r[2]) == Some(FamilyRole::Kit)
                && r[1].role(r[2]) == Some(FamilyRole::Kit)
                && r[2].role(r[0]) == Some(FamilyRole::Parent)
                && r[2].role(r[1]) == Some(FamilyRole::Parent)
                && r[0].effects.contains(&Effect::Lullaby)
        },
    )
    .await?;
    ensure!(
        bao.effects.contains(&Effect::Lullaby) && carol.effects.contains(&Effect::Lullaby),
        "a lullaby on both sides of the code"
    );
    ensure!(
        anis.played(&Effect::Ceremony) == 1,
        "A hears of a birth, not of a marriage"
    );
    ensure!(
        carol.pairing_sent == 1,
        "one request of C ({})",
        carol.pairing_sent
    );
    ensure!(carol.family_name() == Some(name), "the kit takes the name");
    done(
        start,
        "B accueille un lapereau, C : berceuse chez A, B et C, C porte le nom",
    );

    let moved = anis.family.ears_moved(4, 10, now() * 1000);
    anis.apply(moved)?;
    let ears = Effect::Ears {
        left: 4,
        right: 10,
        sound: true,
    };
    until(&mut [&mut anis, &mut bao, &mut carol], "ears", |r| {
        r[1].effects.contains(&ears) && r[2].effects.contains(&ears)
    })
    .await?;
    ensure!(
        bao.packets
            .iter()
            .any(|packet| packet["type"] == "ears" && packet["left"] == 4 && packet["right"] == 10),
        "packet ears for nabd"
    );
    done(
        start,
        "oreilles de A bougées à la main : B et C les reproduisent (paquet ears)",
    );

    let pressed = carol.family.pressed(now() * 1000);
    carol.apply(pressed)?;
    until(&mut [&mut anis, &mut bao, &mut carol], "wink", |r| {
        r[0].effects.contains(&Effect::Wink) && r[1].effects.contains(&Effect::Wink)
    })
    .await?;
    done(start, "appui sur la tête de C : clin d'œil chez A et B");

    // People: Léa may write to A, Eve may not; read by the people of A.
    let (lea, eve) = (Keys::generate(), Keys::generate());
    let mut people = Postbox::new(anis.family.keys().clone(), now(), anis.hub.budget());
    people.set_people(
        BTreeMap::from([(
            lea.public_key(),
            Person {
                admin: false,
                alerts: false,
                format: Format::Nip17,
            },
        )]),
        now(),
    );
    let mut mail = anis
        .hub
        .client("people", crate::people::admit(people.people()));
    mail.set_relays(vec![url.clone()]);
    mail.subscribe(people.subscriptions());
    let mut texts = Vec::new();
    letters_until(&mut mail, &mut people, &mut texts, |ready, _| {
        ready.contains(letters::LETTERS) && ready.contains(letters::LETTERS_NIP04)
    })
    .await?;
    // Léa's application: a client of its own hub that only publishes.
    let person_hub = Hub::new()?;
    let person = person_hub.client("application", std::sync::Arc::new(|_| false));
    person.set_relays(vec![url.clone()]);
    let deadline = Instant::now() + Duration::from_secs(30);
    while person.connected() == 0 {
        ensure!(Instant::now() < deadline, "person not connected");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let stranger = letters::wrap(&eve, &anis.family_key(), "Ouvre-toi", now())?;
    person.publish(&stranger);
    let hello = letters::wrap(&lea, &anis.family_key(), "Bonne nuit les lapins", now())?;
    person.publish(&hello);
    letters_until(&mut mail, &mut people, &mut texts, |_, texts| {
        texts.iter().any(|text| text == "Bonne nuit les lapins")
    })
    .await?;
    ensure!(
        !texts.iter().any(|text| text.contains("Ouvre")),
        "Eve's message must be ignored"
    );
    done(
        start,
        "message NIP-17 de Léa (autorisée) lu ; celui d'Ève ignoré",
    );

    // Damus 1.17 writes in the older way (NIP-04): the relay sends both
    // (the subscription names nobody), Eve's is dropped as it arrives,
    // Léa's is read.
    let stranger = letters::nip04_message(&eve, &anis.family_key(), "Ouvre-toi encore", now())?;
    person.publish(&stranger);
    let hello = letters::nip04_message(&lea, &anis.family_key(), "Bonjour de Damus", now())?;
    person.publish(&hello);
    letters_until(&mut mail, &mut people, &mut texts, |_, texts| {
        texts.iter().any(|text| text == "Bonjour de Damus")
    })
    .await?;
    ensure!(
        !texts.iter().any(|text| text.contains("encore")),
        "Eve's NIP-04 message must be ignored"
    );
    done(
        start,
        "message NIP-04 (Damus) de Léa lu ; celui d'Ève ignoré",
    );

    // The family name, renamed by B: a pink wink for A and C.
    let winks = (anis.played(&Effect::Wink), carol.played(&Effect::Wink));
    let renamed = bao.family.set_family_name("Lapin-Doré".to_owned(), now());
    bao.apply(renamed)?;
    until(&mut [&mut anis, &mut bao, &mut carol], "renamed", |r| {
        r.iter()
            .all(|rabbit| rabbit.family_name().as_deref() == Some("Lapin-Doré"))
    })
    .await?;
    ensure!(
        anis.played(&Effect::Wink) > winks.0 && carol.played(&Effect::Wink) > winks.1,
        "a wink for the new name"
    );
    done(
        start,
        "B renomme la famille : A et C l'apprennent, clin d'œil",
    );

    // A crush: D gives the code, C types it.
    dan.pair(Role::Propose, Intent::Crush, "radis-nuage-flute-tambour")
        .await?;
    until(&mut [&mut dan], "D's code ready", |r| {
        r[0].ready.contains(family::PAIRING)
    })
    .await?;
    carol
        .pair(Role::Accept, Intent::Marry, "radis-nuage-flute-tambour")
        .await?;
    until(&mut [&mut carol, &mut dan], "a crush", |r| {
        r[0].family.crushes().len() == 1 && r[1].family.crushes().len() == 1
    })
    .await?;
    ensure!(
        carol.frissons() == 1 && dan.frissons() == 1,
        "a frisson each"
    );
    ensure!(
        carol.family.others().len() == 2 && dan.family.others().is_empty(),
        "a crush is of no family"
    );
    let meadow = dan.family.meadow(now());
    dan.apply(meadow)?;
    until(&mut [&mut carol, &mut dan], "meadow", |r| {
        r[0].frissons() == 2
    })
    .await?;
    let again = dan.family.meadow(now());
    dan.apply(again)?;
    let passed = carol.family.let_pass(dan.family_key(), now());
    carol.apply(passed)?;
    until(&mut [&mut carol, &mut dan], "adieu", |r| {
        r[1].family.crushes()[0].passed_at.is_some()
    })
    .await?;
    ensure!(
        carol.frissons() == 2,
        "one meeting in twenty hours ({})",
        carol.frissons()
    );
    done(
        start,
        "béguin de C et D : un frisson chacun, une rencontre au pré, puis C le laisse passer",
    );

    // C marries E: it leaves the burrow, A and B follow it.
    elio.pair(Role::Propose, Intent::Marry, "navet-soleil-harpe-tambour")
        .await?;
    until(&mut [&mut elio], "E's code ready", |r| {
        r[0].ready.contains(family::PAIRING)
    })
    .await?;
    carol
        .pair(Role::Accept, Intent::Marry, "navet-soleil-harpe-tambour")
        .await?;
    until(
        &mut [&mut anis, &mut bao, &mut carol, &mut elio],
        "C married away",
        |r| {
            r[0].family.others().len() == 1
                && r[1].family.others().len() == 1
                && r[2].role(r[3]) == Some(FamilyRole::Spouse)
                && r[0].family.lineage().iter().any(|row| {
                    row.relation == Relation::Child
                        && row.name == "Carol"
                        && row.left_burrow
                        && row.partner == "Elio"
                })
        },
    )
    .await?;
    ensure!(
        anis.effects.contains(&Effect::Farewell) && bao.effects.contains(&Effect::Farewell),
        "A and B told of the departure"
    );
    ensure!(
        carol.family_name() != Some("Lapin-Doré".to_owned()),
        "a name of its own couple"
    );
    done(
        start,
        "C épouse E : elle quitte le terrier, A la suit dans sa lignée",
    );
    ensure!(
        start.elapsed() < Duration::from_secs(6),
        "the whole in less than 6 s"
    );
    Ok(())
}

/// One rabbit of a trial between two versions of nabz, each in its own
/// process on the same local relay (`NABZ_ENTRE_VERSIONS`: `propose`, the
/// rabbit that gives the code, or `accept`): marriage, ears both ways, a
/// wink, a last move of the ears as an acknowledgement. Never run by the
/// suites.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "trial between versions: NABZ_ENTRE_VERSIONS and NABZ_TEST_RELAIS"]
async fn garenne_entre_versions() -> Result<()> {
    let start = Instant::now();
    let role = std::env::var("NABZ_ENTRE_VERSIONS").context("NABZ_ENTRE_VERSIONS")?;
    let address = std::env::var("NABZ_TEST_RELAIS").context("NABZ_TEST_RELAIS")?;
    let url = RelayUrl::parse(&address).context("relay address")?;
    let proposes = role == "propose";
    let mut me = Rabbit::new(if proposes { "Anis" } else { "Bao" }, &url)?;
    until(&mut [&mut me], "connected", |r| r[0].nostr.connected() == 1).await?;
    let role = if proposes {
        Role::Propose
    } else {
        Role::Accept
    };
    me.pair(role, Intent::Marry, "carotte-lune-violon-tambour")
        .await?;
    until(&mut [&mut me], "married", |r| {
        r[0].family.others().len() == 1
    })
    .await?;
    done(start, "mariés");
    let ears = |left: u8, right: u8| {
        move |r: &[&mut Rabbit]| {
            r[0].effects.iter().any(|effect| {
                matches!(effect, Effect::Ears { left: l, right: r, .. } if (*l, *r) == (left, right))
            })
        }
    };
    let ms = || now() * 1000;
    if proposes {
        until(&mut [&mut me], "ears of Bao", ears(3, 12)).await?;
        done(start, "oreilles de Bao reçues");
        let moved = me.family.ears_moved(5, 9, ms());
        me.apply(moved)?;
        let pressed = me.family.pressed(ms());
        me.apply(pressed)?;
        until(&mut [&mut me], "acknowledgement of Bao", ears(1, 1)).await?;
        done(start, "accusé de Bao reçu");
    } else {
        let moved = me.family.ears_moved(3, 12, ms());
        me.apply(moved)?;
        until(&mut [&mut me], "ears of Anis", ears(5, 9)).await?;
        done(start, "oreilles d'Anis reçues");
        until(&mut [&mut me], "wink of Anis", |r| {
            r[0].effects.contains(&Effect::Wink)
        })
        .await?;
        done(start, "clin d'œil d'Anis reçu");
        let moved = me.family.ears_moved(1, 1, ms());
        me.apply(moved)?;
        // Long enough for Anis to read it.
        let quiet = Instant::now() + Duration::from_secs(5);
        until(&mut [&mut me], "acknowledgement sent", |_| {
            Instant::now() > quiet
        })
        .await?;
    }
    Ok(())
}

impl Rabbit {
    fn family_key(&self) -> PublicKey {
        self.family.public_key()
    }

    /// The role of `other` for this rabbit.
    fn role(&self, other: &Rabbit) -> Option<FamilyRole> {
        let key = other.family_key();
        self.family
            .roles()
            .into_iter()
            .find_map(|(member, role)| (member == key).then_some(role))
    }

    /// The family name it shows.
    fn family_name(&self) -> Option<String> {
        self.family.family_name().map(|name| name.text)
    }

    /// How many times `effect` was played.
    fn played(&self, effect: &Effect) -> usize {
        self.effects.iter().filter(|e| *e == effect).count()
    }

    /// How many frissons were played.
    fn frissons(&self) -> usize {
        self.effects
            .iter()
            .filter(|effect| matches!(effect, Effect::Frisson { .. }))
            .count()
    }
}
