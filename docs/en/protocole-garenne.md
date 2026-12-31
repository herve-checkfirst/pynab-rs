**English** · [Français](../protocole-garenne.md)

# The Warren protocol

The messages the rabbits of the [Warren](garenne.md) exchange over Nostr. Specific to nabz
(version 1 of the contents), implemented in `nabz-rs/src/warren/`: `protocol.rs` (messages,
envelope), `pairing.rs` (code), `family.rs` (the core, without network). The messages of the
people and their commands are read by the service of the people, `nabz-rs/src/people/` (since
1.7). The connection to the relays, the check of the events received and the key of the rabbit
belong to the Nostr hub, `nabz-rs/src/nostr_hub/`
([Nostr in nabz](nostr.md)); the address of a relay and the number of rabbits of a family are in
`nabz-rs/nabpresence/src/warren.rs`, read the same way by the row.

[Back to contents](README.md)

## The words of the family (1.17)

The same rabbit is said one way on the screen, another in the code, a third on the wire (the
messages): this table links them.

| On the screen | In the code | On the wire |
|---|---|---|
| free, without parents | `Status::Free` | `free` (`join`) |
| free, a former kit that left the burrow | `Status::Grown` | `grown` (`join`) |
| kit at the burrow of its parents | `Status::Nest`; role `FamilyRole::Kit` seen from the parents | `nest` (`knock`) |
| in a couple, or a single parent (it founded its burrow) | `Status::Founder`; role `FamilyRole::Spouse` seen from the spouse | `founder` (`knock`) |
| married on Mastodon, or a proposal under way | `Status::Mastodon`, `married_on_mastodon` | `mastodon` (`knock`) |
| family from before (1.17), without roles | "simple family": `Situation::Simple`, `Status::Simple`; empty role in the database (`nabwarrend_member.role`) | `simple` (`knock`); `welcome` without `tie` |
| spouse, kit (the tie a code makes) | `Tie::Spouse`, `Tie::Kit` | `tie`: `spouse`, `kit` |
| crush | `crush` | `crush`, `meadow`, `adieu` |
| Let this crush pass | `let_pass` (`let_pass_request`) | `adieu` |
| Stop waiting | `forget` (`forget_request`) | — (nothing is sent) |

A family from before is thus the same thing everywhere: "simple family" in the code, empty role in
the database, `simple` on the wire.

## The keys

Each rabbit has its Nostr key (secp256k1), created on the first start of the service in
`nabwarrend/etat/nostr.key` (hexadecimal, mode 0600, folder 0700). Its public key identifies it in
the family and to the people who write to it.

## The events

All are signed Nostr events (NIP-01).

| kind | Nature | Signed by | Tags | Content |
|---|---|---|---|---|
| 10934 | replaceable: **state** (the last one of each rabbit) | a member | `p` of each recipient | envelope |
| 20934 | ephemeral: **wink**, since 1.15 **"thinking of you"** and **choreography**, since 1.16 **sharing a tag**, since 1.20 **greeting of Rabbit Day** | a member | `p` of each recipient | envelope |
| 20935 | ephemeral: **pairing** | the key of the code | none | NIP-44 from the key of the code to itself |
| 10935 | replaceable: **family record** (1.17) | a member | `p` of each recipient | envelope |
| 1059 | message of a person (NIP-17), and answer of the rabbit | a throwaway key (NIP-59) | `p` of the recipient | encrypted seal |
| 4 | message of a person (NIP-04, Damus), and answer of the rabbit | the author | `p` of the recipient | encrypted text (NIP-04) |
| 10050 | relays of the messages of a person, read | the person | `relay` of each relay | empty |
| 0 | profile of the rabbit, published | the rabbit | none | `{"name","display_name","about"}` |
| 10002 | relays of the rabbit (NIP-65), published | the rabbit | `r` of each `wss://` relay | empty |
| 10050 | message relays of the rabbit (NIP-17), published | the rabbit | `relay` of each `wss://` relay | empty |

