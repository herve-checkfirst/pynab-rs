**English** · [Français](../garenne.md)

# The Warren

The Warren marries rabbits into a **family**: an ear moved by hand on one moves on all the
others, and a press on the head of one makes the others wink in pink. A family holds up to eight
rabbits. No account to create: the rabbits talk through public **Nostr relays**, in encrypted and
signed messages.

Chosen people can also write to the rabbit from a Nostr application (private message): it
answers them and follows their commands, like the [Telegram bot](telegram.md) (ears, weather,
dance, radio…), or winks and reads the text aloud.

Since 1.17, the family has **roles**: a couple, its kits, a family name, a family tree; and each
rabbit can have quiet **crushes** with rabbits of other families. A rabbit has one spouse only:
married on [Mastodon](protocole-mastodon.md), it does not marry in the Warren, and the other way
round (the row says where to divorce first).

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
   the wedding music). They form a **couple**, in a new burrow, with a **family name** drawn at
   random ("of the Carrots", "of the Clover"…).
4. Check that it is the right rabbit: the row shows a **print** of three words for each rabbit
   (**Print** column, and "Print of this rabbit"). The same words must show for the same rabbit on
   both rows.

The same **Accept a code** field serves for everything: marriage, birth or crush. The rabbit that
gives the code chose; the one that accepts it is told why not, if it cannot ("This rabbit is
already married", "It is already a rabbit of the family"…). **Cancel the code** clears the code
in progress. An expired code no longer works: ask for a new one.

The **Family** part of the row shows what the rabbit can do, depending on its situation:

| Situation | The row says | Buttons |
|---|---|---|
| No family | "This rabbit has no family." | Propose to a rabbit |
| Couple | "Pompon and Caramel, married since 3 May 2027." (without a known date: "Pompon and Caramel are married."), the next anniversary ("On 3 May 2028: clover anniversary."), the kits ("Kits (baby rabbits): Praline, Myrtille (2, up to 6).") | Welcome a kit, Change the name or the date, Divorce |
| Single parent (kits, no more spouse) | the kits | Welcome a kit, Propose to a rabbit, Change the name, Leave the family |
| Kit at the burrow of its parents | "Pompon, kit of Biscotte and Flocon." | Propose to a rabbit (it will leave to found its family), Leave the burrow |
| Family from before 1.17 | "A family from before 1.17, without roles: no couple, no kits." | Propose to a rabbit (brings a rabbit in, as before), Leave the family |

A single parent that marries again keeps its kits: the new spouse comes into the burrow, and the
family is a couple with its kits again. A rabbit married on Mastodon, or with a proposal under way
there, gets neither Propose to a rabbit nor Welcome a kit: the row says so, and points to the
Mastodon row.

The table of the rabbits of the family gains a **Role** column: spouse, parent, kit, or "of the
family" (a family from before, or a rabbit whose role nobody confirms).

### Kits

In a couple (or as a single parent), **Welcome a kit** gives a code to type on another rabbit, with
no family nor spouse: that rabbit is **born** into the family, as a kit (a baby rabbit). The whole
family, the newborn included, plays a lullaby, in soft lights; the kit takes the family name. A
family holds **eight rabbits** at most (the couple and six kits): at eight, the row says "The
family is full (8 rabbits)".

A rabbit that already has parents cannot be born elsewhere, and a married rabbit cannot be born
at all. There is no marriage between rabbits of the same burrow.

A kit that wants to found its own family clicks **Propose to a rabbit** (or accepts a marriage
code): it **leaves the burrow** of its parents and forms a new couple. It can also **Leave the
burrow** alone. Either way, it stays the kit of its parents in the family tree, and its parents
learn of its marriage (a pink wink); at the birth of its first kit, they become grandparents.

### The family name and the anniversaries

**Change the name or the date** (in a couple) changes the family name, for the whole family, and
corrects the wedding date (from 1 January 2005, the year of the first Nabaztag, to today). The
name follows the rules of a rabbit name: 40 characters at most. The row asks the rabbit, which
writes it and tells the family as soon as it is connected. If both spouses change it at the same
time, the last one wins, the same everywhere.

Every year, on the day of the wedding, the rabbit celebrates the **anniversary** with the wedding
music, at the times of the [Birthdays](anniversaires.md) row, which shows it ("Wedding with
Caramel"). The first year is the clover anniversary, then alfalfa, carrot… The Warren row tells the
next one: "On 3 May 2029: alfalfa anniversary."

### The family tree

**Family tree** (folded) shows, in nested lists, two generations above and two below: the
grandparents, the parents, the couple, its kits ("left the burrow" for those that left), and the
kits of those that founded their family ("Home of Grain and Plume (of the Clover): Mûre, Lin").
Names only: a rabbit knows the key of its parents and of its kits only.

### Divorce, leave, stop waiting

- **Divorce**: the rabbit that divorces leaves the burrow and finds itself without a family; the
  other keeps the burrow, the name and the kits. Without kits, the other keeps the burrow and the
  name. The row says so beside the button.
- **Leave the burrow** (a kit), **Leave the family** (the others): the same leave.
- **Stop waiting**: a rabbit of the family that has given no news for three months (a rabbit on
  1.17 gives some every week) can be taken out of the family of **this** rabbit only. If it comes
  back, that is if it writes again a record that still counts this rabbit, it is in the family
  again, by itself. It is also the way for a lost key (card changed without a
  [backup](nabzctl.md)): stop waiting for the old key, then invite the rabbit again. If the old
  key may have fallen into other hands (a card thrown away, a rabbit given away without being
  reset), stopping waiting is not enough: leave the family, then make it again with new codes.
  Nothing of the kind for a rabbit on 1.16: its silence cannot be measured.

In every case, those who stay play the farewell sound. If the rabbit is not connected, the
request is done as soon as it is.

### Deep in the meadow: the crushes

A **crush** is a quiet tie with a rabbit of another family, besides its own: every rabbit may have
some, married or not. The **Deep in the meadow** part, folded at the bottom of the family, names
nobody until it is opened.

- **Give a crush code**: on the other rabbit, the code goes into the same **Accept a code** field.
  Three crushes at most each; both rabbits must be on 1.17 or later.
- Every evening, around sunset (that of the town of the Weather row, between 5 pm and 9:30 pm;
  7 pm without a town), the rabbit sends a meeting to each of its crushes: if awake, one ear of
  the crush quivers a little, a pale glow on the nose, without any sound. The time of the meadow
  is shifted at random (up to half an hour), so as not to tell the town. The part notes the last
  meeting.
- **Let this crush pass** ends it, quietly. A crush without a meeting for 30 days passes by itself
  ("A crush has passed", shown for a week). A crush that joins the family fades away.
- **The family sees nothing of it**: the interface and the messages of the family never show the
  crushes, neither to the spouse, nor to its rabbits, nor to the allowed people (no command names
  them). The part can still be read on the page of the rabbit, by opening it. And a curious person
  who reads the relays can see that a rabbit writes every evening to a key outside the family (see
  [Privacy and security](#privacy-and-security)).

### With a rabbit from before 1.17

A rabbit on 1.16 still marries a rabbit on 1.17: it sees a family from before, without roles, and
everything works as before (ears, winks, gifts). It cannot take a crush. It does not answer the code
typed by a rabbit already in a family (or in a couple): the code expires without an answer; update
it first. A family from before of two rabbits that both move to 1.17 becomes a couple (wedding date:
the day of the upgrade, to correct in **Change the name or the date**); of three or more, it stays a
family from before (to move to the new model: leave and marry again). If a rabbit of the family goes
back to 1.16, it becomes a rabbit of a family from before again; nothing is erased: back on 1.17, it
finds its roles, tree and crushes again.

## In the family

- **The ears**: moved by hand on one rabbit, they take the same position on the others, with a
  small sound. A rabbit asleep or busy moves them when it wakes up. A rabbit switched back on
  takes the last known position of the family.
- **The wink**: a press on the head of a rabbit makes the others blink in pink.
- **"Je pense à toi"** (thinking of you, 1.15): an allowed person sends `/pense` (see
  [below](#the-people-allowed-to-write-to-the-rabbit)); the rabbit chosen, or the whole family,
  plays a small sound and beats its nose in pink.
- **Making another rabbit dance** (1.15): `/fairedanser` sends a choreography saved on this
  rabbit (Choreographies page) to a rabbit of the family, or to all: they dance it. A
  choreography of one minute and a few dozen steps at most (otherwise: "Cette chorégraphie est
  trop longue pour être envoyée", this choreography is too long to be sent).

These two gifts are **ephemeral**: a rabbit asleep, busy for more than a minute or not
connected at that moment does not see them, and does not keep them for its waking up. A rabbit
still on 1.14 or older ignores them too. A rabbit plays **one gift a minute** of each rabbit of
the family at most: the others of the same minute are ignored (the wink always goes through).
- **The greeting of Rabbit Day** (1.20): on the fourth Saturday of September, each rabbit that
  celebrates [International Rabbit Day](anniversaires.md#international-rabbit-day-120) greets its
  whole family when it celebrates it, only once that day, even if it restarts (1.22); each rabbit
  greeted beats its body in the colours of the carrot, with a small sound. A rabbit dances one
  greeting in 20 hours, wherever it comes from (eight rabbits greeting one another at once each
  dance once), and answers nothing. The greeting is ephemeral like the gifts, and carries no text; a
  rabbit that does not celebrate the Day does not play it, a rabbit from before 1.20 ignores it.
- **Sharing a tag** (1.16): a radio, a podcast, an audio book or a choreography, put by the
  other rabbit on one of its tags (see [below](#sharing-a-tag-116)).
- **Leave the family**: see [Divorce, leave, stop waiting](#divorce-leave-stop-waiting).

Nobody can exclude another rabbit from the family of the others: only a rabbit can leave its
family ("Stop waiting" acts on this rabbit only). The rabbits of a family trust one another.

The sounds are those of the [Mastodon marriage](protocole-mastodon.md) (`nabmastodond` folder of
the sounds of the rabbit): the wedding music for the ceremony, a small sound when the ears move,
the farewell sound when a rabbit leaves.

## Sharing a tag (1.16)

A rabbit of the family can **share** a radio, a podcast, an audio book or a choreography with
another: the other rabbit puts it on one of its own NFC tags. Nothing else is shared (no
webhook, no IFTTT, no shut-down of the rabbit).

**To send**, two ways:

- on the **NFC tags** page, read a tag of this rabbit that plays a radio, a podcast, an audio
  book or a choreography: under the tag, **Share with the family** asks **To which rabbit?** (a
  rabbit of the family, chosen first, or the whole family), then **Send**; the page then says to
  whom it went. Without a family, a note says to marry the rabbit first in the Warren row;
- in a private message, a person allowed sends `/partager`: the rabbit asks what (a radio, a
  podcast, an audio book, a choreography), which one, then to which rabbit; a question with one
  answer only is not asked, and `/partager fip` looks for "fip" in the four lists.

**To receive**, nothing to do at the time: the rabbit that receives it winks pink, without
sound (nothing if it sleeps). The Rabbit page says so, and the **NFC tags** page shows the
section **Received from the family**: each offer says who sent it, on which day, and, for a radio
or a podcast, its address. **Put on a tag**, then put a tag on the rabbit's nose; the rabbit
remembers this tag (nothing is written on it), and the radio, the podcast, the book or the
choreography is added to its lists if it is not there yet. If the tag already starts something
else, the page asks first; otherwise, take another tag. Without an NFC reader, the button becomes
**Add to my radios** (podcasts, audio books, choreographies). **Decline** removes it.

A few cases:

- a name already taken in the list of the rabbit (another radio "FIP"): the page proposes
  another name, for example "FIP (Léo)", which can be changed, then **Put on a tag** is pressed
  again, without putting the tag on the nose again;
- a choreography received keeps its title; its file name is made of the title;
- an audio book comes from the catalogue of the rabbit that receives it, and the page names it as
  that catalogue does: if the audio books are off, if the language of the book is not in the
  **Languages of the books** or if the catalogue is not copied yet, the page says what to do, and
  the offer waits;
- a rabbit that is off, without Internet or still on 1.15 receives nothing: send it again later;
- a rabbit receives at most one offer a minute from each rabbit: otherwise the page (or the
  answer to `/partager`) asks to wait a minute;
- a rabbit keeps eight offers at most, the most recent; those of a rabbit that leaves the family
  go with it.

What leaves and what arrives is checked: an address of the home network (a radio on a local IP
address, the rabbit itself) is never sent nor accepted, a podcast address with a password is not
sent. Before adding a radio, the rabbit that receives it tries it by the Internet only, as a radio
of the [directory](radios.md): a radio that leads to the house, even by its name, does not answer.
A podcast received is read the same way, by the Internet only, at each check of its feed:
neither its address, nor its name, nor a redirection lead the rabbit to the house. The whole
address goes to the other rabbit: an address that holds a token (`?token=…`) gives it along. A
public host name that would later lead to the house ("DNS rebinding") does not lead there
either: the rabbit checks the address again each time it plays the radio (1.19, see
[Radios](radios.md#when-the-rabbit-plays-a-radio)). The details are in the
[Warren protocol](protocole-garenne.md#the-events).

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
| `/cadavre` | A funny sentence drawn at random, an [exquisite corpse](cadavres.md), written as the answer (1.25). |
| `/recaler` | The ears of the rabbit make a full turn, then come back upright, as the gesture [Recalibrate the ears](interface-web.md#the-gestures) (1.20); nothing moves on the family. Once a minute at most; with an ears driver too old, the rabbit asks to be upgraded. |
| `/danse` | A choreography: the rabbit sends the numbered list; `/danse 2` or `/danse valse` picks it at once. |
| `/podcast` | The last episode of a podcast (Podcasts row), likewise. |
| `/radio` | A radio (Radio row, see [Radios](radios.md)), likewise (`/radio fip`). |
| `/message texte` | A voice message for a rabbit (Messages row): the rabbit asks which rabbit will say it, then in which tone; `/message` alone first asks for the text. |
| `/programmer demain 9h texte` | A message this rabbit will say later, on the day and at the time given; it asks for the tone (1.8, as on [Telegram](telegram.md#having-a-message-said-later-18)). |
| `/programmes` | The messages the person scheduled and not said yet, numbered: "Réponds par son numéro pour l'annuler." (Answer with its number to cancel it.) (1.8). |
| `/famille` | The family of this rabbit (1.17): "Famille des Carottes : Biscotte et Flocon, mariés depuis le 3 mai 2027 (noces de luzerne le 3 mai). Lapereaux : Praline, Myrtille." (in French, as the other commands); for a kit, its parents. Never the crushes. |
| `/pense` | "Thinking of you" to a rabbit of the family (1.15): the rabbit sends the numbered list of the family, with the role of each since 1.17 ("1. Caramel (conjoint)"), "Toute la famille" (the whole family) last; `/pense Tom` picks it at once. |
| `/fairedanser` | A choreography of this rabbit, danced by a rabbit of the family (1.15): the rabbit asks which one, then to which rabbit. |
| `/partager` | A radio, a podcast, an audio book or a choreography of this rabbit, sent to a rabbit of the family to put on a tag (1.16): the rabbit asks what, which one, then to which rabbit; `/partager fip` chooses it at once. See [Sharing a tag](#sharing-a-tag-116). |
| `/etat`, `/redemarrer`, `/eteindre` | Only for a person whose box **Can restart and shut down the rabbit** is ticked: the state of the rabbit (version of nabz and date of its installation, memory, temperature, services…), restart it, shut it down. |
| `/mettreajour`, `/relancer`, `/journal` | The [remote help](#the-remote-help) (1.15, `/journal` in 1.19): only if the switch **Allow the remote help** of the rabbit is on, and for a person who can restart the rabbit. |
| Another command (`/xyz`) | "Je ne connais pas cette commande" (I do not know this command), with a reminder of `/aide`. It is not read aloud. |
| Any other text | A pink wink; then the text is read aloud if **Read them aloud** is ticked (cut at 280 characters). To the first text of each person since the rabbit started, it answers "Je le dis à voix haute. /aide pour mes commandes." (I say it aloud. /aide for my commands.), or "Clin d'œil ! /aide pour mes commandes." (Wink! …) if it does not read it; then no answer, unless the text cannot be read (see below). |

When the rabbit offers a choice, it sends a numbered list: the person **answers with the number**
("2"), within ten minutes, once (the choice made, a number is a text again). The list of
`/programmes` too: "2" cancels the second message ("Message annulé : je ne le dirai pas."), and
another number afterwards is a text; to cancel another one, send `/programmes` again. Each person
sees and cancels her own messages only; the Messages row of the web interface sees them all ("Nostr:
Léa"). To **restart, shut down, upgrade or restart a service**, it asks to **answer OUI (yes) within
two minutes**; only the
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

## The alerts

Since 1.15, the rabbit can **write by itself** to the allowed people when something goes wrong,
in a private message, like its answers. Nothing is sent by default: turn on **Receives the
alerts** on the line of each person who should receive them. In the settings of the row (on),
**Alerts to send** chooses which ones (the three are on by default; like the other switches of
the row, each is saved as soon as it is touched):

| Alert | Message |
|---|---|
| When a new version of nabz comes out | "🆕 Une nouvelle version de nabz est disponible : 1.16.0. Pour l'installer : page Système de l'interface du lapin." (a new version… to install it: System page). The rabbit looks every six hours; each version is told once. |
| When a service of the rabbit keeps stopping | Three lines: "⚠️ La ligne « Météo » du lapin s'arrête sans cesse. Elle repart toute seule ; si ça dure, redémarre le lapin.", "Avec l'aide à distance : /relancer relance un de ses services (si tu as le droit de redémarrer le lapin) ; /journal donne ses dernières erreurs, à envoyer à qui t'aide.", then "Aide :" and the link to [The remote help](#the-remote-help) (the Weather row of the rabbit keeps stopping. It starts again by itself; if it lasts, restart the rabbit. With the remote help: /relancer restarts one of its services, if you may restart the rabbit; /journal gives its last errors, to send to the person who helps you. Help: the link). Sent after three stops in thirty minutes. Since 1.22, the alert cites `/relancer` and `/journal`: the owner can so restart the service, or forward the errors to the person who helps. Once per series of stops. The service is named by the row that sets it, as on the Services page (in French, as the messages). |
| When the air of the room is too dry or too humid (Room row) | "🌡️ Pièce : L'air est trop sec." (Room: the air is too dry), at the same time as the alert the rabbit says: only if **Warn if the air is too dry or too humid** is ticked ([The room](interface-web.md#the-room)). |

Each alert is sent once. The text says what is needed, never a figure of the room nor an
address. If no relay is connected, the alert waits one hour at most (eight alerts at most); a
rabbit restarted meanwhile forgets it. When a relay is back, the services that fell meanwhile go
in a single message ("Les lignes « Météo » et « Mastodon » du lapin s'arrêtent sans cesse…").
A rabbit switched off or stuck writes nothing, and if the service of the messages itself falls,
no alert goes: the alerts do not replace a real monitoring system.

## The remote help

For someone close who helps from afar, for example with the rabbit of a parent. **Off by
default**: on the parent's rabbit, someone on the spot turns on **Allow the remote help** in the
settings of the Warren row (on). Then the people whose box **Can restart and shut down the rabbit** is ticked
can, by private message, and, since 1.20.0, the accounts paired with the [Telegram
bot](telegram.md#the-remote-help-120) of the rabbit, in Telegram:

- `/etat`: see the state of the rabbit (version and date of the last installation, memory,
  temperature, services…), as before;
- `/mettreajour`: start its upgrade, the same as the button of the System page. The rabbit asks
  to answer **OUI** (yes) within two minutes ("La mise à jour prend de 5 à 30 minutes ; si elle
  échoue, le lapin revient tout seul à sa version d'avant.", the upgrade takes 5 to 30 minutes;
  if it fails, the rabbit goes back to its previous version by itself);
- `/relancer`: restart one of its services, from a closed list: nabz (the services: weather,
  Warren…), nabd-rs (lights, ears, sounds), nabweb (the web interface), nabz-bt (Bluetooth).
  The rabbit also asks to answer **OUI** within two minutes ("Vraiment relancer nabd-rs
  (lumières, oreilles, sons) ?", really restart…?). Restarting nabz also cuts the conversation
  for a minute;
- `/journal` (1.19): receive the last errors of the rabbit, to understand a failure from afar
  when nobody on the spot has a terminal (a rabbit that no longer says its messages, for
  example). Without OUI (it changes nothing): the rabbit answers "Je lis le journal du
  lapin…" (I am reading the journal of the rabbit), then, a few seconds later, sends the
  warnings and errors of the last 24 hours of its services (nabz, nabd-rs, nabweb, nabz-wifi,
  nabz-bt, the upgrade…), the twenty most recent, or "Rien à signaler" (nothing to report).
  Each takes two lines, made for a phone: the time and the service ("30/12 15:05, nabz,
  avertissement :", a warning), then the message. What could name the house is masked: the IP
  and MAC addresses ("[IP]", "[MAC]"), the e-mails ("[e-mail]"), the names of the machines of
  the house ("[machine]"), the credentials written in a web address ("[identifiants]"), what
  looks like a token ("[jeton]") and the values of the settings ("[valeur]"). The names of the
  Wi-Fi networks become "[réseau]": those the rabbit knows, wherever they are written, and the
  others when written between quotes after "SSID", "network", "connection" or "réseau", as the
  programs of the Wi-Fi do. One request at a time, one a minute at most, even if the Warren row
  is switched off and on again in between.

**Nothing else**: no system command, no file, no setting (`/journal` takes no setting: it
always sends the same thing). Switch off, these commands answer "L'aide à distance n'est pas
activée sur ce lapin…" (the remote help is not on for this rabbit), even in the middle of a
question (the switch is checked at the time of the action).

**One switch for Telegram and Nostr** (1.20.0): **Allow the remote help** stands for both, with
the same rules (the same question, the same two minutes, the same `/journal` a minute at most,
whichever channel asks). On Telegram, the confirmation is the button **Oui, mettre à jour** (or
**Oui, relancer**) instead of OUI, and the right is that of `/redemarrer`: every paired account.
The switch counts only with the Warren row on, as the page shows: row off, it is hidden, and the
remote help is cut on both channels. A rabbit driven by Telegram only thus turns on the Warren
row to allow it, without marrying the rabbit nor adding anybody.

Each action is **logged**: the journal of nabz (`journalctl -u nabz | grep "remote help"`, without a
name or a key), the one of the script of root (`journalctl -u nabz-aide-distance`: what it did or
refused, "demande refusée", "trop ancienne") and the Warren row of the rabbit, which shows the last
five ("December 28, 10:15: Upgrade started, by Tom", "Lights, ears and sounds restarted, by Tom",
"Last errors sent, by Léa (Telegram)"). A Telegram account is followed there by "(Telegram)", so
that it does not pass for a person of the Warren (its name cut if too long). The action is noted
before it is asked of root: no action without its trace. The rabbit does not say it aloud: an
upgrade or a service restarted would cut its sentence.

How it works: nabz has no right on the system. It writes a single word (`upgrade`, or the name
of the service) in `/run/nabz/aide-distance` (in memory: never on the SD card nor in a backup);
a systemd unit of root (`nabz-aide-distance.path`) sees it, and the script
`/opt/nabz/bin/nabz-aide-distance` first moves the request out of the folder of nabz (renamed in
`/run`, root's: nabz can no longer change it), checks that it is a plain file less than two
minutes old, reads that word, compares it with its closed list, deletes the file, then starts
`nabweb-upgrade.service` (the upgrade of the System page) or restarts the service. Any other
content is ignored; the script is stopped if it lasts more than 15 seconds.

For `/journal`, the script runs `journalctl` itself, always with the same arguments (the
services of nabz, 24 hours, 20 lines at most, those of a warning or an error, the most recent
first), and writes the answer in `/run/nabz-aide-distance.journal` (in memory; root's, readable
by the group nabz only, 32 KiB at most), which nabz reads back, formats and masks
(`src/commands/journal.rs`). nabz waits for it 20 seconds at most, aside: the other messages
do not wait for it. So nabz gains no right: neither sudo (impossible under `NoNewPrivileges`)
nor the group `systemd-journal`, which would open the whole journal of the system to it.

## Driving the rabbit from the house, without an open port

For tinkerers: this section assumes a script and the nak tool.

A script, or Home Assistant, can drive the rabbit with the same private messages: nothing to
open on the router, the rabbit fetches its messages from the relays by itself. The existing
commands are enough: `/oreilles 4 12`, `/dormir`, `/reveiller`, `/taichi`, `/humeur`,
`/danse 2`, `/radio fip`, `/podcast 1`, `/meteo`, `/pense`, or a text to say aloud.

1. Make a **separate key** for the house, never yours: for example with
   [nak](https://github.com/fiatjaf/nak), `nak key generate` (the secret key, in hexadecimal),
   then `nak key public <secret key>` (the public key). Keep the secret key in a file readable by
   the script alone.
2. On the rabbit, add this public key to the **People allowed** (name: "House"), without ticking
   **Can restart and shut down the rabbit**: a stolen key could then only do what a person
   without the box does (ears, dances, radio, texts said aloud, gifts to the family), never
   restart, shut down or upgrade the rabbit.
3. The script sends a private message to the rabbit. With nak, in NIP-04 (the simplest), to one
   of the relays of the Warren row:

```sh
#!/bin/sh
# Moves the ears of the rabbit. Example: the keys and the relay are FAKE.
set -eu
KEY=$(cat /etc/house/nabz.key)        # secret key of the house (hexadecimal), never in the script
RABBIT=0000000000000000000000000000000000000000000000000000000000000001  # key of the rabbit (hex, fake)
RELAY=wss://relay.example.org
CIPHER=$(nak encrypt --nip04 --sec "$KEY" -p "$RABBIT" "/oreilles 4 12")
nak event --sec "$KEY" -k 4 -p "$RABBIT" -c "$CIPHER" "$RELAY"
```

`nak key public`, `nak decode npub1…` (to turn the key of the rabbit, `npub1…`, into
hexadecimal) and the options of `nak encrypt` may vary from one version of nak to another: see
`nak --help`. In Home Assistant, a `shell_command` calls this script. The rabbit answers with a
private message the script may ignore.

The rules of every person apply: six messages a minute at most, a message older than ten
minutes ignored (a relay that would replay it can do nothing), each message once only, as long
as nabz does not restart.

## The relays

The rabbits of a family must share **at least one relay**. Three public relays are offered by
default, chosen after a trial: `wss://nos.lol`, `wss://relay.primal.net` and `wss://nostr.mom`.
The row shows how many are connected; relays can be removed or added (eight at most, `wss://`
address; `ws://`, unencrypted, only for a relay of the house: a name without a dot, in `.local`
or `.lan`, or a private address). A relay that requires authentication (NIP-42, often to read the
private messages) works too: the rabbit proves its identity with its key, automatically. A lost
relay is called back on its own, more and more spaced out (up to 5 minutes).

If you agreed that the rabbit be counted (System page, section **Count the rabbits**), the first
two public relays of this list also get its count, once a day, even when the Warren is off: see
[What the rabbit sends](envois.md).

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
- **What the family sees**: the name and the ears of each rabbit, the roles, the family name and
  the tree. The interface and the messages of the family never show the crushes.
- **The crushes seen from the relays**: as for the family, a relay sees that a key writes to
  another, one ephemeral message an evening; never a name nor a content. A curious person who
  reads the relays, a member of the family who knows the keys for example, can still see that a
  rabbit writes every evening to a key outside the family. The time of this message is shifted at
  random (up to half an hour after sunset): it does not tell the town of the rabbit. The rabbit
  does not hide the author of these messages (no throwaway envelope): it is a toy, not a secret.
- **Giving the rabbit away** ("Forget the Wi-Fi and shut down", System page): its family of the
  Warren goes with it, with its crushes and its tree. To leave it behind, leave the family before
  giving the rabbit away.
- **The family tree**: the parents of a kit that left receive only names from it (not the keys of
  its spouse nor of its kits); the parents of the spouse are neither shown nor followed.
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
