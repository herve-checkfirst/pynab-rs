**English** · [Français](../garenne.md)

# The Warren

The Warren marries rabbits into a **family**: an ear moved by hand on one moves on all the
others, and a press on the head of one makes the others wink in pink. A family holds up to eight
rabbits. No account to create: the rabbits talk through public **Nostr relays**, in encrypted and
signed messages.

Chosen people can also write to the rabbit from a Nostr application (private message): it
answers them and follows their commands, like the [Telegram bot](telegram.md) (ears, weather,
dance, radio…), or winks and reads the text aloud.

The Warren comes in addition to the [Mastodon marriage](protocole-mastodon.md), which stays as
it is: the two are independent.

[Back to contents](README.md)

## Turning the Warren on

Services page, **Messages** category, **Warren** row: the switch of the row turns it on (it is
off by default). On its first start, the rabbit creates its **Nostr key**, kept on its SD card (see
[Privacy and security](#privacy-and-security)). The rabbit has no clock of its own: until it gets
the network time, the row shows "Waiting for the network time" and the Warren waits.

The **Name of this rabbit in the family** field gives the name the other rabbits will see
(optional, 40 characters at most).

## Getting married

The marriage takes a **code of four words** (`carotte-lune-violon-tambour`), valid for ten
minutes and only once. Both rabbits must be on and connected to the Internet.

1. On the first rabbit, **Warren** row, click **Propose to a rabbit**: the row shows a code of
   four words.
2. On the second rabbit, copy that code into **Accept a code**, then **Accept**.
3. The two rabbits find each other within seconds: ceremony (pink lights, ears beating together,
   the wedding music). The row of both rabbits shows the family.
4. Check that it is the right rabbit: the row shows a **print** of three words for each rabbit
   (**Print** column, and "Print of this rabbit"). The same words must show for the same rabbit on
   both rows.

To grow the family, any rabbit of the family can propose to a new rabbit: the others learn of it
and celebrate too. A family holds eight rabbits at most: at eight, **Propose to a rabbit** goes
away, and a rabbit that accepts the code of a full family is told so ("The family is full"). A
rabbit that already has a family cannot accept a code: it must leave it first.

**Cancel** clears the code in progress. An expired code no longer works: ask for a new one.

## In the family

- **The ears**: moved by hand on one rabbit, they take the same position on the others, with a
  small sound. A rabbit asleep or busy moves them when it wakes up. A rabbit switched back on
  takes the last known position of the family.
- **The wink**: a press on the head of a rabbit makes the others blink in pink.
- **Leave the family**: button of the row, after confirmation. The other rabbits are told (a
  farewell sound) and stay married together. If the rabbit is not connected, it leaves as soon
  as it is.

Nobody can exclude another rabbit: only a rabbit can leave its family. The rabbits of a family
trust one another (any of them can bring a new rabbit in).

The sounds are those of the [Mastodon marriage](protocole-mastodon.md) (`nabmastodond` folder of
the sounds of the rabbit): the wedding music for the ceremony, a small sound when the ears move,
the farewell sound when a rabbit leaves.

## The people allowed to write to the rabbit

In the **People allowed to write to the rabbit** section, add a name and the public Nostr key of
the person (`npub1…`), as their Nostr application shows it. At the top of the row, the **Key of
the rabbit** (`npub1…`, **Copy** button): the person writes to it, as a private message, from
Amethyst, 0xchat, Primal, Coracle… (NIP-17) or **Damus** (which still sends the older NIP-04
format, supported too). Once a person is allowed, the rabbit publishes a profile (its name,
"Nabaztag (nabz)", no picture) and the list of its relays: the application finds it and shows its
name.

Allow the key **before** the person writes: a message sent before she was allowed is ignored
(give or take a minute, the gap between the clocks); just send it again.

**Removing** a person ("Remove this person? Their scheduled messages not said yet are deleted
with them.") cuts their access: the rabbit no longer reads their messages, and their scheduled
messages (`/programmer`) not said yet are deleted.

Damus sends its NIP-04 messages **to its own relays**: the rabbit must share at least one with the
person (`wss://nos.lol` is among the default relays of both). Recent NIP-17 applications write to
the message relays the rabbit publishes (NIP-17, kind 10050).

The rabbit **answers** in the same conversation, in the format of the person's last message
(NIP-17, or NIP-04 if she writes from Damus). It sends its answer to the relays where the person
reads her messages (two at most of her NIP-17 list, kind 10050); if it does not find that list, to
its own relays (those of the row). The relays of a person never see the answers made to the
others.

What the rabbit does with a message:

| Message | Effect |
|---|---|
| `/aide` | The list of the commands the person can send. |
| `/oreilles 4 12` (or `/ears 4 12`) | The left and right ears go to the given positions (0 to 16), and move on the whole family. While the warren starts (it waits for the time of the network), "La Garenne n'est pas encore prête : réessaie dans un moment." (The warren is not ready yet: try again in a moment.) |
| `/meteo` | The rabbit says the weather of today, then of tomorrow (Weather row). |
| `/meteo Moscou dimanche` | Météo-France's forecast for a city and a day, as a written answer; also said by the rabbit if it is enrolled on a message server (as on [Telegram](telegram.md#the-weather-of-elsewhere-on-a-given-day-17)). |
| `/dormir`, `/reveiller` | The rabbit falls asleep or wakes up, overriding the schedule of the Clock (as on [Telegram](telegram.md#sleep-and-wake-up)). |
| `/taichi`, `/humeur` | Its tai chi; a mood at random. |
| `/danse` | A choreography: the rabbit sends the numbered list; `/danse 2` or `/danse valse` picks it at once. |
| `/podcast` | The last episode of a podcast (Podcasts row), likewise. |
| `/radio` | One of the radios of the [NFC tags](tags-nfc.md), likewise (`/radio fip`). |
| `/message texte` | A voice message for a rabbit (Messages row): the rabbit asks which rabbit will say it, then in which tone; `/message` alone first asks for the text. |
| `/programmer demain 9h texte` | A message this rabbit will say later, on the day and at the time given; it asks for the tone (1.8, as on [Telegram](telegram.md#having-a-message-said-later-18)). |
| `/programmes` | The messages the person scheduled and not said yet, numbered: "Réponds par son numéro pour l'annuler." (Answer with its number to cancel it.) (1.8). |
| `/etat`, `/redemarrer`, `/eteindre` | Only for a person whose box **Can restart and shut down the rabbit** is ticked: the state of the rabbit, restart it, shut it down. |
| Another command (`/xyz`) | "Je ne connais pas cette commande" (I do not know this command), with a reminder of `/aide`. It is not read aloud. |
| Any other text | A pink wink; then the text is read aloud if **Read them aloud** is ticked (cut at 280 characters). To the first text of each person since the rabbit started, it answers "Je le dis à voix haute. /aide pour mes commandes." (I say it aloud. /aide for my commands.), or "Clin d'œil ! /aide pour mes commandes." (Wink! …) if it does not read it; then no answer, unless the text cannot be read (see below). |

When the rabbit offers a choice, it sends a numbered list: the person **answers with the number**
("2"), within ten minutes, once (the choice made, a number is a text again). The list of
`/programmes` too: "2" cancels the second message ("Message annulé : je ne le dirai pas."), and
another number afterwards is a text; to cancel another one, send `/programmes` again. Each person
sees and cancels her own messages only; the Messages row of the web interface sees them all ("Nostr:
Léa"). To **restart or shut down**, it asks to **answer OUI (yes) within two minutes**; only the
person who asked can confirm, "non" cancels, and any other text gets "Réponds OUI ou NON." (Answer
YES or NO.). These conversations stay in the memory of the rabbit, never in the database: a
restarted rabbit forgets them.

**Two levels.** By default, an allowed person has the commands of the family. The box **Can
restart and shut down the rabbit**, on the row of each person, also opens `/etat`, `/redemarrer`
and `/eteindre` to her; unticked, these commands get a polite refusal.

The answers are in French, like the commands; only the weather of elsewhere
(`/meteo Moscou dimanche`) answers in the language of the rabbit.

Reading goes through the message server of the [Messages](messages.md) row: the rabbit must be
enrolled there, and the text goes to that server to be spoken. Messages of a person not in the
list are ignored, and so is a message older than ten minutes, or written before the service
started (a rabbit switched back on does not repeat what it already said) or before the person was
allowed. A person can send six messages a minute, and gets ten answers a minute at most. She can
have five texts said an hour, counting the texts read, the weather of elsewhere said, the voice
messages (`/message`) and the scheduled messages (`/programmer`); beyond: "Trop de messages
vocaux pour l'instant, réessaie plus tard." (Too many voice messages for now, try again later.)
The texts are read one after the other, with those of [MQTT](mqtt.md) and the weather of
elsewhere: four at most wait for their turn (beyond: "Le lapin en dit déjà d'autres : réessaie
dans un moment." (The rabbit is already saying others: try again in a moment.)), and a text that
has waited for more than ten minutes is no longer read. The same rules hold for the NIP-04
messages (Damus); those of others are dropped as they arrive, without any computation. Neither
the messages nor the answers are written in the logs.

Scheduled messages (`/programmer`) wait on the rabbit: ten at most per person ("Tu as déjà 10
messages programmés qui attendent d'être dits : annules-en un avec /programmes, ou réessaie
quand l'un d'eux sera passé." (You already have 10 scheduled messages waiting…)), twenty at most
wherever they come from, and the rabbit prepares their voices at its own pace. The day before a
scheduled message whose voice is still not ready, the rabbit warns the person, once, as on
[Telegram](telegram.md#having-a-message-said-later-18); if its answer cannot leave at that moment
(too many answers that hour), it tries again later.

The NIP-17 message of a person who is not in the list leaves a line in the log of nabz
(`journalctl -u nabz | grep "unknown sender"`): "people: message ignored: unknown sender", with the
beginning of her key (`sender=npub1qpzry9x`, twelve characters: enough to recognize her in her
application before allowing her, not her whole key). The key is written only once the signature
of her message is checked: nobody can make the key of someone else appear there. Each key is
named once every ten minutes at most, eight keys at most in those ten minutes; `others` counts the
messages of strangers ignored since the previous line. Never the text. A NIP-04
message (Damus) of a person who is not in the list never gets that far: dropped as it arrives, it
leaves no line.

## The relays

The rabbits of a family must share **at least one relay**. Three public relays are offered by
default, chosen after a trial: `wss://nos.lol`, `wss://relay.primal.net` and `wss://nostr.mom`.
The row shows how many are connected; relays can be removed or added (eight at most, `wss://`
address; `ws://`, unencrypted, only for a relay of the house: a name without a dot, in `.local`
or `.lan`, or a private address). A relay that requires authentication (NIP-42, often to read the
private messages) works too: the rabbit proves its identity with its key, automatically. A lost
relay is called back on its own, more and more spaced out (up to 5 minutes).

## Privacy and security

- **What the relays see**: the public keys, which key writes to which (in clear), when and how
  often (an ear moved, a wink show as activity), the size of the messages, that these are nabz
  rabbits (their kinds of messages are nabz's own), the last state of each rabbit (encrypted, kept
  by the relay) and the IP address of the rabbit. **Never** the position of the ears, the names
  nor the texts, encrypted for each recipient (NIP-44).
- **The NIP-04 messages (Damus)** show the relays, in clear, who writes to the rabbit and when
  (NIP-17 hides it behind a throwaway key); their text stays encrypted. The rabbit asks the relays
  for the NIP-04 messages addressed to it, without naming the people of the list: a relay only
  sees those who really write to it, where they write.
- **The public profile** of the rabbit (kind 0) and its lists of relays (kinds 10002 and 10050),
  published only while a person is allowed (taken back, empty, after), say that it is a Nabaztag,
  its name and its public relays: never the members of the family, never a relay of the house
  (`ws://`, private address, name in `.lan` or `.local`).
- **The rabbit's answers** (NIP-17) are in an envelope of a throwaway key, dated at a moment
  picked at random in the two past days: the relays see neither who answers nor when. A NIP-04
  answer shows, like the message, who writes to whom. The relays where a person reads her
  messages also see the rabbit's answers to the other people (encrypted, addressed to a key): the
  rabbit sends each answer to every relay it knows.
- **What the family sees**: the name and the ears of each rabbit.
- **The key of the rabbit** is in `/opt/nabz/donnees/nabwarrend/etat/nostr.key`, readable by
  nabz only. It is in the [backups](nabzctl.md) (keep them private), never in the database nor in
  the logs. If it is lost, the rabbit creates a new one: it must marry again, and give the new key
  to the people who write to it.
- **The code** of four words does not leave the rabbit: it is used to make, slowly (Argon2id), a
  key for the rendezvous, valid for the time of the marriage. Finding it from what the relays see
  would take far longer than its ten minutes.
- Every message received is checked (author member of the family, duplicates, age, rate,
  signature); a relay can hold back or replay a message, not forge one. A stranger costs the
  rabbit almost nothing: its message is dropped before its signature is checked.
- **The marriage** has no other confirmation than the code: compare the prints.

The detail of the exchanges is in [The Warren protocol](protocole-garenne.md).

## Credits

- The [Nostr](https://github.com/nostr-protocol/nips) protocol and its NIPs 01, 17, 19, 44 and 59.
- The [nostr](https://github.com/rust-nostr/nostr) crate (MIT licence).
- The French list of 2048 words of
  [BIP-39](https://github.com/bitcoin/bips/blob/master/bip-0039/french.txt) (MIT licence),
  without its accents and with one word replaced (`clapier`), for the codes.