The kinds 4, 0, 10002 and 10050 (coming version, see [Versions](versions.md)) only concern people
and their applications: the messages between rabbits do not change, a rabbit of that version
marries a 1.4.0 rabbit. The profile and the lists of relays are published only if at least one
person is allowed (taken back, empty, when nobody is any more), again at each connection to a
relay, and again when the relays, the name or the time change (their date only grows); they name
neither the family nor a relay of the house (`ws://`, private address, local name, even in
`wss://`).

The ears and the members have **one channel**: the state. A rabbit publishes it each time its
ears move and each time the members it knows change; the relays keep the last one of each rabbit,
and a rabbit back online reads it. The ephemeral event only carries the wink and, since 1.15, the
gifts of an allowed person (`/pense`, `/fairedanser`): for the whole family, or for one member
(the only `p` and the only entry of the envelope are then hers).

The **envelope** encrypts one content for the whole family in a single event: a JSON object that
maps the public key (hexadecimal) of each recipient to the NIP-44 v2 ciphertext from the author
to it. The recipients of a state are the other present members (eight at most, the family first).
Each ciphertext is 8 KiB at most: beyond, it is not opened.

The clear content is JSON, with `"v": 1`:

- state: `{"v":1,"ears":[4,12],"ears_at":…,"members":[…]}` (`ears` is `null` until an ear has
  moved; `ears_at` in milliseconds);
- wink: `{"v":1,"type":"wink"}`;
- "thinking of you" (1.15): `{"v":1,"type":"thinking"}`;
- choreography (1.15): `{"v":1,"type":"dance","choreography":{"tempo_ms":100,"steps":[…]}}`, the
  model of the Choreographies page, 5000 bytes at most in clear (the sending rabbit refuses
  beyond), checked on reception as a choreography of the page (tempo, number of steps, values).
  It lasts one minute at most (`GIFT_MAX_MS`; refused beyond, when sent as when received). The
  receiving rabbit plays it once, with an expiration of one minute: asleep or busy, it forgets
  it. It plays one gift ("thinking of you" or choreography) a minute per member at most
  (`GIFT_EVERY_SECS`), the wink always: the others are refused (rate). A rabbit on 1.14 or older opens these two messages, cannot read them and drops them;
- greeting of Rabbit Day (1.20): `{"v":1,"type":"rabbit_day"}`, without a text, sent to the
  whole family by a rabbit that celebrates the Day, the first time it celebrates it that day
  (never in answer to a greeting: no loop). Counted as a gift (one a minute per member), and
  played once in 20 hours at most, whoever the member (`RABBIT_DAY_EVERY_SECS`), with an
  expiration at the end of the day of the receiving rabbit, in its time zone: asleep, it plays it
  when it wakes up; refused from a crush. A rabbit that does not celebrate the Day opens
  it and does not play it; a rabbit on 1.19 or older cannot read it and drops it;
- sharing a tag (1.16), of four kinds only, counted as a gift (one a minute per member):
  - radio: `{"v":1,"type":"radio","name":"FIP","url":"https://…"}`;
  - podcast: `{"v":1,"type":"podcast","name":"…","url":"https://…"}`;
  - audio book: `{"v":1,"type":"book","id":47,"title":"…","language":"French"}` (the number of
    the book at LibriVox; the rabbit that receives it takes it from its own catalogue);
  - choreography: `{"v":1,"type":"choreography","title":"…","choreography":{…}}`, bounded as
    above.

  Names and titles are bounded (60 characters for a name, 200 for the title of a book), without
  control nor invisible characters; an address starts with `http://` or `https://` (500
  characters at most), without a user or a password. An address that leads to the house (the
  rabbit itself, an IP address that is not public, read as HTTP clients read it:
  `http://2130706433/` is 127.0.0.1) is refused when sent, when received, and again when the
  person accepts it. A host name, or a redirection, is judged when the rabbit that accepts it
  fetches it, by the Internet only: the radio when it is tried, the podcast at each check of its
  feed. A public name that would later point to the house ("DNS rebinding") is ruled out for a
  radio too: nabd-rs (1.19) checks every address and every redirection again when it plays it.
  Nothing else travels: no webhook, no IFTTT, no shut-down. An offer that, written again by the
  rabbit that receives it, would be longer than 5000 bytes (the bound of a signal sent) is refused. The rabbit that receives it
  keeps it (eight at most, the same
  offer of the same member once) for its NFC tags page, with a pink wink, without sound; asleep,
  it keeps it without a wink. The offers of a member who leaves the family go with them. A rabbit
  on 1.15 or older cannot read them and drops them;
