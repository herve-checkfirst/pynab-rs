**English** · [Français](../accueil.md)

# Welcome home

The rabbit notices that someone of the house is back from their phone, over Bluetooth, and
greets them: a gesture of the ears and lights, a sound, or a choreography chosen for each person,
followed if wanted by a phrase said with a voice prepared in advance (“Te revoilà, Léa !”).
It can also go to sleep when everyone is away and wake up at the first return.

[Back to contents](README.md)

## The words of this page

- **Question**: the rabbit asks a phone whether it is in range.
- **Call**: during a question, the Bluetooth chip calls the phone (a *page*); the **call
  timeout** is the longest it tries.
- **Miss**: a question the phone did not answer.
- **Problem**: a fault of the rabbit's own Bluetooth (not set up, no controller…), shown by the
  row; never a miss.
- **Greeting**: what the rabbit does to welcome someone.
- **Phrase**: what it says after the greeting, if the box of the person is ticked; its
  **voice** is the sound file prepared for it in advance, by the message server or by the
  rabbit itself.

## How it works

The rabbit regularly asks each phone of the row whether it is in range: it asks for its name
over classic Bluetooth (a “Remote Name Request”), as a device does to know whom it talks to. A
phone in range answers, even **without pairing** and without anyone touching it (an iPhone
answers in 0.2 to 1.3 s, measured on the rabbit). **Only the answer counts**: the name the phone
gives (often the full name of its owner) is never kept, logged or shown.

