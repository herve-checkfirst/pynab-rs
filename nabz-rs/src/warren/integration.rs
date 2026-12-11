//! Integration test of the warren: three rabbits in this process, each with
//! the real core ([`Family`]) and its own connection ([`Relays`]) to a
//! local Nostr relay (nabz-rs/test-garenne.sh starts it in Docker, image
//! pinned by digest, and gives its address in NABZ_TEST_RELAIS). The nabd
//! of each rabbit is a fake that keeps the packets of the effects.
//!
//! Pairing A → B, then B → C (the family grows to three), ears of A on B and
//! C, wink of C, a person's message allowed and another refused, then C
//! leaves. The whole in a few seconds: each step waits for what it needs
//! (a subscription ready at the relay), never for a fixed time; a request
//! of pairing sent twice is a failure.

use std::collections::BTreeSet;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use nostr::prelude::*;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::family::{self, CODE_SECS, Effect, Family, Output, Role};
use super::protocol::{KIND_PAIRING, Members};
use super::relay::{self, Incoming, RelayUrl, Relays};
use super::{humans, pairing, rabbit};

/// A rabbit: its warren, its relay, and what its fake nabd received.
struct Rabbit {
    family: Family,
    relays: Relays,
    received: mpsc::Receiver<Incoming>,
    effects: Vec<Effect>,
    packets: Vec<Value>,
    /// The subscriptions the relay has (end of their stored events).
    ready: BTreeSet<String>,
    /// The pairing messages this rabbit sent.
    pairing_sent: usize,
}

fn now() -> u64 {
    Timestamp::now().as_secs()
}

impl Rabbit {
    fn new(name: &str, url: &RelayUrl) -> Result<Rabbit> {
        let mut family = Family::new(
            Keys::generate(),
            name.to_owned(),
            Members::new(),
            (None, 0),
            0,
            now(),
        );
        family.set_join_every(1);
        let (relays, received) = Relays::start(vec![url.clone()], relay::tls_config()?);
        let rabbit = Rabbit {
            family,
            relays,
            received,
            effects: Vec::new(),
            packets: Vec::new(),
            ready: BTreeSet::new(),
            pairing_sent: 0,
        };
        rabbit.resubscribe();
        Ok(rabbit)
    }

    fn resubscribe(&self) {
        self.relays.subscribe(self.family.subscriptions());
    }

    /// What the service does with an output (without the database).
    fn apply(&mut self, output: Output) -> Result<()> {
        for event in &output.publish {
            if event.kind == Kind::from(KIND_PAIRING) {
                self.pairing_sent += 1;
            }
            self.relays.publish(event);
        }
        if let Some(state) = &output.state {
            self.relays.publish_state(state);
        }
        for effect in output.effects {
            self.packets.extend(rabbit::packets(&effect)?);
            self.effects.push(effect);
        }
        if output.members_changed || output.pairing_end.is_some() {
            self.resubscribe();
        }
        Ok(())
    }

    /// Takes what came from the relay, and the clock.
    fn step(&mut self) -> Result<()> {
        while let Ok(incoming) = self.received.try_recv() {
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
    async fn pair(&mut self, role: Role, code: &str) -> Result<()> {
        let code = code.to_owned();
        let keys = tokio::task::spawn_blocking(move || pairing::rendezvous(&code)).await??;
        self.ready.remove(family::PAIRING);
        self.pairing_sent = 0;
        let output = self
            .family
            .start_pairing(role, keys, now() + CODE_SECS, now());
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
    until(&mut [&mut anis, &mut bao, &mut carol], "connected", |r| {
        r.iter().all(|rabbit| rabbit.relays.connected() == 1)
    })
    .await?;
    done(start, "trois lapins connectés au relais");

    // The code is given by A (its subscription ready), then typed on B.
    anis.pair(Role::Propose, "carotte-lune-violon-tambour")
        .await?;
    until(&mut [&mut anis], "A's code ready", |r| {
        r[0].ready.contains(family::PAIRING)
    })
    .await?;
    bao.pair(Role::Accept, "carotte-lune-violon-tambour")
        .await?;
    until(&mut [&mut anis, &mut bao], "A and B married", |r| {
        r.iter().all(|rabbit| rabbit.family.others().len() == 1)
    })
    .await?;
    ensure!(anis.effects.contains(&Effect::Ceremony) && bao.effects.contains(&Effect::Ceremony));
    ensure!(
        bao.pairing_sent == 1,
        "one request of B, sent once its subscription was ready ({})",
        bao.pairing_sent
    );
    done(
        start,
        "A demande, B accepte le code : mariés, cérémonie des deux côtés, une seule demande",
    );

    bao.pair(Role::Propose, "pomme-lune-violon-tambour").await?;
    until(&mut [&mut bao], "B's code ready", |r| {
        r[0].ready.contains(family::PAIRING)
    })
    .await?;
    carol
        .pair(Role::Accept, "pomme-lune-violon-tambour")
        .await?;
    until(
        &mut [&mut anis, &mut bao, &mut carol],
        "family of three",
        |r| r.iter().all(|rabbit| rabbit.family.others().len() == 2),
    )
    .await?;
    ensure!(carol.effects.contains(&Effect::Ceremony));
    ensure!(
        anis.effects
            .iter()
            .filter(|e| **e == Effect::Ceremony)
            .count()
            == 2,
        "A celebrates C's arrival"
    );
    ensure!(
        carol.pairing_sent == 1,
        "one request of C ({})",
        carol.pairing_sent
    );
    done(start, "B donne un code à C : famille de trois, A l'apprend");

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

    // People: Léa may write to A, Eve may not.
    let (lea, eve) = (Keys::generate(), Keys::generate());
    anis.family.set_humans(BTreeSet::from([lea.public_key()]));
    anis.resubscribe();
    until(&mut [&mut anis], "A's letters ready", |r| {
        r[0].ready.contains("letters")
    })
    .await?;
    let (person, _) = Relays::start(vec![url.clone()], relay::tls_config()?);
    let deadline = Instant::now() + Duration::from_secs(30);
    while person.connected() == 0 {
        ensure!(Instant::now() < deadline, "person not connected");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let stranger = humans::wrap(&eve, &anis.family_key(), "Ouvre-toi", now())?;
    person.publish(&stranger);
    let hello = humans::wrap(&lea, &anis.family_key(), "Bonne nuit les lapins", now())?;
    person.publish(&hello);
    let said = Effect::Say("Bonne nuit les lapins".to_owned());
    until(&mut [&mut anis], "letter", |r| r[0].effects.contains(&said)).await?;
    ensure!(
        !anis
            .effects
            .iter()
            .any(|effect| matches!(effect, Effect::Say(text) if text.contains("Ouvre"))),
        "Eve's message must be ignored"
    );
    done(
        start,
        "message NIP-17 de Léa (autorisée) lu ; celui d'Ève ignoré",
    );

    let left = carol.family.leave(now());
    carol.apply(left)?;
    until(&mut [&mut anis, &mut bao, &mut carol], "departure", |r| {
        r[0].family.others().len() == 1
            && r[1].family.others().len() == 1
            && r[2].family.others().is_empty()
    })
    .await?;
    ensure!(anis.effects.contains(&Effect::Farewell) && bao.effects.contains(&Effect::Farewell));
    done(
        start,
        "C quitte la famille : A et B restent mariés, prévenus",
    );
    ensure!(
        start.elapsed() < Duration::from_secs(3),
        "the whole in less than 3 s"
    );
    Ok(())
}

impl Rabbit {
    fn family_key(&self) -> PublicKey {
        self.family.public_key()
    }
}