- members: `[{"key":"<hex>","name":"…","present":true,"at":…}]`, 16 at most: the present ones,
  then the latest departures. A name refused (an older rule took more) becomes empty, "a rabbit
  without a name"; the other members are kept.

A full state (16 members with names of 40 characters of 4 bytes, encrypted for 8 rabbits) fits in
64 KiB.

## The members

The **members** form a "last writer wins" set: for each key, the entry with the greatest `at`
wins; on a tie, a departure, then the greatest name. Every rabbit reaches the same result,
whatever the order of the messages.

- `at` is in milliseconds, and always **after the entry known** for the same key (a Lamport clock:
  `max(now, known + 1)`): the departure of a rabbit whose clock is late still wins over the
  arrival another one wrote, and a return wins over a departure.
- An `at` more than 30 s after the clock of the rabbit that receives it is ignored (an endless
  `at` would freeze the entry).
- **Any member can bring a rabbit in; only a rabbit can take itself out**: a `present: false`
  entry is taken only from the state of the rabbit that leaves. A rabbit never applies to itself
  what another one writes about it.
- A departure is kept 30 days (by the clock of the rabbit that keeps it), so that an old message
  does not bring the rabbit back. Beyond, a forgotten key is not taken back from a state that
  dates it more than 30 days ago: a rabbit long offline does not bring back a ghost.
- **The family** is the first eight present entries by (`at`, key). Two invitations at the same
  time can make nine present: every rabbit leaves out the same one, the last arrived, which
  learns it from the states (it is one of their recipients), takes itself out and shows "family
  full".
- 32 entries are kept at most; a new key beyond takes the place of the oldest departure.
- A name has 40 characters at most; an ear, 0 to 16.

When the members it knows change (an arrival, a departure), a rabbit publishes its state again:
two newcomers invited at the same time by two different rabbits learn each other that way, and
the state kept by the relays can be read by the new list.

## The ears

The ears of a state are the last ones its author knows, with `ears_at`. A rabbit takes them if
they are newer than its own (and not more than 30 s in the future); they **sound** (a small
sound) if they moved less than 120 s ago, otherwise (a rabbit back online) they move silently.
The same state received from several relays moves the ears once.

## The marriage

1. Rabbit A draws a code of four words from the French BIP-39 list without accents (2048 words,
   44 bits), valid for ten minutes.
2. A and B (which copied the code) derive the same secret key E from it:
   `Argon2id(code, salt "nabz-garenne-v1", 8 MiB, 3 passes, 1 lane)`, 32 bytes (one derivation at
   a time on the rabbit). The public key of E is the label of their rendezvous: each subscribes to
   the 20935 events it signs.
3. B waits for its subscription to be in place (end of stored events, EOSE, of a relay; 5 s at
   most), then publishes `{"v":1,"type":"join","key":B,"name":…}` signed and encrypted by E, again
   every 20 seconds until answered.
4. A adds B to the members and answers `{"v":1,"type":"welcome","to":B,"from":A,"members":[…]}`,
   then publishes its state. The code is used up: a `join` from another key is ignored, a repeated
   `join` from B gets the same `welcome`. If the family of A already has eight rabbits, A answers
   `{"v":1,"type":"full","to":B}` to every request.
