//! The people's post box, their commands and the Nostr hub together, on
//! fake relays of this process (as `nostr_hub/tests.rs`): the relays of a
//! person learned from her kind 10050, and the answer of the rabbit
//! published there only.

use std::time::Duration;

use anyhow::{Context, Result};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

use super::*;
use crate::commands::desk::tests::{FakeRabbit, start};
use crate::nostr_hub::letters::{self, Inbox};
use crate::nostr_hub::{Aborting, Budget};

/// A fake relay: tells what each connection sends (`+` for a new one, then
/// each text), and sends what it is given.
struct FakeRelay {
    url: RelayUrl,
    heard: mpsc::UnboundedReceiver<String>,
    say: mpsc::UnboundedSender<String>,
    /// Everything heard so far (a subscription asked before it is awaited).
    seen: Vec<String>,
    _task: Aborting,
}

impl FakeRelay {
    async fn start() -> Result<FakeRelay> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = RelayUrl::parse(&format!("ws://127.0.0.1:{}", listener.local_addr()?.port()))
            .context("url")?;
        let (told, heard) = mpsc::unbounded_channel();
        let (say, mut said) = mpsc::unbounded_channel::<String>();
        let task = tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let Ok(mut socket) = tokio_tungstenite::accept_async(tcp).await else {
                    continue;
                };
                let _ = told.send("+".to_owned());
                loop {
                    tokio::select! {
                        message = socket.next() => {
                            let Some(Ok(message)) = message else { break };
                            let Ok(text) = message.into_text() else { continue };
                            let _ = told.send(text.to_string());
                        }
                        text = said.recv() => {
                            let Some(text) = text else { return };
                            if socket.send(Message::text(text)).await.is_err() {
                                break;
                            }
                        }
                    }
                }
            }
        });
        Ok(FakeRelay {
            url,
            heard,
            say,
            seen: Vec::new(),
            _task: Aborting(task),
        })
    }

    /// The first message heard that `wanted` takes (10 s at most).
    async fn until(&mut self, wanted: impl Fn(&str) -> bool) -> Result<String> {
        loop {
            let text = tokio::time::timeout(Duration::from_secs(10), self.heard.recv())
                .await?
                .context("relay stopped")?;
            self.seen.push(text.clone());
            if wanted(&text) {
                return Ok(text);
            }
        }
    }

    /// Waits for the subscription `id`, then gives it `event`.
    async fn give(&mut self, id: &str, event: &Event) -> Result<()> {
        let request = format!("[\"REQ\",\"{id}\"");
        if !self.seen.iter().any(|text| text.starts_with(&request)) {
            self.until(|text| text.starts_with(&request)).await?;
        }
        self.say
            .send(format!("[\"EVENT\",\"{id}\",{}]", event.as_json()))?;
        Ok(())
    }

    /// The next event published (kind 1059 or 4).
    async fn answer(&mut self) -> Result<Event> {
        let text = self.until(|text| text.starts_with("[\"EVENT\"")).await?;
        let message: serde_json::Value = serde_json::from_str(&text)?;
        Ok(Event::from_json(message[1].to_string())?)
    }
}

async fn received(client: &mut nostr_hub::Client) -> Result<Event> {
    loop {
        let incoming = tokio::time::timeout(Duration::from_secs(10), client.recv())
            .await?
            .context("client closed")?;
        if let Incoming::Event(event) = incoming {
            return Ok(*event);
        }
    }
}

/// What the service does with an event: the post box, then the desk; the
/// answer published on the relays of its person.
async fn serve(
    postbox: &mut Postbox,
    desk: &mut Desk<PublicKey>,
    rabbit: &mut FakeRabbit,
    client: &nostr_hub::Client,
    relays: &[RelayUrl],
    event: &Event,
) -> Result<()> {
    let at = rabbit.now.as_second().try_into()?;
    match postbox.received(event, at) {
        Ok(Some(letter)) => {
            let admin = postbox.is_admin(&letter.author);
            if let Some(reply) = desk
                .handle(rabbit, &letter.author, admin, Input::Text(&letter.text))
                .await
                && let Some(answer) = postbox.answer(&letter.author, &reply.nostr_text(), at)
            {
                client.publish_on(&answer, &postbox.relays_for(&letter.author, relays));
            }
        }
        Ok(None) => client.set_relays(postbox.relays(relays)),
        Err(refusal) => anyhow::bail!("{refusal:?}"),
    }
    Ok(())
}

/// The answer of the rabbit, as `person` reads it.
fn read(answer: &Event, person: &Keys, rabbit: PublicKey, at: u64) -> Result<String> {
    assert_eq!(answer.kind, Kind::from(letters::KIND_GIFT_WRAP));
    let mut inbox = Inbox::new(at);
    inbox.set_people([rabbit].into(), at);
    let letter = inbox
        .receive(
            person,
            &mut crate::nostr_hub::gate::Gate::default(),
            answer,
            at,
        )
        .map_err(|refusal| anyhow::anyhow!("{refusal:?}"))?;
    Ok(letter.text)
}

