//! The Nostr hub against fake relays (in this process), and a trial of public
//! relays (never run by the suites). The fake relay serves the tests of the
//! clients too (the doorbell of the messages).

use std::time::Duration;

use anyhow::{Context, Result, ensure};
use futures_util::{SinkExt, StreamExt};
use nostr::prelude::*;
use tokio::sync::mpsc;
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;

use super::*;
use super::{RelayUrl, relay};

/// Takes every event (the tests).
fn every() -> Admit {
    Arc::new(|_| true)
}

/// A fake relay: accepts WebSockets one after the other; tells what each
/// one sends (`+` for a new connection, then each text), and sends what
/// it is given; after `hang_up` messages received, closes the connection.
pub(crate) struct FakeRelay {
    pub(crate) url: RelayUrl,
    heard: mpsc::UnboundedReceiver<String>,
    pub(crate) say: mpsc::UnboundedSender<String>,
    _task: Aborting,
}

impl FakeRelay {
    pub(crate) async fn start(hang_up: usize) -> Result<FakeRelay> {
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
                let mut count = 0;
                loop {
                    tokio::select! {
                        message = socket.next() => {
                            // Closed by the hub, or broken: the next one.
                            let Some(Ok(message)) = message else { break };
                            let Ok(text) = message.into_text() else { continue };
                            let _ = told.send(text.to_string());
                            count += 1;
                            if count == hang_up {
                                break;
                            }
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
            _task: Aborting(task),
        })
    }

    /// The next thing heard (10 s at most).
    pub(crate) async fn next(&mut self) -> Result<String> {
        tokio::time::timeout(Duration::from_secs(10), self.heard.recv())
            .await?
            .context("relay stopped")
    }

    /// The next thing heard, however long it takes: no timer of the test,
    /// so that with time paused the clock moves only for the code tested
    /// (None: the relay stopped).
    pub(crate) async fn wait(&mut self) -> Option<String> {
        self.heard.recv().await
    }

    /// The kind of message heard next: `+`, `R` a subscription, `E` an
    /// event, `C` a close.
    async fn next_kind(&mut self) -> Result<char> {
        let text = self.next().await?;
        Ok(match text.get(..5) {
            Some("[\"REQ") => 'R',
            Some("[\"EVE") => 'E',
            Some("[\"CLO") => 'C',
            _ if text == "+" => '+',
            _ => '?',
        })
    }
}

async fn received(client: &mut Client) -> Result<Incoming> {
    tokio::time::timeout(Duration::from_secs(10), client.recv())
        .await?
        .context("client closed")
}

async fn wait_until(what: &str, done: impl Fn() -> bool) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        ensure!(Instant::now() < deadline, "{what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    Ok(())
}

/// A request of pairing waits for its answer: the subscription that
/// changed always goes to the relay before the publication made after it,
/// whatever the turn of the tasks.
#[tokio::test]
async fn subscriptions_sent_before_publications() -> Result<()> {
    let mut relay = FakeRelay::start(usize::MAX).await?;
    let hub = Hub::new()?;
    let client = hub.client("warren", every());
    client.set_relays(vec![relay.url.clone()]);
    assert_eq!(relay.next_kind().await?, '+');
    let keys = Keys::generate();
    for index in 0..100 {
        client.subscribe(Subscriptions::from([(
            "pairing".to_owned(),
            Filter::new()
                .kind(Kind::from(20935))
                .since(Timestamp::from_secs(index)),
        )]));
        client.publish(&EventBuilder::new(Kind::from(20935), index.to_string()).finalize(&keys)?);
        let order = [relay.next_kind().await?, relay.next_kind().await?];
        assert_eq!(order, ['R', 'E'], "turn {index}");
    }
    Ok(())
}

/// The relay hangs up: the link comes back, sends its subscriptions and
/// the replaceable event again.
#[tokio::test]
async fn reconnect_resends_req_and_state() -> Result<()> {
    let mut relay = FakeRelay::start(2).await?;
    let hub = Hub::new()?;
    let client = hub.client("warren", every());
    let keys = Keys::generate();
    client.subscribe(Subscriptions::from([(
        "states".to_owned(),
        Filter::new().kind(Kind::from(10934)),
    )]));
    client.publish_replaceable(&EventBuilder::new(Kind::from(10934), "état").finalize(&keys)?);
    client.set_relays(vec![relay.url.clone()]);
    for _ in 0..2 {
        let connection = [
            relay.next_kind().await?,
            relay.next_kind().await?,
            relay.next_kind().await?,
        ];
        assert_eq!(connection, ['+', 'R', 'E']);
    }
    Ok(())
}

/// A relay that says nothing more (not even to the pings) is given up
/// (paused time: minutes in an instant).
#[tokio::test]
async fn silent_relay_is_dropped() -> Result<()> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let url = RelayUrl::parse(&format!("ws://127.0.0.1:{}", listener.local_addr()?.port()))
        .context("url")?;
    let _relay = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await?;
        let _socket = tokio_tungstenite::accept_async(tcp).await?;
        // Holds the connection, never reads it.
        std::future::pending::<()>().await;
        anyhow::Ok(())
    });
    let hub = Hub::new()?;
    let client = hub.client("warren", every());
    client.set_relays(vec![url]);
    wait_until("not connected", || client.connected() == 1).await?;
    tokio::time::pause();
    let start = Instant::now();
    while client.connected() == 1 {
        ensure!(
            start.elapsed() < relay::SILENCE + relay::PING_AFTER * 2,
            "kept"
        );
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
    assert!(start.elapsed() >= relay::SILENCE);
    Ok(())
}