5. B checks that `to` is its key and that A is present after the merge, takes the members,
   forgets the code, publishes its state. Each rabbit that sees a new member arrive performs the
   ceremony.

The code is neither sent nor logged; only the public key of E appears on the relays. Finding the
code from it takes on average 2^43 Argon2 computations of 8 MiB: out of reach in ten minutes, and
the code is useless afterwards. The marriage has no confirmation: the row of each rabbit shows a
**print** of three words of each key (SHA-256 of the key, 33 bits), to compare on both rabbits.

## The marriage since 1.17

The same meetings (salt `nabz-garenne-v1`, key E, kind 20935, `"v":1`) serve the marriage, the
birth and the crush: rabbit A chooses what its code makes (`pairing_intent`: `marry`, `kit`,
`crush`), rabbit B accepts it in the same field. The messages of 1.16 gain optional fields, which a
1.16 rabbit ignores; three messages are added, which it ignores too:

| Message | Who | Fields |
|---|---|---|
| `join` | a **free** rabbit that accepts | `key`, `name`, + `status` (`free`, or `grown`: a former kit, it has parents), `crushes_full`; absent: a 1.16 rabbit, free by force |
| `knock` | a rabbit **that is not free** (at the burrow, in a couple or a single parent, married on Mastodon, in a family from before) | `key`, `name`, `status` (`nest`, `founder`, `mastodon`, `simple`), `crushes_full` |
| `welcome` | A, for a marriage or a birth | `to`, `from`, `members`, + `tie` (`spouse` or `kit`), `family` (the name), `parents` (both keys, birth), `grandparents` (names); without `tie`: A is on 1.16 (family from before) |
| `crush` | A, for a crush | `to`, `from`, `name`, `family` (its family name, or empty) |
| `no` | A, refusal | `to`, `why`: `adoption`, `married`, `busy`, `kin`, `crushes`, `old` |
| `full` | A, family full | `to` (unchanged) |

`crushes_full` is a boolean, written only when true (the rabbit has three crushes already): the
number of crushes is never sent, not even to a future spouse.

Why `knock`: a rabbit that is not free must not be welcomed by a 1.16 rabbit, which would answer
`welcome` and keep it as a ghost; a 1.16 rabbit ignores `knock`, the code expires harmlessly (the
row of B asks, after a minute, whether the other rabbit is on 1.17 or later).

What A answers, depending on B and the code:

| B | `marry` | `kit` | `crush` |
|---|---|---|---|
| 1.16 (`join` without `status`) | `welcome spouse` (B sees a family from before) | `welcome kit` | `no old` (ignored by B; A notes nothing) |
| free, without parents (`free`) | `welcome spouse` | `welcome kit` | `crush` |
| free, former kit (`grown`) | `welcome spouse` | `no adoption` | `crush` |
| at the burrow (`nest`) | `welcome spouse` (B leaves its burrow) | `no adoption` | `crush` |
| in a couple or a single parent, married on Mastodon (`founder`, `mastodon`) | `no married` | `no married` | `crush` |
| in a family from before (`simple`) | `no busy` | `no busy` | `crush` |
| already of the family of A | `no kin` | `no kin` | `no kin` |
| three crushes, on A or on B | — (not applicable) | — (not applicable) | `no crushes` |
| family of A full | `full` | `full` | — (not applicable: a crush does not join the family) |

The cases that come from A itself, whatever B: a `marry` code of a rabbit in a couple or married on
Mastodon gets `no married`; a `marry` code of a rabbit of a family from before brings a free rabbit
in as before (`welcome` without `tie`), `no busy` otherwise; a kit at the burrow that gives a
`marry` code leaves to found a new couple, and its full family does not count (never `full`). A
`kit` code of a rabbit that is neither in a couple nor a single parent gets `no busy`.