/// The events published on `relay` so far.
fn events_heard(relay: &mut FakeRelay) -> usize {
    while let Ok(text) = relay.heard.try_recv() {
        relay.seen.push(text);
    }
    relay
        .seen
        .iter()
        .filter(|text| text.starts_with("[\"EVENT\""))
        .count()
}

/// Léa and Tom publish where they read their messages (kind 10050): the
/// rabbit connects there. Each one's /aide is answered on her relay only,
/// in NIP-17, readable by her only: nothing of Tom on Léa's relay, nothing
/// on the rabbit's.
#[tokio::test]
async fn answer_published_on_the_relays_of_the_person() -> Result<()> {
    let mut own = FakeRelay::start().await?;
    let (mut hers, mut his) = (FakeRelay::start().await?, FakeRelay::start().await?);
    let rabbit_relays = vec![own.url.clone()];
    let (keys, lea, tom) = (Keys::generate(), Keys::generate(), Keys::generate());
    let me = keys.public_key();
    let mut rabbit = FakeRabbit {
        now: start(),
        ..FakeRabbit::default()
    };
    let at: u64 = rabbit.now.as_second().try_into()?;
    let hub = Hub::new()?;
    let mut postbox = Postbox::with_any_relay(keys, at, Budget::default());
    let person = Person {
        admin: false,
        alerts: false,
        format: Format::Nip17,
    };
    postbox.set_people(
        BTreeMap::from([(lea.public_key(), person), (tom.public_key(), person)]),
        at,
    );
    let mut desk = Desk::new(Channel::Nostr);
    let mut client = hub.client("people", admit(postbox.people()));
    client.set_relays(postbox.relays(&rabbit_relays));
    client.subscribe(postbox.subscriptions());

    for (keys, relay) in [(&lea, &mut hers), (&tom, &mut his)] {
        let list = EventBuilder::new(Kind::from(KIND_MESSAGE_RELAYS), "")
            .tag(Tag::parse(["relay", relay.url.to_string().as_str()])?)
            .custom_created_at(Timestamp::from_secs(at - 3600))
            .finalize(keys)?;
        own.give("people:relays", &list)
            .await
            .context("REQ relays")?;
        let event = received(&mut client).await.context("10050 received")?;
        serve(
            &mut postbox,
            &mut desk,
            &mut rabbit,
            &client,
            &rabbit_relays,
            &event,
        )
        .await?;
        relay.until(|text| text == "+").await.context("her relay")?;
        // Subscribed there too: the link runs.
        relay
            .until(|text| text.starts_with("[\"REQ\""))
            .await
            .context("REQ there")?;
    }

    for (keys, relay) in [(&lea, &mut hers), (&tom, &mut his)] {
        let hello = letters::wrap(keys, &me, "/aide", at)?;
        own.give("people:letters", &hello)
            .await
            .context("REQ letters")?;
        let event = received(&mut client).await.context("letter received")?;
        serve(
            &mut postbox,
            &mut desk,
            &mut rabbit,
            &client,
            &rabbit_relays,
            &event,
        )
        .await?;
        let text = read(&relay.answer().await.context("answer")?, keys, me, at)?;
        assert!(text.starts_with("Je suis Nabz."), "{text}");
        assert!(!text.contains("/eteindre"));
    }
    // Each relay heard one answer: none for the other person, none on the
    // rabbit's relay (the publications go out together).
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(events_heard(&mut own), 0);
    assert_eq!(events_heard(&mut hers), 1);
    assert_eq!(events_heard(&mut his), 1);
    Ok(())
}

/// What the client takes as it arrives: anyone's gift wraps, the NIP-04
/// messages and the lists of relays of the people only, nothing too large.
#[test]
fn admitted_as_it_arrives() -> Result<()> {
    let (lea, eve, me) = (Keys::generate(), Keys::generate(), Keys::generate());
    let mut postbox = Postbox::new(me.clone(), 1_800_000_000, Budget::default());
    postbox.set_people(
        BTreeMap::from([(
            lea.public_key(),
            Person {
                admin: false,
                alerts: false,
                format: Format::Nip17,
            },
        )]),
        1_800_000_000,
    );
    let admit = admit(postbox.people());
    let at = 1_800_000_000;
    assert!(admit(&letters::wrap(&eve, &me.public_key(), "x", at)?));
    assert!(admit(&letters::nip04_message(
        &lea,
        &me.public_key(),
        "x",
        at
    )?));
    assert!(!admit(&letters::nip04_message(
        &eve,
        &me.public_key(),
        "x",
        at
    )?));
    let list = |keys: &Keys| {
        EventBuilder::new(Kind::from(KIND_MESSAGE_RELAYS), "")
            .tag(Tag::parse(["relay", "wss://inbox.example.org"])?)
            .finalize(keys)
    };
    assert!(admit(&list(&lea)?));
    assert!(!admit(&list(&eve)?));
    let long = "a".repeat(MAX_WRAP + 1);
    assert!(!admit(&letters::nip04_message(
        &lea,
        &me.public_key(),
        &long,
        at
    )?));
    let note = EventBuilder::new(Kind::from(1), "x").finalize(&lea)?;
    assert!(!admit(&note));
    Ok(())
}

