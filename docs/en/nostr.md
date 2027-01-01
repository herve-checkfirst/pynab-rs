**English** · [Français](../nostr.md)

# Nostr in nabz

For whoever writes a nabz service that speaks Nostr. The [Warren](garenne.md) is the first one, the
people (their commands, since 1.7) the second, the doorbell of [Messages](messages.md#the-doorbell)
the third; others (notifications) will plug into the same hub without copying anything. Nothing here
changes what the user sees.

[Back to contents](README.md)

## The Nostr hub: `nabz-rs/src/nostr_hub/`

A module of the `nabz` program (not a crate of its own: it uses the paths and the runtime of
nabz).

| File | Role |
|---|---|
| `mod.rs` | `Hub`: the Nostr hub of the rabbit, one per process (made by `main.rs`); `Client`: what a service holds. |
| `relay.rs` | One task per relay: WebSocket (tokio-tungstenite over our rustls), reconnection from 2 s to 5 min (± 20 %), a ping every 60 s, given up after 150 s of silence, messages of 80 KiB at most, a read buffer of 16 KiB. And `publish_once` (`Hub::publish_once`, 1.20): one event on a connection of its own, opened then closed for it, which waits 10 s for its `OK` and never answers `AUTH`; the same handshake (`open`) as the links. |
| `auth.rs` | Authentication to a relay that asks for it (NIP-42): an answer signed with the rabbit's key (given to the hub by `Hub::set_keys`), four challenges at most per connection; the subscriptions and replaceable events refused for want of it sent again once it is accepted. |
| `gate.rs` | The check of every event received: replay, age, rate per author (30 a minute, every attempt counted, even badly signed), signature; budget of costly checks **shared** by every service, paid at once before an event is remembered; a rate of their own for gift wraps, which never take the half of the budget kept for the authors expected; bounded memory. |
| `letters.rs` | The private messages of the people allowed: NIP-17 (wrap, seal, rumor) and NIP-04 (Damus); date, author and "already read" checked before any signature, ten-minute window, not from before the start, no replay, six a minute per person. And the rabbit's answers (`write`): NIP-17 (rumor 14, seal 13, wrap 1059 of a throwaway key dated at random in the two past days) or NIP-04. |
| `identity.rs` | The key of the rabbit: `nabwarrend/etat/nostr.key` (the 1.4.0 path, kept), 0600, never replaced, never logged, saved by nabzctl; read (or made) at the start of nabz and given to the hub, whether the Warren is on or not; a service takes it back through `Hub::keys`. |
| `profile.rs` | What the rabbit says of itself: profile (kind 0), relays (10002), message relays (10050); never a relay of the house (`ws://`, private address, `.lan`, `.local`…). |

## The hub and its clients

- The hub connects to the relays its clients ask (eight at most, the clients taken in the order
  of their rank, `RANKS` in `mod.rs`: the Warren first, then the people, then the doorbell of
  the message server, then the others in the order of their names; a relay left out is
  logged), and to none without a client: a service stopped takes its relays away.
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

## Three services on the hub

| Client | Service | What it reads | What it publishes |
|---|---|---|---|
| `warren` | `src/warren/`: the Warren, rabbit to rabbit | the kinds 10934, 20934, 20935 of the family; since 1.17, the family records (10935) of the family and of the kits that left, the meetings of the crushes (20934) | its state, its ears, its record; the profile and the lists of relays (kinds 0, 10002, 10050) |
| `people` | `src/people/`: the people allowed | the private messages (1059 from anyone, 4 from the people) and the 10050 list of the people | the answers (`letters::write`) |
| `doorbell` | `src/messages/doorbell.rs`: the doorbell of the message server | the kind 20936 of the server | nothing |

The first two run while the Warren row is on (the second only if a person is allowed), with the same
key and the relays of the row; `people` adds at most two relays of each person (`wss://`, no relay
of the house), learned from her 10050 list and kept in memory. An answer goes only to the relays of
its recipient (`Client::publish_on`, `Postbox::relays_for`), or, if none is connected, to those of
the Warren row: the relays of the other people never see it. The third, `doorbell`, runs as soon as
the rabbit is enrolled on a message server that has a doorbell, whether the Warren is on or not (see
below).

The commands themselves are apart from the channel, in `src/commands/` (parsing, help, running,
conversations in memory), shared by Telegram and Nostr. `people` hands each opened letter to its
`Desk` and encrypts the answer; it sends `/oreilles`, `/pense`, `/fairedanser` and `/partager`
(1.16) to the Warren through a channel (`warren::Asks`, `main.rs`), which moves the ears as by hand
or sends the gift to the family (kind 20934); `Asks` also keeps the time of the last gift to each
member, to say to wait a minute rather than send it for nothing. The button "Share with the family"
of the NFC tags page goes through the database (`nabwarrend_config.share_request`) and SIGUSR1, as
"Leave the family" does; what the other rabbits share is kept in `nabwarrend_offer` for the page
(`src/warren/share.rs`). Since 1.15, `people` also writes by itself: the alerts (`people::alerts`,
raised by `services::supervise`, the climate and the search for a new version), sent like answers to
the people who receive them, once each, kept one hour at most when no relay is connected. The remote
help (`commands/remote.rs`) goes through a file of one word, read by a systemd unit of root
(`nabz-aide-distance.path`): nabz gains no right. For `/journal` (1.19), root answers with a file
that nabz reads back in a task of its own: `commands/journal.rs` formats it and masks the addresses,
e-mails, Wi-Fi networks (those NetworkManager knows, read on the system bus) and tokens, and the
text comes back to the service that asked for it (`people`, or the Telegram bot) through a channel
(`commands::world::Later`), without holding the other messages; one `/journal` at a time for both
(`commands::world::JournalTurn`, made once when nabz starts: the row switched off and on keeps it).
The hub itself did not change. The Warren no longer opens any private message. The weather of
elsewhere (`/meteo Moscou dimanche`, `src/weather_query/`) is one for the rabbit, shared by Telegram
and Nostr (`commands::world::Common`): the same places kept, the same limit of 10 requests an hour
to Météo-France. The texts said (a person's free text, weather said, MQTT) all go through a single
`messages::Speaker`, a queue of four (see [Messages](messages.md#the-texts-said-on-demand)).

For another service: a client name in `RANKS`, a narrow `Admit`, its own `Gate` (or a `Postbox`,
`src/people/postbox.rs`, if it reads the messages of the people), the budget of the hub
(`hub.budget()`). The test `two_services_share_one_connection` (`nostr_hub/tests.rs`) puts two
clients on a fake relay; `answer_published_on_the_relays_of_the_person` (`people/tests.rs`)
follows an answer up to the relays of a person.

### The doorbell of the message server: the `doorbell` client

The Messages service (`nabz-rs/src/messages/doorbell.rs`, see
[Messages](messages.md#the-doorbell)) holds the `doorbell` client (rank 3), only when the rabbit
is enrolled on a server that has a doorbell:

- at start-up then every 24 h (every hour after a failure), `PUT /api/v1/nostr`
  `{"cle": "<rabbit's public key>"}` with the rabbit's token; the answer
  `{"cle": "<server's key>", "relais": ["wss://…"]}` gives the relays (the first two valid ones,
  same rules as the Warren's: `ws://` only at home). 404 or 405: a server without a doorbell,
  nothing but the regular check, with no error;
- a subscription `doorbell:rings`, `{"kinds": [20936], "authors": [server's key], "#p":
  [rabbit's key]}` (ephemeral kind: nothing is kept by the relays); the `Admit` takes only the
  empty events of the server's key addressed to the rabbit alone (a single `p` tag, its own: a
  relay may send anything), then the `Gate` checks the age (two minutes at most), the replay and
  the signature. The server's key is public: fake rings in its name (well formed, badly signed)
  count in its rate of 30 a minute, and so take no more of the shared budget; at worst, the
  doorbell is silent for the rest of the minute and the regular check takes over;
- if the client is replaced (another one of the same name in the hub), the doorbell is asked
  again an hour later, not at the renewal of the next day;
- an accepted ring wakes the check of the messages (at most one every 5 s) and the text of the
  `messages::Speaker` waiting for its voice, never anything else: all that follows goes through
  the message server, with the rabbit's token.

The message server signs these events with `nabz-voix/src/nabz_voix/nostr.py`; an event of
that code (`nabz-voix/tests/vecteur-sonnette.json`) is read back and verified by the `nostr`
crate (test `ring_of_the_python_server_is_verified`).

## What does not change

The messages between rabbits (kinds 10934, 20934, 20935, NIP-44 envelope, marriage code) are those
of 1.4.0. 1.17 only adds optional fields, messages that a 1.16 rabbit ignores and the family
record (10935), which it does not read.

Vectors written by 1.4.0 (`src/warren/vecteurs-1.4.0.json`) and by 1.17.0
(`src/warren/vecteurs-1.17.0.json`: `join`/`knock`/`welcome`/`crush`/`no`, record, `meadow`,
`adieu`) are read again and compared with what the current code writes (`src/warren/vectors.rs`).
The details are in [The Warren protocol](protocole-garenne.md).