A notes the tie when it sends its answer; B checks on its side (`to` is its key, A is not of its
family) before applying it. An unknown value of `status`, `tie` or `why` means "nothing" (family
from before, generic refusal): a later version can add some. A kit that marries first leaves the
burrow of its parents (a state of leave published), then forms the new couple.

## The family record (1.17)

A **replaceable event of kind 10935**, signed by its author, in the same envelope as the state
(`p` tags of the recipients: the other present members, plus its parents if it left their burrow,
nine at most). A 1.16 rabbit does not subscribe to it: it never sees it. The state (10934) stays
that of 1.4.0, byte for byte: nothing of the roles, the name or the crushes goes into it.

```json
{"v":1,
 "family":  {"spouse":"<hex>", "wed_at":1800000000000,
             "name":{"text":"des Carottes","at":1800000000000},
             "kits":["<hex>"], "parents":["<hex>","<hex>"]},
 "lineage": {"born":{"parents":["Biscotte","Flocon"],"family":"des Carottes",
                     "grandparents":["Noisette","Réglisse"]},
             "left_at":1800000000000,
             "spouse":"Caramel", "family":"du Trèfle",
             "children":[{"name":"Grain","at":1800000000000}]}}
```

- 4000 bytes at most in clear; empty fields are not written; an unknown field is ignored, `v`
  stays 1 forever (only optional fields are added).
- `family` is encrypted for the family only; the parents outside the burrow receive the same
  event, but their ciphertext holds only `{"v":1,"lineage":{…}}`: names, no key
  (`protocol::seal_for` encrypts one text per recipient; `seal` calls it with a single text).
- **The roles** are computed from the records, the same way on every rabbit: two rabbits are
  **spouses** if their records name each other (`spouse`), or if one names the other and the other
  has no record (a 1.16 rabbit); a rabbit is a **kit** if its record names its parents and the
  record of one of its parents names it in `kits` (the parent attests; a claim alone is worth
  nothing); otherwise, it is "of the family". Six kits attested at most with a couple, seven for a
  single parent.
- `name`: the family name, "the last writer wins" between the spouses (Lamport `at`, on a tie the
  greatest text); the kits read it in the record of their parents. A name refused (rules of a
  rabbit name) becomes empty.
- `left_at`: when the author left the burrow of its parents. A member that receives from a rabbit
  of its family a signed record whose `left_at` follows its known entry applies its leave, as if it
  came from its state (it is its own word, signed): a 1.17 rabbit offline at the time of the leave
  keeps no ghost; a 1.16 rabbit keeps one, as before. A `left_at` more than 30 s in the future, or
  before the known entry, is ignored.
- The lineage: two generations above (grandparents copied from the record of the parents at
  birth, frozen), two below (12 children kept, 6 kits that left followed, 6 grandchildren each).
  The parents-in-law are neither shown nor followed.
- The record is signed again every week (`created_at` growing, kept as that of the state): the
  proof of life. A member whose record was not signed again for 90 days "gives no news"; "Stop
  waiting" takes it out of the family of this rabbit only (nobody excludes anybody on the others);
  if it writes again, it comes back.

## The crushes (1.17)

A crush is born of an accepted code (`crush`), between two 1.17 rabbits that are not of the same
family, three crushes at most each. It lives neither in the members, nor in the state, nor in the
record: the interface and the messages of the family never show the crushes. A curious person who
reads the relays can still see that a rabbit writes every evening to a key outside the family (the
`p` tags are in clear). Two signals are added to kind 20934, in an envelope with a
single recipient, the crush:

- the evening meeting: `{"v":1,"type":"meadow"}`, sent once an evening at meadow time (the sunset
  of the town of the Weather row, between 5 pm and 9:30 pm; 7 pm without a town); the time of the
  meadow is shifted at random (up to half an hour), so as not to tell the town; one played per 20
  hours and per crush, the others refused (rate);