- **Every phone is asked about every 60 seconds** (give or take 15 %, drawn at random each
  time), whether it is at home or not: the period counts from the start of a question, never
  from its end, so a phone away (a call of 2 s) is not asked less often than a phone at home (an
  answer within 1.3 s). See [Privacy](#privacy) for what this protects, and what it does not.
- A phone **at home** is only taken for **gone** after **three misses in a row**: a phone asleep
  sometimes misses a question. A departure is thus seen 2 to 3 minutes after it.
- A phone **away** that comes back is seen at the next question: within about a minute (a little
  more when several phones wait for their turn).
- But the rabbit **counts it as home only once it has seen it without a break for 30 seconds**:
  the person is through the door, no longer in the hall of the building or in the street. It
  thus needs two answers in a row, at least 30 s apart: since the rabbit asks once a minute, the
  greeting (and the waking of a sleeping rabbit) comes with the next question, about a minute
  after the first answer. A miss during this wait starts the count again (the phone stays
  away); a Bluetooth problem changes nothing.
- **One question at a time** for the whole house, their starts at least 6 seconds apart. The
  Bluetooth chip of the Pi Zero W shares its antenna with the Wi-Fi, which slows down during a
  call (latency from 11 ms to about 320 ms on average, peaks of 1.9 s, measured): hence these
  spaced questions, and a **call timeout of 2 s** (instead of 5.12 s by default, which gave
  peaks of 3.3 s). The Bluetooth service (`nabz-bt`) keeps on its side at least 5 seconds between
  the end of a call and the start of the next, whatever it is asked: a safeguard. A question thus
  keeps the chip busy 7.5 s at worst (a call of 2.5 s, then 5 s); with the **6 phones** of the
  row at most, a round fits in 45 s, less than the shortest period (51 s): the queue never
  saturates, and the randomness of the rhythm stays (nabz checks it at compile time).
- The chip tells the phone a repetition mode R1 (the phone listens at least every 1.28 s, as a
  phone in standby does): it thus tries both trains of frequencies within the 2 s of the call.

**The greeting** comes when a phone is back after at least the absence set (30 minutes by
default), outside the **quiet hours** (22:00 to 08:00 by default). It never comes:

- for the first state seen after the rabbit (or nabz) starts, nor after a change of address: the
  rabbit does not know since when the phone was there;
- while the rabbit's clock is not synchronised since it started (it may show any time): as
  during quiet hours.

The greeting (and the phrase) is played at once if the rabbit is free; if it sleeps or is busy for
more than 2 minutes, it is dropped.

A **problem** (Bluetooth not ready, chip that does not answer) is never taken for a departure:
the state stays as it was, and the row shows the problem.

## Setting up Bluetooth (once)

**Rabbit installed from the nabz image** (see [Installation](installation.md#installing-from-the-image)):
this step is already done, when the image was built (`activer-bluetooth.sh --image`); nothing
to run, go on to [Setting the welcome](#setting-the-welcome).

On a rabbit under DietPi, Bluetooth is off: it must be set up once, by hand. **No upgrade does
it**: it installs packages and changes how the system starts. Over SSH, as root:

```sh
/opt/nabz/share/nabz-bt/activer-bluetooth.sh && reboot
```

The script, safe to run again (it only does what is missing):

1. refuses, without changing anything, if the units of `nabz-bt` are missing (incomplete
   update), or if `/boot/config.txt` (or `/boot/firmware/config.txt`) turns Bluetooth off or
   takes its port away: `dtoverlay=disable-bt`, `dtoverlay=miniuart-bt` (or their `pi3-…`
   variants) before any section. Remove the line by hand, then run it again. The same line in a
   section (`[pi4]`…) or an `include` are only reported: to check by hand;
2. **masks `bluetoothd`** (the usual Bluetooth service), even before installing the packages: it
   never starts. Without it, the rabbit is **neither visible nor connectable** over Bluetooth;
3. runs `apt-get update`, then installs the packages `bluez`, `bluez-firmware` and
   `pi-bluetooth` if some are missing. If it fails after that, it reminds that `bluetoothd`
   stays masked (`systemctl unmask bluetooth.service` gives it back); once the problem is
   solved, run the script again;
4. sets DietPi's blacklist aside (`/etc/modprobe.d/dietpi-disable_bluetooth.conf`, moved to
   `/var/lib/nabz/bluetooth/`, never deleted). If DietPi puts it back later (`dietpi-config`),
   a new run sets it aside in turn, under a dated name
   (`dietpi-disable_bluetooth.conf.YYYYMMDDhhmmss`);
5. installs the udev rule `/etc/udev/rules.d/99-nabz-serial1.rules`, only if Bluetooth is on
   `ttyAMA0`: on Raspbian 11, the rule that makes `/dev/serial1` (the port of the Bluetooth
   chip, which `hciuart.service` waits for) is too long for udev and fails, so the chip was never
   attached;
6. enables `hciuart.service` and `nabz-bt.socket`.

After the restart, `hciconfig hci0` shows the chip. It is only powered on (`UP RUNNING`) at the
rabbit's first question, never visible (`ISCAN`) nor connectable (`PSCAN`).

**With the [Bluetooth speaker](enceinte-bluetooth.md) on**, `bluetoothd` runs: the rabbit stays
connectable (`PSCAN`) by the paired phones, and `nabz-bt` no longer touches the scan before its
questions. It stays invisible (`ISCAN` off) outside the pairing window.

## Setting the welcome

In the web interface, **Services** page, **House** category, **Welcome home** row. The switch of
the row (**Greet the people of the house**) saves itself: no phone is asked anything while it is
off, nor while the list is empty. Only this switch and the **Turn Welcome home on** button turn
it on or off: the **Save** button of the settings never does (a tab left open cannot turn off
what another one turned on).

### Adding a phone

Under **Add a phone**, for each person (6 at most):

- **First name**: 1 to 40 characters, no invisible character; the only name the rabbit knows;
- **Bluetooth address of the phone** (see [below](#where-to-find-the-bluetooth-address));
- **Greeting**:

| Greeting | What the rabbit does |
|---|---|
| Ears and lights | The ears wave twice, the body lights up green, yellow, orange (2.5 s, no sound). |
| Tai chi | The tai chi of pynab. |
| A mood sound (Surprises) | A sound of the moods, with the ears and lights. |
| A wake-up sound (Clock) | A wake-up sound, with the ears and lights. |
| Choreography: … | A choreography saved in the [Choreographies](choregraphies.md) page (deleted since: ears and lights). |

then click **Add**: it is saved at once, and the row confirms it (“Léa's phone added.”).
**The first phone of an empty list turns the welcome on** if it was off (“Welcome home is now
on.”). A refused entry keeps what was typed, and the message shows just above the **Add**
button, with what to fix (a digit missing, a letter O instead of a zero, a first name taken, a
phone already in the list under another first name…). If the list filled up meanwhile (6
phones, added from another tab), the refusal shows at the top of the row.

Each phone of the list shows its first name, its state, its address, its greeting (changed in the
menu of the row, saved at once) and a **Remove** button. It asks “Remove Léa's phone?”; if the
person has their own phrases, the window warns that they are removed too.

The state is **At home**, **Away** or **Not known yet**, with when the phone was last seen, never
more than 24 hours back; it does not update by itself: the **Refresh the states** button reloads
the row. While the welcome is off, the state says **Welcome home is off**, and the row offers a
**Turn Welcome home on** button under the list.

### Checking that it works

A phone in range becomes **At home** about a minute after it is added (the first state seen is
never greeted). The first greeting comes the next time the person comes home after at least the
set absence (30 minutes by default), outside the quiet hours: the rabbit notices the departure 2
to 3 minutes after it, and greets about a minute after the return (see
[How it works](#how-it-works)).

### When to greet

These settings are applied by the **Save** button just below them (**Reset** puts them back as
saved):

- **Greeted after an absence of at least**: 5 to 1440 minutes;
- **Quiet hours**: no greeting between these two times (equal: no quiet hours);
- **Sleep while everyone is away** (unchecked by default): see below.

To have a phrase said after the greeting, see [Saying a phrase](#saying-a-phrase).

### Bluetooth problems

A Bluetooth problem shows at the top of the row, in plain words (restart the rabbit, ask for
help); **Detail for help** gives the technical cause:

| Problem | What to do |
|---|---|
| Bluetooth is not installed (no socket `/run/nabz-bt.sock`) | Run `activer-bluetooth.sh` ([above](#setting-up-bluetooth-once)). |
| `nabz-bt` refuses the questions | `nabz-bt` failed or was stopped: `systemctl status nabz-bt`, `nabzctl logs nabz-bt`. |
| No right to reach `/run/nabz-bt.sock` | The rights of the socket were changed (expected: root, group nabz, 0660). |
| `nabz-bt` does not answer in time | A question did not end in time; if it happens again, restart `nabz-bt`. |
| No Bluetooth controller (hci0) | Restart the rabbit after the setup; check `hciuart.service`. |
| The controller does not answer as it should | Restart the rabbit; if it happens again, see the log of `nabz-bt`. |

### Where to find the Bluetooth address

Twelve digits or letters from A to F, such as `00:00:5E:00:53:2A`. Copy it as the phone shows it:
lower or upper case, separated by colons, dashes, dots or spaces, or not separated at all
(`00005E00532A`); the row puts it back as `00:00:5E:00:53:2A`. The invisible characters a copy
and paste sometimes adds are ignored; an address made only of zeros or of F belongs to no phone.

- **iPhone**: Settings → General → About → **Bluetooth**.
- **Android**: Settings → About phone → **Status** (or “Hardware information”) → Bluetooth
  address.

It is the **classic**, fixed address of the phone: the one the rabbit asks. The phone's
Bluetooth must stay on (it does not need to be visible).

## Saying a phrase

After the greeting, the rabbit can say a phrase, with a voice prepared in advance by the message
server (**Messages** row, see [Messages](messages.md)). Without a message server, the rabbit
prepares these voices itself, mostly at night (see
[The rabbit's own voice, without a server](sons.md#the-rabbits-own-voice-without-a-server)).
While nobody can prepare them (the rabbit's voice not downloaded yet, for example), this part of
the row is greyed out and says why: “Rabbit's voice: downloading (40%). The rabbit will speak
once it is ready.”. In the section **Phrases of the welcome**:

- **Say a phrase when greeting**, one box per person (unticked by default);
- the **phrases of the person** (10 at most), under their box once ticked;
- the **Phrases for everyone** (10 at most), said to every person whose box is ticked. Three are
  offered at first: “Bonjour {prénom} !”, “Te revoilà, {prénom} !”, “Contente de te revoir,
  {prénom}.” (the voice speaks French); they can be deleted.

A phrase has 1 to 120 characters, on one line; `{prénom}` in it is replaced by the first name of
the person (5 times at most, so that the phrase stays within what the server accepts). **Add**
and **Delete** (after the window “Delete this phrase?”) apply at once.

At each return, the rabbit draws at random one of the phrases of the person and of the phrases
for everyone **whose voice is ready**, never the same twice in a row (unless there is only one).
No voice ready: the greeting alone. The draw only remembers the last phrase said for each person,
in memory: a restart of nabz forgets it.

**The voices are prepared in advance**, as those of the birthday wishes (without a server, by the
rabbit itself, a few minutes a phrase). With a server, nabz asks it, one phrase at a time and at
most 10 an hour and 30 a day, for the voice of each phrase of each person whose box is ticked (a
phrase for everyone makes one voice per person), and keeps it on the SD card. It only does so when
the phrases, the boxes or the first names change: 3 people with the 3 phrases offered make 9 voices,
ready in about an hour. Under the box of each person, the row tells how far it is (“3 phrases ready
out of 5”). A phrase deleted, a box unticked or a phone removed: its voices are deleted at the next
cleaning. The voices do not go into the backups: the rabbit makes them again after a restoration.

## Sleeping while everyone is away

With this option, when the last phone leaves, the rabbit goes to sleep, as with “go to sleep” by
voice: through the override of the Clock. While everyone is away, the sleep is set again if the
Clock lifted it (its schedule agreed at bedtime, then its wake-up in the morning), never over
somebody else's override; a wake-up or a sleep by hand (button, voice, tag) ends it. A “go to
sleep” of someone (voice, tag, nabzctl, Home Assistant) already in force when everyone leaves
stays theirs: the welcome does not take it over, never lifts it (neither at the return nor when
the option is turned off), and greets nobody while the rabbit sleeps on that order. Limit: a
“go to sleep” said while the welcome already keeps the rabbit asleep writes the same override;
nabz cannot tell it from its own, and lifts it at the first return. In the
morning, the Clock may wake the rabbit, with its wake-up sound if set, before the next question
puts it back to sleep: up to a minute.

At the first return, if the sleep asked by the welcome is still there, it is lifted and **the
Clock decides**: the rabbit wakes up if its schedule wants it awake, stays asleep if it is night
for the Clock. A rabbit without schedule is woken up explicitly; the welcome remembers it, and
puts it back to sleep at the next departure. A return during quiet hours (or before the clock is
synchronised) leaves the rabbit asleep until they end: the wake-up is owed, then done. Waking up
may take up to a minute (the Clock looks every minute).

“Everyone is away” means: nobody at home and at least one phone away; a phone still unknown (not
asked yet, or whose questions fail) holds the house back 10 minutes at most. Removing the last
phone at home from the row counts as a departure too. Turning the option or the welcome off, or
removing the phones, lifts the override set by the welcome (never somebody else's). What the
welcome did with the override (nothing, asleep, wake-up owed, woken) is kept in the database,
without saying whose: a restart of nabz goes on from there, and wakes nobody before it knows who
is in.

## Privacy

The comings and goings of a household must not become a history of its habits.

- **Nothing is logged** of a person or of the comings and goings: no first name, no address, no
  number of a phone in the row, no arrival, no departure, no greeting played, no sleep asked, at
  any level of the log (in a household of one, a dated greeting is a dated return). The log only
  tells the problems of Bluetooth. Nor does nabd-rs write, even at debug level, the packets of
  the greetings it receives. Nor is the phrase drawn logged.
- **The message server never knows when someone comes home**: at a return, the rabbit only
  looks whether the voice is on its SD card, it asks nothing of the server (a voice not ready is
  not asked for at that moment). The voices are made when the phrases, the boxes or the first
  names change, never at an arrival. But the server receives the **text** of each phrase, first
  name included, when it makes its voice, and its administrator can see it for 7 days (as any
  message said by the server): put nothing in it you would not entrust to them.
- **In the database**, for each phone: the first name typed, the address, the greeting, the box of
  the phrase and its phrases, and only the current state (at home, away, unknown) with the time it
  was last confirmed and the time of the last answer, to the minute. A state that does not change is
  written again every 15 minutes at most. **Nothing is kept more than 24 hours**: nabz empties what
  is older (or dated in the future, if the rabbit's clock went back) at its start, every hour and at
  the first synchronisation of the clock, the row before showing it; after each purge, the table is
  vacuumed (`VACUUM`), so that old versions of the rows do not stay long on the SD card. There is no
  table of history. Turning the welcome off empties every state. The state in nabz's memory goes
  with it.
- **Backups** (`nabzctl backup`): the phones go into them with their settings only (first name,
  address, greeting, phrases), never their state nor its times, nor the voices; a restoration
  forgets any state too.
- **On the radio**, every phone is called at the same rhythm whether it is in or not (60 s,
  random within 15 %, counted from the start of each question): a listener **who only hears the
  rabbit** cannot tell from the rhythm of the calls whether the house is occupied. But a phone at
  home answers by itself, on the radio: a listener who also hears the phones knows who is in,
  welcome or not. The constant rhythm only protects from the first.
- **Presence is a hint**, never an authentication: a Bluetooth address can be read and imitated.
  Someone who knows the address of a phone could make it “come home” (a greeting, a wake-up).
  Do not use the welcome for anything else.

## Security

- One program alone touches the chip: **`nabz-bt`**, a small daemon started at the first
  question (`nabz-bt.socket`) and stopped after 10 minutes without one. Just before it,
  `nabz-bt up`, run as root by systemd, powers the controller on (the only step that needs
  `CAP_NET_ADMIN`); the daemon itself only keeps `CAP_NET_RAW` (talking to the chip), under a
  dynamic user, the system read-only, neither IP network nor PostgreSQL. If it finds the
  controller off after it worked, it stops: the next question starts it again after powering on.
  If it was off from the start (no chip yet), it answers “no controller” and tries a new power
  on every 5 minutes at most, within the start limit of systemd.
- Only `nabz` may talk to it (socket `/run/nabz-bt.sock`, group `nabz`, 0660); it strictly
  checks each address, makes one call at a time, and does not call a phone for a client already
  gone.
- At each question, it sets the chip neither visible nor connectable again (`Write Scan Enable`
  0) and the call timeout to 2 s.
- `bluetoothd` is masked: no pairing, no Bluetooth service offered around. Except with the
  [Bluetooth speaker](enceinte-bluetooth.md) on: it has its own `bluetoothd`, and `nabz-bt` no
  longer sets the chip unconnectable (it stays connectable by the paired phones, never visible
  outside the pairing window).
- A phone's name is never copied beyond the read buffer, wiped at once.

## Undoing

Turning off the switch of the row (**Greet the people of the house**) is enough to ask nothing any
more (and empties the states). To turn Bluetooth off as before, as root:

```sh
systemctl disable --now nabz-bt.socket hciuart.service
systemctl stop nabz-bt.service
mv /var/lib/nabz/bluetooth/dietpi-disable_bluetooth.conf /etc/modprobe.d/
rm /etc/udev/rules.d/99-nabz-serial1.rules
reboot
```

What stays: `bluetoothd` masked (`systemctl unmask bluetooth.service` gives it back), the
packages `bluez`, `bluez-firmware` and `pi-bluetooth` (`apt-get remove` if not wanted any more),
and the dated copies of the blacklist, if any, in `/var/lib/nabz/bluetooth/`.

## Limits

- The phone must have its Bluetooth on. A phone off or in airplane mode is away.
- The range depends on the house: a phone at the far end of the garden may look gone.
- Watches and other devices with only a (random) Bluetooth Low Energy address do not fit.
- The durations (2 s call, 60 s between two questions, 3 misses) come from measures on a single
  rabbit and an iPhone: if isolated misses are frequent, the call timeout may go to 2.56 s
  (`PAGE_TIMEOUT_SLOTS` of `nabz-bt`). To count them: `RUST_LOG=info,nabz::presence::radio=debug`
  in the environment of `nabz.service` gives, every hour, the number of questions and isolated
  misses, and nothing else (no greeting, no sleep, no person).
- The presence is not published on MQTT (Home Assistant) yet: a possible follow-up.