/// A stored event comes back to the subscription that asked it, the end
/// of the stored events too (its id without the name of the client), and
/// a publication reaches the relay.
#[tokio::test]
async fn subscribes_receives_and_publishes() -> Result<()> {
    let mut relay = FakeRelay::start(usize::MAX).await?;
    let hub = Hub::new()?;
    let mut client = hub.client("warren", every());
    let keys = Keys::generate();
    client.subscribe(Subscriptions::from([(
        "states".to_owned(),
        Filter::new()
            .kind(Kind::from(10934))
            .author(keys.public_key()),
    )]));
    client.set_relays(vec![relay.url.clone()]);
    assert_eq!(relay.next().await?, "+");
    let request = relay.next().await?;
    assert!(
        request.starts_with(r#"["REQ","warren:states",{"#),
        "{request}"
    );
    assert!(request.contains("\"kinds\":[10934]"));
    let stored = EventBuilder::new(Kind::from(10934), "état").finalize(&keys)?;
    relay
        .say
        .send(format!(r#"["EVENT","warren:states",{}]"#, stored.as_json()))?;
    relay.say.send(r#"["EOSE","warren:states"]"#.to_owned())?;
    assert_eq!(
        received(&mut client).await?,
        Incoming::Event(Box::new(stored))
    );
    assert_eq!(
        received(&mut client).await?,
        Incoming::Ready("states".to_owned())
    );
    assert_eq!(client.connected(), 1);
    let signal = EventBuilder::new(Kind::from(20934), "oreilles").finalize(&keys)?;
    client.publish(&signal);
    let published = relay.next().await?;
    assert!(published.contains(&signal.id.to_hex()));
    Ok(())
}

/// A second service beside the first: one connection for both, each its
/// own subscriptions and events, the publications of both; the second
/// gone, its subscriptions are closed and the first goes on; both gone,
/// no connection.
#[tokio::test]
async fn two_services_share_one_connection() -> Result<()> {
    let mut relay = FakeRelay::start(usize::MAX).await?;
    let hub = Hub::new()?;
    // The first takes only the kind 10934 (its Admit).
    let mut warren = hub.client(
        "warren",
        Arc::new(|event: &Event| event.kind == Kind::from(10934)),
    );
    let mut other = hub.client("other", every());
    warren.subscribe(Subscriptions::from([(
        "states".to_owned(),
        Filter::new().kind(Kind::from(10934)),
    )]));
    other.subscribe(Subscriptions::from([(
        "states".to_owned(),
        Filter::new().kind(Kind::from(1)),
    )]));
    warren.set_relays(vec![relay.url.clone()]);
    other.set_relays(vec![relay.url.clone()]);
    assert_eq!(relay.next().await?, "+");
    let mut requests = [relay.next().await?, relay.next().await?];
    requests.sort();
    assert!(requests[0].starts_with(r#"["REQ","other:states""#));
    assert!(requests[1].starts_with(r#"["REQ","warren:states""#));
    let keys = Keys::generate();
    let note = EventBuilder::new(Kind::from(1), "note").finalize(&keys)?;
    let state = EventBuilder::new(Kind::from(10934), "état").finalize(&keys)?;
    // Each event to the service of its subscription only; an event the
    // service does not take, and one of a subscription unknown: dropped.
    relay
        .say
        .send(format!(r#"["EVENT","warren:states",{}]"#, note.as_json()))?;
    relay
        .say
        .send(format!(r#"["EVENT","nobody:states",{}]"#, state.as_json()))?;
    relay
        .say
        .send(format!(r#"["EVENT","warren:states",{}]"#, state.as_json()))?;
    relay
        .say
        .send(format!(r#"["EVENT","other:states",{}]"#, note.as_json()))?;
    assert_eq!(
        received(&mut warren).await?,
        Incoming::Event(Box::new(state.clone()))
    );
    assert_eq!(
        received(&mut other).await?,
        Incoming::Event(Box::new(note.clone()))
    );
    assert!(warren.try_recv().is_none() && other.try_recv().is_none());
    // The publications of both reach the relay.
    warren.publish(&state);
    other.publish(&note);
    let published = [relay.next().await?, relay.next().await?];
    assert!(published[0].contains(&state.id.to_hex()));
    assert!(published[1].contains(&note.id.to_hex()));
    // The second service stops: its subscription is closed, the
    // connection stays.
    drop(other);
    assert_eq!(relay.next().await?, r#"["CLOSE","other:states"]"#);
    assert_eq!(warren.connected(), 1);
    assert_eq!(lock(&hub.0.links).running.len(), 1);
    drop(warren);
    wait_until("still connected", || hub.connected() == 0).await?;
    assert!(lock(&hub.0.links).running.is_empty());
    assert!(hub.0.clients.borrow().is_empty());
    Ok(())
}

/// A service started again (same name) replaces its client: the old one,
/// dropped later, takes nothing away from the new one.
#[tokio::test]
async fn a_service_started_again_replaces_its_client() -> Result<()> {
    let mut relay = FakeRelay::start(usize::MAX).await?;
    let hub = Hub::new()?;
    let mut old = hub.client("warren", every());
    old.set_relays(vec![relay.url.clone()]);
    old.subscribe(Subscriptions::from([(
        "old".to_owned(),
        Filter::new().kind(Kind::from(1)),
    )]));
    assert_eq!(relay.next().await?, "+");
    assert!(relay.next().await?.starts_with(r#"["REQ","warren:old""#));
    let mut new = hub.client("warren", every());
    // The old one hears nothing more, its subscription and relays went.
    assert!(old.recv().await.is_none());
    wait_until("old link kept", || hub.connected() == 0).await?;
    new.set_relays(vec![relay.url.clone()]);
    new.subscribe(Subscriptions::from([(
        "new".to_owned(),
        Filter::new().kind(Kind::from(1)),
    )]));
    drop(old);
    assert_eq!(relay.next().await?, "+");
    assert!(relay.next().await?.starts_with(r#"["REQ","warren:new""#));
    relay.say.send(r#"["EOSE","warren:new"]"#.to_owned())?;
    assert_eq!(received(&mut new).await?, Incoming::Ready("new".to_owned()));
    Ok(())
}

/// A client replaced (same name) but still held changes nothing any more:
/// neither the relays, the subscriptions nor the replaceables of the new
/// one.
#[tokio::test]
async fn replaced_client_cannot_write() -> Result<()> {
    let mut relay = FakeRelay::start(usize::MAX).await?;
    let hub = Hub::new()?;
    let old = hub.client("warren", every());
    let new = hub.client("warren", every());
    new.set_relays(vec![relay.url.clone()]);
    new.subscribe(Subscriptions::from([(
        "new".to_owned(),
        Filter::new().kind(Kind::from(1)),
    )]));
    assert_eq!(relay.next().await?, "+");
    assert!(relay.next().await?.starts_with(r#"["REQ","warren:new""#));
    let keys = Keys::generate();
    old.subscribe(Subscriptions::from([(
        "old".to_owned(),
        Filter::new().kind(Kind::from(2)),
    )]));
    old.publish_replaceable(&EventBuilder::new(Kind::from(10934), "ancien").finalize(&keys)?);
    old.publish(&EventBuilder::new(Kind::from(1), "ancien").finalize(&keys)?);
    old.set_relays(Vec::new());
    // Only what the new one publishes reaches the relay, still connected.
    let note = EventBuilder::new(Kind::from(1), "nouveau").finalize(&keys)?;
    new.publish(&note);
    let heard = relay.next().await?;
    assert!(heard.contains(&note.id.to_hex()), "{heard}");
    assert_eq!(new.connected(), 1);
    Ok(())
}

/// The hub asks at most MAX_RELAYS relays, each once whoever asks it.
#[tokio::test]
async fn relays_asked_are_shared_and_bounded() -> Result<()> {
    let hub = Hub::new()?;
    let urls: Vec<RelayUrl> = (0..=MAX_RELAYS)
        .map(|index| RelayUrl::parse(&format!("ws://127.0.0.1:{}", index + 1)))
        .collect::<Option<_>>()
        .context("url")?;
    let warren = hub.client("warren", every());
    let other = hub.client("other", every());
    warren.set_relays(urls.clone());
    other.set_relays(urls[..2].to_vec());
    let running: Vec<RelayUrl> = lock(&hub.0.links)
        .running
        .iter()
        .map(|link| link.url.clone())
        .collect();
    assert_eq!(running.len(), MAX_RELAYS);
    warren.set_relays(Vec::new());
    assert_eq!(lock(&hub.0.links).running.len(), 2);
    Ok(())
}

/// The relays running, in order.
fn running(hub: &Hub) -> Vec<RelayUrl> {
    lock(&hub.0.links)
        .running
        .iter()
        .map(|link| link.url.clone())
        .collect()
}

/// The relays, sorted (the links run in the order they were made).
fn sorted(mut urls: Vec<RelayUrl>) -> Vec<RelayUrl> {
    urls.sort_by_key(ToString::to_string);
    urls
}

/// Beyond MAX_RELAYS, the relays of the warren are kept (it comes first),
/// whatever the order the services start in.
#[tokio::test]
async fn relays_beyond_the_eighth_are_the_warrens() -> Result<()> {
    let hub = Hub::new()?;
    let urls: Vec<RelayUrl> = (0..=MAX_RELAYS)
        .map(|index| RelayUrl::parse(&format!("ws://127.0.0.1:{}", index + 1)))
        .collect::<Option<_>>()
        .context("url")?;
    let warren = hub.client("warren", every());
    warren.set_relays(urls[1..].to_vec());
    // « application » before « warren » by its name, but after it by rank.
    let other = hub.client("application", every());
    other.set_relays(urls[..1].to_vec());
    let warrens = sorted(urls[1..].to_vec());
    assert_eq!(sorted(running(&hub)), warrens);
    // The warren started again, after the other: the same relays.
    drop(warren);
    assert_eq!(running(&hub), urls[..1]);
    let warren = hub.client("warren", every());
    warren.set_relays(urls[1..].to_vec());
    assert_eq!(sorted(running(&hub)), warrens);
    Ok(())
}

/// The clients in the order of their ranks: the warren, the people, the
/// message server, then the others by name; beyond MAX_RELAYS, the relays
/// of the last ones are left out.
#[tokio::test]
async fn relays_kept_by_rank() -> Result<()> {
    let hub = Hub::new()?;
    let urls: Vec<RelayUrl> = (0..MAX_RELAYS + 4)
        .map(|index| RelayUrl::parse(&format!("ws://127.0.0.1:{}", index + 1)))
        .collect::<Option<_>>()
        .context("url")?;
    let half = MAX_RELAYS / 2;
    // Started in the reverse order of their ranks.
    let other = hub.client("aaa", every());
    other.set_relays(urls[MAX_RELAYS..].to_vec());
    let doorbell = hub.client("doorbell", every());
    doorbell.set_relays(urls[half + 2..MAX_RELAYS + 1].to_vec());
    let people = hub.client("people", every());
    people.set_relays(urls[2..half + 2].to_vec());
    let warren = hub.client("warren", every());
    warren.set_relays(urls[..2].to_vec());
    let names: Vec<&str> = hub
        .0
        .clients
        .borrow()
        .iter()
        .map(|client| client.name)
        .collect();
    assert_eq!(names, ["warren", "people", "doorbell", "aaa"]);
    // The relays of the warren, the people, then the message server up to
    // MAX_RELAYS; nothing of the last client (its first relay is one of
    // the message server's, left out too).
    assert_eq!(sorted(running(&hub)), sorted(urls[..MAX_RELAYS].to_vec()));
    Ok(())
}

/// A relay common to the old and the new list keeps its connection; the
/// one gone is closed; the one added gets the subscriptions, then the
/// replaceables.
#[tokio::test]
async fn relays_changed_keeps_common_link() -> Result<()> {
    let (mut a, mut b, mut c) = (
        FakeRelay::start(usize::MAX).await?,
        FakeRelay::start(usize::MAX).await?,
        FakeRelay::start(usize::MAX).await?,
    );
    let hub = Hub::new()?;
    let client = hub.client("warren", every());
    let keys = Keys::generate();
    client.subscribe(Subscriptions::from([(
        "states".to_owned(),
        Filter::new().kind(Kind::from(10934)),
    )]));
    client.publish_replaceable(&EventBuilder::new(Kind::from(10934), "état").finalize(&keys)?);
    client.set_relays(vec![a.url.clone(), b.url.clone()]);
    for relay in [&mut a, &mut b] {
        let heard = [
            relay.next_kind().await?,
            relay.next_kind().await?,
            relay.next_kind().await?,
        ];
        assert_eq!(heard, ['+', 'R', 'E']);
    }
    client.set_relays(vec![b.url.clone(), c.url.clone()]);
    let heard = [
        c.next_kind().await?,
        c.next_kind().await?,
        c.next_kind().await?,
    ];
    assert_eq!(heard, ['+', 'R', 'E']);
    wait_until("two connected", || hub.connected() == 2).await?;
    assert_eq!(running(&hub), vec![b.url.clone(), c.url.clone()]);
    // B was not connected again: what comes next is a publication.
    let note = EventBuilder::new(Kind::from(1), "note").finalize(&keys)?;
    client.publish(&note);
    assert!(b.next().await?.contains(&note.id.to_hex()));
    Ok(())
}

/// A relay cannot give a client an event of a subscription it was not
/// sent, nor an event its subscription does not ask for.
#[tokio::test]
async fn relay_cannot_route_to_unknown_subscription() -> Result<()> {
    let mut relay = FakeRelay::start(usize::MAX).await?;
    let hub = Hub::new()?;
    let mut client = hub.client("warren", every());
    let keys = Keys::generate();
    client.subscribe(Subscriptions::from([(
        "states".to_owned(),
        Filter::new()
            .kind(Kind::from(10934))
            .author(keys.public_key()),
    )]));
    client.set_relays(vec![relay.url.clone()]);
    assert_eq!(relay.next_kind().await?, '+');
    assert_eq!(relay.next_kind().await?, 'R');
    let state = EventBuilder::new(Kind::from(10934), "état").finalize(&keys)?;
    let note = EventBuilder::new(Kind::from(1), "note").finalize(&keys)?;
    let other = EventBuilder::new(Kind::from(10934), "autre").finalize(&Keys::generate())?;
    for (id, event) in [
        ("warren:inconnu", &state),
        ("warren:states", &note),
        ("warren:states", &other),
        ("warren:states", &state),
    ] {
        relay
            .say
            .send(format!(r#"["EVENT","{id}",{}]"#, event.as_json()))?;
    }
    relay.say.send(r#"["EOSE","warren:inconnu"]"#.to_owned())?;
    relay.say.send(r#"["EOSE","warren:states"]"#.to_owned())?;
    assert_eq!(
        received(&mut client).await?,
        Incoming::Event(Box::new(state))
    );
    assert_eq!(
        received(&mut client).await?,
        Incoming::Ready("states".to_owned())
    );
    assert!(client.try_recv().is_none());
    Ok(())
}

/// A relay that asks the rabbit to prove its key (NIP-42): it answers with
/// an event signed by its key, for this relay and this challenge; once the
/// relay accepts it, the subscription it closed for want of it and the
/// replaceable event it refused are sent again; the others are not.
#[tokio::test]
async fn relay_asking_authentication_is_answered() -> Result<()> {
    let mut relay = FakeRelay::start(usize::MAX).await?;
    let hub = Hub::new()?;
    let keys = Keys::generate();
    hub.set_keys(&keys);
    let client = hub.client("warren", every());
    client.subscribe(Subscriptions::from([
        ("letters".to_owned(), Filter::new().kind(Kind::GiftWrap)),
        ("states".to_owned(), Filter::new().kind(Kind::from(10934))),
    ]));
    let state = EventBuilder::new(Kind::from(10934), "état").finalize(&keys)?;
    client.publish_replaceable(&state);
    client.set_relays(vec![relay.url.clone()]);
    let connection = [
        relay.next_kind().await?,
        relay.next_kind().await?,
        relay.next_kind().await?,
        relay.next_kind().await?,
    ];
    assert_eq!(connection, ['+', 'R', 'R', 'E']);
    relay.say.send(
        r#"["CLOSED","warren:letters","auth-required: DMs to their owner only"]"#.to_owned(),
    )?;
    relay.say.send(format!(
        r#"["OK","{}",false,"auth-required: sign in first"]"#,
        state.id
    ))?;
    relay.say.send(r#"["AUTH","défi-42"]"#.to_owned())?;
    let answer = relay.next().await?;
    let Ok(ClientMessage::Auth(event)) = ClientMessage::from_json(&answer) else {
        anyhow::bail!("not an AUTH: {answer}");
    };
    event.verify()?;
    assert_eq!(event.pubkey, keys.public_key());
    let theirs = nostr::types::RelayUrl::parse(&relay.url.to_string())?;
    assert!(nostr::nips::nip42::is_valid_auth_event(
        &event, &theirs, "défi-42"
    ));
    relay
        .say
        .send(format!(r#"["OK","{}",true,""]"#, event.id))?;
    let letters = relay.next().await?;
    assert!(
        letters.starts_with(r#"["REQ","warren:letters""#),
        "{letters}"
    );
    let again = relay.next().await?;
    assert!(again.contains(&state.id.to_hex()), "{again}");
    // Nothing more: the subscription the relay kept is not asked again.
    let publication = EventBuilder::new(Kind::from(20934), "oreilles").finalize(&keys)?;
    client.publish(&publication);
    assert!(relay.next().await?.contains(&publication.id.to_hex()));
    Ok(())
}

/// A relay that refuses for lack of authentication after its `OK`: the
/// subscription is sent again at once, once only.
#[tokio::test]
async fn refused_after_the_authentication_is_sent_again() -> Result<()> {
    let mut relay = FakeRelay::start(usize::MAX).await?;
    let hub = Hub::new()?;
    let keys = Keys::generate();
    hub.set_keys(&keys);
    let client = hub.client("warren", every());
    client.subscribe(Subscriptions::from([(
        "letters".to_owned(),
        Filter::new().kind(Kind::GiftWrap),
    )]));
    client.set_relays(vec![relay.url.clone()]);
    assert_eq!(
        [relay.next_kind().await?, relay.next_kind().await?],
        ['+', 'R']
    );
    relay.say.send(r#"["AUTH","défi"]"#.to_owned())?;
    let answer = relay.next().await?;
    let Ok(ClientMessage::Auth(event)) = ClientMessage::from_json(&answer) else {
        anyhow::bail!("not an AUTH: {answer}");
    };
    relay
        .say
        .send(format!(r#"["OK","{}",true,""]"#, event.id))?;
    let closed = r#"["CLOSED","warren:letters","auth-required: not yet"]"#;
    relay.say.send(closed.to_owned())?;
    let letters = relay.next().await?;
    assert!(
        letters.starts_with(r#"["REQ","warren:letters""#),
        "{letters}"
    );
    // Refused again: not asked a third time.
    relay.say.send(closed.to_owned())?;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let publication = EventBuilder::new(Kind::from(20934), "oreilles").finalize(&keys)?;
    client.publish(&publication);
    assert!(relay.next().await?.contains(&publication.id.to_hex()));
    Ok(())
}

/// Without the key of the rabbit (no service gave it), a challenge is not
/// answered: the connection goes on.
#[tokio::test]
async fn no_key_no_answer() -> Result<()> {
    let mut relay = FakeRelay::start(usize::MAX).await?;
    let hub = Hub::new()?;
    let client = hub.client("warren", every());
    client.set_relays(vec![relay.url.clone()]);
    assert_eq!(relay.next_kind().await?, '+');
    relay.say.send(r#"["AUTH","défi"]"#.to_owned())?;
    let keys = Keys::generate();
    let publication = EventBuilder::new(Kind::from(20934), "oreilles").finalize(&keys)?;
    // The challenge read before the publication (one task reads both).
    tokio::time::sleep(Duration::from_millis(200)).await;
    client.publish(&publication);
    assert_eq!(relay.next_kind().await?, 'E');
    assert_eq!(client.connected(), 1);
    Ok(())
}

/// A service that does not read loses its events (and is told so); the
/// other services of the same relay still get theirs.
#[tokio::test]
async fn slow_client_does_not_starve_other() -> Result<()> {
    let mut relay = FakeRelay::start(usize::MAX).await?;
    let hub = Hub::new()?;
    let slow = hub.client("slow", every());
    let mut quick = hub.client("quick", every());
    for client in [&slow, &quick] {
        client.subscribe(Subscriptions::from([(
            "notes".to_owned(),
            Filter::new().kind(Kind::from(1)),
        )]));
        client.set_relays(vec![relay.url.clone()]);
    }
    assert_eq!(relay.next_kind().await?, '+');
    assert_eq!(
        [relay.next_kind().await?, relay.next_kind().await?],
        ['R', 'R']
    );
    let keys = Keys::generate();
    for index in 0..40 {
        let note = EventBuilder::new(Kind::from(1), index.to_string()).finalize(&keys)?;
        relay
            .say
            .send(format!(r#"["EVENT","slow:notes",{}]"#, note.as_json()))?;
    }
    let last = EventBuilder::new(Kind::from(1), "à temps").finalize(&keys)?;
    relay
        .say
        .send(format!(r#"["EVENT","quick:notes",{}]"#, last.as_json()))?;
    assert_eq!(received(&mut quick).await?, Incoming::Event(Box::new(last)));
    assert!(slow.take_lost());
    assert!(!slow.take_lost());
    Ok(())
}

/// A relay hears the subscriptions and publications of the services that
/// asked it only; a service asks again: its subscriptions are sent again.
#[tokio::test]
async fn relay_hears_only_its_services() -> Result<()> {
    let (mut mine, mut theirs) = (
        FakeRelay::start(usize::MAX).await?,
        FakeRelay::start(usize::MAX).await?,
    );
    let hub = Hub::new()?;
    let warren = hub.client("warren", every());
    let other = hub.client("other", every());
    warren.set_relays(vec![mine.url.clone()]);
    other.set_relays(vec![theirs.url.clone()]);
    let filter = Filter::new().kind(Kind::from(1));
    warren.subscribe(Subscriptions::from([("notes".to_owned(), filter.clone())]));
    other.subscribe(Subscriptions::from([("notes".to_owned(), filter)]));
    let keys = Keys::generate();
    let (state, note) = (
        EventBuilder::new(Kind::from(10934), "état").finalize(&keys)?,
        EventBuilder::new(Kind::from(1), "note").finalize(&keys)?,
    );
    assert_eq!(mine.next().await?, "+");
    assert!(mine.next().await?.starts_with(r#"["REQ","warren:notes""#));
    assert_eq!(theirs.next().await?, "+");
    assert!(theirs.next().await?.starts_with(r#"["REQ","other:notes""#));
    warren.publish_replaceable(&state);
    warren.publish(&note);
    // The publication, then the replaceable.
    assert!(mine.next().await?.contains(&note.id.to_hex()));
    assert!(mine.next().await?.contains(&state.id.to_hex()));
    warren.ask_again();
    assert!(mine.next().await?.starts_with(r#"["REQ","warren:notes""#));
    // Nothing of the warren on the other relay.
    other.publish(&state);
    assert!(theirs.next().await?.contains(&state.id.to_hex()));
    Ok(())
}

/// A publication for some relays only (an answer to a person, on her
/// relays): the other relays of the service never see it.
#[tokio::test]
async fn publish_on_reaches_those_relays_only() -> Result<()> {
    let (mut hers, mut others) = (
        FakeRelay::start(usize::MAX).await?,
        FakeRelay::start(usize::MAX).await?,
    );
    let hub = Hub::new()?;
    let people = hub.client("people", every());
    people.subscribe(Subscriptions::from([(
        "notes".to_owned(),
        Filter::new().kind(Kind::from(1)),
    )]));
    people.set_relays(vec![hers.url.clone(), others.url.clone()]);
    for relay in [&mut hers, &mut others] {
        assert_eq!(relay.next().await?, "+");
        assert!(relay.next().await?.starts_with(r#"["REQ","people:notes""#));
    }
    let keys = Keys::generate();
    let (answer, note) = (
        EventBuilder::new(Kind::from(1059), "réponse").finalize(&keys)?,
        EventBuilder::new(Kind::from(1), "note").finalize(&keys)?,
    );
    people.publish_on(&answer, std::slice::from_ref(&hers.url));
    people.publish(&note);
    assert!(hers.next().await?.contains(&answer.id.to_hex()));
    assert!(hers.next().await?.contains(&note.id.to_hex()));
    // The other relay hears the note only.
    assert!(others.next().await?.contains(&note.id.to_hex()));
    Ok(())
}

/// The `OK` of a relay to `event`.
fn ok(event: &Event, taken: bool, reason: &str) -> String {
    format!(r#"["OK","{}",{taken},"{reason}"]"#, event.id)
}

/// [`Hub::publish_once`] of `event` to `relay`, in a task of its own.
fn publish_once(
    hub: &Hub,
    relay: &FakeRelay,
    event: &Event,
) -> tokio::task::JoinHandle<Result<()>> {
    let (hub, url, event) = (hub.clone(), relay.url.clone(), event.clone());
    tokio::spawn(async move { hub.publish_once(&url, &event).await })
}

/// One event on a connection of its own: the notices and the answers to
/// other events passed over, it waits for its `OK`, then closes; a relay
/// that refuses says why. Nothing else is sent: no subscription, no event
/// of a client of the hub.
#[tokio::test]
async fn publish_once_waits_for_its_ok() -> Result<()> {
    let mut relay = FakeRelay::start(usize::MAX).await?;
    let hub = Hub::new()?;
    let keys = Keys::generate();
    let event = EventBuilder::new(Kind::from(10937), "{}").finalize(&keys)?;
    let other = EventBuilder::new(Kind::from(1), "autre").finalize(&keys)?;
    let sent = publish_once(&hub, &relay, &event);
    assert_eq!(relay.next().await?, "+");
    assert_eq!(
        relay.next().await?,
        ClientMessage::event(event.clone()).as_json()
    );
    relay.say.send(r#"["NOTICE","bonjour"]"#.to_owned())?;
    relay.say.send(ok(&other, true, ""))?;
    relay.say.send(ok(&event, true, ""))?;
    sent.await??;
    // The close of the WebSocket, and nothing before it.
    assert_eq!(relay.next().await?, "");
    assert_eq!(hub.connected(), 0);
    let refused = publish_once(&hub, &relay, &event);
    assert_eq!(relay.next().await?, "+");
    assert_eq!(relay.next_kind().await?, 'E');
    relay.say.send(ok(&other, false, "blocked: not this one"))?;
    relay
        .say
        .send(ok(&event, false, "rate-limited: slow down"))?;
    let error = refused.await?.err().context("taken")?;
    assert!(
        format!("{error:#}").contains("rate-limited: slow down"),
        "{error:#}"
    );
    Ok(())
}

/// A relay that asks the rabbit to prove its key (NIP-42) is never
/// answered on this connection, even with the key given to the hub: its
/// refusal for want of it is a refusal.
#[tokio::test]
async fn publish_once_never_proves_the_key() -> Result<()> {
    let mut relay = FakeRelay::start(usize::MAX).await?;
    let hub = Hub::new()?;
    hub.set_keys(&Keys::generate());
    let event = EventBuilder::new(Kind::from(10937), "{}").finalize(&Keys::generate())?;
    let sent = publish_once(&hub, &relay, &event);
    assert_eq!(relay.next().await?, "+");
    assert_eq!(relay.next_kind().await?, 'E');
    relay.say.send(r#"["AUTH","défi"]"#.to_owned())?;
    relay
        .say
        .send(ok(&event, false, "auth-required: sign in first"))?;
    let error = sent.await?.err().context("taken")?;
    assert!(format!("{error:#}").contains("auth-required"), "{error:#}");
    // No AUTH: the close comes next.
    assert_eq!(relay.next().await?, "");
    Ok(())
}

/// A relay that never answers is given up after OK_WAIT (paused time); a
/// relay that cannot be reached fails at once.
#[tokio::test]
async fn publish_once_gives_up() -> Result<()> {
    let mut relay = FakeRelay::start(usize::MAX).await?;
    let hub = Hub::new()?;
    let event = EventBuilder::new(Kind::from(10937), "{}").finalize(&Keys::generate())?;
    let sent = publish_once(&hub, &relay, &event);
    assert_eq!(relay.next().await?, "+");
    assert_eq!(relay.next_kind().await?, 'E');
    tokio::time::pause();
    let start = Instant::now();
    let error = sent.await?.err().context("taken")?;
    assert!(start.elapsed() >= relay::OK_WAIT);
    assert!(format!("{error:#}").contains("no answer"), "{error:#}");
    tokio::time::resume();
    let closed = {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        RelayUrl::parse(&format!("ws://127.0.0.1:{port}")).context("url")?
    };
    assert!(hub.publish_once(&closed, &event).await.is_err());
    Ok(())
}

/// The connection of [`Hub::publish_once`] resumes no TLS session: its
/// configuration is not the one of the links (whose sessions the relay
/// would recognize), and its resumption is disabled; that of the links is
/// left as it was.
#[test]
fn publish_once_resumes_no_session() -> Result<()> {
    let hub = Hub::new()?;
    assert!(!Arc::ptr_eq(&hub.0.tls, &hub.0.once_tls));
    let once = format!("{:?}", hub.0.once_tls.resumption);
    assert!(once.contains("NoClientSessionStorage"), "{once}");
    assert!(once.contains("Disabled"), "{once}");
    let links = format!("{:?}", hub.0.tls.resumption);
    assert!(!links.contains("NoClientSessionStorage"), "{links}");
    Ok(())
}

/// Tries public relays (NABZ_ESSAI_RELAIS, addresses separated by spaces)
/// with throwaway keys and a few events: connection, an ephemeral event
/// forwarded, a replaceable one kept, a gift wrap kept and given back, an
/// event of the count of the rabbits kept and given back.
/// Prints the measures; never run by the suites.
#[tokio::test]
#[ignore = "Internet: NABZ_ESSAI_RELAIS=\"wss://… wss://…\""]
async fn essai_relais_publics() -> Result<()> {
    let list = std::env::var("NABZ_ESSAI_RELAIS").unwrap_or_default();
    let tls = relay::tls_config()?;
    for address in list.split_whitespace() {
        let url = RelayUrl::parse(address).context("address")?;
        let result = tokio::time::timeout(Duration::from_secs(60), essai(&url, &tls)).await;
        match result {
            Ok(Ok(report)) => println!("{address}: {report}"),
            Ok(Err(error)) => println!("{address}: ÉCHEC {error:#}"),
            Err(_) => println!("{address}: ÉCHEC délai dépassé"),
        }
    }
    Ok(())
}

async fn essai(url: &RelayUrl, tls: &Arc<rustls::ClientConfig>) -> Result<String> {
    // The kinds of the warren (docs/protocole-garenne.md) and NIP-17's.
    const KIND_SIGNAL: u16 = 20934;
    const KIND_STATE: u16 = 10934;
    use letters::KIND_GIFT_WRAP;
    let start = Instant::now();
    let mut reader = relay::open(url, tls).await?;
    let connected_ms = start.elapsed().as_millis();
    let mut writer = relay::open(url, tls).await?;
    let (alice, bob) = (Keys::generate(), Keys::generate());
    let now = Timestamp::now();
    let request = ClientMessage::req(
        SubscriptionId::new("essai"),
        vec![
            Filter::new()
                .kind(Kind::from(KIND_SIGNAL))
                .pubkey(bob.public_key())
                .since(now),
        ],
    );
    reader.send(Message::text(request.as_json())).await?;
    // EOSE of the subscription before publishing.
    while let Some(message) = reader.next().await {
        if message?.to_text()?.starts_with("[\"EOSE\"") {
            break;
        }
    }
    let signal = EventBuilder::new(Kind::from(KIND_SIGNAL), "essai éphémère")
        .tag(Tag::public_key(bob.public_key()))
        .finalize(&alice)?;
    let sent = Instant::now();
    writer
        .send(Message::text(
            ClientMessage::event(signal.clone()).as_json(),
        ))
        .await?;
    let mut answers = Vec::new();
    let forwarded = loop {
        tokio::select! {
            message = reader.next() => {
                let text = message.context("closed")??.into_text()?.to_string();
                if text.contains(&signal.id.to_hex()) {
                    break Some(sent.elapsed().as_millis());
                }
            }
            message = writer.next() => {
                answers.push(message.context("closed")??.into_text()?.to_string());
            }
            () = tokio::time::sleep(Duration::from_secs(10)) => break None,
        }
    };
    // A burst of ten (a hand playing with the ears): how many arrive?
    let mut burst = std::collections::HashSet::new();
    for index in 0..10 {
        let signal = EventBuilder::new(Kind::from(KIND_SIGNAL), format!("rafale {index}"))
            .tag(Tag::public_key(bob.public_key()))
            .finalize(&alice)?;
        burst.insert(signal.id.to_hex());
        writer
            .send(Message::text(ClientMessage::event(signal).as_json()))
            .await?;
    }
    let mut arrived = 0;
    let deadline = tokio::time::sleep(Duration::from_secs(10));
    tokio::pin!(deadline);
    while arrived < burst.len() {
        tokio::select! {
            message = reader.next() => {
                let text = message.context("closed")??.into_text()?.to_string();
                if burst.iter().any(|id| text.contains(id.as_str())) {
                    arrived += 1;
                }
            }
            message = writer.next() => {
                let text = message.context("closed")??.into_text()?.to_string();
                if text.contains("false") {
                    answers.push(text);
                }
            }
            () = &mut deadline => break,
        }
    }
    // Replaceable and gift wrap, then read back.
    let state = EventBuilder::new(Kind::from(KIND_STATE), "{}")
        .tag(Tag::public_key(bob.public_key()))
        .finalize(&alice)?;
    let wrap = EventBuilder::new(Kind::from(KIND_GIFT_WRAP), "essai")
        .tag(Tag::public_key(bob.public_key()))
        .finalize(&Keys::generate())?;
    // An event of the count of the rabbits (a throwaway rabbit), as nabz
    // sends it (crate::census).
    let census = crate::census::event(&Keys::generate(), jiff::Timestamp::now(), "dev", "other")?;
    for event in [&state, &wrap, &census] {
        writer
            .send(Message::text(ClientMessage::event(event.clone()).as_json()))
            .await?;
        // Its OK (the answers of the burst may come first).
        while let Ok(Some(answer)) =
            tokio::time::timeout(Duration::from_secs(5), writer.next()).await
        {
            let text = answer?.into_text()?.to_string();
            if text.contains(&event.id.to_hex()) {
                answers.push(text);
                break;
            }
        }
    }
    let mut kept = Vec::new();
    for (name, filter) in [
        (
            "etat",
            Filter::new()
                .kind(Kind::from(KIND_STATE))
                .author(alice.public_key()),
        ),
        (
            "enveloppe",
            Filter::new()
                .kind(Kind::from(KIND_GIFT_WRAP))
                .pubkey(bob.public_key()),
        ),
        (
            "compte",
            Filter::new()
                .kind(Kind::from(crate::census::KIND))
                .hashtag(crate::census::TAG)
                .author(census.pubkey),
        ),
    ] {
        let request = ClientMessage::req(SubscriptionId::new(name), vec![filter]);
        reader.send(Message::text(request.as_json())).await?;
        let mut found = false;
        while let Ok(Some(message)) =
            tokio::time::timeout(Duration::from_secs(5), reader.next()).await
        {
            let text = message?.into_text()?.to_string();
            if text.starts_with("[\"EVENT\"") {
                found = true;
            } else if text.starts_with("[\"EOSE\"") || text.starts_with("[\"CLOSED\"") {
                if !found && text.starts_with("[\"CLOSED\"") {
                    answers.push(text);
                }
                break;
            }
        }
        kept.push(format!("{name} {}", if found { "gardé" } else { "absent" }));
    }
    let answers: Vec<String> = answers
        .into_iter()
        .map(|a| a.chars().take(140).collect())
        .collect();
    Ok(format!(
        "connexion {connected_ms} ms ; éphémère {} ; rafale {arrived}/10 ; {} ; réponses {answers:?}",
        forwarded.map_or("NON transmis".to_owned(), |ms| format!(
            "transmis en {ms} ms"
        )),
        kept.join(", ")
    ))
}
