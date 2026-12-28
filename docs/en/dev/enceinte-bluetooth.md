**English** · [Français](../../dev/enceinte-bluetooth.md)

# The rabbit as a Bluetooth speaker (design)

A phone plays its music through the rabbit, as through a Bluetooth speaker (issue #4). This page
is the **design note**: it compares the ways to do it, recommends one, says what becomes of
Welcome home, lists the edge cases and the decisions taken. The trial on a real rabbit took place
([Trial of the Bluetooth speaker](essai-enceinte-bluetooth.md)); the speaker ships in 1.15: what
changed while coding it is in [What was coded (1.15)](#what-was-coded-115), the user guide in
[The Bluetooth speaker](../enceinte-bluetooth.md).

[Back to the contents](README.md)

## In short

- **Recommendation**: `bluetoothd` and **BlueALSA** (`a2dp-sink` role only), in units of nabz
  that run **only while the speaker is on**; the sound goes **through nabd-rs**, like a radio:
  nabd-rs stays the only one playing on the sound card, and bass and treble, the button, **Stop**
  and the streaming choreography work as for a radio.
- **Off by default**, turned on in the Services page, which then installs BlueALSA if it is
  missing; pairing is done from the interface (a 2-minute window), without a terminal or a code.
- **Welcome home keeps working** while the speaker is on, on one condition: `nabz-bt` must no
  longer make the chip "not connectable" at each question (it does today). While music plays,
  the questions to the other phones may make it stutter: to be measured.
- **The rabbit's system is enough**: Raspbian 13 Trixie (ARMv6) has `bluez-alsa-utils` 4.3.1 in
  its repositories (checked on 2026-12-27 on a rabbit), like the nabz image.
- Before any code, **a trial on a real rabbit**: memory, CPU, sound and Wi-Fi dropouts, Welcome
  home (see the trial plan).

## What a Bluetooth speaker takes

A phone sends its music with the **A2DP** profile: it opens a classic Bluetooth (BR/EDR)
connection to the speaker, negotiates a codec over AVDTP, then sends compressed audio packets.
The only mandatory codec is **SBC**; in high quality (44.1 kHz, stereo, bitpool 53) that is
**328 kbit/s** (medium quality, bitpool 35: about 230 kbit/s). The **AVRCP** profile comes with
it: play, pause, next track, and absolute volume.

On Linux, two pieces are needed:

1. **`bluetoothd`** (BlueZ): pairing and its keys, the service directory (SDP), A2DP and AVRCP
   signalling, and the D-Bus API `org.bluez` (`Media1`) through which an audio program declares
   that it can receive SBC;
2. **an audio program** that registers with `bluetoothd`, receives the stream (an L2CAP socket
   that `bluetoothd` hands it), decodes SBC to PCM and plays it: BlueALSA, PulseAudio or
   PipeWire.

Decoding SBC is light (it is a codec designed for headsets): a fraction of an ARM1176 core, to be
measured on the rabbit.

## What nabz already has

- **Bluetooth already serves Welcome home** ([Welcome home](../accueil.md)). `nabz-bt` talks to the
  chip over a raw HCI socket (`HCI_CHANNEL_RAW`, crate `hci-sys`), shared with the kernel: it asks
  each phone for its name (Remote Name Request), one at a time, a 2 s call at most, 5 s at least
  between two. It is started on demand (`nabz-bt.socket`), under a dynamic user, with the single
  capability `CAP_NET_RAW`.
- **`bluetoothd` is masked** (`activer-bluetooth.sh`): the rabbit is neither discoverable nor
  connectable, offers no service, accepts no pairing.
- **At each question, `nabz-bt` makes the chip neither discoverable nor connectable again**
  (`Write Scan Enable` to 0, `nabz-bt/src/probe.rs`) and sets the call timeout to 2 s. This is the
  point that clashes with a speaker: a speaker must stay **connectable** (`PSCAN`) for the phone
  to connect to it.
- **nabd-rs owns the sound card** (WM8960, `nabd-rs/src/hw/sound.rs`): one sound at a time,
  played by `aplay -D plughw:CARD=tagtagtagsound`, without mixing (`dmix`). Decoding happens in a
  confined child process (`nabd-rs decode`, not root, address space limited); a radio is read by
  `curl`, another child, whose output goes to the decoder; between the decoder and `aplay`, the
  rabbit's bass and treble. Another program opening the card while nabd-rs plays fails ("device
  busy"), and the other way round.
- **A radio is a message** (`nabz-rs/src/actions.rs`, `radio`): nabd-rs's queue plays it when the
  rabbit is free; while it plays, other commands wait (until they expire); a click on the head or
  **Stop** (Rabbit page) cancels it; the rabbit only falls asleep once the queue is empty.
  **Interactive mode** (PROTOCOL.md) takes the whole rabbit (no more infos, commands or sleep):
  too much for music.

## The options

Memory figures are **orders of magnitude, to be measured** on the rabbit (resident memory).

| | Option | What it adds | Memory | Welcome home | Code to write | Verdict |
|---|---|---|---|---|---|---|
| **A** | `bluetoothd` + BlueALSA on demand, sound through nabd-rs | `bluez-alsa-utils` (BlueZ is already there) | 5 to 10 MB | keeps working, `nabz-bt` adapted | medium (nabd, nabz, nabweb, units) | **recommended** |
| A′ | the same, but `bluealsa-aplay` plays straight to the card | same | same | same | small | **for the trial only**: the card is taken from nabd-rs (alerts, alarm, voice lost during music) |
| B | `bluetoothd` always running, as on an ordinary Raspberry Pi | same | same, always | same | small | no: an always connectable rabbit and a root daemon on every rabbit, even without a speaker |
| C | `bluetoothd` + a home-made A2DP stack (a `Media1` endpoint in Rust, an SBC decoder) | `libsbc1` or an SBC decoder in Rust | 3 to 6 MB | same | large (D-Bus, AVDTP through `bluetoothd`, SBC, tests) | no: nothing to gain, BlueALSA is packaged for ARMv6 |
| D | PulseAudio or PipeWire (+ WirePlumber) | a full audio stack | 15 to 40 MB | same | small, but nabd-rs would have to play through them | no: too heavy for 512 MB, and nabd-rs would lose hold of the card |
| E | a full Bluetooth stack in user space (BTstack, HCI "user" channel) | a library | 2 to 4 MB | **to be redone inside it**: the user channel takes the chip for itself | large | no: BTstack's licence (non-commercial use), and `nabz-bt` would have to be rewritten |

**Why A** (Einstein: the simplest thing that works): BlueZ is already installed; BlueALSA is
small (`bluez-alsa-utils` 4.3.1 in Trixie: 584 KiB installed, plus its libraries), made for
embedded use, without a sound server; it does nothing but what it is asked (`-p a2dp-sink`). The
rest is glue, almost all made of pieces of nabz that exist.

## The recommendation in detail

```
phone ──A2DP (SBC)──► bluetoothd (pairing, signalling)
                      bluealsa (stream, SBC → PCM)
                          │  "bluealsa-cli open": raw PCM
                          ▼
nabz (Speaker service) ──message──► nabd-rs: reader child → bass/treble → aplay → WM8960
        ▲    pause (AVRCP) when stopped
        └── follows the state of bluealsa's streams (D-Bus)
```

### 1. The units: `bluetoothd` and `bluealsa` only while the speaker is on

- `bluetooth.service` (Debian's) **stays masked**, and so do the package's `bluealsa.service` and
  `bluealsa-aplay.service` (masked **before** it is installed, as `activer-bluetooth.sh` does for
  `bluetoothd`: otherwise the package enables and starts them; the `bluealsa` one would also
  offer `a2dp-source`).
- **The installation** (decision 2): turning the speaker on installs `bluez-alsa-utils` if it is
  missing, as `activer-bluetooth.sh` installs Welcome home's packages (only what is missing, units
  masked first). As root, hence through a `oneshot` unit started by nabweb's sudo rule
  "`systemctl start --no-block`", on the model of `nabweb-systeme.service`: coded steps in a log
  under `/var/lib/nabz`, which the page translates. Nothing in the image: a rabbit without a
  speaker has no BlueALSA.
- nabz ships its own units, not enabled: `nabz-enceinte-bluetoothd.service`
  (`bluetoothd -n -f /opt/nabz/share/nabz-bt/enceinte.conf -P <useless plugins>`) and
  `nabz-enceinte-bluealsa.service` (`bluealsa -p a2dp-sink`, `BindsTo=` the first one). Turning
  the speaker on starts them, turning it off stops them; nabz starts them again at boot if the
  speaker was on. nabweb's path to `systemctl` already exists for other units (nabweb-systeme):
  to be reused.
- `enceinte.conf` (the `main.conf` of this instance): `Name`, `Class = 0x240414` (loudspeaker),
  `ControllerMode = bredr` (no Bluetooth Low Energy: less surface), `DiscoverableTimeout` and
  `PairableTimeout` at 180 s (a safety net if the interface forgets to close), `JustWorksRepairing =
  never`, `ReconnectAttempts = 0` (the rabbit never calls a phone: the phone comes to it, and the
  chip does not call while the Wi-Fi works).
- Plugins removed (`-P`): `input`, `hog` (keyboards, mice: the CVE-2023-45866 flaw), `network`,
  `sap`, `midi`, `battery`, `deviceinfo`, `hostname` (the name comes from the configuration),
  `autopair`, and those of Bluetooth LE Audio. Remaining: `a2dp`, `avrcp`, `policy`.
- Hardening of the units (`ProtectSystem=strict`, `CapabilityBoundingSet=CAP_NET_ADMIN
  CAP_NET_BIND_SERVICE`, `MemoryMax=`…) to be taken from Debian's and from `nabz-bt.service`
  (systemd 257 on Trixie), tried on the rabbit (BlueALSA must own `org.bluealsa`, kept for root by
  its D-Bus policy).

### 2. nabd-rs: a `bluetooth:` resource played like a radio

- In `sound.rs`, a resource `bluetooth:<D-Bus path of the PCM>`: instead of `curl`, the child
  feeding the decoder is `bluealsa-cli open <path>`, which writes the raw PCM (S16_LE, in the PCM's
  format: 44.1 or 48 kHz, stereo; `etat` shows it during the trial) to its output. Same `Download`
  type, same confinement (`nobody`, plus the group `audio`: BlueALSA's D-Bus policy only lets that
  group talk to it).
- The decoder gains a raw mode (`nabd-rs decode --raw RATE CHANNELS`) that cuts its input into
  chunks, without symphonia. All the rest is the radios': bass and treble, `aplay`, stopping, an
  end at the end of the stream.
- The reader stops on its own after 10 s without data (a paused phone sends nothing, and
  `bluealsa-cli open` would wait forever): nabd-rs's queue never stays blocked, even if nabz is
  no longer there to cancel.
- Nothing else changes in nabd-rs: it is one more sound in a message.

### 3. nabz: the Speaker service

- It follows BlueALSA's streams (D-Bus signals of `org.bluealsa`: PCM added, removed, `Running`).
  When a phone's stream starts playing, it sends nabd-rs a message (sound `bluetooth:…`,
  streaming choreography, cancelable, with a short expiration: if it cannot play right away, it
  does not play).
- When the phone pauses (`Running` false for 5 s) or leaves (PCM removed), it cancels the
  message: otherwise the reader would wait for data that no longer comes and block nabd-rs's
  queue.
- When nabd-rs answers "canceled" (click on the head, **Stop**), it pauses the phone over AVRCP
  (`org.bluez.MediaPlayer1.Pause`): the music stops on the phone too, and comes back through the
  rabbit when playback starts again.
- **The pairing agent**: `bluetoothd` refuses any pairing without an agent. The Speaker service
  registers one (`NoInputNoOutput`: no code, "Just Works") that only accepts during the window
  opened from the interface, closes it at the first paired phone, and marks it "trusted"
  (otherwise each reconnection asks the agent again). It refuses a fifth phone (4 at most,
  decision 8); the bottom LED is blue during the window, a sound tells the pairing succeeded
  (decision 9).
- **Two phones** (decision 4): the first one playing keeps the rabbit until it pauses or leaves;
  another stream starting meanwhile is ignored (it plays on its phone).
- **Bedtime** (decision 3): it pauses the phone (AVRCP) and cancels the message; an alert, the
  alarm or a message wait for the end of the music, as during a radio.
- For all this, nabz speaks D-Bus: the crate `zbus` (pure Rust, tokio), a new dependency accepted
  (decision 7), to be pinned and weighed (size of the ARMv6 binary). The other way, driving
  `bluetoothctl` through its input, is fine for a trial, not for a product (its "yes/no" questions
  come when they want). The `nabz` user joins the groups `bluetooth` and `audio` (D-Bus policies of
  BlueZ and BlueALSA).

### 4. nabz-bt: no longer touching the scan while the speaker is on

- Today, each question starts with `Write Scan Enable(0)`: with `bluetoothd` running, the rabbit
  would become not connectable after each Welcome home question (and the kernel would tell
  `bluetoothd`, which would see its pairing window closed). While the speaker is on, `bluetoothd`
  decides the scan: `nabz-bt` no longer writes it.
- The simplest sign: a directory created by the `bluetoothd` unit
  (`RuntimeDirectory=nabz-enceinte`, so `/run/nabz-enceinte`, which only root can create);
  `nabz-bt` looks at it before each question. The call timeout (2 s) is still written: it does
  not bother `bluetoothd`, which calls nobody (`ReconnectAttempts = 0`).
- The phone that plays is connected: its question goes over the existing connection, without a
  call, and it is at home. The other phones are called as usual: **if the trial shows the sound
  stuttering during a call**, `nabz-bt` will skip questions while a stream plays, answering
  "busy" (a new failure of `nabpresence::protocol::Failure`, which leaves the state unchanged,
  like a problem, but which the Welcome home line does not show as a fault). Only to be written if
  the measurement asks for it.

### 5. Packages

| Package | Where | Size | Notes |
|---|---|---|---|
| `bluez`, `bluez-firmware`, `pi-bluetooth` | already there (Welcome home) | | BlueZ 5.82 (`5.82-1.1+rpt3` on the rabbit) |
| `bluez-alsa-utils` | Raspbian 13 Trixie, ARMv6: **4.3.1-3** (repositories `raspbian.raspberrypi.com` trixie main, DietPi trixie main-armv6, `archive.raspberrypi.com` trixie); Debian 13 armhf for the Zero 2 W | 584 KiB (armhf) + 144 KiB to download | depends on `libasound2-plugin-bluez`, `libsbc1`, `libglib2.0-0t64`, `libdbus-1-3`, `libbluetooth3`, and on the codecs it also knows (LDAC, aptX, LC3, Opus, MP3): a few MB in all, to be measured (the trial script's `preparer` counts them) |

- **The rabbit**: Raspbian GNU/Linux 13 (trixie), `armv6l`, checked on 2026-12-27: `bluez` is
  installed, `bluez-alsa-utils` 4.3.1-3 is available. So it is no longer a prerequisite; the
  first step of the trial checks it again in one command.
- A rabbit still on Raspbian 11 has no BlueALSA (neither Debian 11 nor Raspberry Pi has one for
  Bullseye): the line says so and points to the system upgrade, without a home-made package.
- **Maintenance**: BlueALSA is an active project (arkq/bluez-alsa), packaged by Debian; its
  security updates follow Debian's, as for BlueZ.

### 6. Pi Zero 2 W

- Same nabz (ARMv6 binaries), separate image (Debian armhf, ARMv7): `bluez-alsa-utils` is in
  Debian Trixie armhf.
- Four Cortex-A53 cores: CPU is no longer a question. Same memory (512 MB).
- The chip changes from batch to batch (43436, 43436s, 43430B0: see `image/cartes.sh`), with the
  same antenna shared between Wi-Fi and Bluetooth: dropouts are to be measured on that model too.
- The `armv7` branch is separate: nothing proposed here depends on it.

## Wi-Fi and Bluetooth: one chip, one antenna

- The Pi Zero W's chip (BCM43438) does 2.4 GHz Wi-Fi and Bluetooth with **a single antenna**; it
  alternates them in time (hardware coexistence, tuned by its firmware). Bluetooth avoids busy
  channels by itself (adaptive frequency hopping), not antenna time.
- Already measured on the rabbit, for Welcome home: during a Bluetooth call, Wi-Fi latency goes
  from 11 ms to about 320 ms on average, with peaks of 1.9 s. A call is short; an A2DP stream is
  **continuous**: it takes a share of antenna time as long as music plays (328 kbit/s in high
  quality SBC, plus retransmissions).
- What to expect (reported for Raspberry Pi 3 and Zero W, to be checked here): slower Wi-Fi
  during music, and music that stutters when the Wi-Fi works hard (an upgrade, a podcast
  download, the network scan of a reconnection).
- To be measured (trial plan): Wi-Fi latency and losses to the router during music; sound
  dropouts during a big download; both quality levels (the phone chooses the bitpool; medium
  quality takes less antenna); the distance of the phone.
- Levers if it stutters (to try in this order, promising nothing): Wi-Fi power management
  (`iw wlan0 set power_save off`), a lower SBC quality imposed by BlueALSA, no downloads during
  music (podcasts wait).

## Welcome home meanwhile

| Speaker | Welcome home |
|---|---|
| Off (default) | Exactly as today: `bluetoothd` does not run. |
| On, nothing playing | Questions go on; `nabz-bt` no longer touches the scan; the rabbit stays connectable for paired phones. |
| A phone plays | That phone is seen at home without a call (already connected). The others are called: if the trial shows the sound stuttering, their questions wait for the end of the music (state kept, no invented departure or return). |
| Pairing window | Questions go on; the rabbit is discoverable for 2 minutes. |

- **Privacy**: Welcome home logs nothing about a person or their comings and goings. Yet a phone
  connecting to the speaker **is** an arrival. Do `bluetoothd` and `bluealsa` write the phone's
  address to the journal at each connection? To be looked at in the trial; if they do, their units
  lower the log level (`--loglevel=error` for bluealsa; `bluetoothd` without `-d`) or write
  elsewhere than the persistent journal. **1.15**: until step 8 of the trial, both units have
  `LogLevelMax=crit` (nothing below "critical" in the journal; the messages of systemd about the
  unit stay). For a diagnosis, the time to make it: `systemctl edit nabz-enceinte-bluetoothd` (or
  `nabz-enceinte-bluealsa`), `[Service]` then `LogLevelMax=debug`, and take it back afterwards
  (`systemctl revert …`). nabd-rs writes only the prefix of a `bluetooth:` resource, and does not
  keep the error output of `bluealsa-cli`.
- **The name a phone gives** (often its owner's full name) is shown on the page only, never
  written to a nabz log (decision 6): nabz reads it from `bluetoothd` (`org.bluez.Device1`) at
  each display, without keeping it; nabz logs name a phone by its rank in the list.
- Pairing keys are in `/var/lib/bluetooth/<adapter>/<phone>/`, in clear (as everywhere on Linux):
  they do not go into nabz backups (a phone pairs again in 2 minutes), and they are erased when a
  phone is removed.

## Security

- **Today**: the rabbit is neither discoverable nor connectable over Bluetooth; no daemon
  listens. The speaker turned on changes that: **it is connectable by anyone in range**, all the
  time. An unknown device can open an L2CAP connection, read the SDP directory (which says "A2DP
  speaker"), try to pair. That is the price of any speaker; hence **off by default**, and nothing
  more than `a2dp-sink` (no hands-free, no network, no keyboard, no Bluetooth LE).
- **Pairing**: without a screen or keyboard, it is "Just Works" (no code), with no protection
  against a man in the middle. Only during a **2-minute window** opened from the interface, closed
  at the first paired phone, and closed again by `bluetoothd` itself after 180 s. Outside the
  window, any pairing is refused, and a device that is not paired can open neither A2DP nor AVRCP
  (BlueZ requires an encrypted link, hence pairing, for these profiles). The list of paired phones
  is in the interface, each with **Forget**.
- **A fixed code** ("0000") protects from nothing (the code of legacy pairing can be guessed); a
  code said aloud by the rabbit would be better than "Just Works", but takes a `DisplayOnly` agent
  and phones willing to type it: a question for later.
- **What a paired phone can do**: play sound on the rabbit, at any hour, at the rabbit's volume.
  Nothing else (no access to files, network or commands). Quiet hours do not apply: the person
  starts the music.
- **The daemons**: `bluetoothd` and `bluealsa` run as root (BlueALSA must own its D-Bus name) and
  have had flaws (BlueZ: CVE-2023-45866 in `input`, removed here; AVRCP flaws in 2022; kernel:
  BleedingTooth in 2020, in L2CAP). Hence: hardened units, plugins removed, no Bluetooth daemon
  while the speaker is off (only the Speaker service of nabz stays connected to the system bus,
  asking nothing), Debian's updates.
- **The Bluetooth name** is visible to all during the window, and to whoever knows the rabbit's
  address afterwards: it must say nothing about the household (no family name).
- Presence stays **indicative**: a device imitating a paired phone's address could also try to
  play sound, but it would need the pairing key.

## Edge cases (to check in the trial, then to test in the code)

| Case | What must happen |
|---|---|
| The phone leaves (out of range) | The stream stops (PCM removed, end of the reader): nabd-rs's message ends, the rabbit is free again; the phone often switches to its own speaker. |
| The phone pauses | After 5 s without data, the message is canceled (otherwise nabd-rs's queue stays blocked); resuming starts a new message. |
| Two phones connected | Only one plays: the first that plays keeps the rabbit until it pauses (decision 4); the other plays afterwards, when it starts again (BlueALSA accepts both connections). |
| Wi-Fi drop | The music does not go over Wi-Fi: it goes on; the Wi-Fi reconnection (scan) may make it stutter. |
| nabd-rs restarts | The reader dies with it; the Speaker service sees its connection to nabd-rs cut, and sends the message again if the stream still plays. |
| nabz restarts | To be checked: what nabd-rs does with a message in progress whose connection is cut. If it goes on, the reader ends by itself after 10 s without data; nabz reads the state of the streams at start and resumes. |
| `bluetoothd` or `bluealsa` crashes | The streams disappear: end of the message; the unit restarts (`Restart=on-failure`); the phone reconnects when playback starts again. |
| Bedtime (Clock) | The music stops (decision 3): AVRCP pause of the phone, message canceled, then the rabbit falls asleep. |
| "Go to sleep" (voice command, Rabbit page) | Open question: like bedtime (proposed), or like a radio (the rabbit waits for the end)? |
| Music starts during sleep | The message does not play (short expiration): the music comes out of the phone. Open question: wake it up? |
| An alert, the alarm, a message during music | As during a radio: they wait for the end (or expire) (decision 3). nabd-rs needs no priority. |
| A voice command (button held) | To be checked: what nabd-rs does with a long press during a message in progress (as during a radio). |
| Volume | The rabbit's volume (Voice, Rabbit page) applies; the phone's too, through BlueALSA (software, `SoftVolume`: chosen in the trial). |
| A video on the phone | The sound arrives late (A2DP plus our buffers); BlueALSA can report a delay to the phone (`delay-adjustment`), to be tuned if it bothers. |
| A phone call | Nothing on the rabbit (no hands-free): the call stays on the phone, which cuts its music. |
| The rabbit reboots, speaker on | The units start again; paired phones reconnect when playing. |
| `dietpi-config` puts the Bluetooth blacklist back | As for Welcome home: Bluetooth disappears; the line says so (Bluetooth problem). |
| Speaker and Welcome home on the same phone | The phone plays: it is at home. It no longer plays: asked like the others. |

## The user's path (proposed texts)

In the **Services** page, **House** category, a **Bluetooth speaker** row, off by default, under
Welcome home (same chip, same preparation).

1. **Turn on**: the switch "The rabbit is a speaker". Text under the line: "Play your phone's
   music through the rabbit. The rabbit stays reachable over Bluetooth while the speaker is on."
   - Bluetooth not prepared (as for Welcome home): "The rabbit's Bluetooth is not ready." and
     **Detail for help**.
   - The first time, BlueALSA is installed (decision 2): "Installing the speaker… The rabbit must
     be connected to the Internet."; on failure: "The speaker could not be installed. Check the
     rabbit's Internet connection, then try again." and **Detail for help**.
   - System too old (Raspbian 11): "The speaker needs the new version of the rabbit's system."
     with a link to Installation.
2. **Pair**: the button **Pair a phone**, then: "The rabbit is visible for 2 minutes as
   "Nabaztag". On your phone, open Settings, then Bluetooth, and tap "Nabaztag"." with the time
   left (the rabbit's name, "Nabaztag" by default: decision 5). The rabbit's bottom LED is blue during
   the window, so you know it is this one.
   - Done: a sound from the rabbit, and "The phone "iPhone" is paired. Play some music on the
     phone: it comes out of the rabbit." (the name the phone gives, on the page only:
     decision 6.)
   - Already 4 phones: the button is greyed out, with "The rabbit already knows 4 phones: forget
     one to pair another."
   - Nothing after 2 minutes: "No phone paired. Bring the phone closer to the rabbit, check that
     its Bluetooth is on, then try again."
3. **Listen**: nothing to do on the rabbit; the Rabbit page says "The rabbit plays music from a
   phone." and shows **Stop**, as for a radio; a click on the head too.
4. **The list** "Paired phones" (4 at most), each under the name it gives, with **Forget** ("Forget
   this phone? It will have to be paired again. Remember to forget "Nabaztag" on the phone too.").
5. **Turn off**: the switch. "The speaker is off: the rabbit is no longer reachable over
   Bluetooth. Paired phones stay known: turn the speaker on again to find them."

## Hervé's decisions

Taken on 2026-12-27:

1. **The trial** is done on Hervé's rabbit (Raspbian 13 Trixie), with the reversible script:
   transient units, `defaire` at the end.
2. **The package**: BlueALSA is installed when the speaker is turned on, as Welcome home installs
   its packages; it is not in the image.
3. **Music and the rest**: an alert, the alarm or a message wait for the end of the music, as for
   a radio; **bedtime stops the music**.
4. **Two phones**: the first one playing keeps the rabbit.
5. **The Bluetooth name**: the rabbit's name, "Nabaztag" by default.
6. **The name the phone gives**: shown on the page only, never in the logs.
7. **`zbus`**: accepted.
8. **4 paired phones** at most.
9. **The bottom LED blue** during the pairing window, and **a sound** when pairing succeeds.

## What is still open

- **The measurement**: does the sound stutter (Wi-Fi at work, Welcome home questions, distance),
  and does memory hold? The trial says so, and it alone decides whether the speaker is made.
- ~~Volume~~, ~~"Go to sleep"~~, ~~music started during sleep~~, ~~the rabbit's name~~:
  settled, see [What was coded (1.15)](#what-was-coded-115).
- **A pairing code** said aloud by the rabbit, rather than "Just Works": later.

## The results of the trial

On Hervé's rabbit (Raspbian 13 Trixie, 2026-12-27):

- **Sound and delay**: very good. A2DP SBC stream, S16_LE, 2 channels, 44,100 Hz.
- **The phone's volume** works with `bluealsa-aplay --volume=software`: BlueALSA itself applies
  the phone's volume to the samples (`SoftVolume` of the PCM); `--a2dp-volume` (volume through
  AVRCP) is not needed. The trial script now does so.
- **The cost**: about 8 % of the processor and 16 MB of memory for the three daemons.
- **A fault**: outside the pairing window, the rabbit stayed **visible** (inquiry scan, `ISCAN`,
  still on in the chip) while `bluetoothctl` said `Discoverable: no`. Fixed in the code (see
  below), with a test.

## What was coded (1.15)

The order planned below was followed; what differs from the design:

- **Really invisible**: after every window (closed by nabz or by `bluetoothd`), when BlueZ comes
  and when it goes, nabz asks `nabz-bt` to `hide` (a new question of the `nabpresence` protocol):
  `nabz-bt` writes `Write Scan Enable` (`0x02`, connectable only, while the speaker is on; `0`,
  nothing, otherwise), then **reads back** `Read Scan Enable`; it answers `hidden`, or `visible` if
  the chip still answers inquiries, and nabz tries again (three times, 2 s apart). One daemon
  only speaks HCI to the chip, as before.
- **Welcome home and the speaker share the chip**: speaker on (`/run/nabz-enceinte`), the
  questions of Welcome home no longer write the scan; `bluetoothd` decides it.
- **Volume**: nabz sets `SoftVolume` to true on every PCM of a phone; the stream nabd-rs reads is
  already at the phone's volume, the card's mixer stays nabz's.
- **D-Bus rights**: rather than the groups `bluetooth` and `audio`, a policy of nabz
  (`nabz-enceinte-dbus.conf`, installed at every start of the speaker): `nabz` speaks to BlueZ and
  BlueALSA; `nabweb` only to three methods of BlueZ (read the objects, set a property,
  `RemoveDevice`); `nobody` (the `bluealsa-cli` reader of nabd-rs) only to BlueALSA; `www-data`
  and `postgres`, to nothing. The policy of BlueZ itself lets every local user call bluetoothd
  (`context="default"`): each user policy of nabz therefore starts with
  `<deny send_destination="org.bluez"/>`, then gives what is needed (a `user=` policy applies
  after `context="default"`, the last rule wins; the order of the files of the folder is not
  guaranteed). D-Bus does not filter on the name of a property: `Properties.Set` lets nabweb set
  any property of BlueZ. This is accepted: nabz closes every window after 120 s, and its agent
  accepts a phone only with the adapter pairable **and** discoverable.
- **The window** is opened by the row of the Services page (nabweb sets `Pairable`, then
  `Discoverable`, through `busctl`); nabz sees the window open and does the rest. No table nor
  migration: the page reads the state from BlueZ (window open, phones and their names), keeping
  nothing.
- **The music message does not expire**: it waits in nabd-rs's queue and nabz cancels it when the
  phone stops (5 s of pause, or gone); the reader ends by itself after 10 s without data.
- **The night** (Hervé's decision): bedtime stops the music, but during sleep a phone may start
  the music again on purpose (a bedridden person): nabz wakes the rabbit and plays; the Clock does
  not put it to sleep meanwhile, nor take this waking for a change asked by someone else. At the
  end, the Clock puts it back to sleep, if it is still time (it decides at once, without the
  bedtime sound): a music that ends after the wake-up time leaves the rabbit awake. A Speaker
  service started again (by `supervise`) sets this flag back to false, and its `request_id` carry
  the instant it started.
- **The Bluetooth name** is the rabbit's name of the messages (that of the enrolment),
  "Nabaztag" if it has none, given to BlueZ (`Alias`) whenever BlueZ comes and whenever the
  settings are reloaded.
- **"Go to sleep"** during music: by voice, by a Clock tag, by Telegram, Nostr, MQTT or the
  address of the automations, the music stops at once (`actions::sleep_now` sets the sleep
  override and rings `Bedtime`, as bedtime does); by **Dormir** (Sleep) of the Rabbit page, within
  the minute (the Clock reads the override again); by `nabzctl`, the request waits in nabd-rs's
  queue, as during a radio, and the rabbit falls asleep at the end of the music.

## What will be coded after the trial (the plan, as it was)

In this order, each piece only if the trial has confirmed what it assumes:

1. **nabd-rs: the `bluetooth:` resource** (`bluealsa-cli open` reader, `nabd-rs decode --raw
   RATE CHANNELS`, stop after 10 s without data), with its tests.
   *The trial must confirm*: the cost of nabd-rs's chain during a radio (step 0) stays within
   budget; the stream format (`Format`, `Channels`, `Sampling` in `etat`, step 4).
2. **The units and the installation**: `nabz-enceinte-bluetoothd.service`,
   `nabz-enceinte-bluealsa.service`, `enceinte.conf`, the `oneshot` unit that installs
   `bluez-alsa-utils` (masks first), the sudo rule, `fabriquer-paquet.sh` and `test-paquet.sh`.
   *The trial must confirm*: the packages added and the space taken (step 1); the daemons' memory
   (step 2); what their journal writes about a phone (step 8), which sets their log level; the
   hardening is tried afterwards on the rabbit, unit by unit.
3. **nabz: the Speaker service** (`zbus`): following the streams, the message to nabd-rs, AVRCP
   pause, pairing agent (window, 4 at most, bottom LED blue, sound), the first one playing keeps the
   rabbit, bedtime stopping the music, reading the state again at start.
   *The trial must confirm*: how long a stream stays `Running` after a pause, a phone
   reconnecting by itself, the behaviour with two phones (step 6); the volume choice and the delay
   (step 4).
4. **nabz-bt: no more `Write Scan Enable(0)` while the speaker is on** (sign:
   `/run/nabz-enceinte`), and, only if the measurement asks for it, questions skipped during a
   stream ("busy").
   *The trial must confirm*: `PSCAN` lost and the pairing window closed with Welcome home on
   (step 7, the fault to fix); sound stuttering or not at each question.
5. **nabweb-rs: the Bluetooth speaker row** of the Services page (switch, installation, pairing,
   list, **Forget**), the Rabbit page ("The rabbit plays music from a phone.", **Stop**), the FR
   and EN texts.
   *The trial must confirm*: what the phone shows and asks at pairing, and its icon (step 3), so
   that the texts say what one really sees.
6. **The documentation and the battery**: `docs/enceinte.md` (and `docs/en/`), Welcome home
   (`docs/accueil.md`: what changes with the speaker on), PROTOCOL.md (the `bluetooth:` resource),
   the release notes; the edge cases above as tests, and their place in `batterie.sh`.
   *The trial must confirm*: the figures the page will give (memory, distance, slower Wi-Fi
   during music).

## Next

1. Hervé runs [the trial](essai-enceinte-bluetooth.md) on his rabbit and reports the results.
2. If the measurement holds (sound does not stutter too much, memory stays within budget): the
   code, in the order above.
3. Otherwise: the page says why, and issue #4 is closed with the measurements.
