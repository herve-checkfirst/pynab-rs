**English** · [Français](PROTOCOL.md)

# nabd protocol
- [Introduction](#introduction)
- [Examples](#examples)
  - [Interactive console](#interactive-console)
  - [Sending a batch of commands](#sending-a-batch-of-commands)
- [`state` packets](#state-packets)
- [`info` packets](#info-packets)
- [`ears` packets](#ears-packets)
- [`command` packets](#command-packets)
  - [The sounds of a third-party service](#the-sounds-of-a-third-party-service)
- [`message` packets](#message-packets)
- [`cancel` packets](#cancel-packets)
- [`stop` packets](#stop-packets)
- [`wakeup` packets](#wakeup-packets)
- [`sleep` packets](#sleep-packets)
- [`mode` packets](#mode-packets)
- [`asr_event` packets](#asr_event-packets)
- [`ears_event` packets](#ears_event-packets)
- [`ear_event` packets](#ear_event-packets)
- [`button_event` packets](#button_event-packets)
- [`gesture_event` packets](#gesture_event-packets)
- [`time` field of events](#time-field-of-events)
- [`rfid_event` packets](#rfid_event-packets)
- [`response` packets](#response-packets)
- [`rfid_write` packets](#rfid_write-packets)
- [`gestalt`, `test`, `config-update` and `shutdown` packets](#gestalt-test-config-update-and-shutdown-packets)
- [`mic_test`, `mic_apply` and `mic_restore` packets](#mic_test-mic_apply-and-mic_restore-packets)
- [`song_signature` packets](#song_signature-packets)
- [`ears_home` packets](#ears_home-packets)
- [`tone` packets](#tone-packets)
- [`sim` packets](#sim-packets)
- [`watch` and `visual` packets](#watch-and-visual-packets)

## Introduction

nabd is a TCP/IP server and interfaces with the service daemons this way. It listens on port 10543, on 127.0.0.1 only.

nabd-rs also listens, with the same protocol, on the Unix socket `/run/nabd-applis.sock` (open to every program of the rabbit, as the port is): this is how the third-party services installed from an address reach it, their unit closing the loopback to them ([third-party applications](docs/en/applications-tierces.md#security)). `nc -U /run/nabd-applis.sock` talks to it as `nc` does to the port.
Each packet is on one line (CRLF), encoded in JSON. Each packet includes a "type" slot.

## Examples

To interact with the rabbit yourself by sending it such packets, you must have enabled SSH so you can log in on the command line (for security reasons, traffic on the protocol port is restricted to 127.0.0.1/localhost: local access from the rabbit).

### Interactive console

Once logged in to the rabbit, just run the following command to see the rabbit's status and send it a command by typing it (validated by a newline):
```
 nc -4 -v localhost 10543
```

A simple Ctrl+C closes the 'nc' utility.

### Sending a batch of commands

If you want to prepare a set of actions beforehand (to make a notification, a choreography, just for fun...), just create a text file containing one command per line:
```
 {"type":"ears", "left": 10, "right": 15}
 {"type":"ears", "left": 5, "right": 0}
```

This packet file can then be sent to the nabd process to be applied:
```
cat mes_commandes.json | nc -4 -w 5 -v localhost 10543
```

With nabz, `nabzctl send mes_commandes.json` does the same, checks the file before sending
anything, and shows the answers (see [nabzctl](docs/en/nabzctl.md)).

## `state` packets

Indicates the rabbit's state. This packet is sent on connection and on every state change.

Sender: nabd

- `{"type":"state","state":state}`

The `"state"` slot can be:
- `"asleep"`: the rabbit is sleeping;
- `"idle"`: the rabbit is awake and displays the infos;
- `"interactive"`: the rabbit is in interactive mode;
- `"playing"`: the rabbit is playing a command;
- `"recording"`: the rabbit is listening to a voice command (button held, see `asr_event`), or
  recording a take for the microphone check (`mic_test`) or the sound of a song
  (`song_signature`).

## `info` packets

Changes the rabbit's visual animation, i.e. what it displays at rest (`"idle"` mode).

Senders: services

- `{"type":"info","request_id":request_id,"info_id":info_id,"animation":animation}`

The `"request_id"` slot is optional and is returned in the response.

The `"info_id"` slot, required, identifies the info. This is the sequence that is changed. `info_id` is a string.

One connection holds at most **64 infos** (nabd-rs): one more is refused (`MalformedPacket`); replacing or removing one is still possible.

The `"animation"` slot, optional, gives the visual animation. If it is absent, the info is removed. If it is present, it is an object:

`{"tempo":tempo, "colors":colors}`

`tempo` is the length of each step of the animation, in **tens of milliseconds** (a number: `25`
= 250 ms), as pynab reads it and as nabd-rs reads it.
`colors` is a __[__ list __]__ of steps, one object per step for the LED colours:

`{"left":color,"center":color,"right":color}`

For nabd-rs, the three slots are optional: a missing LED, `null` or `""` is off (`{}` = all LEDs
are off). `color` is a string: `rrggbb`, 1 to 6 hexadecimal digits (`"ff8000"`: orange;
`"00000"`: off), or exactly 6 digits after `#` or `0x` (`"#ff8000"`, `"0xff8000"`; `"#fff"` is not
white: it is refused). Numbers (the old 0 to 15 palette) and colour names are not supported.
nabd-rs refuses the packet (error answer `MalformedPacket`) if `colors` is not a list of objects
or if a colour is in none of these formats.

pynab reads each colour with Python's `int(colour, 16)`: `null` and `""` are off there too, but an
LED missing from the object (missing key), `#rrggbb` or a string it cannot read raise an error
there; it accepts, on the other hand, forms that nabd-rs refuses (spaces around, `_` between the
digits, a sign, more than 6 digits). **For a service that works with both pynab and nabz: the three
LEDs in every step, each one `rrggbb` without `#`, or `""` for off.**

## `ears` packets

Changes the position of the ears at rest (`"idle"` mode). The position of the ears in interactive mode can be changed with a `"command"` packet through a choreography. The `"ears"` packet type is designed for the ear-pairing service.

Senders: services

- `{"type":"ears","request_id":request_id,"left":left_ear,"right":right_ear,"event":boolean}`

The `"request_id"` slot is optional and is returned in the response.

The `"left"` and `"right"` slots are optional (only one is required), and `left_ear` and `right_ear` are integers representing the position.

The `"event"` slot is optional. It lets you stimulate the ear-pairing service by sending such a packet to the local rabbit, without having to move its ears by hand
(if `"event"` is `true`, nabd simulates an `ears_event` packet with the new ear position).

## `command` packets

Command to be executed by the rabbit.

Senders: services

- `{"type":"command","request_id":request_id,"sequence":sequence,"expiration":expiration_date,"cancelable":cancelable}`

The `"request_id"` slot is optional and is returned in the response.

The `"expiration"` slot is optional and gives the expiration date of the command. The command is played when the rabbit is available (not asleep, not busy doing something else) and if the expiration date has not been reached.

The `"sequence"` slot is required and `sequence` is a __[__ list __]__ of items of the form:

`{"audio":audio_list,"choreography":choreography}`

The `"audio"` and `"choreography"` slots are optional.

`audio_list` is a __[__ list __]__ of sounds to play. Each sound is a resource, or several separated by ";" (the first one found is played).

Each resource is a path to a sound such as `"nabmastodon/communion.wav"`. The algorithm first tries the subdirectory of each application matching the rabbit's current language (`"sounds/fr_FR"`), then the `"sounds"` directory, applications in the alphabetical order of their directories. The first sound found is the one played.

If the resource ends with `"*"` or `"*.suffix"`, the sound is picked at random from the list of matching sounds found in these directories.

A third-party service can also play **its own sounds** (nabd-rs only): the resource `"file:<path>"` names a file of its folder `$STATE_DIRECTORY/sons/`, `<path>` being relative to that folder (`"file:message-12.mp3"`, `"file:2026/a.mp3"`). See [The sounds of a third-party service](#the-sounds-of-a-third-party-service).

Specific to nabd-rs (nabz 1.15), the music of a phone, for the [Bluetooth speaker](docs/en/enceinte-bluetooth.md): the resource `"bluetooth:<RATE>:<CHANNELS>:<PCM>"`, for instance `"bluetooth:44100:2:/org/bluealsa/hci0/dev_00_00_5E_00_53_01/a2dpsnk/source"`, names the PCM of a phone in BlueALSA, already decoded (S16_LE). `<RATE>` is a rate of the SBC codec (16000, 32000, 44100 or 48000), `<CHANNELS>` 1 or 2, `<PCM>` a D-Bus path of BlueALSA (`/org/bluealsa/…`, letters, digits, `_` and `/`, 128 characters at most). nabd-rs reads it with `bluealsa-cli open <PCM>`, as the user `nobody`, and plays it like a radio (bass and treble, **Stop**, a click on the head); the sound ends after 10 seconds without data (a phone paused or gone). Refused as a sound not found on the socket of the third-party services. nabz sends it, in a `message` packet without expiration, which it cancels when the phone stops.

Specific to nabd-rs (nabz 1.19), a sound read at an address (`http://` or `https://`: a radio, a chapter, the sound of a service) leads only where its address says. nabd-rs resolves the name itself, checks each of its addresses (IPv4 and IPv6), then starts `curl` on those addresses only (`--resolve`); it follows the redirections itself, five at most, checked the same way. Never the rabbit itself (loopback, link-local addresses, the addresses of its interfaces); the home network only if the starting address says so: an IP address that is not public, or a name of the house, without a dot or ending with `.local`, `.lan`, `.home`, `.home.arpa`, `.internal` or `.localdomain`. A name of the Internet leads to the Internet only, even resolved again later ("DNS rebinding"). A sound asked on the Unix socket of the third-party services never leads to the house, even with an address of the house: nabd-rs judges by the socket the connection came by, and every program on that socket, a recognised third-party service or not, counts as a third-party application (nabz 1.21). A refused address makes the sound fail (`SoundError`, like a sound not found).

`choreography` can be:
- a list of resources pointing to choreographies, with the same mechanism as sounds, in the `choreographies` directories of the various applications.
- `"urn:x-chor:streaming"` for the streaming choreography with a random palette.
- `"urn:x-chor:streaming:N"` for the streaming choreography with palette N.
- `"data:application/x-nabaztag-mtl-choreography;base64,<BASE64>"` for a choreography supplied in Base64

The choreography is played while the various audio files of the list are played and is interrupted at the end of the audio.
If no sound is played, the choreography is played to the end.
If the same choreography is given for the different sequences, it is not interrupted.

Specific to nabd-rs (nabz 1.13), three optional slots of an item, for the long sounds read at an
address (the chapters of the [audio books](docs/en/livres-audio.md)):

- `"start"`: a number of seconds; the first sound of the item starts there. The decoder goes there
  by reading the frames from the start without decoding them (symphonia's accurate seek): exact
  whatever the bit rate, from a file as from a stream. Past the end, the sound plays nothing and
  counts as played. Less than 0, or anything but a number: 0.
- `"cache"`: `true` keeps the sounds of the item read at an address in the cache of nabd-rs
  (`/var/cache/nabz/livres/`). curl writes the sound into a file while the decoder reads it: it
  plays at once, as a stream, but the download gets ahead. Cut (the Wi-Fi), it resumes where it
  stopped (`curl -C`), six tries in a row without receiving anything, 10 seconds apart; beyond,
  the sound stops with the `SoundError` error. A sound already complete in the cache is read as a
  file.
- `"preload"`: an address (`http://` or `https://`), downloaded into the cache once the sound of
  the item is complete: the next chapter.

The cache holds the sound playing and the one to preload, nothing else: 50 MB at most for both,
and always 100 MB free on the SD card (the rule of the podcasts). Without room, or if the download
fails before its first byte (a chapter too long for the cache), the sound is read as a stream, as
without a cache.

The `"cancelable"` slot is optional. By default, the command is cancelled by a click on the button. If `cancelable` is `false`, the command is not cancelled by the button (the service must handle the button).

### The sounds of a third-party service

The sounds of a third-party service stay on the rabbit: it puts them in `$STATE_DIRECTORY/sons/` (its state folder, its own), then gives them to nabd as `"file:<path>"` in `audio_list`, in a `command` or `message` packet.

- **Only on the Unix socket** `/run/nabd-applis.sock`. When it connects, nabd-rs knows the service at the other end: the process (credentials of the socket) runs in the unit `nabz-appli-<name>.service`, and the state folder of that unit belongs to its user. It then plays only the files of **that** folder: `/var/lib/private/nabz-appli-<name>/sons/`.
- **Everywhere else** (TCP port 10543, a program that is not a third-party service), `file:` is refused as a sound not found.
- `<path>` is relative, made of names (no `..`, no `.`, no empty name). No symbolic link, at any level (the folder `sons` included); a regular file only (no pipe, no device, no folder); 16 MiB at most (a message of a few minutes). Formats: those of the other sounds.
- No alternative: a `file:` resource stands alone (no `;`).
- nabd **opens the file when it plays it**, not when the packet arrives. The service deletes it when it wants, preferably after the answer to the packet (`ok`, `canceled` or `SoundError`). A file gone when its turn comes is not played: the other sounds of the command are, and the answer is the error `SoundError`. Deleted while it plays, it is read to the end (nabd has it open).

## `message` packets

Messages to be broadcast by the rabbit.

Senders: services

- `{"type":"message","request_id":request_id,"signature":signature,"body":body,"expiration":expiration_date,"cancelable":cancelable}`

The `"request_id"` slot is optional and is returned in the response.

The `"expiration"` slot is optional and gives the expiration date of the command. The command is played when the rabbit is available (not asleep, not busy doing something else) and if the expiration date has not been reached.

The `"signature"` slot is optional and is of the form:

`{"audio":audio_list,"choreography":choreography}`

The `"body"` slot is required and is a __[__ list __]__ of items of the form:

`{"audio":audio_list,"choreography":choreography}`

The `"audio"` and `"choreography"` slots are optional.

`audio_list` is a __[__ list __]__ of sounds to play, as for `"command"` packets.
`choreography` is a choreography, as for `"command"` packets. However, if no choreography is given, the streaming choreography is used.

The signature is played first, followed by the body of the message, then the signature is played again.

The `"cancelable"` slot is optional. By default, the command is cancelled by a click on the button. If `cancelable` is `false`, the command is not cancelled by the button (the service must handle the button).

## `cancel` packets

Cancels a command being executed (or scheduled).

Senders: services

- `{"type":"cancel","request_id":request_id}`

The `"request_id"` slot is required and matches the `"request_id"` slot of the command sent earlier. Only works for commands and messages, not for other packets.

## `stop` packets

nabz: stops what the rabbit is playing, as a click on its head does (the Stop button of the
Rabbit page of the web interface).

Senders: services

- `{"type":"stop","request_id":request_id}`

The current command or message is cancelled, with the abort sound, if it is cancelable and no
service in interactive mode takes the button (see [`button_event` packets](#button_event-packets));
its sender then gets the `"canceled"` status. Unlike a click, nothing is broadcast to the services:
`stop` never wakes the rabbit nor reaches a service.

Answers:

- `{"type":"response","request_id":request_id,"status":"ok"}`: stopped;
- `{"type":"response","request_id":request_id,"status":"error","class":"NotPlaying","message":message}`:
  nothing is playing;
- `{"type":"response","request_id":request_id,"status":"error","class":"NotCancelable","message":message}`:
  a click would not stop it either (not cancelable, or the button goes to an interactive service);
  it goes on.

## `wakeup` packets

Wakes the rabbit up.

Senders: services

- `{"type":"wakeup","request_id":request_id}`

The `"request_id"` slot is optional and is returned in the response.

## `sleep` packets

Puts the rabbit to sleep. The rabbit falls asleep as soon as all commands have been executed and it is in `"idle"` mode.

Senders: services

- `{"type":"sleep","request_id":request_id}`

The `"request_id"` slot is optional and is returned in the response.

## `mode` packets

Senders: services

Changes the mode for a given service.

- `{"type":"mode","request_id":request_id,"mode":mode,"events":events}`

The `"mode"` slot can be:
- `"idle"`
- `"interactive"`

The `"events"` slot, optional, is a list with:
- `"asr/*"`
- `"button"`
- `"ears"`
- `"gesture"` (specific to nabd-rs, see [`gesture_event` packets](#gesture_event-packets))
- `"rfid/*"`

For `"idle"` mode, if `"events"` is not given, it is equivalent to the empty list: the service receives no events. If `"asr/*"`, `"button"`, `"ears"`, `"gesture"` or `"rfid/*"` are given, the service receives the corresponding events when the rabbit is awake and not in `"interactive"` mode with another service. By default, the mode is `"idle"`, with no events.

In `"interactive"` mode, the service takes control of the rabbit and receives the given events. The rabbit stops displaying the infos. Only one service can be in interactive mode. If `"events"` is not given: `"ears"` and `"button"`. The other services do not receive events, the rabbit does not play commands and does not fall asleep. Interactive mode ends when the service sends a `"mode"` packet with the `"idle"` mode (or when the connection is lost).

## `asr_event` packets

Sender: nabd

Tells the services that a voice command has been understood.

The "nlu" slot contains the details of the understood command, from the NLU engine.
In particular, the "intent" slot contains the detected intent.

`{"type": "asr_event", "nlu": {"intent": intent}, "time": time}`

The event goes to the services subscribed to `"asr/<app>"`, where `<app>` is the prefix of the intent
(`"asr/nabweatherd"` for `"nabweatherd/forecast"`), and to `"asr/*"`.

With nabd-rs, recognition is the keyword recognition of `nabz-kws` (see
`nabz-rs/kws/README.en.md`), when it is installed: button held for 2 s (`hold`) while the rabbit is
in the `"idle"` state, `"recording"` state, purple nose, `asr/listen.mp3` sound, listening until
the button is released (5 s at most), `asr/acquired.mp3` sound, then the event, or the
`asr/failed/*.mp3` sound if nothing is understood. While listening, `hold` and `up` are not sent as
`button_event`. Without `nabz-kws`, `hold` remains a `button_event`. The intents:

| Keyword | `nlu` |
|---|---|
| "dis-moi" (tell me) | `{"intent": "nab8balld/8ball"}` |
| "dodo" (sleep) | `{"intent": "nabclockd/sleep"}` |
| "heure" (time) | `{"intent": "nabclockd/clock"}` |
| "météo" (weather) | `{"intent": "nabweatherd/forecast", "date": "2026-11-29T00:00:00+01:00"}` (today) |
| "météo demain" (weather tomorrow) | `{"intent": "nabweatherd/forecast", "date": …}` (tomorrow, at midnight) |
| "pollution" | `{"intent": "nabairqualityd/forecast"}` |
| "radio" | `{"intent": "nabradio/play"}` (specific to nabz: the first radio of the list; without a radio, the failure sound) |
| "surprise" | `{"intent": "nabsurprised/surprise"}` |
| "tai chi" | `{"intent": "nabtaichid/taichi"}` |

## `ears_event` packets

Sender: nabd

Tells the services that the ears have been moved.
In `"idle"` mode, nabd computes the position by running a detection and sends it to the services (for ear pairing).
The packet then has this form:
- `{"type":"ears_event","left":ear_left,"right":ear_right}`

In `"interactive"` mode, nabd sends an `ear_event` packet to the interactive service (see below).

## `ear_event` packets

Sender: nabd

In `"interactive"` mode, tells the interactive service that an ear has moved (if it asks for `"ears"` events).

- `{"type":"ear_event","ear":ear}`

The `"ear"` slot is `"left"` or `"right"`.

## `button_event` packets

Sender: nabd

Tells the services that the button has been pressed. Sent to the services that ask for this type of event (`"idle"`/`"interactive"` mode).

- `{"type":"button_event","event":event}`

The `"event"` slot can be:
- `"down"`
- `"up"`
- `"click"`
- `"double_click"`
- `"hold"` (button held for 2 s)
- `"click_and_hold"`

A triple click turns the rabbit off: it is not broadcast to the services. Outside interactive mode on the button, a click cancels the current command if it is cancelable, and is then not broadcast either.

## `gesture_event` packets

Sender: nabd (specific to nabd-rs)

Tells the services that the rabbit was tilted or tapped: a gesture of the accelerometer of the
TagTagTag board (a LIS3DH). Sent to the services that ask for `"gesture"` events (`"idle"` /
`"interactive"` mode). As an exception, `"gesture"` must always be asked for: a service that does
not ask for it gets none, in interactive mode too when `"events"` is not given. Nothing is sent
while the rabbit sleeps, as for the button.

- `{"type":"gesture_event","gesture":gesture,"time":time}`

The `"gesture"` slot can be:
- `"tilt_left"`, `"tilt_right"`, `"tilt_forward"`, `"tilt_back"`: the rabbit tilted to the left,
  to the right, forward (towards its nose) or back, then set straight again. The gesture counts
  from about 20° (a gentle one goes to about 30°), held from 0.4 s to 6 s: neither a jolt nor a
  rabbit put down askew. The angle is measured from the rest position of the rabbit, learned when
  it stays still for 2 s, less than 25° from the vertical: a rabbit put down a little askew tilts
  and taps like a straight one. A rabbit lying down (on its side, on its back: 60° and more from
  the vertical) sends nothing.
- `"tap"`, `"double_tap"`: a tap on the head or the body of the rabbit, still and standing for
  1 s, or two taps less than 0.6 s apart. They are sent once the gesture is over, 0.8 s after the
  first tap. A press on the button, which shakes the head too, is not a tap: nothing in the 0.8 s
  around it.

These thresholds are those of the default setting, the "normal" sensitivity. Since nabz 1.14, the
Gestures section of the Rabbit page chooses a sensitivity for the tilts and one for the taps
(table `nabd_gesture_tuning`, read at start and at each `config-update` of the
`"gesture_tuning"` slot): "low", 25° held from 0.6 s to 6 s, and a tap above 500 mg from one
sample to the next (350 mg at "normal"); "high", 15° held from 0.3 s to 7 s, and 300 mg, always
above the jolts of the ears and of the sound (261 mg at most, measured). It may also swap left and
right, for a board mounted the other way: `"tilt_left"` and `"tilt_right"` are then swapped at
the source, for every service. The gestures of the `sim` packet (simulated rabbit) stay those it
names.

After a gesture of the accelerometer, nothing for 1 s. The ears turning and the sounds make no
gesture. Without an accelerometer (a board that has none), no `gesture_event`; the answer to
`gestalt` says so (see below).

Since nabz 1.12, nabd-rs itself also does the action chosen for a gesture in the Gestures section of
the Rabbit page (table `nabd_gesture`, read at start and at each `config-update` of the `"gestures"`
slot): after the `gesture_event`, it sends the `asr_event` of the voice command of the chosen word
(`"heure"`, `"meteo"`, `"meteo_demain"`, `"pollution"`, `"radio"`, `"surprise"`, `"taichi"`,
`"dodo"`, `"dis_moi"`: `nabclient::gestures::ACTIONS`), the same one, with the same `"time"` as the
gesture, to the services that ask for `"asr/<app>"`. The action `"climate"` is not a voice command:
its `asr_event` has the intent `"nabz/climate"` (`"asr/nabz"`), and nabz tells the temperature of
the room (see [The sensor of the room](#the-sensor-of-the-room)). The action `"ears_home"` (nabz
1.14) sends nothing to the services: nabd-rs recalibrates the ears itself (as for the packet
[`ears_home`](#ears_home-packets)), with the command `#` of the tagtagtag-ears driver 1.1 (the turn
of start-up, which finds the position again), then puts them back at their idle position; the
packets that come meanwhile wait for the end, and nothing is sent to an older driver
(`/sys/module/tagtagtag_ears/version` absent). Only while the rabbit is idle, as for the voice:
nothing while it plays, listens to a voice command or a service is interactive, and nothing is
queued. After an action, the gestures do none for 5 s (a gesture made again because the answer is
slow to come does not do it twice); their `gesture_event` is sent all the same. At first, no gesture
has an action.

## `time` field of events

The `ears_event`, `ear_event`, `button_event`, `gesture_event` and `rfid_event` packets also carry a `"time"` slot: the time of the event, in seconds since 1 January 1970 (UTC), with a fractional part.

## `rfid_event` packets

Sender: nabd

Tells the services that an NFC tag has been detected or removed. Sent to the services that ask for this type of event (`"idle"`/`"interactive"` mode).

- `{"type":"rfid_event", "tech":tech, "uid":uid, "event":event}`

The `"event"` slot can be:
- `"detected"`
- `"removed"`

If `"detected"`, the packet contains additional `"support"` and `"tag_info"` slots describing the tag.

The `"support"` slot can be:
- `"formatted"`
- `"foreign-data"`
- `"locked"`
- `"empty"`
- `"unknown"`

If `"formatted"`, the packet contains additional `"picture"`, `"app"` and `"data"` slots describing the tag's contents.

Specific to nabd-rs: a tag **remembered by the rabbit** (file `nabtags/etat/tags.json` under
`/opt/nabz/donnees`, written by the NFC tags page, see the `nabtags` crate) carries `"remembered":
true`, and its `"picture"`, `"app"` and `"data"` are those of the file, whatever its
`"support"`, on detection as on removal; they take precedence over what the tag contains. The
event type follows (`rfid/<app>`, or `rfid/*` without `"app"` or `"data"` if the remembered
application is `none`). nabz answers tags of the `nabshutdown` application (number 15, specific
to nabz) with a `shutdown` packet (`reboot` mode if their data is `"reboot"`, `shutdown`
otherwise), except in the minute following its startup. It answers tags of the `nabpodcastd`
application (number 16, specific to nabz) with a `command` packet that plays the latest episode
of the podcast whose number is their data (the podcast's number, its number on the row). nabz
answers a tag whose target is missing (radio removed from the list, webhook without a URL,
choreography not saved, podcast removed or without an episode), whatever the application, with a
`command` packet that plays the failure sound `nabd/abort.wav`.

## `response` packets

Sender: nabd

nabd's response to a packet from a service.

- `{"type":"response","request_id":request_id,"status":"ok"}`
- `{"type":"response","request_id":request_id,"status":"canceled"}`
- `{"type":"response","request_id":request_id,"status":"expired"}`
- `{"type":"response","request_id":request_id,"status":"error","class":class,"message":message}`

The `"ok"` status means that the info has been added, or the command executed, or the mode changed. For a command, this response is sent when the command has finished. Same for the `"sleep"` packet. The `"request_id"` slot, if present, repeats the id given in the request.

The `"canceled"` status means that the user cancelled the command with the button.

Specific to nabd-rs: a `"command"` or `"message"` packet one of whose sounds could not be played
(sound not found, not decodable, decoder or aplay failed) answers
`{"type":"response","request_id":request_id,"status":"error","class":"SoundError","message":"a sound could not be played"}`,
not `"ok"`; `"canceled"` still wins. nabz then does not count a podcast episode as listened to.

Specific to nabd-rs (nabz 1.13): the `"canceled"` and `"error"` (`SoundError`) responses of a
`"command"` or `"message"` packet also say where it stopped, once one of its sounds started:
`"position":{"sound":rank,"seconds":seconds}`. `rank` is that of the sound playing, from 0, in
the order of the sequence (for a message: the signature, the body, the signature), each resource
counted, even one not found; all played, it is their number. `seconds` is the time reached in
that sound, its start (`"start"`) included, to the millisecond: the sound taken by aplay, at
most half a second ahead of what is heard (aplay's buffer).

- `{"type":"response","request_id":request_id,"status":"canceled","position":{"sound":0,"seconds":754.25}}`

Specific to nabd-rs (nabz 1.21): when the failed sound is a sound at an address that `curl` could
not open (before any answer of the server), the `SoundError` response also carries the exit code
of `curl`: `"curl":56` (6 name not found, 7 connection refused, 22 HTTP error, 28 timed out, 35 or
60 secure connection refused, 52 empty answer, 56 connection cut). The interface says it in plain
words; the journal of nabd-rs keeps the code and its meaning. curl gives up connecting to a
stream after 3 seconds (code 28). nabd-rs resolves the name of a stream of a message as soon as the
message starts, while the ears move and the signature plays (the first two names of the message at
most), and gives it up 7 seconds after that start, redirections included (code 6; another stream: 7
seconds after the start of its own resolution). A sound kept in the cache is not resolved ahead: it
waits 15 seconds for its name from the start of its own resolution, then tries again (nabz 1.22).

The `"expired"` status means that the command has expired.

The `"error"` status means a protocol error, or, for the `SoundError` class, a sound that could not be played. `class` and `message` are strings.

Specific to nabd-rs (nabz 1.14): at most **1000 packets** wait their turn in the queue of nabd
(`command`, `message`, `sleep`, interactive `mode`, `test`, `rfid_write` waiting for the rabbit
to be idle). One more packet is refused at once, without being played:
`{"type":"response","request_id":request_id,"status":"error","class":"QueueFull","message":"Too many packets waiting (1000 at most)"}`.
The queue empties as the rabbit plays; a packet sent afterwards is accepted.

## `rfid_write` packets

Used internally to configure RFID tags. After a successful write, nabd-rs
does not announce the tag again (`rfid_event` `"detected"`): it waits for its removal, as
after a read, then sends `"removed"`.

## `gestalt`, `test`, `config-update` and `shutdown` packets

Used internally for communication between the website and nabd.

Specific to nabd-rs: on a Raspberry Pi with the kernel's `rpi_volt` sensor, the answer to
`gestalt` also gives
`"hardware":{…,"supply":{"low_now":low_now,"drops":drops,"last_drop_ago":last_drop_ago,"watched_for":watched_for}}`:
whether the voltage is too low right now (`low_now`, `true` or `false`); the number of voltage
drops seen (`drops`; a drop counts once, however long it lasts, and drops less than about 2 s
apart count as one); how long ago the last one started, in seconds (`last_drop_ago`, `null` if
there was none: a duration, not a date, since the Pi has no clock of its own before the network
sets it); and for how long the supply has been watched, in seconds (`watched_for`: since
nabd-rs started, or found the sensor). The kernel clears the alarm about every 2 s; nabd-rs
reads it every second, on a thread of its own, and so misses almost none (only a reading more
than a second late can). Without a sensor, or while it cannot be read, there is no `"supply"`.
The count starts again with nabd-rs (an upgrade, a reboot); the kernel journal
(`journalctl -k`, "Undervoltage detected!") keeps the earlier drops when the journal is kept
from one boot to the next, as on the nabz image.

Also specific to nabd-rs: `"left_ear_status"` and `"right_ear_status"` (`"ok (position=N)"`,
`"ok (position unknown)"` or `"broken"`, as in pynab) do not wait for the end of a move of the
ears: during a move (an `ears` packet, going to sleep), they give the target position, where the
ear will stop; outside a move, the driver's answer. `"ok (position unknown)"` means that nabd-rs
does not know it: an ear moved by hand, or finding its position again (start-up, homing), never an
ear merely on its way (1.15; before, about 1.5 s of `unknown` after an `ears` packet). The
simulated rabbit (`--simulated`) gives, during a move, the notch the ear is passing.

Also specific to nabd-rs: `"hardware":{…,"accelerometer":accelerometer}`, `null` without an
accelerometer, else `{"gravity":[x,y,z]}`: the gravity the chip sees, averaged over the last
200 ms, in thousandths of g (standing, `y` near -1000), or `{"gravity":null}` while the chip
cannot be read, and always on the simulated rabbit.

Also specific to nabd-rs: `"hardware":{…,"simulated":simulated}`, `true` if nabd-rs runs on the
simulated hardware of a machine without the rabbit's board (Docker, qemu), requested with
`nabd-rs run --simulated` or `NABD_SIMULATED=1`, and `false` otherwise. The simulated rabbit is a
`"2022_NFC"` with no microphone (`"sound_input":false`) and no `"supply"`, whose button, ears, tag
reader (`"rfid":true` if it started) and accelerometer (`{"gravity":null}`) are models: the button
is read like the real one, the ears take the commands and move like the real ones
(`"ok (position=0)"` at first), the reader reads and writes tags like the real one, the
accelerometer sends the gestures it is made to make, and the [`sim`](#sim-packets) packets are the
hand that touches them, puts the tags and makes the gestures. Its sounds are decoded as on the real one, then played without a
sound card, silently, at their pace: a command lasts as long as its sounds, and `SoundError` only
comes from a sound that is missing or cannot be decoded; nabd-rs's log names each sound it starts.
`shutdown` neither halts nor reboots it. On a real rabbit (ears, tag reader, TagTagTag or HiFiBerry
sound card, or a rabbit overlay in the device tree, applied by the firmware even when a driver is
missing), the simulation is refused: nabd-rs logs it as an error and runs on the real hardware, with
`"simulated":false`. Its sensor of the room always measures 30.0 °C and 35 % (see
[The sensor of the room](#the-sensor-of-the-room)).

Also specific to nabd-rs, on every rabbit, real or simulated:
`"hardware":{…,"leds":[{"color":color,"pulse":pulse},…]}`, what nabd-rs has the five LEDs show,
in the order nose, left, center, right, bottom (with no LED strip, as on the simulated rabbit,
nothing lights up). `color` is the colour as `rrggbb`, always six lowercase hexadecimal digits
(a form `info` packets accept), `"000000"` when off; `pulse` is `true` if the LED pulses to that
colour (from black to the colour and back to black, in 4 s), `false` if it shows it steadily.
It is the colour requested, not the one shown at a given moment of the pulse; an `info`
animation, though, changes the colours at each of its steps.

### The sensor of the room

Specific to nabd-rs (nabz 1.12): `"hardware":{…,"climate":climate}`, the temperature and the
humidity of the room, measured once a minute by the sensor of the board (a Si7020 or a Si7021 at
address 0x40 of the I2C bus, looked for at start):

```json
"climate": null                       // no sensor (pynab's nabd: no field)
"climate": {"reading": null}          // a sensor, no measure in the last 3 minutes
"climate": {"reading": {
  "temperature": 20.4, "humidity": 61.0,              // the room, corrected: what is shown
  "board_temperature": 28.1, "board_humidity": 38.45, // the board, raw
  "board_steady_temperature": 28.1,                   // the board without the rabbit's heat (1.14)
  "temperature_offset": -7.7, "humidity_offset": 0.0, // the correction applied
  "settled": true, "age": 23}}                        // settled, age of the measure in seconds
```

The board is warmer than the room: the temperature of the room is the steady temperature of the
board (`board_steady_temperature`) plus `temperature_offset` (°C); the humidity of the room is that of the board, plus `humidity_offset`
(points), worked out again at the temperature of the room with the same dew point (Magnus
formula), bounded to 0–100 %. `temperature_offset` and `humidity_offset` are −7.7 and 0 until
someone corrects them (table `nabd_climate`, Rabbit page, read again at the `config-update` of
the `"climate"` slot). `settled` is `false` for the first 45 minutes after the Pi starts (the
board still warms up: the correction does not hold). The values are rounded to the hundredth. An
absurd measure is dropped: a temperature of the board outside −10 to 70 °C, a frame of zeros. The
simulated rabbit has a sensor that always measures 30.0 °C and 35 % on the board, `settled` being
`true`.

Specific to nabd-rs (nabz 1.14): `board_steady_temperature` sets the heat of the rabbit itself
aside. When it plays a sound, its amplifier warms the sensor (+1.7 °C in 6 minutes of a song,
measured on a rabbit, down again as soon as it stops), while a room does not warm up that fast.
During a sound and the 10 minutes after it, it keeps its last value (a fall goes through);
otherwise, it follows the board, but rises by 0.5 °C a quarter of an hour at most; a fall always
goes through, which brings it back to the board once the rabbit cooled down. For the first 45
minutes, it is the temperature of the board. nabd-rs looks whether a sound plays at each
measure, once a minute. The humidity of the room keeps the water vapour measured (that of the
board at its raw temperature): the heat of the rabbit does not change it. Without this field
(pynab's nabd, nabd-rs before 1.14), it is `board_temperature`.

nabz keeps the history (table `nabd_climate_reading`, a row a minute, the raw values of the
board and its steady temperature, 8 days), tells the temperature when asked (action `"climate"`, button of the Rabbit page)
and, if they are on, the alerts "The air is too dry." or "too humid.". nabz and the Rabbit page
correct the board themselves with the correction of the table: they do not depend on when
nabd-rs read it again.

### The `config-update` packet

The `config-update` packet (`{"type":"config-update","service":"nabd","slot":slot}`) tells nabd
that a setting changed in the database. nabd-rs reads again, depending on `slot`, `"locale"` (the
language), `"heartbeat"` (the colour of the heartbeat, table `nabd_heartbeat`), `"gestures"` (the
actions of the gestures, table `nabd_gesture`, see [`gesture_event`
packets](#gesture_event-packets)), `"climate"` (the correction of the sensor of the room, table
`nabd_climate`, see [The sensor of the room](#the-sensor-of-the-room)) or `"gesture_tuning"` (the
sensitivity of the gestures, table `nabd_gesture_tuning`, see [`gesture_event`
packets](#gesture_event-packets)), then answers `ok`; a setting that cannot be read keeps its
value. It also reads these settings at start, until it can (PostgreSQL may start after it): 5 s
after a failure, then twice as long each time, a minute at most.

## `mic_test`, `mic_apply` and `mic_restore` packets

Specific to nabd-rs: checking and tuning the microphone, for the "Microphone" page of nabweb-rs
(which has access neither to the sound card nor to the mixer settings). See `nabz-rs/kws/README.en.md`,
"Setting the microphone".

Senders: services (nabweb-rs)

- `{"type":"mic_test","request_id":request_id,"step":step}`
- `{"type":"mic_test","request_id":request_id,"step":step,"capture":capture,"boost":boost}`

One take: `"step"` is `"silence"` (3 s) or `"speech"` (4 s). Only if the rabbit is in the
`"idle"` state and no packet is waiting to be played; it goes into the `"recording"` state for the
duration of the take: purple nose, `asr/listen.mp3` beep, recording, then back to `"idle"`
before the response. With `"capture"` (0 to 63) and `"boost"` (0 to 3, both together), these gains
are set for the take only, with mixerd paused (SIGSTOP) since it immediately puts back its
own gains, then gains and mixerd restored as before (even after an error, and mixerd even if
the take is abandoned). Nothing of the recording is kept. The response arrives within 15 s at
most. Responses:

- `{"type":"response","request_id":request_id,"status":"ok","levels":levels,"gains":gains,"channel":channel,"channel_fixed":channel_fixed}`
- `{"type":"response","request_id":request_id,"status":"error","class":"StateError","message":message,"state":state}`
- `{"type":"response","request_id":request_id,"status":"error","class":"MicrophoneError","message":message}`

For example:

```json
{"type":"response","request_id":request_id,"status":"ok",
 "levels":{"seconds":3.0,"channels":[{"offset":0.001,"rms_dbfs":-62.3,"hum":0.85,"peak_dbfs":-30.1,"clipped":0.0,"loudest_dbfs":-61.8}, …]},
 "gains":{"capture":[39,39],"boost":[3,3]},"channel":1,"channel_fixed":false}
```

`"levels"`: the levels of each channel measured by `nabz-kws micro measure --json` (DC offset
as a fraction of full scale, noise after the 100 Hz high-pass filter, fraction of energy below
100 Hz, peak, fraction of clipped samples, level of the loudest second and a half);
`"gains"`: those of the take; `"channel"`: the voice-command channel;
`"channel_fixed"`: `true` if the `NABD_KWS_CHANNEL` variable of nabd-rs.service sets it.

`"StateError"`: the rabbit is not at rest, or packets that arrived during the previous take
(the time, a `sleep`...) are waiting to be played: they go first. `"state"` gives the rabbit's
state (`"idle"` when packets are waiting): the page retries a little later, unless the
rabbit is sleeping (`"asleep"`). `"MicrophoneError"`: a hardware error (microphone busy, arecord or
amixer missing, gains that could not be restored).

- `{"type":"mic_apply","request_id":request_id,"capture":capture,"boost":boost,"channel":channel}`

Keeps a setting: the microphone keys of `/var/lib/tagtagtag-sound/mixer.conf`
(`microphone-enabled`, `input1-base`, `capture-base`) are rewritten, the other lines kept
as they are (copy `mixer.conf.avant-calibration` the first time, empty if there was no
file), `tagtagtag-mixerd` reloads it (SIGUSR1), and the voice-command channel (0 or 1) goes
into `/var/lib/nabz/micro.json`. Responses:

- `{"type":"response","request_id":request_id,"status":"ok","channel_fixed":channel_fixed}`
- `{"type":"response","request_id":request_id,"status":"error","class":class,"message":message}`

`"channel_fixed"`: `true` if `NABD_KWS_CHANNEL` decides the channel whatever `micro.json` says. The
error class is `"MicrophoneError"`, or `"StateError"` (with `"state"`) during a take or a
voice command.

- `{"type":"mic_restore","request_id":request_id}`

Goes back to the setting from before the first `mic_apply`: the microphone keys of `mixer.conf` take
back the values of the copy (removed if it has none), the other lines, such as the speaker
volume, stay as they are; the copy and `micro.json` are removed, mixerd reloads
the file. Responses:

- `{"type":"response","request_id":request_id,"status":"ok","restored":restored}`
- `{"type":"response","request_id":request_id,"status":"error","class":class,"message":message}`

`"restored"` is `false` if there was nothing to restore (no `mic_apply` before: the current
setting is already the original one). The error class is `"MicrophoneError"`, or `"StateError"`
(with `"state"`) during a take or a voice command.

## `song_signature` packets

Specific to nabd-rs: the listening of nabz's "What's this song?" application
([docs/en/morceau.md](docs/en/morceau.md)). nabd-rs records the sound around the rabbit and
computes its **signature** in Shazam's format (the peaks of its spectrum, SongRec's algorithm:
`nabz-rs/nabd-rs/src/signature.rs`); the sound itself never leaves nabd-rs, and nothing of it is
kept.

Senders: services (nabz)

- `{"type":"song_signature","request_id":request_id}`

Only if the rabbit is in the `"idle"` state and no packet is waiting to be played; it goes into
the `"recording"` state for the listening, as for a voice command: purple nose, `asr/listen.mp3`
beep, 10 s recorded on the channel of the voice commands (16 kHz, the NFC reader paused: its field
adds a hum to the microphone), then `asr/acquired.mp3` while the signature is computed, and back
to `"idle"` before the response. The microphone gains are those in place. Responses:

- `{"type":"response","request_id":request_id,"status":"ok","signature":signature,"samplems":samplems,"peaks":peaks}`
- `{"type":"response","request_id":request_id,"status":"error","class":"StateError","message":message,"state":state}`
- `{"type":"response","request_id":request_id,"status":"error","class":"MicrophoneError","message":message}`

`"signature"`: the signature, a `data:audio/vnd.shazam.sig;base64,…` address (a few kilobytes);
`"samplems"`: the length recorded, in milliseconds; `"peaks"`: the number of peaks (0 for a
silence). `"StateError"`: the rabbit is not idle, or packets are waiting (`"state"` is then
`"idle"`), as for `mic_test`. `"MicrophoneError"`: the recording failed (microphone busy, arecord
missing).

## `ears_home` packets

Specific to nabd-rs (nabz 1.20): the recalibration of the ears of the action `"ears_home"` of a
gesture (see [`gesture_event` packets](#gesture_event-packets)), asked by a service; it is the
command `/recaler` of nabz's bots.

Senders: services (nabz)

- `{"type":"ears_home","request_id":request_id}`

Responses, within 2 s (the turn of the ears is not waited for):

- `{"type":"response","request_id":request_id,"status":"ok"}`
- `{"type":"response","request_id":request_id,"status":"error","class":"StateError","message":message,"state":state}`
- `{"type":"response","request_id":request_id,"status":"error","class":"EarsError","message":message}`

`"ok"`: the recalibration starts (or it was already under way), surely: nabd-rs has already taken
the idle lock; LEDs cyan, the command `#` to each ear, then their idle position, as for the gesture.
`"StateError"`: the rabbit is not idle (it sleeps, plays, listens to a voice command, a service is
interactive, or what it was doing does not end within the 2 s); nothing is queued. nabz says to try
again later, or, if `"state"` is `"playing"` (a radio, for example), to stop first what plays with a
press on the head. `"EarsError"`: the ears driver does not take `#` (before tagtagtag-ears 1.1);
nothing is sent to it.

## `tone` packets

The bass and treble of the speaker, applied by nabd-rs to every sound (the WM8960 chip has no
tone control): two shelving filters, around 200 Hz and around 4 kHz, from −6 to +6 dB in whole
decibels; bass and treble both at 0 (the default) leave the sound unchanged. The setting is kept in
`/var/lib/nabz/tone.json` and also applies to the sound playing.

- `{"type":"tone","request_id":request_id}`: the setting in force;
- `{"type":"tone","request_id":request_id,"bass":bass,"treble":treble}`: changes and keeps it.

Answers:

- `{"type":"response","request_id":request_id,"status":"ok","bass":bass,"treble":treble}`
- `{"type":"response","request_id":request_id,"status":"error","class":class,"message":message}`

The error class is `"MalformedPacket"` (a value missing, not whole or outside −6 to 6) or
`"ToneError"` (the file could not be written: nothing is changed).

## `sim` packets

Specific to nabd-rs: a hand on the simulated rabbit (`nabd-rs run --simulated`, see the `gestalt`
packet), to try it without a rabbit. What the hand does takes the same path as on a real rabbit:
the services get the same `button_event`, `ears_event`, `ear_event`, `gesture_event` and
`rfid_event`.

Senders: services, tools (`nabzctl sim`)

- `{"type":"sim","request_id":request_id,"button":button}`

`button` is `"down"` (the button pressed, until `"up"`), `"up"` (released) or `"click"` (pressed
then released). The simulated button is read every 5 ms, like the real one, and its gestures
(`"click"`, `"double_click"`, `"hold"`, `"click_and_hold"`, the triple click) come from the same
state machine, with the same delays. The answer comes once each change has lasted, at least
100 ms pressed and 20 ms released, so that two `"click"` in a row on a
connection make a double click, three a triple click, and `"down"` followed by `"up"` more than
2 s later a `"hold"`, sent once the 2 s have passed. The button is the same for all connections:
the last change wins.

The triple click shuts the rabbit down, as on a real one: the simulated rabbit, which `shutdown`
does not halt, then runs no more commands but nabd-rs still answers packets; restart nabd-rs.

- `{"type":"sim","request_id":request_id,"ear":ear,"position":position}`

The ear `ear` (`"left"` or `"right"`) turned by hand to `position` (0 to 16). As with the real
driver, its position becomes unknown (`"ok (position unknown)"` in `gestalt`). In interactive
mode, the service gets `ear_event` and nabd-rs does not look for the position. Otherwise nabd-rs,
0.5 s later, looks for it: the ear turns forward until it passes the gap of the encoder (the space
between holes 13 and 14, as wide as 4 holes), where the position is known again, then back to its
position, a turn at most (about 4 s). nabd-rs keeps the positions found and sends them to the
services in an `ears_event`, unless the rabbit is asleep: it then looks for them and keeps them
without sending anything.

A move of the ear to a position (the driver's `go`: `ears` packet, choreographies that go to a
position) from an unknown position also starts with this search, in its direction: forward, as
above; backward, the ear turns backward until it passes the gap, from 14 to 13. It then goes to
the position asked the same way if that is 9 holes away at most, the other way otherwise. A move
by a number of holes (the driver's `move`) keeps the position unknown. The driver sees no hand
while the ear turns: the hand waits for the end of the move under way, and the answer comes
after.

- `{"type":"sim","request_id":request_id,"tag":{"tech":tech,"uid":uid}}`
- `{"type":"sim","request_id":request_id,"tag":null}`

A tag put on the nose, in place of the one there (taken off), or the tag taken off (`null`).
`tech` is `"st25tb"` (a ztamp of the Nabaztag) or `"iso14443a_t2t"` (an NFC sticker, an
NTAG213), `uid` is the UID as in `rfid_event` and `rfid_write` (8 bytes for `"st25tb"`, 4, 7 or
10 for `"iso14443a_t2t"`, in hexadecimal, `:` optional). The tag is put as it was last taken off
(written meanwhile: the reader keeps the last 16 tags taken off), blank the first time: an erased
ST25TB, an NDEF-formatted T2T with no message, none locked. To program a tag, `rfid_write` writes
it on the nose, then it is taken off and put back: it comes back written. Putting back the tag
already on the nose lifts it: it is reported `"removed"` then `"detected"` (nothing during a pause,
see below). An ST25TB is read only if pynab knows its model from its UID (the UID of an SRI512
starts with `d0:02:18` to `d0:02:1b`), otherwise it is reported `"unknown"` without being read.

The simulated reader follows the same procedure as the real one, without the radio. The answer
comes at once, the `rfid_event` follows (in no guaranteed order between the two): `"detected"`,
with the decoding of the real reader (`support`, `app`, `data`, `picture`, `tag_info`: `model`
for an ST25TB, `sak` for a T2T, and `ndef` if it holds records), then `"removed"` when the tag is taken off. An `rfid_write` writes the tag on the nose if it
is the one asked (same `tech`, same `uid`), with no new `"detected"`: the reader waits for its
removal. Without that tag on the nose, it waits until the tag is put on or the delay of
`rfid_write` has passed (`"timeout"`), and discovers nothing else meanwhile, like the real one.
During a pause of the reader (a voice command, a take of the microphone check), nothing is read,
reported or written; when it resumes, the reader sees what changed: the tag followed and still
there is not reported again, a tag gone is reported `"removed"`, a tag put on meanwhile
`"detected"`.

- `{"type":"sim","request_id":request_id,"gesture":gesture}`

A gesture of the accelerometer (see [`gesture_event` packets](#gesture_event-packets)): `gesture`
is `"tilt_left"`, `"tilt_right"`, `"tilt_forward"`, `"tilt_back"`, `"tap"` or `"double_tap"`. The
gesture is sent to the services as one of the real chip, unless the rabbit sleeps.

Answers:

- `{"type":"response","request_id":request_id,"status":"ok"}`
- `{"type":"response","request_id":request_id,"status":"error","class":class,"message":message}`

The error class is `"NotSimulated"` on a rabbit that is not simulated (it refuses every `sim`
packet), `"ButtonUnavailable"` for a `button` packet if the simulated button could not start
(nabd-rs logged it as an error; the ears and the tag reader can still be used),
`"ReaderUnavailable"` for a `tag` packet if the simulated reader could not start (nabd-rs logged
it as an error; the button and the ears can still be used), or `"MalformedPacket"`: not exactly
one of `"button"`, `"ear"`, `"tag"` and `"gesture"`, a button other than `"down"`, `"up"` or
`"click"`, an ear other than `"left"` or `"right"`, a position missing, not whole or outside 0 to
16, a `tag` that is neither an object nor `null`, a `tech` other than `"st25tb"` or
`"iso14443a_t2t"`, a `uid` missing, not hexadecimal or of a length the type does not have, a
gesture not in the list above.

## `watch` and `visual` packets

Specific to nabd-rs: watching the rabbit (its LEDs, its ears, its state), so that the "Rabbit"
page of nabweb-rs draws it as it is. Watching does not take control of the rabbit: it never
queries the ears, and changes neither the interactive mode nor which services receive events.

Senders: services (nabweb-rs)

- `{"type":"watch","request_id":request_id}`

The connection watches the rabbit until it closes. Responses:

- `{"type":"response","request_id":request_id,"status":"ok"}`
- `{"type":"response","request_id":request_id,"status":"error","class":"TooManyWatchers","message":message}`:
  8 connections watch already; the connection stays an ordinary one.

A second `watch` on the same connection answers `ok` and changes nothing. A watching connection only
watches: any other packet on it gets a `"MalformedPacket"` error ("This connection watches: only
watch packets"), and the watching goes on; commands need another connection. Like every connection,
it also receives the `state` packets, and the events it asked for before watching: the Rabbit page
of nabweb-rs asks for `"gesture"` (`mode` packet) before `watch`, to show the gesture recognised. It
does not count in the `"connections"` of `gestalt`. An older nabd (nabd-rs before 1.11, pynab's
nabd) does not know `watch`: it answers an error (`"MalformedPacket"`, "Packet of unknown type", for
nabd-rs) and sends no `visual`.

Sender: nabd

```json
{"type":"visual","state":"idle","hardware":{
  "simulated":false,"turn_ms":4500,"ears":[{"target":3,"remaining_ms":-400},null],
  "leds":[{"color":"000000","pulse":false},{"color":"000000","pulse":false},
          {"color":"000000","pulse":false},{"color":"000000","pulse":false},
          {"color":"8000ff","pulse":true,"phase_ms":1250}]}}
```

The first `visual` follows the `ok` response. nabd-rs then samples the state every 50 ms and
sends a `visual` when it changed, and the same one at least every 10 s: a connection that has
received nothing for more than 10 s can take nabd as gone. One sample serves every watching
connection, and there is none while no connection watches. As for any service, a connection that
does not read its packets is closed.

`state` is the state of the rabbit, as in the `state` packets. `simulated` is that of `gestalt`.
`leds` follows the order and format of the `"leds"` of `gestalt`; a pulsing LED also gives
`phase_ms`, the time spent in its 4 s cycle (0 to 3999, the cycle starting from black), so that
a drawing pulses in step with it. The same pulse asked again goes on in its cycle.

`ears` gives the ears in the order left, right. Each is `null` if its position is unknown (turned
by hand, until the next detection) or if it is broken, otherwise
`{"target":target,"remaining_ms":remaining_ms}`: `target`, the position where the ear stops (0 to
16), and `remaining_ms`, the estimated time before it is there, in milliseconds, negative if it
turns backward, zero when stopped. The move is estimated from the commands the driver accepted,
each starting from where the previous one stops, a turn lasting `turn_ms` milliseconds (4500 on a
real rabbit, measured on a TagTagTag board; 4000 on the simulated rabbit, whose model gives the
real move). A position reported by the driver replaces the estimate once the estimated move is
over (not before: it may come on the way). From an unknown position, a command to a position (the
driver's `go`) is estimated as a turn that ends at that position, the driver finding the position
first; a command by a number of holes leaves it unknown.