- the farewell: `{"v":1,"type":"adieu"}`, when the rabbit lets the crush pass.

A crush without a meeting for 30 days passes quietly; a crush that joins the family (marriage,
birth) fades away. From a crush, the rabbit accepts only `meadow` and `adieu`; from a member,
every other type, but not these two.

The messages of 1.17 (`join`/`knock`/`welcome`/`crush`/`no`, the record, `meadow`, `adieu`) have
their test vectors, `nabz-rs/src/warren/vecteurs-1.17.0.json`, beside those of 1.4.0: a later
version must read them again as they are.

## Leaving

The rabbit that leaves the family publishes for the others a last state where it is marked
`present: false`, then forgets the family. The others remove it and play the farewell sound. Only
its own row makes it leave.

## The time

The rabbit has no clock of its own: until the network time has come
(`/run/systemd/timesync/synchronized` newer than the boot), the service waits, and the row shows
"Waiting for the network time". A state is always signed after the previous one (`created_at`
kept in the database: the relays keep the newest); when the clock jumps by more than a minute, the
state is published again.

## Receiving

An event is taken if it passes, in this order (the cheap checks first):

1. the kind and the size, as soon as it arrives from the relay (otherwise it does not enter the
   queue);
2. the announced author: a present member for a state or a wink, the key of the code for a
   pairing; since 1.17, a present member or a kit followed for a record, a crush for a meeting or
   a farewell; a stranger costs no signature check;
3. duplicates (the same event from several relays, or replayed);
4. age: a wink (or a gift) or a pairing made less than 120 s ago (or 30 s in the future); a state, whatever
   its age, but not from the future;
5. rate: 30 events a minute per author, 256 authors a minute at most; the wraps of the messages of
   people (throwaway keys) apart: 60 a minute at most;
6. the id (a hash, out of the budget); a forged signature already seen is refused without any
   computation;
7. a global budget of the costly operations (signature check, decryption): 120 at once, then 20
   a second, the whole cost of an event paid at once **before** it is remembered (refused for want
   of budget, it is read from another relay, or asked again of the relays 30 s later); the wraps
   never take the half kept for the authors expected (members, code, people): strangers cannot
   starve the family;
8. the signature;
9. the content (version, bounded values).

The logs only give reasons for refusals, never a full key, a name or a text.

## Messages of people

