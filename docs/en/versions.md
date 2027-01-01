**English** · [Français](../versions.md)

# The versions

What each published version of nabz changes, from the most recent to the oldest. Versions are
installed from the [Upgrade](mise-a-jour.md) section of the System page.

[Back to contents](README.md)

## 1.25.0

**The exquisite corpses**: a new row, **Exquisite corpses** (Services page, Games and surprises
category, off by default), has the rabbit make up funny sentences with words drawn at random, as
in the game of the same name ("For sale: a polite teapot, very chatty. Reason for selling: a
trampoline."), and say them once, twice or three times a day at most, at moments drawn at random
while it is awake, after a salute of its ears. Five kinds of sentences (classics, twisted
proverbs, fake weather forecasts, "Did you know?", small ads), in English or in French as the
rabbit speaks, with the right agreements; the names of the family and of the pets sometimes slip
in. A button **Say one now**, which also writes the sentence said, and an example sentence each
time the row opens. The voices are prepared in advance, as those of the messages: by the message
server, or by the rabbit itself, at night. The lists of words, written for children of 6 (nobody
and no animal is eaten or sold in them, nothing frightens or mocks), are under the CC0 licence
(public domain). See [Exquisite corpses](cadavres.md).

**/cadavre on Telegram** (and through the Warren): a new sentence, written at once. See [The
exquisite corpses](telegram.md#the-exquisite-corpses-125).

**Database**: migration 0033 (tables `nabcadavred_config`, `nabcadavred_name`,
`nabcadavred_phrase` and `nabcadavred_voice`, no column added to the tables of pynab); going back
to 1.24 ignores them.

## 1.24.0

**The rain within the hour, announced**: the Weather row sums up, under **Within the hour**, the
rain Météo-France expects ("Dry until 18:10, then light rain until 19:00."). A new switch,
**Announce the rain aloud** (off by default), has the rabbit say "It will rain in 15 minutes." or
"It is starting to rain.", 15, 30 or 45 minutes before, as chosen (**Warn of rain**): once a
shower, at its start only, never while it sleeps, and only once its phrases are ready. Without a
town, or out of metropolitan France where Météo-France does not give it, these settings are
greyed out, and the row says why. See [The rain within the
hour](interface-web.md#the-rain-within-the-hour).

**/pluie on Telegram**: the rain within the hour, written, with a button **Me prévenir quand il va
pleuvoir** (Warn me when it is going to rain); each account chooses for itself, and the bot writes
to it « 🌧️ Pluie faible dans 15 minutes à Brest, jusqu'à 19:00. » when the rain comes near, even
if the rabbit does not announce it aloud. See [The rain within the
hour](telegram.md#the-rain-within-the-hour-124).

**The glow of the rain**: the blue glow "rain within the hour" pulses twice as fast when the rain
is 15 minutes away or less, or has started.

**Database**: migration 0032 (columns `rain_aloud` and `rain_ahead` of the Weather row,
`rain_alerts` of the Telegram accounts). They are the first columns nabz adds to tables of pynab;
going back to 1.23, or to the python branch, ignores them.

## 1.23.0

**espeak-ng on the rabbit**: to make its voices itself, the rabbit needs the espeak-ng package
(it only takes from it how words are pronounced; the voice stays Piper's). A new rabbit
installs it with the rest; a rabbit already in service installs it right after its upgrade,
from the one that takes it from 1.22 to 1.23, in a few minutes and only once: without Internet
at that time, the upgrade stays done and it tries again on its own, every day. The rabbit's voice
is kept in `/opt/nabz/donnees/voix-piper`, out of the backups (it is downloaded again). The
image already has espeak-ng and the French voice. See [Upgrades](mise-a-jour.md).

**The local voice, its engine**: a new program, nabz-piper, makes the rabbit say a text with a
Piper voice, the same as the message server's, but computed on the rabbit, without a server. It
is slow (a few minutes for a sentence on a Pi Zero W): the rabbit prepares its voices in advance.
The voice of its language (siwis in French, under the CC BY 4.0 licence) is downloaded once from
Hugging Face and checked. The espeak-ng program (GPLv3, run apart) only finds the sounds of the
words, as in Piper; the voice is computed by rten (MIT or Apache), in Rust.

**The rabbit's own voice, without a server**: without a message server, or when its own has not
answered for 6 hours (the pages then say so), the rabbit prepares its voices itself (wishes,
scheduled messages, resumptions of books, phrases of the welcome and of the room); it first
downloads the voice of its language if it lacks it, and checks it at each start. Urgent voices
(a message to say as soon as ready, a voice due within 48 hours) are prepared at once, the
others at night; a text it could not say is tried again the next day, without holding up the
others. A voice prepared by the rabbit and no longer used is kept 400 days (150 MB at most):
next year's wishes are already ready; a change of language removes them. See [Added
sounds](sons.md).

**Writing to one's rabbit without a server**: without a message server, write to your rabbit in the
Messages row, section "Write to my rabbit", then **Send to the rabbit**: it prepares the voice of
the message itself, then says it. The answer tells the time ("It will say it in about 10 minutes",
counting the urgent voices waiting before; "in a moment" if the voice is ready already). The same
when the server has not answered for 6 hours. The message waits in the list of the scheduled
messages, "As soon as its voice is ready"; not ready after 24 hours, the line says "Not said: the
rabbit could not prepare its voice." for one more day. While the rabbit's voice is not there, every
row that waits for it (messages, birthdays, welcome, room) says why, with the same words
(downloading, not downloaded yet, one part still missing), instead of "enrol the rabbit on a
server". Without a server, the birthdays, the welcome, the room and the scheduled messages are no
longer silent: the rabbit prepares these voices itself, mostly at night. The System page gains the
line "Rabbit's voice". With a server that answers, nothing changes; the messages to other rabbits,
by Telegram or Nostr, and the answer of the recognition of songs stay with the server. See
[Messages](messages.md).

## 1.22.0

**Telegram: Internet address and radio**: `/etat` also gives the address of the rabbit on the
Internet (that of the home box), under its address on the home network, as the System page does:
asked of the same STUN service of Cloudflare when `/etat` is sent, kept 10 minutes, without making
the answer wait more than 2 seconds ("introuvable pour l'instant", not found for now, otherwise).
Every person allowed on the bot sees it, and the message goes through the servers of Telegram.
`/radio` waits for the rabbit, as the **Listen** button of the Radios page does: after "Le lapin
lance la radio…" (The rabbit starts the radio…), the bot writes that the radio plays, or why it
does not (the server of the radio does not answer, cuts the connection…), in the same words as the
page, and what can be done. It answers the other commands while it waits. If the rabbit is already
playing something, the radio waits for its turn, and the bot and the page say so ("The rabbit
finishes what it is playing, then starts the radio."); before, the page could lose a radio asked
for while the rabbit was playing. See [Telegram](telegram.md) and [What the rabbit
sends](envois.md).

**A silent name server, told in time**: when the box does not answer the question "where is the
server of this radio?", **Listen**, on the Radios page, said "Here we go: the radio is playing."
while the rabbit stayed silent: it waited for the answer up to 15 seconds, the page only 8. The
rabbit now looks for the server of the radio from its jingle on, and gives up 7 seconds after the
click: the page says "The rabbit cannot find the server of this radio…". A radio whose name comes
only at the second try of the box (5 seconds) still plays. Audiobooks and podcasts keep their wait
of 15 seconds, then try again on their own. See [Radios](radios.md#listening-to-a-radio).

**Rabbit Day**: the rabbit greets its family of the Warren only once on International Rabbit Day,
even if it restarts that day. If the rabbit was off at the time of the feast and sings it just after
midnight, it no longer greets the family; the phrase said on the Day is indeed that of that year.
See [In the family](garenne.md#in-the-family).

**The errors in their place in the journal**: the services of nabz now file each line of their
journal at its level (error, warning, information): `journalctl -p warning` shows their warnings and
errors, which so far all arrived as "info". Each message takes one line only, and a service that
crashes (a panic) writes it as an error. `/journal` also tells the level of what systemd writes
about a service ("avertissement", a warning, for a service that fell). The alert "a service of the
rabbit keeps stopping" is shorter, one idea per line. With the remote help, it offers `/relancer` to
restart a service, and `/journal` to send the last errors to the person who helps, with a link to
[The remote help](garenne.md#the-remote-help). See [The logs](dev/architecture.md#the-logs).

**Housekeeping**: the Weather card always names the chosen town, even when its full name is missing
(the name of the place, else "Town chosen") instead of an empty summary; under "Location in use", it
then says how to show that name. In the code, nabz-wifi and `/journal` read the Wi-Fi networks known
to NetworkManager through one small shared crate (`nabnm`) instead of two copies; nothing changes
for the rabbit.

## 1.21.0

**The number of rabbits on the website**: the home page of the nabz website says "At least N rabbits
use nabz every day", under the line of the latest version. It is the average over the last 7
complete days of the rabbits whose owner agreed to count them (1.20), computed every day by the
public repository from the relays (the median of the relays, so that a lying relay changes nothing);
the sentence only appears from 10 rabbits on. The visitor of the website contacts no relay. See
[What the rabbit sends](envois.md).

**Nothing before a town**: a new rabbit no longer asks anything of Météo-France (the weather) nor of
api.waqi.info (the air quality) until its town is chosen; so far it took Paris 14. The Weather and
Air quality rows of the Services page say so: "Choose your town so that the rabbit can give the
weather." Without a town, **Tell the weather** on the Rabbit page becomes a link **Choose the
town**, and the forecast buttons of the Weather and Air quality rows say to choose it first. A
rabbit already installed keeps its town, Paris 14 included. An animation set to "No visual
animation" no longer has the weather downloaded every 5 minutes, nor the air quality every hour: the
rabbit still gives them when asked. See [What the rabbit sends](envois.md).

**Internet address**: the System page, State section, also shows the address of the rabbit on the
Internet, that of the home box, next to its address on the home network (the row "IP address" is now
called so). It is asked of a STUN service of Cloudflare only when the page opens, then kept 10
minutes (30 seconds when it was not found); nothing goes in the background, and the page is shown
without waiting for it. That service sees the address of the box, and it can change. See [What the
rabbit sends](envois.md).

**Sounds of the third-party applications**: nabd-rs knows who asks for a sound by the socket the
request comes by. Every program on the socket of the third-party services counts as a
third-party application, recognised or not: never the home network, nor the music of a phone.
Before, a program not recognised on that socket counted as the owner.

**/journal masks the Wi-Fi too**: the names of the Wi-Fi networks the rabbit knows become
"[réseau]" wherever they are written in the errors sent by `/journal`, and so does a name written
between quotes after "SSID", "network", "connection" or "réseau". The limit of one `/journal` a
minute holds even when the Warren row is switched off and on again. See [The remote
help](garenne.md#the-remote-help).

**A radio out of order, in plain words**: after **Listen**, the Radios page now waits a few
seconds to say whether the radio works. When the server of a radio refuses the connection, cuts
it or does not answer, it says so in plain words ("The server of this radio cut the connection.
Try again later, or look for this radio with Find a radio."); the journal of the rabbit keeps
the technical detail. `/radio`, in Telegram, no longer says "En direct !" (Live!) without
knowing: "C'est parti : la radio démarre dans quelques secondes." (Here we go: the radio starts
in a few seconds.) See [Radios](radios.md#listening-to-a-radio).

**The Telegram menu follows the remote help**: the command menu of the bot shows `/mettreajour`,
`/relancer` and `/journal` only while the remote help is on, and is updated as soon as it
changes. See [Telegram](telegram.md).

## 1.20.0

**Count the rabbits**: to know how many rabbits use nabz, the interface asks once, at the top of
the Rabbit page, whether this rabbit may be counted. This message does not go without a yes.
With a yes, the rabbit sends once a day, at a time drawn at random, a small public message to
two Nostr relays of the Warren row (even off): its version of nabz and the model of its
electronic board, nothing else, under a number that changes every day. The relay sees the IP
address of the home box, as for anything sent on the Internet. The System page, section **Count
the rabbits**, lets you change your mind; handing the rabbit over to someone else erases the
answer. See [What the rabbit sends](envois.md).

**International Rabbit Day**: every year, on the fourth Saturday of September (the next one:
Saturday 25 September 2027), the rabbit celebrates International Rabbit Day, at the singing times
of the birthdays: it dances in the colours of the carrot, says a phrase (with a message server; a
new one each year) and keeps an orange and green glow on its top lights all day long. If it has
a family in the Warren, it greets it the first time it celebrates the Day that day: each rabbit
dances a moment, when it wakes up if it sleeps. It is on by default for every rabbit; the
Birthdays row turns it off, or puts a message of your own in place of the phrase. See
[International Rabbit Day](anniversaires.md#international-rabbit-day-120).

**Telegram: the remote help**: `/mettreajour`, `/relancer` and `/journal` work on Telegram too, with
the same rules as by Nostr private message: only if **Allow the remote help** is on (one switch for
both, in the Warren row, which must be on), for every paired account (as `/redemarrer`),
`/mettreajour` and `/relancer` confirmed by a button **Oui, …** (yes, …) within 2 minutes,
`/journal` once a minute at most, Telegram and Nostr together. Each action is noted in the Warren
row before it is asked, with the name of the account followed by "(Telegram)". The three commands
join the menu of the bot. See [The remote help](telegram.md#the-remote-help-120).

**Recalibrating the ears by message**: the command `/recaler` ("Remettre les oreilles droites", put
the ears back upright, in the menu of the bot) does what the gesture Recalibrate the ears does: each
ear makes a full turn, as at start, then goes back to its place at rest. By Telegram and by Nostr
private message, for the whole family, without the right to restart, once a minute at most. The
rabbit answers "Je refais un tour de chaque oreille, puis je les remets droites." (I turn each ear
round again, then put them back upright) when the turn really starts; asleep, it first asks to be
woken up (`/reveiller`); during a radio or a sound, to stop it with a press on its head; otherwise
busy (it speaks or listens), to try again later. It needs the ears driver of nabz 1.14: with an
older one, the rabbit answers that it cannot put its ears back upright from afar yet and asks to
upgrade it (System page). See [The gestures](interface-web.md#the-gestures).

## 1.19.0

**Messages**: the last messages received can be removed from the list, one by one (**Remove**)
or all together (**Remove all**), once confirmed. A message removed is never said again, even if
the server offers it once more; its sound stays in the rabbit up to two days, as before.

**Automations**: the row says when the rabbit last sent an event, and whether it arrived
(received, refused by the automation, address unreachable, no answer in time); a failed send is
shown as a warning. The button **Send a test** sends a `test` event at once and says what became
of it: received, or the error returned, with its code.

**Remote help**: `/journal`, sent to the rabbit as a Nostr private message (not on Telegram), sends
back the last errors of the rabbit (the warnings and errors of its services, over 24 hours, the
twenty most recent, IP and MAC addresses, e-mails and tokens masked), to understand from afar a
rabbit that no longer does what is expected, when nobody on the spot has a terminal. Like
`/mettreajour` and `/relancer`: only if **Allow the remote help** is on, for the people who can
restart the rabbit, and each request is noted in the Warren row. See [The remote
help](garenne.md#the-remote-help). The rabbit first answers that it reads its log, then sends the
errors in a second message; one request a minute at most.

**Interface**: one more theme, **VT323**, named after its pixel font: an amber phosphor screen
of the eighties with the layout of a Minitel, amber text on black, bulged glass and scan lines,
double-height titles with a cursor, buttons as keys of a keyboard, the drawing of the rabbit in
amber (its LEDs keep their colours). It is chosen in the **Theme** menu, like Psyché (see
[The web interface](interface-web.md#the-frame)).

**Interface**: another theme, **Aqua**, inspired by the Pantone Color of the Year 2027, PANTONE
14-4812 Aqua Splash, in a Mediterranean mood: whitewash, turquoise, terracotta, sand. Its day and
night versions follow the light or dark setting of the device; all its contrasts reach the AA
level. It is chosen in the **Theme** menu too (see [The Aqua
theme](interface-web.md#the-aqua-theme)).

**Radios**: the rabbit checks the address of a radio each time it plays it, no longer only when
it is added. It looks up the IP address of its name itself, checks it, and connects only to it;
it follows the redirections itself, checked the same way. A name of the Internet that would
later point to the house ("DNS rebinding") no longer leads the rabbit there. A radio of the
house is accepted if its address says so (an IP address of the house, a `.local`, `.lan`,
`.home`… name, or one without a dot); a name of the Internet leads to the Internet only, even
typed by hand: a radio of the house added under a name of the Internet is to be added again
with its IP address or its local name. The same rule holds for the chapters of the audio books
and the sounds read at an address by a service; a sound asked by a third-party application never
leads to the house. See
[Radios](radios.md#when-the-rabbit-plays-a-radio).

**Sound**: Opus is played (crate symphonia-opus, in safe Rust, in the confined decoding process like
the other formats): podcasts in Opus are downloaded, instead of being refused.

## 1.18.0

**Clock**: the announcement of the hours can be chosen, as on the original Nabaztag: just the
time, or the time with a short remark picked at random, as pynab (the default). The **Listen**
button plays it at once, with its little tune. "Quelle heure est-il ?" follows the same choice
(PR #27, thanks to sgillott).

**Sounds**: **Test** of the volume and **Listen** of a sound say to wake the rabbit up while it
sleeps, instead of announcing a sound it did not play.

## 1.17.2

**Startup**: the SD card is read in chunks of 1 MB instead of 128 KB (a udev rule,
`read_ahead_kb`). The startup mostly waits for the card: 155 MB read, the card busy 65 s out of
the first 115 seconds. Measured on a Pi Zero W: startup 52.5 s then 48.3 s, nabz started 2.5 s
sooner, network online 4.3 s sooner. Applied from the startup after the upgrade. And the check of
the available kernel (System page), run by DietPi just after the startup, goes to the lowest
priority for the processor and the card (`nice`, `ionice`): about one minute of processor on a
Pi Zero W.

**Telegram**: the command menu is sent again as soon as Telegram answers, if it could not be at
startup (nabz no longer waits for the network since 1.17.0); it was missing until the next
startup.

## 1.17.1

**Tag reader**: a fix of 1.17.0. As nabd-rs no longer waited for PostgreSQL, it started before the
rabbit's drivers: the sound card and the NFC reader (`/dev/nfc0`) came one or two seconds too late.
The rabbit no longer read its tags, and the System page no longer gave its model. nabd-rs now waits
for what the rabbit's overlays announce (`dtoverlay=` of config.txt): the sound card, the ears, the
NFC or RFID reader; until 90 s after power on at most, and not at all on a rabbit without these
overlays (simulated, qemu). A driver loaded without its chip (the cr14 overlay of the image on a
2019 card without a reader) is not waited for. The startup gain of 1.17.0 stays: nabd is ready as
soon as its drivers are.

**Zero W image**: the Zero W image of 1.17.0, withdrawn (nothing lit up on a real rabbit), is made
again. The boot partition is mounted before `local-fs.target` again, as in 1.16.3: the on-demand
mount (`x-systemd.automount`) is withdrawn, the only change of 1.17.0 that touched the boot order
of nabboot (the LEDs of the boot). It only concerned the images, not upgraded rabbits.

## 1.17.0

**Marriage in the Warren**: the family has roles, see [The Warren](garenne.md#getting-married).

- **A couple and its kits**: **Propose to a rabbit** forms a couple, in a new burrow, with a
  family name drawn at random ("of the Carrots", "of the Clover"…); **Welcome a kit** gives a
  code to type on another rabbit, with no family nor spouse: that rabbit is born into the family,
  which plays a lullaby. Eight rabbits at most, the couple included. A kit that marries leaves the
  burrow of its parents and stays their kit in the family tree.
- **One "Accept a code" field** for marriage, birth and crush: the rabbit that gives the code
  chose, the one that accepts it is told why if it cannot.
- The Family part of the Warren row follows the situation of the rabbit (no family, couple,
  single parent, kit, family from before), with a **Role** column, **Change the name or the
  date**, **Divorce** (the one that divorces leaves the burrow, the other keeps the burrow, the
  name and the kits), **Leave the burrow**, and **Stop waiting** for a rabbit without news for
  three months (it comes back if it writes again).
- **The family tree** (folded, in lists): grandparents, parents, kits, and the kits of those that
  founded their family. Names only.
- **Deep in the meadow**, a folded part: up to three **crushes** with rabbits of other families;
  every evening, around sunset (the time shifted at random, up to half an hour, so as not to tell
  the town), one ear of the crush quivers, without a sound. The interface and the messages of the
  family never show them, nor to the allowed people.
- **Wedding anniversaries**: every year, on the wedding day, the rabbit celebrates them through
  the [Birthdays](anniversaires.md#wedding-anniversaries-117) row, which shows them with the wish
  (clover, alfalfa anniversary…); the Warren row tells the next one. A Mastodon marriage has its
  anniversaries if it was made since 1.17.
- **One spouse only**: a rabbit married on Mastodon does not marry in the Warren, and a rabbit
  married in the Warren does not answer Mastodon proposals (silence is a refusal; see
  [The Mastodon protocol](protocole-mastodon.md#with-the-warren-117)). Each row says where to
  divorce first.
- New command `/famille`; `/pense`, `/fairedanser` and `/partager` name the role of each.
- **Compatibility**: a rabbit on 1.16 still marries a rabbit on 1.17 (it sees a family
  from before). A family from before of two rabbits moved to 1.17 becomes a couple; of three or
  more, it stays as before. The protocol gains the family record (kind 10935) and pairing
  messages that a 1.16 rabbit ignores: see [The Warren protocol](protocole-garenne.md).
- Database: migration `0022_kin` (its dates in milliseconds; the name and the date of the
  wedding written by nabz alone, at the request of the row); back on 1.16.3, roles, tree and
  crushes are ignored (and found again back on 1.17), the rabbit becomes a family from before
  again.
- **Giving the rabbit away** ("Forget the Wi-Fi and shut down"): the note says that the family of
  the Warren goes with the rabbit.

**A shorter startup.** The rabbit's startup no longer waits for what it does not need at that
moment; from the 1.16.3 measurements, nabd-rs should be ready about fifteen seconds sooner. The
details, measurements and reasons are in [Boot time](dev/demarrage.md#1170).

- **PostgreSQL starts without Debian's Perl scripts**: it was ready in 0.4 s, but `pg_ctlcluster`
  made its startup last 14 to 15 s on a Pi Zero W. A systemd generator in the package starts the
  server of each cluster directly; it follows a PostgreSQL version change or a recreated cluster
  on its own, and leaves to `pg_ctlcluster` any cluster not made the usual way. `pg_ctlcluster`
  works as before; PostgreSQL's log is now in `journalctl -u postgresql@17-main`.
- **nabd-rs no longer waits for the database**: it starts with its default settings and takes the
  language, the heartbeat colour and the other settings as soon as PostgreSQL answers.
- **nabz no longer waits for the network**: each service that needs it retries on its own, as when
  the Wi-Fi is off.
- **nabzctl calls PostgreSQL's psql directly**, without Debian's intermediate program (1.4 s per
  call on a Pi Zero W, against 0.1 s).
- **One PostgreSQL process fewer** (logical replication, useless on the rabbit), for a new rabbit
  (1.17.0 image or `install.sh`); the package does not change the PostgreSQL settings of an
  upgraded rabbit (see
  [Deploying by hand](dev/deployer-a-la-main.md#postgresql-settings-for-the-pi-zero)).
- **Image**: the `/boot/firmware` partition is mounted on first read instead of holding up the
  whole startup; DietPi's SSH banner (`dietpi-motd`) and `epmd` (NabBlockly) no longer start at
  boot. On an upgraded rabbit, the banner only moves to the lowest priority.
- **Memory limits removed**: the `MemoryMax=` lines of nabz units and of third-party applications
  had no effect on a Pi Zero W (its firmware turns this kernel control off). They are removed,
  Zero 2 W included, and the [third-party application](applications-tierces.md) contract no
  longer asks for them.

## 1.16.3

**The SD card images**: two new images, on the base of 1.16.2 (same code): the one for the
Raspberry Pi Zero W (`nabz-1.16.3-dietpi-trixie-armv6-….img.xz`) and the one for the Raspberry Pi
Zero 2 W (`nabz-1.16.3-dietpi-trixie-armv7-….img.xz`). A rabbit installed with one of them starts
straight on 1.16.3, without a long upgrade from 1.5.0 or 1.9.2. The Zero 2 W image is validated
by owners of rabbits who run it; the documentation and the READMEs now point to these images.
Nothing changes for a rabbit already installed.

## 1.16.2

**Radios**: the radios that send their AAC in ADTS frames of MPEG-2 (Catalunya Ràdio, Catalunya
Informació and the other radios of the CCMA, among others) play at last: the rabbit only got
scraps of them, then stopped. The symphonia decoder goes from 0.5 to 0.6.1, which knows all the
variants of these frames. An HE-AAC radio is still played without its SBR part (a slightly
muffled sound), as before.

## 1.16.1

**NFC reader**: the st25r391x driver (our fork, branch nabz) gets four fixes, tried on a rabbit:
the oscillator of the reader is judged by its real state (no more dozens of "Failed to turn
oscillator on" an hour in the kernel log), the interrupts are read again before giving up a wait,
the wait for a tag's answer goes from 5 to 1 ms, and the parity is turned back on after a frame
sent without it. Nothing changes in the interface; the upgrade compiles the driver again on the
rabbit.

## 1.16.0

**The radios of the whole world and the favourite radios**: see [Radios](radios.md).

- New **Find a radio** page (a link under the list of the Radio row): thousands of radios from
  all over the world, from the IPRD directory, to search by name or genre, by theme (fourteen
  themes, from News and talk to Local radios) and by country; **Listen** has the rabbit play it,
  **Add** puts it in the list. The rabbit tries each radio before playing or adding it, never on
  the home network; a name already taken is numbered ("FIP 2").
- The rabbit keeps a copy of the directory (about 5 MB), made at the first visit of the page,
  country by country (that of the interface first), then once a month; **Update the directory**
  makes it again at once. The previous directory stays whole during a copy and if it fails.
- **Favourite**, next to a radio: as many favourites as you want, at the top of the list, of
  `/radio` and of the NFC tags; the voice and the gesture "radio" play the first favourite.
- Database: migration `0020_radio_directory`; back to 1.15.2, the favourites and the directory
  are ignored, the radios go back to the order they were added in.

**Sharing a tag in the Warren**: see [Sharing a tag](garenne.md#sharing-a-tag-116).

- A radio, a podcast, an audio book or a choreography can be shared with a rabbit of the family,
  or with the whole family: button **Share with the family** under a tag read on the NFC tags
  page, or command `/partager` in a private message (what, which one, to which rabbit; a question
  with one answer only is not asked, `/partager fip` looks in the four lists).
- The rabbit that receives it winks pink, without sound (nothing if it sleeps); the Rabbit page
  says so, and the section **Received from the family** of the NFC tags page puts it on a tag,
  remembered by the rabbit, after a question if the tag is already used; without an NFC reader,
  **Add to my radios** (podcasts, audio books, choreographies). A name already taken proposes
  "FIP (Léo)"; a book missing from the catalogue says what to do and waits.
- Nothing else travels (no webhook, no IFTTT, no shut-down); an address of the home network is
  neither sent nor accepted, a podcast address with a password is not sent. A radio or a podcast
  received from the family is read over the Internet only, never on the home network, neither
  by a name nor through a redirection.
- Database: migration `0021_tag_offers` (table `nabwarrend_offer`, three columns of
  `nabwarrend_config`, and the column `elsewhere` of `nabpodcastd_feed`, which marks a podcast
  received from the family); going back to 1.15.2 stays possible, the unknown migration is only
  reported.

**Fixes**

- A gift ("thinking of you", choreography, sharing) to the same rabbit less than a minute after
  the last one is no longer sent for nothing: the answer asks to wait a minute.
- The feed of a podcast typed on the card, which may be on the home network, can no longer lead
  to the rabbit itself (`localhost`, its own addresses), neither directly nor through a
  redirection: the card says so in red ("The feed leads to the rabbit itself…").
- For developers: an address on the web has only one rule (`nabtags::valid_url`), as does a name
  shown as it is (`nabtags::valid_label`, with the one list of invisible characters,
  `nabtags::invisible`, and `nabtags::clean_label` for a text from elsewhere) and the network
  rule of an address (`nabweb_settings::address::allowed`, one guarded resolver,
  `nabhttp::GuardedResolver`), for nabz and nabweb-rs. The copy of the directory of radios and
  that of the LibriVox catalogue share their loop (`services::copy`), their pages their search
  (`pages::search`).

## 1.15.2

**Fix** (nabz #26)

- An upgrade could still go back to the old version on a Pi Zero 2: nabd-rs, restarted just
  before nabz, opens the hardware before it listens, and nabz, which did not wait for it, stopped
  once. nabz now waits up to 30 seconds for nabd-rs at its start.

## 1.15.1

1.15.0 was not published: its build on GitHub stopped on a test of nabd-rs that did not
pass as root. 1.15.1 holds all of 1.15.0 below, with this test fixed; nothing changes on the
rabbit.

## 1.15.0

**The Bluetooth speaker** (issue #4): see [Bluetooth speaker](enceinte-bluetooth.md).

- A paired phone plays its music through the rabbit, as through a Bluetooth speaker: the sound
  goes through nabd-rs, like a radio (bass and treble, **Stop**, a click on the head, which also
  pauses the phone); the phone's volume applies. Alerts and the alarm wait for the end of the
  music; bedtime stops it; during sleep, a phone that starts the music again wakes the rabbit for
  the time of the music.
- A **Bluetooth speaker** row in the Services page, House section, off by default: **Turn on**
  (BlueALSA is installed the first time), **Pair a phone** (the rabbit visible for 2 minutes, the
  bottom LED blue, a sound once done), the list of paired phones (4 at most) with **Forget**, **Turn
  off**. The Bluetooth name is the rabbit's, "Nabaztag" by default; the name a phone gives is shown
  on the page only, never written in a log.
- The rabbit becomes **invisible** again after every pairing window: `nabz-bt` checks it with the
  chip (a fault seen in the trial: visible while BlueZ said otherwise). Welcome home and the
  speaker work together.
- Protocol: the `bluetooth:` resource of nabd-rs ([PROTOCOL.en.md](../../PROTOCOL.en.md)), the
  `hide` question of `nabz-bt`.

**Automations** (n8n, Node-RED, Home Assistant without MQTT, Make…)

- **Connections page**, new **Automations** row: the rabbit sends its events to the address of a
  webhook (press on the head, NFC tags, gestures, return home, alerts of the room, falling asleep
  and waking up), in JSON, each one signed (HMAC-SHA256, with the time, to refuse a sending
  replayed more than 5 minutes later, and an identifier to drop a duplicate); one sending per
  event, within 5 seconds, never tried again. Saving an address, or allowing the commands, turns
  the row on. See [Automations](automatisations.md).
- New address of the rabbit, `POST /api/command`, protected by a token (shown once, can be made
  again), off at first: the same commands as MQTT (sleep, ears, choreography, podcast, tai chi,
  mood, weather, say a text, reboot if the row allows it), answers in JSON, 30 requests per minute
  at most with the token (wrong tokens do not hold up the right one), for nginx only.
- Two n8n workflows to import (announce an important e-mail, a double click on the head that turns
  a lamp on) and a curl example.
- The commands of MQTT and of the address are read and done by the same code
  (`nabz-rs/src/control.rs`); the log now names only the command, never the text to say.
- The webhook of the automations and that of the NFC tags never call the rabbit itself (`localhost`,
  `127.0.0.1`, its address on the home network, the link-local ones), by a name or by an address:
  the same rule as the check of the radios.
- Settings in the `nabautomationsd_config` table (migration 0019), kept by the backup. Going back
  to 1.14 is possible: it does not read this table.

**Nostr: the rabbit writes, the family gives gifts, the remote help**

- **The alerts**: the rabbit writes by itself, in a private message, to the allowed people whose
  box **Receives the alerts** is ticked (unticked by default): a new version of nabz, a service
  that keeps stopping (named by its row of the Services page), the air of the room too dry or too
  humid, when the rabbit says it. Each one is ticked in the Warren row, and is sent once per
  event. See [The Warren](garenne.md#the-alerts).
- **Gifts in the family**: `/pense` sends a "thinking of you" (a sound, the nose beating in
  pink) to a rabbit of the family or to all; `/fairedanser` sends them a choreography to dance (a
  minute at most). A rabbit plays at most one gift per member of the family and per minute; a
  rabbit asleep, not connected or not yet on 1.15 does not see them.
- **The remote help**, off by default: the switch **Allow the remote help** of the Warren row lets
  the people who can restart the rabbit start its upgrade (`/mettreajour`) and restart one of its
  services (`/relancer`), each confirmed by OUI (YES), nothing else; the row shows the last five
  actions. See [The remote help](garenne.md#the-remote-help).
- `/etat` also gives the installation date of the version of nabz.
- **Driving the rabbit from the house** (a script, Home Assistant) without opening a port, with a
  separate key: see [The Warren](garenne.md#driving-the-rabbit-from-the-house-without-an-open-port).
- For development: migration 0018 (`nabwarrend_help`, columns of alerts and help); going back to
  1.14.1 leaves it in place and only reports it. New units `nabz-aide-distance.path` and
  `.service`.

**Radios**

- **Radio** row of the Services page: **Rename**, next to a radio, changes its name; its address
  stays, and its NFC tags still play it. See [Radios](radios.md#adding-a-radio).
- A radio added is tried first (10 seconds at most, the headers only): an address that does not
  give a sound (a web page, a playlist) is refused, saying to paste the address of the live
  stream; so is an address that cannot be reached. A radio on another machine of the house is
  accepted, an address of the rabbit itself is not; a SHOUTcast radio ("ICY 200 OK") is too. A
  name or an address already in the list is refused before the try, and a refusal keeps what was
  typed (a renaming refused stays a renaming).
- Telegram and Nostr: `/radio`, `/podcast`, `/danse`, `/taichi`, `/humeur` and `/meteo` alone,
  while the rabbit sleeps, answer "Le lapin dort : réveille-le d'abord (/reveiller)." (The rabbit
  is asleep: wake it up first), as `/morceau` and the page do; before, the bot said "En direct !"
  (Live!) or "C'est parti !" (Here we go!) and nothing played. MQTT and the address of the
  automations refuse the same way (code `asleep`).
- "Sleep" by Telegram, Nostr, MQTT or the address of the automations stops the music of a phone
  at once, as the voice does.

**Messages**

- When the message server has a doorbell, the regular check is only a fallback,
  at most once every 15 minutes; the rabbit also checks at each connection to a relay of the
  doorbell, and goes back to its interval if a message comes without a ring
  ([The doorbell](messages.md#the-doorbell)).

**Fixes**

- **nabd-rs**: just after an `ears` packet, the state of the rabbit (`gestalt`) said "position
  unknown" for about 1.5 s; it now gives the position the ears are going to, and "unknown" only
  when nabd-rs does not know it (an ear moved by hand, homing). See
  [PROTOCOL.en.md](../../PROTOCOL.en.md#gestalt-test-config-update-and-shutdown-packets).
- **nabd-rs**: an MP3 that starts with a large ID3v2 tag (a cover of 8 KB) is played, from a file
  as from a stream (radio, podcast); test added (pynab stayed silent, PR #505).
- For developers: the bounded reading of an HTTP answer (so many bytes at most) exists only once,
  in the `nabhttp` crate, for nabz, nabweb-rs and `meteofrance`; a test of nabweb-rs that
  sometimes failed ("Text file busy") no longer does: its fake tools are written by another
  process.

## 1.14.1

**Fixes** (nabz #26)

- nabz could stop once at startup, when the Wi-Fi announced its connection (or after a setting
  saved at that moment); it started again 5 seconds later. On a Pi Zero 2, this sent the upgrade
  back to the previous version. nabz now waits until it is ready before listening to these
  announcements.
- After going back to the previous version, the watchdog setting
  (`/etc/systemd/system.conf.d/nabz-chien-de-garde.conf`) stayed, and the upgrade log reported it
  ("non retiré"): it is now removed, then put back if it was there before.

## 1.14.0

**Gestures to your hand**

- **Rabbit** page, **Gestures** section, new part **If the rabbit misunderstands you**: a
  sensitivity to tilts and one to taps, each Low, Normal (the default setting) or High; **Swap
  left and right**, for a board mounted the other way; **Back to the default setting**, once
  confirmed. The choices work at once, without restarting. See [Web
  interface](interface-web.md#the-gestures).
- **nabd-rs**: at Low, a tilt counts from 25°, held 0.6 s, and a tap above 500 mg; at High, 15°
  held 0.3 s, and 300 mg, always above the jolts of the ears and of the sound (261 mg at most,
  measured). Normal keeps the thresholds of 1.12. Swap exchanges `tilt_left` and `tilt_right` for
  every service. New `"gesture_tuning"` slot of the `config-update` packet (see
  [PROTOCOL.en.md](../../PROTOCOL.en.md#gesture_event-packets)).
- Settings in the table `nabd_gesture_tuning` (migration 0016), kept by the backup. Going back to
  1.13 is possible: it does not read this table.
- New gesture action **Recalibrate the ears**: each ear makes the turn of start-up again, then
  goes back to its place; command `#` of the ears driver, updated (tagtagtag-ears 1.1). See [Web
  interface](interface-web.md#the-gestures).

**Fixes**

- **Rabbit page, Room section**: the heat of the rabbit itself is set aside. During music, its
  amplifier warmed the sensor by 1.7 °C in 6 minutes (measured); the temperature of the room now
  keeps its last safe value during a sound and the 10 minutes after it, and never rises by more than
  0.5 °C a quarter of an hour. Charts, "Now", alerts and announcement follow; the raw measures stay
  in the history (migration 0017).
- **Rabbit page, Room section, the history**: on a phone, the chart is drawn at its size (text
  readable, hours every 6 hours, days short); the labels of the thresholds no longer overlap, nor
  those of the hours at the right edge. The period chosen (7 days) stays after the card is saved.
  A screen reader reads the summary once. A browser without `:has` (iPhone before iOS 15.4) shows
  both charts, each under its title, without the 24 hours / 7 days buttons that did nothing there.
- **Rabbit page, Room section**: no alert until the clock of the rabbit has been set by the
  network (its hours, and so those of its sleep, are unknown). A clock set back no longer delays
  the alerts, and the measures dated in the future are deleted and not drawn. "Once a day at most"
  counts the days of the calendar: an alert in the evening and another just after midnight are
  possible (documented, unchanged).
- **For services**: the queue of nabd-rs keeps 1000 waiting packets at most; beyond, the packet is
  refused (`QueueFull`, see [PROTOCOL.en.md](../../PROTOCOL.en.md)): a service that sends without
  end no longer fills the memory of the rabbit.
- **For contributors**: the function that sets the umask of the tests of nabzctl now exists only
  in the tests (feature `test-support`): the nabzctl shipped no longer has it.

## 1.13.0

**Audio books of LibriVox**

- **Services page**, News category, new **Audio books** row, off at first: the rabbit reads books
  of the public domain recorded by the volunteers of LibriVox. Switched on, it copies the list
  of the books (about ten minutes, then an update every week), in the languages chosen, the
  interface's by default. The row says what the rabbit contacts (librivox.org, archive.org) and
  where the copy is. See [Audio books](livres-audio.md).
- **New Audio books page**: find a book in the copy, on the rabbit (words of the title or of the
  author, language, genre, length), add it to the library (100 books at most), start it with
  **Listen**, start it again, remove it; the readers and LibriVox are thanked.
- **NFC tags**, new **Audio book** application: put on the nose, the tag starts the book where
  it was left, to a few seconds; the rabbit announces it in its own voice ("The Count of Monte
  Cristo, chapter 12, resuming"), prepared by the message server, else with the sound of the
  interactive books. The head button closes it. The ears change chapters, as in the interactive
  books: the right one, the next; the left one, the previous. On a board with an accelerometer,
  tilting the rabbit too, whatever the Gestures section says: to your right (facing it), the next
  chapter; to your left, back to the start of the chapter, or to the previous one in its first
  ten seconds. A book does not start while the rabbit sleeps, and a book being
  read is closed at bedtime. The **Make a tag** button of the library chooses the book on the
  tags page.
- **The timer**: the **Stop at the end of each chapter** box of the Audio books row, for the
  evening. The library says where each book was left, chapter and minute.
- **nabd-rs** keeps the chapters in a cache (`/var/cache/nabz/livres/`, 50 MB at most, 100 MB
  always free on the SD card): the chapter plays while it downloads, a cut of the Wi-Fi goes
  unheard while the download is ahead, and it resumes where it stopped; the next chapter
  downloads at the end of the previous one. New slots `"start"`, `"cache"`, `"preload"` of an
  item of `sequence`, and `"position"` of the `"canceled"` and `SoundError` responses (see
  [PROTOCOL.en.md](../../PROTOCOL.en.md)). The position is the sound taken by aplay, less what
  still waits in its pipe: the pipe keeps its size, every sound plays as smoothly as in 1.12.
- **nabz** introduces itself to LibriVox with the user agent `nabz/<version>` and the address of
  the project, nothing about the rabbit or its owner. Tables `nablibrivox_*` (migration 0015),
  kept by the backup.

**Third-party services**

- **Static soft-float programs accepted**: the installation from an address accepts a static
  program for ARMv6 or earlier, with hard float (`armhf`) or soft float (`armel`). A dynamic
  program is still refused. See [Third-party
  applications](applications-tierces.md#what-the-program-must-do).
- **The sounds of a service stay on the rabbit**: a service puts its sounds in
  `$STATE_DIRECTORY/sons/` and has them played as `"file:<path>"`, on the Unix socket
  `/run/nabd-applis.sock` only. nabd-rs knows the service at the other end and reads only its
  folder: no symbolic link, a regular file, 16 MiB at most. Elsewhere (TCP port, another
  program), `file:` is a sound not found. See
  [PROTOCOL.en.md](../../PROTOCOL.en.md#the-sounds-of-a-third-party-service).

## 1.12.0

**An action for each gesture** (nabz #8)

- **Rabbit page**, new **Gestures** section: for each gesture (tilt the rabbit to your left, to your
  right, towards you, away from you, tap it once, twice), a list says what it does: tell the time,
  today's or tomorrow's weather, the air quality, play the radio (the first of the list), play a
  mood, do the tai chi, go to sleep or answer like the Magic 8 Ball, the same actions as the voice
  commands, or tell the temperature of the room. At first, no gesture does anything. Each choice is
  saved at once. The section shows live the gesture recognised, and what the rabbit did; without an
  accelerometer, it says so. See [Web interface](interface-web.md#the-gestures).
- **nabd-rs** does the action itself, while the rabbit is idle: the services get the `asr_event` of
  the voice command of the same word. A gesture made while the rabbit plays, listens or sleeps does
  nothing, and nothing is queued; within 5 seconds after an action, another gesture does nothing
  either (a double tap counts once). Settings in the table `nabd_gesture` (migration 0013), kept by
  the backup. See [PROTOCOL.en.md](../../PROTOCOL.en.md#gesture_event-packets).

**The temperature and the humidity of the room** (nabz #9)

- **Rabbit page**, new **Room** section, after the Clock: the temperature and the humidity
  measured every minute by the sensor of the board (Si7020 or Si7021), the word of the air (dry,
  pleasant, humid), the history over 24 hours and 7 days, the correction (the temperature of a
  thermometer of the room and, if it shows it, its humidity; −7.7 °C at first) and alerts "too
  dry" and "too humid", off at first, said aloud once a day at most. The top of the page shows the
  measure and the **Tell the temperature** button; a gesture can have it said too. Unit of the
  weather (°F if chosen). A board without a sensor says so, in one line. See
  [Web interface](interface-web.md#the-room).
- **nabd-rs** reads the chip once a minute, without getting in the way of the ears or the
  accelerometer; its heater stays off. An absurd measure (empty frame, temperature outside −10 to 70
  °C on the board) is dropped. At start, it reads its settings until it manages to: every 5 seconds
  at first, then further and further apart, a minute at most. The measure is in the answer to
  `gestalt` (`hardware.climate`, `null` without a sensor). See
  [PROTOCOL.en.md](../../PROTOCOL.en.md#the-sensor-of-the-room).
- **nabz** keeps the history for 8 days (table `nabd_climate_reading`, migration 0014, left out of
  the backup), says the alerts, and `/etat` on Telegram adds the « Pièce » line. The phrases of
  the air are voices prepared by the message server. System page: "Temperature sensor: Yes /
  No".
- **Rabbit page, correction**: during the first 45 minutes, the rabbit still warms up; the page then
  refuses the temperature typed and says to wait. Each error shows under its field. "Back to the
  default setting" asks for a confirmation. As long as the sentences of the alerts are not ready, a
  **Set up** link leads to the message server.

**Fixes**

- **System page**: when the upgrade tool cannot be started, the page says so in one sentence ("The
  rabbit cannot check the published versions: its upgrade tool is missing. Reinstalling nabz repairs
  it.") with a link to the help on the installation, instead of showing the raw error; the detail
  goes to the log.
- **Package**: the licence of the voice command model (`LICENCE-MODELE.md`, CC BY-NC 4.0) is
  installed with it, in `share/kws`.
- **Services page, Welcome home**: the example Bluetooth address is `00:00:5E:00:53:2A`, an
  address reserved for documentation.
- **For contributors**: the tests of nabzctl no longer depend on the umask of the machine (the
  CI of the forge ran them with umask 000, and 16 tests failed).

## 1.11.0

**A rendered rabbit that follows the real one** (nabz #6, #24, thanks to sgillott)

- **Rabbit and Choreographies pages**: a real rendering of the Nabaztag replaces the line art; its
  ears turn in the direction and at the speed of the motors. The Rabbit page follows the rabbit
  live: its LEDs, their pulses and its ears as they move. The same pulse asked again no longer
  restarts from black. Little load on the Pi: one sample every 50 ms for all the open pages, at
  most 4 pages. See [Web interface](interface-web.md).

**Voice commands, with nothing to install** (nabz #3)

- **Package**: the voice command model is now in it, on every rabbit (Zero 2 W included): hold
  the head button, then say "quelle heure", "météo", "radio"… It is under the CC BY-NC 4.0
  licence, trained on synthetic voices only; its corpus is released separately (the
  `corpus-voix-1` release). See [Voice commands](commandes-vocales.md).

**Watchdog and power supply**

- **Watchdog**: the rabbit restarts by itself if it freezes (the Raspberry Pi's hardware timer,
  armed by systemd). See [Installation](installation.md).
- **Power supply**: nabd-rs counts the voltage drops; the System page and `/etat` on Telegram
  show them, with their likely cause.

**A rabbit without a rabbit** (for development)

- **nabd-rs** runs on simulated hardware (`--simulated`): button, ears, tag reader, sound and
  LEDs; the image boots under qemu, with its network. See [Without a rabbit](dev/sans-lapin.md).

**Fixes**

- **Podcasts**: the addresses given by a feed go through the same guard as the web interface
  (local addresses behind NAT64 or 6to4 are refused).
- **Wi-Fi**: without a Wi-Fi device (not there yet), nabz-wifi waits for it instead of
  restarting in a loop.

**The gestures of the accelerometer** (nabz #8)

- **nabd-rs**: the accelerometer of the rabbit's board becomes an input. Tilt the rabbit to the
  left, to the right, forward or back, then set it straight again, or tap it once or twice: the
  services subscribed to `gesture` get a `gesture_event`; the others see no change. A rabbit put
  down a little askew learns its rest position and tilts from it; a press on the button, the ears
  turning and the sounds make no gesture; nothing while the rabbit sleeps. `gestalt` tells of the
  accelerometer (`hardware.accelerometer`). See
  [PROTOCOL.en.md](../../PROTOCOL.en.md#gesture_event-packets).
- **Simulated rabbit**: `nabzctl sim gesture tilt_left` (or `tilt_right`, `tilt_forward`,
  `tilt_back`, `tap`, `double_tap`) makes the gesture, as the `sim` packet does.

**Hand this rabbit over** (issue #7)

- **System page**, Power part: **Hand this rabbit over…** forgets every Wi-Fi network and its
  password (those of NetworkManager, and those of the old files of wpa_supplicant and of
  DietPi), then shuts the rabbit down. At its new owner's home, it opens its access point, whose
  name the page gives, as on the first day. The rest does not change (services, town, linked
  accounts, scheduled messages). Refused during an upgrade, a restore or a backup. See [Handing
  the rabbit over to someone else](wifi.md#handing-the-rabbit-over-to-someone-else).

## 1.10.1

**Radios, a list of their own** (nabz #5)

- **Radio row** (Services page, News category): add a radio (its name, the address of its live
  stream), remove it, **Listen** to it and **Stop** it; a help to find the address of a radio,
  with those of Radio France. Before, a radio only existed on an NFC tag: no NFC reader, no
  radio. See [Radios](radios.md).
- **Telegram**: `/radio` offers the radios of the list, by their name.
- **"radio" voice command**: the first radio of the list; without a radio, the failure sound (it
  did nothing).
- **NFC tags**: a Radio tag chooses its radio in the list; a removed radio leaves its tags
  without a radio (they play the failure sound), after a confirmation.
- **Upgrade**: the radios of the existing tags join the list, with the name `/radio` gave them;
  the tags keep playing their radio. Going back to 1.10.0 keeps the tags and their radios.

**Fixes**

- **nabd-rs**: while the ears move (going to sleep, waking up), the rabbit's state is given at
  once, with their last known position; it waited for the end of the move, up to 6 s.
- **System update**: the daily check of the kernel version reads apt's package lists once instead of twice
  (DietPi turns apt's cache off): one minute of processor less per day on a Pi Zero W.
- **Board drivers**: after the reboot on a new kernel, the old one is no longer logged as
  "replaced at the next boot".

## 1.10.0

**What's this song? (experimental)**

- **The rabbit recognises music**: on request (button of the "What's this song?" row, double
  press on its head, or `/morceau` on Telegram), it listens for 10 seconds and says the title and
  the artist of the song. Off by default; only a fingerprint of the sound goes to Shazam, an
  unofficial service. A history of the songs recognised in the row, with the link to their page
  at Shazam; no cover, which would be loaded from Apple. See [What's this song?](morceau.md).
- **nabd-rs**: a `song_signature` packet that records 10 seconds and returns their fingerprint in
  Shazam's format, without the sound leaving nabd-rs. See [PROTOCOL.en.md](../../PROTOCOL.en.md).

**A shorter boot, drivers built only once.**

- **netplan**: Raspberry Pi's NetworkManager ran `netplan generate` at every boot (16 s on a
  Pi Zero W), while nabz has no netplan file. Without a `.yaml` file, the nabz one returns at
  once; otherwise the real one does the work. On a Pi Zero W, boot goes from 58.7 to 46.1 s and
  the Wi-Fi connects 12 s earlier. See [Startup](demarrage.md).
- **Board drivers** (Debian 13 Trixie): after a kernel upgrade, a nabz upgrade no longer rebuilds
  them for the old kernel, which will not boot again: 9 minutes saved on a Pi Zero W.

**The board's drivers from our forks: sound, NFC reader, RFID reader** (Debian 13 Trixie)

- **CR14 RFID reader** (2019 board): nabd-rs reads its tags, as pynab did. Its driver comes from
  our fork, fixed after a review (safe removal, a write never replayed, system blocks
  protected). Not yet tried on a 2019 board.
- **NFC reader**: the driver no longer clashes with the kernel's `nfc` module (its class is now
  called `st25r391x`), is removed cleanly, and the oscillator fails much less often. A tag write
  refused by the driver no longer stops the reader.
- **Sound**: the codec driver (wm8960) is the kernel's own instead of a copy; the mixer
  (mixerd) starts with the sound card instead of before it. The old default microphone setting,
  out of range (`capture-base=90`), becomes 39.

**Updating the rabbit's system, with no risk for its drivers** (Debian 13 Trixie)

- **Kernel held**: the Raspberry Pi kernel no longer updates with the rest of the system; it only
  moves to a fix of a series this version of nabz knows (6.18), and only if the drivers (sound,
  ears, tag reader) first build for it. A rabbit already ahead stays where it is.
- **A button**: System page, Upgrade section, **Update the rabbit's system** when a fix is there
  (10 to 15 minutes on a Pi Zero W), then **Reboot now**. If the drivers do not build, nothing
  changes and the page says so; a power cut is undone or finished at the next start. A new series
  will wait for a version of nabz. See [Upgrades](mise-a-jour.md#updating-the-rabbits-system).

**A Stop button on the Rabbit page, and an interface better translated into English**

- **Stop**: while the rabbit plays something (a radio started by a tag, a podcast…), the Rabbit
  page shows a **Stop** button, which does what a press on its head does. It goes away once the
  playback is stopped. See [Web interface](interface-web.md).
- **Upgrade steps translated**: the "Upgrade in progress" window tells each step in the language
  of the interface instead of copying the French log, and no longer shows the lines of the log
  between two steps or after a failure. The longest one says what it does: "Almost done: the
  rabbit is rebuilding its drivers (sound, ears, tag reader). This can take up to 30 minutes: do
  not unplug it." During the upgrade to 1.10.0 itself, the first five steps are still in French:
  the old version is the one that shows them. See [Upgrade](mise-a-jour.md).
- **Wi-Fi portal**: a phone set to a language other than French or English sees the portal in
  English (it saw it in French).
- **"Go to sleep"**: the "Put to sleep" button of the Rabbit page becomes "Go to sleep".
- **Go to sleep, Wake up**: the page waits until the rabbit has finished moving its ears (a few
  seconds); it no longer says, wrongly, that the rabbit took too long to answer.
- **nabd-rs**: a `stop` packet, which stops what the rabbit plays as a click on its head does.
  See [PROTOCOL.en.md](../../PROTOCOL.en.md).

## 1.9.3

**Restoring a backup from the System page, and a shorter boot.**

- **Restoring without SSH**: System page, Backup section, **Restore a backup…**. You choose the
  file, tick the box that says what is replaced, and the rabbit checks the archive, restores it,
  then restarts; if anything goes wrong, nothing changes. See [Web interface](interface-web.md).
- **Moving to a new card**: a step by step, from the backup of the old rabbit to the restore on
  the new one. See [Installation](installation.md#moving-to-a-new-card).
- **Backup**: it also keeps the channel of the microphone and the bass and treble. See
  [nabzctl](nabzctl.md).
- **Shorter boot**: PostgreSQL and nginx no longer wait for the network, ifupdown-pre no longer
  waits for udev for nothing, `nabzctl recover` runs one psql instead of four, and the
  maintenance tasks (dpkg, logrotate) no longer catch up at boot but a quarter of an hour later.
  On a Pi Zero W, nabd was ready in 59.9 s instead of 68.1 s with the first two settings; the
  rest is to be measured on the rabbit.
- **No false alarm at boot**: nabd gives the Wi-Fi a minute to get its address before lighting
  the LED of the connection problem.
- **Board bus at 400 kHz**: the NFC reader and the sound run on a bus four times faster
  (`dtparam=i2c_arm_baudrate=400000` in `config.txt`, from the next restart), and the NFC reader
  takes much less of the processor. See [Startup](demarrage.md).
- **Drivers fixed** (image, Debian 13 Trixie): the NFC reader (st25r391x) and the ears
  (tagtagtag-ears) come from our forks of Wulfaz's drivers, fixed after a review: a rigged tag can
  no longer write outside the buffers of the kernel, no more deadlock, a load average that no
  longer counts the wait for the reader; ears that keep their position after an overshoot and
  whose counters no longer overflow. The fixes are offered to Wulfaz.
- **Texts in the language of the rabbit**: the phrases of the welcome and the default birthday
  wish are in English on a rabbit set to English (those you changed stay).
- **Warren**: a rabbit already married says why it cannot accept another code, and how to bring
  another rabbit into its family.
- **Telegram**: the step by step has its screenshots. See [Telegram](telegram.md).

## 1.9.2

**An image for the Raspberry Pi Zero 2 W.**

- **Zero 2 W image**: rabbits fitted with a Raspberry Pi Zero 2 W have their SD card image
  (`nabz-1.9.2-dietpi-trixie-armv7-….img.xz`), next to the Zero W one. Once installed, it is the
  same nabz, with the same updates. **It has not been tried on a rabbit yet**, only in an emulator
  (qemu). See [Which image for which board](installation.md#which-image-for-which-board).
- **Correction**: it was the f-laurens fork of pynab, that nabz comes from, that made the bottom
  LED pulse cyan; pynab, as the first Nabaztag, made it pulse violet. The "Cyan (as pynab)" choice
  of the **Lights** section is now called "Cyan". Thanks to f-laurens.

## 1.9.1

**A violet heartbeat, and an address easy to remember.**

- **Heartbeat**: at rest, the bottom LED of the rabbit pulses **violet**, as the first Nabaztag
  from the company Violet, and as pynab (the f-laurens fork, that nabz comes from, pulsed cyan). The
  colour is chosen on the Rabbit page, **Lights** section: violet, cyan, blue, green, pink, white, or another colour. Orange and red stay
  the signals of a problem with the connection. See [Web interface](interface-web.md).
- **`http://nabaztag.local/`**: besides its own name (`nabaztag-123.local`), the rabbit answers
  at `nabaztag.local`. With several rabbits at home, the first one switched on keeps it, the
  others stay reachable at their own name. See [The address of the
  rabbit](interface-web.md#the-address-of-the-rabbit).

## 1.9.0

**An interface designed for someone new to it.** Every screen was walked through step by step as a
novice would, then checked for accessibility (WCAG 2.2 AA, axe-core): screen reader, low vision,
colour blindness, phone.

- **Every action answers**: "Saved.", or the row's own message right next to the button; an error
  stays until "Close". A refused entry is no longer wiped.
- **Welcome home** (new name of the welcome by phone): it turns on with the first phone added; the
  Bluetooth address can be typed any way (spaces, dashes, no separator); the row explains how to
  check that it works. See [Welcome home](accueil.md).
- **Messages**: the recipient must be chosen (no more "All rabbits" by default, and a confirmation
  to send to all); a scheduled message that would fall while the rabbit sleeps is refused, with the
  hours it can take. See [Messages](messages.md).
- **Rabbit page**: "Put to sleep" comes last; an action asked while the rabbit sleeps says to wake
  it up instead of having no effect; links lead to messages and to Welcome home.
- **Readability**: stronger contrasts in the three themes, clearly visible fields and switches,
  bigger buttons for fingers, a menu on several lines on phones.
- **Words**: errors in plain language with what to do, distinct French names for "Reset"
  and "Cancel", a confirmation before every deletion.
- **And more**: the README and the [Choreographies](choregraphies.md) page show the interface in
  screenshots; the length of a choreography is written in the page's language.

## 1.8.1

**`/etat` tells more, and more accurately.** Fixes and additions to the `/etat` command (Telegram
and Nostr); nothing else changes.

- **SD card**: "3.9 / 14.5 Go utilisés (27 %)" (used out of total), counted as DietPi shows it.
  The old line gave the free space in billions of bytes ("11.4 Go libres sur 15.6") and read
  like the space in use.
- **New lines**: the rabbit's address on the network and its `.local` name, the power supply
  ("tension trop basse", voltage too low, when the Pi reports it), whether the time is
  synchronized, the system services that failed, the system (Debian or Raspbian) and the
  Raspberry Pi model, and the latest published nabz version when it is newer. See
  [Telegram](telegram.md#health-status-etat).

## 1.8.0

**The rabbit speaks at the chosen time.** It says a message scheduled in advance, welcomes each
person with a phrase when they come back, and prepares all its voices quietly, in advance, so it
no longer needs the server when it speaks.

- **Voices prepared in advance**: the birthday wishes, the scheduled messages and the phrases of
  the welcome go through a single maker, which asks the message server for one voice at a time,
  at most 10 an hour and 30 a day (half of what the server grants, the rest for the texts said
  at once), and tries again later if the server is unavailable. The voices stay on the SD card,
  outside the backups of `nabzctl backup`: the rabbit makes them again from their texts. The
  Birthdays row shows "Wish ready", "voice in preparation…" or "no message server". See
  [Birthdays](anniversaires.md#the-wish) and [nabzctl](nabzctl.md#backing-up).
- **Scheduled message**: the Messages row has a section "Have this rabbit say it later" (date,
  time, tone, text, then **Schedule**), with the list of the messages waiting, their origin and
  the state of their voice. On Telegram and over Nostr,
  `/programmer demain 9h Bonjour mamie !` asks for the tone, then `/programmes` lists those of
  the person and cancels them. Twenty at most wait, a year ahead at most. If the voice is not
  ready at the time, the rabbit rings a chime and moves its ears and lights; the day before, the
  list and the messaging warn. A sleeping rabbit says it when it wakes up, the same day; a rabbit
  restarted without the Internet says nothing before it has the time again. See
  [Messages](messages.md#having-a-message-said-later) and
  [Telegram](telegram.md#having-a-message-said-later-18).
- **Spoken welcome**: after the gesture, the rabbit can say a phrase ("Te revoilà, Léa !",
  Welcome back): a box per person, their phrases and phrases for everyone (three offered), with
  `{prénom}` (first name). The rabbit draws a phrase whose voice is ready, never the same one
  twice in a row. The message server never knows when someone comes home: the voices are made
  when the phrases change, and a return asks nothing of it. See
  [Welcome](accueil.md#saying-a-phrase).
- **Warren**: a Nostr message sent before the person was allowed is ignored (within a minute):
  sending it again is enough. The NIP-17 message of a person who is not in the list leaves a
  line "people: message ignored: unknown sender" in the log, with the start of their key, once
  every ten minutes at most. See [Warren](garenne.md#the-people-allowed-to-write-to-the-rabbit).
- **Installation**: no new SD card image; the 1.5.0 image is the base, then "Upgrade" brings
  1.8.0. See [Installation](installation.md#downloading-the-image).

## 1.7.0

**The rabbit answers.** The people of the Warren command it from their Nostr application, the
weather can be asked for any city and any day, messages arrive a few seconds after they are
sent, and birthdays are sung on time.

- **Commands over Nostr**: the people allowed in the Warren row command the rabbit from their
  Nostr application, as on Telegram: `/aide`, `/oreilles`, `/meteo`, `/dormir`, `/reveiller`,
  `/taichi`, `/humeur`, `/danse`, `/podcast`, `/radio`, `/message`. The rabbit **answers**
  (NIP-17, or NIP-04 to whoever writes from Damus); when it offers a list, the answer is the
  number, once. A box **Can restart and shut down the rabbit** on each person also opens
  `/etat`, `/redemarrer` and `/eteindre`, confirmed by "OUI" within two minutes (any other text
  gets "Réponds OUI ou NON."). An unknown command gets an answer instead of being read aloud;
  another text is read as before, and the first one of each person gets "Je le dis à voix
  haute. /aide pour mes commandes." (I say it aloud. /aide for my commands.). A person has five
  texts said an hour at most. Each answer goes only to the relays of its recipient: the other
  people do not see whom the rabbit writes to. The answers are in French. See
  [Warren](garenne.md#the-people-allowed-to-write-to-the-rabbit).
- **The weather of elsewhere, on a given day**: `/meteo Moscou dimanche`, on Telegram as over
  Nostr, answers in writing "Moscou (Russie), dimanche 13 décembre : neige faible, de −8 à
  −3 °C.", up to 9 days ahead, then the rabbit says it if it is enrolled on a message server. The
  big foreign cities can also be written in French (Londres, Pékin, Moscou…); with no country
  written, the rabbit prefers a city of its own country; a city not found gets three close
  names, and a city that exists in several countries a line to choose ("Ce n'est pas le bon ?
  /meteo Rome, États-Unis", Not the right one?). The answer is in the language of the rabbit.
  `/meteo` alone does not change. See
  [Telegram](telegram.md#the-weather-of-elsewhere-on-a-given-day-17).
- **Messages said at once**: a message server that has a **doorbell** tells the rabbit as soon
  as a message for it is ready, through Nostr relays; the rabbit checks at once instead of
  waiting for the next check. Nothing to set: the rabbit uses it by itself when its server
  offers it, the regular check remains the fallback. The server learns the rabbit's Nostr key
  (the one of its Warren); the relays see the time of the rings, never the text. See
  [Messages](messages.md#the-doorbell).
- **Birthdays at the right time**: the rabbit waits to be on time before it sings, and follows
  the clock even if it changes later; it no longer sings at a wrong time. See
  [Birthdays](anniversaires.md#singing-times).
- **Texts said one after the other**: the texts the rabbit has the server say (a text of a
  person of the Warren, the Say command of [MQTT](mqtt.md), the weather of elsewhere) go
  through one queue: four at most wait for their turn (beyond, "Le lapin en dit déjà d'autres :
  réessaie dans un moment."), a text that has waited for more than ten minutes is no longer
  said, and the voice of a text is waited for five minutes instead of one (two for MQTT). MQTT
  no longer refuses a text while another is said. See
  [Messages](messages.md#the-texts-said-on-demand).
- **Telegram**: `/radio` plays one of the radios of the NFC tags (two radios of the same name
  come after their site); `/danse`, `/podcast` and `/radio` take a number or a name
  (`/danse 2`, `/radio fip`). The help is the same as over Nostr. See
  [Telegram](telegram.md#the-radio).
- **Interface**: in French, the Messages row says « Inscrire » and « Inscrit sous le nom … »
  instead of « Enrôler » and « Enrôlé ».
- **Less memory**: the sounds of the messages are written to the card as they download, instead
  of being kept in memory (up to 5 MiB), and an abandoned download leaves nothing behind. The
  answers of Météo-France are read up to 256 KiB, without following a redirection (the token
  stays with Météo-France).
- **Message server ([nabz-voix](../../nabz-voix/README.en.md))**, for its administrator: the
  doorbell ([nabz-voix](../../nabz-voix/README.en.md#the-doorbell)); `ws://` relays accepted at
  home only; Nostr key file refused if others can read it, written in one go; one Nostr key per
  rabbit; dependencies locked with their hashes. **To change in `config.yaml`**: `nostr.cle`
  becomes `nostr.fichier_cle` (variable `NABZ_VOIX_FICHIER_CLE_NOSTR`); the old name, if
  filled, stops the server from starting.

## 1.6.0

**More accurate day to day.** A welcome that waits until you are through the door, the Warren with
the relays that ask for authentication, a microphone the NFC reader no longer disturbs, shutdown
tags easy to find.

- **A less hasty welcome by phone**: a phone that comes back counts as home only once it has been
  seen without a break for 30 seconds (two answers in a row, at least 30 s apart). The greeting, and
  the waking of a sleeping rabbit, no longer play while you are still in the hall of the building;
  they come about a minute after the first answer. A miss during the wait starts the count again.
  Departures do not change. See [Welcome](accueil.md#how-it-works).
- **Warren: relays with authentication (NIP-42)**. A relay that asks the rabbit to prove its key
  (often to read the private messages) gets an answer signed with the rabbit's key; once the
  authentication is accepted, the subscriptions and the state it had refused are sent to it
  again, and so are those it refuses afterwards (once each). These relays now work. See
  [Warren](garenne.md#the-relays).
- **A cleaner left microphone** (pynab #413): the NFC reader of the 2022 cards stops looking for
  tags during a voice command and during a recording of the microphone check (its field
  disturbed the left microphone), and starts again right after, even after an error. A tag already
  on the nose is not counted twice; one put on during the pause is seen at the end. See
  [Microphone](micro.md#what-the-page-does-behind-the-scenes).
- **NFC tags**: the "Shut the rabbit down with a tag" section shows the remembered tags that
  shut the rabbit down or reboot it (thumbnail, picture name, action, identifier), to find the
  right one in the drawer. A remembered tag can be given a **name** ("blue key ring, hall drawer"),
  kept on the rabbit only. See [NFC tags](tags-nfc.md).
- **Bass and treble**: two sliders under the volume (Rabbit page), from −6 to +6 dB, for every
  sound of the rabbit, applied at once and kept. Filtered by nabd-rs (the sound card has no tone
  control), without clipping; at 0, the sound is not touched. See
  [Web interface](interface-web.md#bass-and-treble).
- **Installation**: a single link to the image of 1.5.0
  (<https://github.com/herve-checkfirst/pynab-rs/releases/tag/v1.5.0>; 1.6.0 has no image: the image
  of 1.5.0 is the base, then "Upgrade" brings the latest version), a last step "Upgrade" from the
  System page, and a step by step of Raspberry Pi Imager in plain sentences. See
  [Installation](installation.md#downloading-the-image).
- A History page: the Nabaztag from 2003 to today, with its sources. See
  [Web interface](interface-web.md#the-pages).
- Documentation for contributors in `docs/en/dev/` (architecture, security model, writing a service,
  working without a rabbit, building the image, publishing, deploying by hand) and
  `CONTRIBUTING.en.md`, in French and English.
- `nabz-rs/batterie.sh`: the full test battery (except the full image build, the switchovers and the
  Warren: see [The battery](dev/batterie.md)) in one command, step by step, with one log per step.
- `nabz-rs/dev/compose.yaml`: build for the rabbit, run the tests with PostgreSQL and open the
  interface without a rabbit, in Docker.

## 1.5.0

**Installing without knowing anything.** A ready SD card image, tried on a real rabbit: write
it, plug the rabbit in, choose your box from your phone, and that's all.

- **SD card image** `nabz-1.5.0-dietpi-trixie-armv6-YYYYMMDD-COMMIT.img.xz`: DietPi for Raspberry
  Pi Zero W on Debian 13 Trixie (kernel 6.18), with nabz installed, the drivers of the TagTagTag
  board built and Bluetooth prepared, with nothing unique (keys generated on first boot). Built in
  Docker by `nabz-rs/image/fabriquer-image.sh`, from 1.5 on. See
  [Installation](installation.md#installing-from-the-image).
- **First boot**: with no known Wi-Fi, the rabbit opens the access point `Nabaztag-<nnn>`
  (nabz-wifi) and its portal, where you choose your box. DietPi's installation then goes on by
  itself, even after a power cut; an animation shows it is working; it reboots once if a new
  kernel asks for it, and says hello at the end (15 to 20 minutes). Name
  `nabaztag-<nnn>.local` from the start, country France (Wi-Fi set for France, channels 12 and 13
  included), Paris time, French, network time kept.
- **nabblockly in the image**, stopped by default (Connections > nabblockly starts it): built
  with the Erlang of Trixie, without root rights, its Erlang distribution limited to the rabbit
  itself.
- **Nose signs**: red = the access point waits for you to choose your box; orange with a sound =
  the chosen network has no Internet (after 3 minutes, the rabbit opens its access point again
  and the portal says why); red with a sound every 30 seconds = the installation failed.
- **Interface open without a password**, as with pynab. A password can be chosen or removed in
  the System page (row "Interface password"). The interface only opens at the rabbit's name (in
  `.local`, or the one the box gives) or at its IP address: a page of another site cannot drive
  it. An "Installation in progress" banner shows while DietPi installs; pages answer meanwhile,
  maybe slowly.
- **SSH off by default.** New **Advanced access (SSH)** section of the System page: enable SSH,
  choose the password of `root` and `dietpi` (and `pi` on Raspbian 11), paste a public key. None
  of this is needed to use the rabbit.
- **Safer, better explained upgrades**: the new version checks the rabbit's database *before*
  installing (`nabweb-rs migrate --check`, exit code 3 = database refused); after a failure, the
  page says what really happened ("stayed at", "went back to", going back pending); an Internet
  outage is no longer taken for a failure; rebuilding the drivers is announced ("preparing the
  sound, up to 30 minutes, do not unplug"). A power cut during an upgrade is noted on restart.
- **Bounded logs**: logrotate installed, no more nginx access log; systemd's journal is kept
  across boots, bounded.
- **Choreographies**: **At random** button, which makes up a choreography (8 to 16 steps, 5 to
  15 seconds, 2 or 3 colours that go together). "Replace?" asks first if the current
  choreography was edited; the title and name are emptied so that a saved choreography is never
  overwritten.
- **Clearer Services page**: the same "active" or "stopped" state on every row, "Not configured
  yet" instead of "Not enrolled" (Messages), shorter Sudoku description. The switches (Magic 8
  Ball, welcome by phone, Warren, MQTT) stay in the row header, visible without unfolding it.
- **Telegram**: with no account linked, the row shows "Last step: link your Telegram account";
  the code comes with an **Open the bot in Telegram** button.
- **Default settings** of every service from the installation (on a new database, the weather
  went round in circles), set in the database (migration `0007_settings`). On a new rabbit,
  messages are fetched every minute. A failing service is restarted later, the others go on.
- **Weather and air quality**: after a failure (no network yet), new try after 1, 2, 4…
  minutes. Météo-France's English descriptions are recognised (classes of Wulfaz's pynab fork),
  as well as « Neige modérée », « Averses de pluie et neige », « Brouillard dense givrant » and
  « Orage avec grêle ».
- **Clock**: sleep or wake-up asked by another means (Telegram, MQTT, `nabzctl`, an app) is kept
  instead of being undone within the minute (as pynab's fix 19a9c78b). Network time is also
  recognised when DietPi stops timesyncd, without blocking the rabbit. Time zone read from
  `/etc/localtime` when `/etc/timezone` is missing (Debian 13).
- **Volume settable on a new rabbit**: the `nabz-volume` tool is shipped.
- **Debian 13 Trixie**: `install.sh` builds the drivers of [Wulfaz](https://github.com/Wulfaz)'s
  forks ported to kernel 6 (pinned) for every installed kernel; the `nabz-pilotes` hook rebuilds
  them for every new kernel. Raspbian 11 does not change. PostgreSQL 17 supported.
- **Damus** writes to the rabbit: the Warren also takes Damus's NIP-04 direct messages (from
  allowed people only). The rabbit publishes a profile and its relays; its key shows at the top
  of the Warren row with a **Copy** button. See [Warren](garenne.md).
- Internal rework: Nostr moves into a common base of nabz, ready for other services; the Warren
  is the first. Nothing changes between rabbits: a 1.5.0 rabbit talks with a 1.4.0 rabbit. See
  [Nostr in nabz](nostr.md).
- The documentation starts with a "Getting started" box and describes Advanced access (SSH) and
  the forgotten password. Thanks to Violet and Olivier Mével, to Paul Guyot and pynab's
  contributors, to Wulfaz and to F. Laurens.

## 1.4.0

- **Warren** (row of the same name, Services page, Messages category; off by default): rabbits
  married into a family (eight at most) through public Nostr relays, without an account: an ear
  moved by hand on one moves on the others, a press on the head makes a pink wink on the others, a
  **Leave the family** button. The marriage takes a code of four words (French BIP-39 list), valid
  for ten minutes, only once; a print of three words of each key shows the right rabbit. Chosen
  people (`npub` key) write to the rabbit as a Nostr private message (NIP-17): `/oreilles L R`, or
  a text read aloud by the message server (Damus, which still sends the older NIP-04 format, is
  not supported). Messages encrypted (NIP-44) and signed: the relays see who talks to whom and
  when, never the ears, the names nor the texts. The Warren waits for the network time before it
  starts. Default relays: nos.lol, relay.primal.net, nostr.mom. The key of the rabbit
  (`nabwarrend/etat/nostr.key`, 0600) is in the nabzctl backups. The Mastodon marriage does not
  change. See [Warren](garenne.md) and [The Warren protocol](protocole-garenne.md).

## 1.3.0

- **Welcome by phone** (row of the same name, Services page; off by default): the rabbit
  notices that someone of the house is back from their phone, over Bluetooth, without pairing
  (Remote Name Request on the classic address of the phone; only the answer counts, the phone's
  name is never kept nor logged), and greets them after an absence of at least 30 minutes
  (adjustable), outside quiet hours: ears and lights, tai chi, a sound, or a saved choreography,
  chosen for each person. One question at a time, a call of 2 s at most, spaced: the Wi-Fi
  shares the antenna. Option: sleep while everyone is away, wake up at the first return. A small
  daemon, `nabz-bt`, is the only one to touch the chip (dynamic user, a single capability,
  started on demand, reserved to nabz). Bluetooth is set up once, by hand
  (`/opt/nabz/share/nabz-bt/activer-bluetooth.sh`, then a restart): the update enables nothing.
  See [Welcome by phone](accueil.md). Constant radio rhythm (every phone every 60 s ± 15 %,
  counted from the start of each question, whether it is in or not; 6 phones at most), departure
  after three misses in a row (2 to 3 minutes). Privacy: nothing of a person is logged, no state
  is kept more than 24 hours in the database, backups keep none, no history.
- **New web interface**, rebuilt without libraries (no more jQuery, Bootstrap or Popper):
  Rabbit, Services, Connections, NFC tags and System pages, each service on a row that unfolds;
  light, dark and Psyché themes; embedded fonts (nothing is loaded from another site, except the
  Mastodon avatar); readable on a phone. Translations are escaped by default. See
  [The web interface](interface-web.md).
- **Backup from the browser**: **Download a backup…** button on the System page (password asked
  again). The archive is the one of `nabzctl backup`, streamed (`nabzctl backup -`); a cancelled
  backup leaves nothing on the SD card, and an update waits for a backup to end. The archive
  holds the secrets of the rabbit, the session key among them: keep it private (if it is lost,
  change the interface password). Restoring stays on the command line (`nabzctl restore`).
- **sudo**: the commands nabweb runs through sudo get a fixed environment and PATH
  (`Defaults:nabweb env_reset, secure_path`); nabzctl no longer uses the PATH it is given.

## 1.2.0

- **Services**: a third-party application can be a **service** that runs all the time (field
  `"type": "service"` of the manifest, web page optional), besides pages like the Sudoku. Same
  sandbox (dynamic user, read-only system, PostgreSQL out of reach…), with the Internet over IPv4
  but neither the local network, nor the loopback (SSH, nginx, PostgreSQL over TCP: nabd is reached
  through its Unix socket `/run/nabd-applis.sock`), nor IPv6, and a limited restart after a failure;
  names resolve through fixed public resolvers, Quad9 (`9.9.9.9`, `149.112.112.112`) and
  Cloudflare (`1.1.1.1`), in a `resolv.conf` delivered by nabz: the rabbit's DNS server (the
  router, or a local resolver) is on the local network or the loopback, both closed to a service,
  so its DNS queries go neither through the router nor through a local filter (AdGuard Home,
  Pi-hole); stopped by default, started and stopped from its card. Pages are no longer restarted
  in a loop when their program fails (their socket starts them again). See [Third-party
  applications](applications-tierces.md).
- **Install from an address** (Services page, forbidden by default, allowed with a warning and the
  password of the interface; refused while PostgreSQL trusts every local connection): the `https://`
  address of a publication signed by its author (Ed25519, the format of nabz releases), that of a
  **service without a page** only (a page is served from the same origin as the interface, where its
  JavaScript could read the settings and act on behalf of the user: pages are kept for the
  applications delivered with nabz, and nginx only serves those); everything is checked before
  anything is written (signature, archive, paths, manifest, static ARMv6 program, addresses of the
  rabbit and of the local network refused); confirmation screen with the fingerprint of the key,
  kept at the first installation (an update signed by another key, or older, is refused; a new
  installation with another key after an uninstallation is flagged); installation by the
  `nabweb-appli` tool, in a unit of its own, unit written by nabz; put back in order at boot after a
  cut; complete uninstallation. The password is asked again for the actions that give rights (the
  page of a delivered application is served from the same origin as the interface). For authors:
  `nabz-rs/exemples/publier-appli.sh` (signing), `nabweb-rs verify-appli` (checking as the rabbit
  does) and the example service `nabz-rs/exemples/clignote`. PostgreSQL in "trust" is checked again
  at every installation and every start of such an application; the publication waiting is forgotten
  when a new check starts; the addresses of the rabbit's interfaces (its address on the local
  network, its public IPv6) are refused as a source, even with the local network allowed. See
  [Installing from an address](applications-tierces.md#installing-from-an-address) and [Publishing
  an application](applications-tierces.md#publishing-an-application).
- **SSH**: a card on the System information page shows the rabbit's SSH server (Dropbear, a SysV
  script, or OpenSSH) and enables it (the password asked again) or disables it, with a
  confirmation if an SSH connection is open. See [The web interface](interface-web.md).
- **nabd `info` packets**: the documentation of the protocol is fixed (reported by an author of a
  third-party service): `tempo` counts **tens of milliseconds** (as pynab), not milliseconds;
  colours are `rrggbb` (nabd-rs also accepts `#rrggbb` and `0xrrggbb`, exactly 6 digits), `null` or
  `""` for off, neither a 0-15 palette nor names. nabd-rs now **refuses** an invalid colour with a
  `MalformedPacket` error answer, instead of silently showing it black; a huge tempo no longer holds
  the infos; the infos of a service go when its connection closes; one connection holds 64 infos at
  most. nabd-rs also listens on the Unix socket `/run/nabd-applis.sock`, for the third-party
  services. See [PROTOCOL.en.md](../../PROTOCOL.en.md).
- nabz upgrades: the applications installed from an address are neither stopped nor restarted,
  an installation in progress finishes first (lock); a version that delivers an application of
  the same name as one installed from an address is refused; a rollback to a version before
  1.2.0 stops and disables these applications (they stay installed). `nabweb.service` has a
  memory cap (`MemoryMax=96M`).

- **`nabzctl`**, the rabbit from the command line, in place of the scripts of pynab_cli: state
  and hardware (`state`), events (`monitor`), tests of the ears and LEDs, sleep and wake-up,
  ears, files of packets of the protocol (those of pynab_cli accepted as they are), reboot and
  shutdown; on the rabbit, or from another computer through SSH (`--host`), without opening the
  port of nabd. As root on the rabbit: the services of nabz (status, start, stop, restart, in the
  right order), their logs, the volume. See [nabzctl](nabzctl.md).
- **Complete backup and restoration** (`nabzctl backup`, `nabzctl restore`): the database, the
  folders written by the services (saved choreographies, remembered tags, messages, wishes,
  podcast episodes) and the settings (key and password of the interface, Wi-Fi access point) in
  one archive, checked whole before anything is touched; a failure halfway puts everything back
  as it was, the old database is kept. A power failure during a restoration is undone at the next
  start, before the services (`nabzctl recover`). The dump is played by the owner of the
  database, never as the administrator. A backup of a newer nabz is refused (unless `--force`). A
  dump of pynab (`backup_pynab_db`) can be restored too: to move from pynab to nabz keeping its
  settings. The archive holds the secrets of the rabbit: keep it safe.
- Installation of a new rabbit: the "peer" rule of PostgreSQL covers `pynab_restore` too, the
  database of a restoration of nabzctl in progress.

## 1.0.0

- **Third-party applications**: a common contract for programs that add their own web page to
  the rabbit (manifest, unprivileged systemd units, page under `/applis/<name>/` protected by
  the interface password, generic card on the Services page). See
  [Third-party applications](applications-tierces.md).
- **Sudoku**: the first one, delivered with nabz and stopped by default. Grids with a single
  solution on three levels, notes, hints; the rabbit follows the progress on its LEDs, lowers its
  ears at a mistake, celebrates the victory, and a press on its head (while a page of the game
  is open) reveals a cell. The clock only counts playing time. See [Sudoku](sudoku.md).
- **Security of the third-party applications**: nginx does not pass them the session cookie,
  drops their cookies and internal redirects, and forbids framing them; their systemd unit only
  sees its own processes and can only reach the rabbit over IP; a folder or manifest that is a
  symbolic link is refused.
- **Shared nabd client** (`nabclient`, also used by nabz): a line from nabd longer than 64 KiB
  closes the connection; the rabbit's state is followed from one connection to the next.
- **The data moves to `/opt/nabz/donnees`**: the sounds, the choreographies (the services' and
  the saved ones), the remembered tags, the podcast episodes and NabBlockly leave `/opt/pynab`,
  where they sat among pynab's Python code. The upgrade moves them itself, once, without copying
  them (owners and permissions are kept); nothing changes in use. Make sure there is enough free
  space for one copy of this data (often 300 MB or more): the backup made by 0.1.3 includes one,
  in case of a rollback. See [Moving the data](mise-a-jour.md#moving-the-data).
  `/etc/pynab` and the `pynab` nginx site keep their names: `/etc/pynab` holds the interface's
  secret key and password, which `nabweb-rs` reads from that path; the nabz nginx site took
  over the name of pynab's site in order to replace it, as nginx accepts only one default site
  (`default_server`).
- **Removing Python** (`retrait-python.sh`): `/opt/pynab` now only holds Python, and is removed
  entirely (except `comitup-callback.sh`, kept as long as comitup is installed or
  `/etc/nabz-wifi.conf` calls it); the script refuses to run while any data is left there.
  See [Installation](installation.md#removing-python).
- **Django leaves the repository**: the old interface and pynab's Python code were only kept
  there for reference; the tests now load a frozen snapshot of the database of a rabbit
  installed with pynab. The repository's sounds and choreographies are gathered in `donnees/`.
  Nothing changes on the rabbit.

## 0.1.3

- **Bookmarks for interactive books**: a book left before its end resumes at the start of
  the chapter it was left in, announced by the "bookmark" introduction; pressing the button
  during the announcement starts again from the first chapter (pynab #121). See
  [NFC tags](tags-nfc.md#interactive-books).
- **Podcasts**: the rabbit follows up to 10 podcasts (Podcasts card of the Services page),
  downloads the latest episode of each one, shows a new episode on its LEDs, and plays it when
  asked by an NFC tag, Telegram (`/podcast`) or Home Assistant (pynab #22). See
  [Podcasts](podcasts.md).
- **Audio formats**: the rabbit played mp3 and wav; it now also plays AAC (`.m4a`, `.aac`), Ogg
  Vorbis and FLAC, for podcasts as for radios. Opus is still not supported. For security, sound
  is decoded in a separate process, without privileges: a booby-trapped file ends that sound
  only.
- **Tags without a target**: a tag whose target is missing (radio without a stream, webhook
  without a URL, choreography not saved, podcast removed or without an episode) plays the
  failure sound, whatever its application.

## 0.1.2

- **"Shut down the rabbit" tag**: a new NFC tag application that shuts down or restarts the
  rabbit (pynab #418).
- **Tags remembered by the rabbit**: a tag that cannot be written (locked, read-only, a chip
  the rabbit cannot write) can be remembered by the rabbit, by its identifier (pynab #419). See
  [NFC tags](tags-nfc.md).
- **MQTT and Home Assistant**: the rabbit joins an MQTT broker, and Home Assistant discovers it
  as a device (state, sleep, ears, choreographies, tai chi, weather, text to say, button, NFC
  tags; restart if the card allows it); pynab #423 and #453. See
  [MQTT](mqtt.md).
- **"Choreography" tags**: in 0.1.1, they did not play their choreography (the services
  program did not receive these tags). Fixed.
- **Interface**: Home gathers the rabbit's general settings (language and password, clock,
  messages, Telegram, MQTT), Services what it does (Mastodon and nabblockly included); the Help
  page is in the same frame as the other pages, updated for nabz; the autocompletion script of
  the Weather card is served by the rabbit, no longer by an external site; the two empty slots
  of the Services page (radio and webhook, which have no card) are gone.
- **Upgrade log**: it is now in `/var/lib/nabz/nabz-upgrade.log`. In `/var/log`, DietPi's
  RAMlog emptied it every hour, sometimes in the middle of an upgrade, and at every shutdown.

## 0.1.1

Fixes, including defects inherited from pynab (pynab issue numbers):

- **Upgrade**: when a password protects the interface, a healthy upgrade was rolled back, its
  check mistaking the login page for a failure. The check now queries that page. A rabbit on
  0.1.0 with a password must install 0.1.1 from the command line:
  `URL_WEB=http://127.0.0.1/login /opt/nabz/bin/nabz-upgrade installer` (as root).
  The following ones go through the page.
- **Weather**:
  - an unknown sky description no longer makes the rabbit silent: it falls back on the
    Météo-France pictogram, and otherwise announces the day and the temperature without the sky
    (#371);
  - outside mainland France, no more request for rain in the next hour, which Météo-France does
    not provide there (#442);
  - the rabbit says when the weather could not be downloaded.
- **Error sounds** of the weather and air quality in every language (#292), see
  [The added sounds](sons.md).
- **NFC tags**: a tag that has just been written is no longer seen as a new tag; the "sleep"
  tag no longer puts the rabbit to sleep while you are setting it up (#389).
- **LEDs**: the breathing is smooth, 40 cosine steps in 4 seconds (#458).
- **Message server**: its code is published in the
  [nabz-voix](../../nabz-voix/README.en.md) folder, with the Piper speech synthesis.

## 0.1.0

First published and signed version: the Rust programs (`nabd-rs`, `nabz`, `nabz-kws`,
`nabweb-rs`, `nabz-wifi`), the upgrade script `nabz-upgrade` and the
[choreography](choregraphies.md) generator.