/// A stranger writes in a loop: a line at her first message, then one
/// every ten minutes at most, with the number of the others; the key shown
/// only by its beginning.
#[test]
fn unknown_sender_logged_once_per_ten_minutes() {
    let mut log = StrangerLog::default();
    let eve = Keys::generate().public_key();
    let start = std::time::Instant::now();
    assert_eq!(log.note(&eve, start), Some(0));
    for second in 1..=599 {
        assert_eq!(log.note(&eve, start + Duration::from_secs(second)), None);
    }
    assert_eq!(log.note(&eve, start + STRANGER_LOG_EVERY), Some(599));
    assert_eq!(
        log.note(&eve, start + STRANGER_LOG_EVERY + Duration::from_secs(1)),
        None
    );
    assert_eq!(log.note(&eve, start + 3 * STRANGER_LOG_EVERY), Some(1));
    let key = Keys::generate().public_key();
    let shown = key_start(&key);
    assert_eq!(shown.len(), STRANGER_KEY_CHARS);
    assert!(shown.starts_with("npub1"), "{shown}");
    assert!(
        key.to_bech32()
            .is_ok_and(|npub| npub.starts_with(&shown) && npub != shown)
    );
}

/// Eve writes in a loop; Léa, the person to allow, writes two minutes
/// later: named at once, not hidden in the count. Throwaway keys by the
/// hundred: eight named in ten minutes, the others counted.
#[test]
fn second_stranger_named_within_ten_minutes() {
    let mut log = StrangerLog::default();
    let (eve, lea) = (Keys::generate().public_key(), Keys::generate().public_key());
    let start = std::time::Instant::now();
    let at = |minutes: u64| start + Duration::from_secs(60 * minutes);
    assert_eq!(log.note(&eve, at(0)), Some(0));
    assert_eq!(log.note(&eve, at(1)), None);
    assert_eq!(log.note(&lea, at(2)), Some(1));
    assert_eq!(log.note(&lea, at(3)), None);
    let named = (0..20)
        .filter(|_| log.note(&Keys::generate().public_key(), at(4)).is_some())
        .count();
    assert_eq!(named, STRANGERS_NAMED - 2);
}

/// The warning of the day before goes to the person who scheduled the
/// message (`nostr:<hex>`, as the desk writes it), if still allowed; to a
/// key removed since, to a Telegram account or to garbage, nobody.
#[test]
fn warning_skipped_for_a_key_removed() {
    let (lea, tom, me) = (Keys::generate(), Keys::generate(), Keys::generate());
    let mut postbox = Postbox::new(me, 1_800_000_000, Budget::default());
    let person = Person {
        admin: false,
        alerts: false,
        format: Format::Nip17,
    };
    postbox.set_people(BTreeMap::from([(lea.public_key(), person)]), 1_800_000_000);
    // The desk writes the key of a person with its Display: the hexadecimal.
    let lea_key = lea.public_key();
    assert_eq!(format!("{lea_key}"), lea_key.to_hex());
    let asked_by = |key: PublicKey| format!("{}{key}", Channel::Nostr.asked_by_prefix());
    assert_eq!(allowed_person(&postbox, &asked_by(lea_key)), Some(lea_key));
    assert_eq!(allowed_person(&postbox, &asked_by(tom.public_key())), None);
    assert_eq!(
        allowed_person(&postbox, &format!("telegram:{}", lea_key.to_hex())),
        None
    );
    assert_eq!(allowed_person(&postbox, "nostr:xyz"), None);
}

/// An alert goes to the people who receive the alerts only, and only if it
/// is ticked in the row (a person allowed without the box: nothing).
#[test]
fn alerts_to_the_people_who_receive_them() {
    let (lea, tom) = (Keys::generate().public_key(), Keys::generate().public_key());
    let person = |alerts| Person {
        admin: false,
        alerts,
        format: Format::Nip17,
    };
    let mut settings = Settings {
        enabled: true,
        speak_messages: false,
        relays: Vec::new(),
        people: BTreeMap::from([(lea, person(true)), (tom, person(false))]),
        ticked: Ticked {
            upgrade: true,
            failure: false,
            room: true,
        },
        alerted_release: String::new(),
    };
    assert_eq!(
        settings.alerted(&Alert::Release("1.15.0".to_owned())),
        [lea]
    );
    assert!(settings.alerted(&Alert::Failing(vec!["Météo"])).is_empty());
    settings.people.insert(lea, person(false));
    assert!(
        settings
            .alerted(&Alert::Release("1.15.0".to_owned()))
            .is_empty()
    );
}
