**English** · [Français](../nostr.md)

# Nostr in nabz

For whoever writes a nabz service that speaks Nostr. The [Warren](garenne.md) is the first one;
others (commands, notifications) will plug into the same hub without copying anything. Nothing
here changes what the user sees.

[Back to contents](README.md)

## The Nostr hub: `nabz-rs/src/nostr_hub/`

A module of the `nabz` program (not a crate of its own: it uses the paths and the runtime of
nabz).

| File | Role |
|---|---|
| `mod.rs` | `Hub`: the Nostr hub of the rabbit, one per process (made by `main.rs`); `Client`: what a service holds. |
| `relay.rs` | One task per relay: WebSocket (tokio-tungstenite over our rustls), reconnection from 2 s to 5 min (± 20 %), a ping every 60 s, given up after 150 s of silence, messages of 80 KiB at most, a read buffer of 16 KiB. |
| `auth.rs` | Authentication to a relay that asks for it (NIP-42): an answer signed with the rabbit's key (given to the hub by `Hub::set_keys`), four challenges at most per connection; the subscriptions and replaceable events refused for want of it sent again once it is accepted. |
| `gate.rs` | The check of every event received: replay, age, rate per author, signature; budget of costly checks **shared** by every service, paid at once before an event is remembered; a rate of their own for gift wraps, which never take the half of the budget kept for the authors expected; bounded memory. |
| `letters.rs` | The private messages of the people allowed: NIP-17 (wrap, seal, rumor) and NIP-04 (Damus); date, author and "already read" checked before any signature, ten-minute window, not from before the start, no replay, six a minute per person. |
| `identity.rs` | The key of the rabbit: `nabwarrend/etat/nostr.key` (the 1.4.0 path, kept), 0600, never replaced, never logged, saved by nabzctl. |
| `profile.rs` | What the rabbit says of itself: profile (kind 0), relays (10002), message relays (10050); never a relay of the house (`ws://`, private address, `.lan`, `.local`…). |

## The hub and its clients

- The hub connects to the relays its clients ask (eight at most, the clients taken in the order
  of their names; a relay left out is logged), and to none without a client: a service stopped
  takes its relays away.
- Each relay gets the subscriptions and publications of the clients that asked it only,
  **always in this order**: subscriptions, publications, replaceable events (a publication that
  waits for an answer goes after the subscription to that answer).
- A subscription has the id `<client>:<id>`. An event goes to the client of that subscription
  only, if the subscription was sent to this relay, the event matches its filter, and the client
  takes it (its `Admit`: the kinds, sizes and authors it reads, checked on arrival, before the
  queue of 32 messages). The client gets `Incoming::Ready(id)` (without the prefix) at the end of
  the stored events of a subscription.
- A slow client does not hold the relay: its queue full, the event is lost and counted
  (`Client::take_lost`); `Client::ask_again` then asks again for the stored events.
- A client of the same name (service started again) replaces the old one: the old one can change
  nothing any more, and dropping it does not erase the new one.
- The check (`Gate`) and the inbox (`Inbox`) belong to each service, pure and tested without a
  network; only the budget of checks is shared (`hub.budget()`, given to `Gate::new`).

## Another service, as an example

Not wired: what a service would need to read, say, commands sent by the people allowed. The test
`two_services_share_one_connection` (`nostr_hub/tests.rs`) does the same with two clients on a
fake relay.

```rust
use crate::nostr_hub::{gate::Gate, letters::Inbox, Hub, Incoming, Subscriptions};

pub async fn run(hub: Hub, keys: Keys, people: BTreeSet<PublicKey>, relays: Vec<RelayUrl>) {
    let mut gate = Gate::new(hub.budget());
    let mut inbox = Inbox::new(now());
    inbox.set_people(people);
    let allowed = inbox.people();
    let mut client = hub.client(
        "commands",
        Arc::new(move |event| event.kind == Kind::from(4) && allowed.contains(&event.pubkey)),
    );
    client.set_relays(relays);
    client.subscribe(Subscriptions::from_iter(
        inbox
            .subscriptions(keys.public_key())
            .into_iter()
            .map(|(id, filter)| (id.to_owned(), filter)),
    ));
    while let Some(incoming) = client.recv().await {
        if let Incoming::Event(event) = incoming
            && let Ok(letter) = inbox.receive(&keys, &mut gate, &event, now())
        {
            // letter.author, letter.text: never in the logs.
        }
    }
}
```

Open point: two services reading the messages of the same people would each get the same wrap
(and each open it); sharing one opening, and choosing the service by command, will be decided
with the second service. The relays and the profile are today those of the Warren row.

## What does not change

The messages between rabbits (kinds 10934, 20934, 20935, NIP-44 envelope, marriage code) are those
of 1.4.0: vectors written by 1.4.0 (`src/warren/vecteurs-1.4.0.json`) are read again and compared
with what the current code writes (`src/warren/vectors.rs`). The details are in
[The Warren protocol](protocole-garenne.md).