Subscription to the 1059 events addressed to the rabbit (`#p`), dated two days back at most (NIP-59
moves their date back), 50 at most, only if the list of people is not empty. A wrap already opened
(the rabbit keeps 512), or dated more than two days before the earliest message taken, is refused
without any computation. Unwrapping: the wrap (NIP-44, throwaway key: its signature and one
decryption, counted in the budget), then the kind 13 seal: if it is not signed by a person of the
list, the message is refused **before** it is opened (its signature is checked, within the budget,
only to name the stranger in the log); otherwise its signature, then the unsigned kind 14 rumor,
whose author must be the signer of the seal. The message is taken if the rumor is less than ten
minutes old and not from before the start of the service nor from before its author was allowed
(minus a minute), if it was not seen already, and within 6 messages a minute per person. The message
goes to the commands (`nabz-rs/src/commands/`, see
[Warren](garenne.md#the-people-allowed-to-write-to-the-rabbit)): `/oreilles L R` (or `/ears L R`)
moves the ears, through the Warren, as by hand; a text that is not a command makes a wink and, if
allowed, is read aloud: cut at 280 characters, one text after the other, 4 waiting at most.

The answers (since 1.7), 10 a minute per person at most, in the format of the person's last
message: NIP-17, a kind 14 rumor of the rabbit (tag `p` of the person), sealed (kind 13, signed by
the rabbit, dated at random in the two past days) then wrapped (kind 1059, throwaway key, dated
likewise); or NIP-04 (kind 4, signed by the rabbit). They go to the relays of the row and to two
at most of the `wss://` relays of the 10050 list of each person (subscription to these lists,
kept in memory, the latest of each).

NIP-04 (Damus 1.17): subscription to the 4 events addressed to the rabbit (`#p`), since the
start of the service (minus a minute), 50 at most, without naming the people of the list. A
message of an author not in the list is dropped as it arrives, before any computation;
otherwise: size, `p` of the rabbit, date, already read, duplicates, rate, then signature and
decryption (paid together from the budget), and the same
rules as NIP-17 (ten minutes, not before the start, already seen, 6 messages a minute per person,
NIP-04 and NIP-17 together).

## Transport

One WebSocket connection per relay (`wss://`, TLS by rustls; `ws://`, unencrypted, only for a
relay of the house: a name without a dot, `localhost`, `.local`, `.lan`, `.home.arpa`,
`.internal`, a private IPv4 address), eight relays at most. At each connection, the rabbit sends
its subscriptions (states and winks of the members, pairing in progress, messages of people; their
filters do not change by themselves: a relay is not asked again for nothing) and publishes its
state again. On each connection, what is sent always goes in this order: subscriptions, then
publications, then the state (a request waits for its answer: its subscription goes before it). A
message is sent to every connected relay; a lost wink is not sent again. Without news from a relay
for 150 s (a ping every 60 s), the rabbit reconnects; a lost connection is retried after 2 s, then
twice as long after each failure, up to 5 minutes, ± 20 %. Messages of 80 KiB at most, 32 waiting
at most: beyond, they are lost (the relay does not wait) and the stored events are asked again
30 s later. An event is read only for a subscription sent to that relay, and if it matches its
filter.

A relay that asks the rabbit to prove its key (NIP-42, `["AUTH", <challenge>]`) gets at once an
event of kind 22242 signed by the rabbit's key, with the tags `relay` (the address of the
connection, as it is kept) and `challenge`; four challenges at most per connection, of 256 bytes
at most. The rabbit answers any relay that asks: it is up to the relay to check that the `relay`
tag holds its own address. A relay that does not check it could be replayed, by another relay,
the answer the rabbit gave to that one. Once the authentication is accepted (`OK`), or after 5 s
without an answer, the subscriptions the relay had closed and the replaceable events it had
refused for lack of authentication (`auth-required:`) are sent to it again; such a refusal that
comes later is sent again at once, once only per subscription (never a loop). Another
publication refused is lost, as with an unreachable relay.

## What the relays see

The content is encrypted, the metadata is not: the `p` tags (who writes to whom) are in clear, the
kinds 10934, 10935, 20934 and 20935 are nabz's own (a relay knows these are rabbits), the date and the
size of each event show the activity (an ear moved, a wink), and the replaceable state of each
rabbit stays stored, with the list of its recipients. The relay also sees the IP address of the
rabbit. A NIP-04 message shows its author in clear (NIP-17 hides it); the NIP-04 subscription of
the rabbit names nobody: a relay only sees the people who really write to the rabbit, where they
write. The profile and the lists of relays are public, while a person is allowed. Since 1.17, the
recipients of the records show the family and the lineage (who writes to whom), and one ephemeral
event an evening towards each crush: nothing tells it from a gift of the family, unless crossed
with the recipients of the states; never a name, a role nor a content. There is no throwaway
envelope (NIP-59) for the crushes.

## Tests

Unit tests (`cargo test -p nabz warren`): format, envelope, gate (author before signature, budget,
bounded memory), members (any order, cap of eight, departures from the rabbit itself only, bounded
`at`, clocks apart, ghosts), marriage, simulated relays (order of what is sent, reconnection,
silent relay). `nabz-rs/test-garenne.sh` starts a local Nostr relay in Docker (image pinned by
digest) and runs three rabbits on it: marriage of A and B, then of C by a code of B, ears of A
reproduced by B and C, wink of C, a message of an allowed person read and another one ignored, C
leaves; one pairing request per marriage, the whole in less than 3 s.
