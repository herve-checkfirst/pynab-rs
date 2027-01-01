**English** · [Français](README.md)

# nabz-rs: the Nabaztag daemons in Rust

Cargo workspace of twenty-two crates:

| Crate | Binary | Role |
|---|---|---|
| `nabz` (root) | `nabz` | The services of the Services page, in a single process. |
| `nabd-rs` | `nabd-rs` | The hardware daemon: LEDs, ears, button, sound, NFC reader, voice commands, and the [nabd protocol](../PROTOCOL.en.md). |
| `kws` | `nabz-kws` | Keyword spotting (tract): training on the server, listening on the rabbit; see [kws/README.en.md](kws/README.en.md). |
| `nabweb-rs` | `nabweb-rs` | The web interface (replacing Django) and the database schema (`nabweb-rs migrate`): see [nabweb-rs/README.en.md](nabweb-rs/README.en.md). |
| `nabz-wifi` | `nabz-wifi` | Wi-Fi, replacing comitup: networks known to NetworkManager, otherwise access point and captive portal; see [nabz-wifi/README.en.md](nabz-wifi/README.en.md). |
| `nabchor` | | The choreographies of the Choreographies page: model, MTL encoding, and the file contract between nabweb-rs (which writes) and nabz (which reads); no I/O. |
| `nabtags` | | The NFC tags shared by nabd-rs, nabz and nabweb-rs: the application table (including `nabchor`, 14, `nabshutdown`, 15, and `nabpodcastd`, 16, specific to nabz), the shutdown mode, the uid, and the tags remembered by the rabbit (file contract between nabweb-rs, which writes, and nabd-rs, which reads); no I/O. |
| `nabclient` | | The client of the nabd protocol (taken out of nabz, which uses it), `Link`, a connection taken up again when nabd restarts, for the third-party applications, `Packets` and `script`, the packets as they are and the files of packets (nabzctl), and `colours`, the rule of the colours of the infos (shared with nabd-rs). |
| `nabzctl` | `nabzctl` | The administration of the rabbit from the command line, in place of pynab_cli: packets of the protocol (through `nabclient`, or from a PC through `ssh -W`), services, logs, volume, backup and restoration (database, folders written by the services, settings); see [docs/en/nabzctl.md](../docs/en/nabzctl.md) and [nabzctl](#nabzctl) below. |
| `nabweb-settings` | | The settings of nabweb-rs that nabzctl shares, without input nor output: paths, database, volume tool. |
| `meteofrance` | | Météo-France for nabz and nabweb-rs: the token, the search of places, answers bounded in size. |
| `nabhttp` | | The bounded reading of an HTTP answer, shared by nabz, nabweb-rs and `meteofrance`: at most so many bytes, a length announced beyond refused before reading, errors without the address. And the address of the rabbit on the Internet, asked of a STUN server (`nabhttp::stun`), shared by nabz (`/etat`) and nabweb-rs (System page). |
| `nablog` | | The lines of the journal of each daemon (nabz, nabd-rs, nabweb-rs, nabz-wifi, nabz-bt, the applications): the level at the head, with neither date nor colour, and, towards journald, the syslog priority of the line (`<3>`, `<4>`…): see [The logs](../docs/en/dev/architecture.md#the-logs). |
| `applis/sudoku` | `nabz-sudoku` | The [Sudoku](../docs/en/sudoku.md), first [third-party application](../docs/en/applications-tierces.md): generator and solver written for nabz, embedded web page, the rabbit plays along. |
| `exemples/clignote` | `nabz-clignote` | The example service of a [third-party application](../docs/en/applications-tierces.md#publishing-an-application) installed from an address: stays `idle` and, at a double press on the head, sends a command whose choreography makes the LEDs blink yellow for 3 s (not an info: nabd shows those in turn); its unit, as nabz writes it, in `unites/`; published by `exemples/publier-appli.sh`. |
| `nabz-bt` | `nabz-bt` | The Bluetooth of Welcome home: a small daemon, the only one to touch the chip (Remote Name Request on a raw HCI socket, call timeout 2 s, one question at a time, spaced), started by its socket under a dynamic user with `CAP_NET_RAW` only; `nabz-bt up`, run as root by systemd just before, powers the controller on; see [docs/en/accueil.md](../docs/en/accueil.md). |
| `nabz-piper` | `nabz-piper` | The local voice of the rabbit, without a message server: a text said by a [Piper](https://github.com/OHF-Voice/piper1-gpl) voice (the `.onnx` model computed by [rten](https://github.com/robertknight/rten), in Rust, MIT or Apache), phrase by phrase, into a 16-bit mono WAV. The phonemes come from the `espeak-ng` program (GPLv3, run apart), cut and cleaned as Piper does: the corpus `nabz-piper/corpus` and `test-piper.sh` check it. The text comes in JSON on the standard input, never as an argument; started by nabz at the lowest priority, first killed when memory runs short. |
| `nabpresence` | | The contract of Welcome home, shared by nabz-bt, nabz and nabweb-rs, without input or output: Bluetooth address, protocol of the socket of nabz-bt, settings of the row, states and problems, retention of 24 hours. |
| `nabnm` | | The settings of the connections of NetworkManager, shared by nabz-wifi and nabz (`/journal`, which masks the names of the Wi-Fi networks known), without input or output: names on the bus, name and SSID of a connection, Wi-Fi client or not. |
| `nabvoices` | | The voices prepared in advance (birthday wishes, scheduled messages, phrases of the welcome), shared by nabz, which has them made, and nabweb-rs, which tells whether they are ready, without network: folder, file name taken from the text and the tone, tones, length of the texts, `{prénom}`, cap and rules of the scheduled messages. And the local voice: Piper settings of each tone (the server's), voice of each language (`voix-piper.tsv`: address pinned to a Hugging Face commit, SHA-256, size), estimated computing time, voice ready or not. |
| `nabcadavre` | | The [exquisite corpses](../docs/en/cadavres.md), shared by nabz and nabweb-rs, without input, output nor dependency: the sentences drawn at random (French and English, right agreements, a draw reproducible from its seed), the lists of words (`mots/`, under CC0, annotated for children: nothing living eaten or sold), the family and pet names checked, what nabz and nabweb-rs share of the row (frequency, kinds of sentences, answer to "Say one now"). |
| `hci-sys` | | The four system calls of the raw HCI socket (socket, bind, filter, `HCIDEVUP`) behind a safe interface, for nabz-bt. |
| `ws281x-sys` | | The C LED driver (rpi_ws281x, commit 4b41a83) behind a small facade. With `hci-sys`, the only `unsafe` code. |

Why: each Python daemon weighed 11 to 47 MB (Python, Django, a PostgreSQL connection), and
nabd 157 MB with speech recognition (Kaldi, Snips), out of the Pi Zero's 477 MB. The static
Rust binaries of the daemons (`nabz`, `nabd-rs`) take 2 to 4 MB each; `nabz-kws` is only
loaded during a voice command (10 MB at most, a few seconds). comitup (Python, 18 MB
permanently) is replaced by `nabz-wifi`, which only opens its web portal in access point
mode.

## nabz: the services

- Ours: **nabtelegramd** (Telegram bot), **nabmessagesd** (messages from the message server), the
  **scheduled messages** (`src/scheduled/`, in the Messages row, `nabmessagesd_scheduled` table: see
  `docs/en/messages.md`), the **voices prepared in advance** (`src/messages/prepare.rs`, crate
  `nabvoices`: wishes, scheduled messages, phrases of the welcome, one request to the server at a
  time, 10 an hour and 30 a day at most), **nabbirthdayd** (birthdays), **nabpodcastd** (podcasts,
  pynab #22: `src/podcasts/`, Podcasts row, `nabpodcastd_config` and `nabpodcastd_feed` tables: see
  `docs/en/podcasts.md`; episodes in mp3, AAC, Ogg Vorbis or FLAC, never fetched from the local
  network, tried again after 1, 2, 4... hours on failure; an episode is listened to only if it is
  the one played to the end), **MQTT and Home Assistant** (`src/mqtt/`, MQTT row, `nabmqttd_config`
  table: see `docs/en/mqtt.md`), and **Welcome home** (`src/presence/`, its row,
  `nabpresenced_config`, `nabpresenced_phone` and `nabpresenced_phrase` tables: see
  `docs/en/accueil.md`; nabz asks nabz-bt whether each phone answers, one question at a time, 6 s
  apart, every phone every 60 s ± 15 % whatever its state, gone after 3 misses in a row; a failure
  is never a departure; greeting after the absence set, once the phone back has been seen for 30 s
  without a break, outside quiet hours and with a synchronised clock, never for the first state;
  nothing of a person in the log, no state kept more than 24 h). Telegram and MQTT perform the same
  actions through `src/actions.rs` (sleep, tai chi, mood, dance, weather, podcast, shutdown).
- pynab's: **nabclockd** (bedtime, wake-up, chime), **nabweatherd** (weather),
  **nabairqualityd** (air quality), **nabtaichid** (tai chi), **nabsurprised** (Surprise: moods),
  **nabradio** (Radio row and NFC tags; in 1.16, the favourites and **the directory of the radios
  of the world**: `src/radio_directory.rs`, a copy of the IPRD directory one country at a time,
  once a month, `nabradio_directory_config` and `nabradio_directory` tables, searched by the Find
  a radio page: see `docs/en/radios.md`), **nabwebhook** and **nabiftttd** (NFC tags),
  **nab8balld** (Magic 8 Ball),
  **nabbookd** (interactive books, with bookmarks: a book left unfinished resumes at the start
  of its chapter, table `nabbookd_bookmark` per book and voice of 64 characters at most, pynab
  #121; no bookmark at chapter 1, a bookmark beyond the last chapter is forgotten),
  **nabmastodond** (rabbit marriage via Mastodon).
- Nostr in the core (`src/nostr_hub/`: one connection to the relays shared by the services, the
  key of the rabbit, the check of the messages received, NIP-17 and NIP-04) and its first
  service, the **Warren** (`src/warren/`, Warren row, tables `nabwarrend_*`); then, since 1.7,
  **the people allowed** in the Warren row (`src/people/`), who command the rabbit by private
  messages with the commands of Telegram (`src/commands/`, shared by both), and the doorbell of
  the message server: see `docs/en/nostr.md` and `docs/en/garenne.md`.

nabz plays the choreographies composed in the Choreographies page of nabweb-rs
(`nabz-rs/src/choreographies.rs`, on the shared `nabchor` library): it reads
`/opt/nabz/donnees/nabchor/etat/usages.json` at play time and replaces the usual choreography of
messages, birthdays, chime, wake-up, bedtime, moods and tai chi with the chosen one (looped with
a sound), plays the one of an NFC tag of the `nabchor` application (number 14, specific to nabz,
known to nabd-rs) and those of `/danse` (Telegram) and Home Assistant (MQTT). See
`docs/en/choregraphies.md`. Tags of the `nabshutdown` application (number 15) shut down or
reboot the rabbit, except within the minute following nabz's start (a tag left on the nose does
not make the rabbit reboot in a loop). Those of `nabpodcastd` (number 16) play the latest
episode of the podcast whose number they hold (its number on the row); any tag whose target is
missing plays the failure sound `nabd/abort.wav`. nabz subscribes to all tags (`rfid/*`): in
0.1.1, `nabchor` tags did not reach it.

The interactive services (Magic 8 Ball, books) and Mastodon (which only listens to the ears
when married) each have their own connection to nabd, as in Python: switching to interactive
mode never changes the other services' subscriptions.

What does not change compared to pynab:

- The **settings rows** are pynab's, ported into nabweb-rs. `nabz` reads and writes the
  **same PostgreSQL tables** (`nabtelegramd_config`, …), through the local socket
  (`/var/run/postgresql`, user `pynab`).
- Reloading: nabweb-rs sends SIGUSR1 to the main process of `nabz.service`
  (`systemctl kill`, via sudo); `nabz` then rereads the configuration of all its services. The
  signal handler is installed right at startup.
- The services' Python tests served as the specification: they are ported to Rust.

Intended differences: tomorrow's weather announces tomorrow's maximum temperature (pynab gave
today's); tai chi and Surprise are scheduled at startup even with no stored date; aqicn.org is
queried over HTTPS; the Magic 8 Ball gives control back after 10 s if the button is not
released; the bot's `/dormir` and `/reveiller` override the clock's schedule, like the sleep
tag; the radio responds to the voice command "radio" (`nabradio/play`, absent from pynab) by
playing the first radio of the list (Radio row of the Services page: a favourite first), and plays the failure
sound when there is none. Weather (pynab #371, #442, #292): an unknown sky description falls back to the
Météo-France pictogram (`p14bisj`…), otherwise the day and temperature are spoken without the
sky; rain within the hour is only requested if `position.rain_product_available` is 1; a
forecast that could not be downloaded is announced (`no-data-error.mp3`).

Time zone: the one in `/etc/timezone`, like nabclockd; the system time zone database first,
the one embedded by jiff as a fallback (daylight saving changes always correct).

## nabd-rs: the hardware

Same protocol as pynab's nabd (packets `info`, `ears`, `command`, `message`, `cancel`,
`wakeup`, `sleep`, `mode`, `gestalt`, `config-update`, `test`, `rfid_write`, `shutdown`), same
queue and same states, choreographies (MTL and streaming), reading and writing of ST25TB and
NTAG tags (T2T, NDEF).

- **LEDs**: `ws281x-sys` (GPIO 13, DMA 12), cleanly released on shutdown.
- **Sound**: mp3, wav, AAC-LC (m4a or ADTS, of MPEG-4 or MPEG-2), Ogg Vorbis (including the
  chained Ogg streams of radios), Opus and FLAC, decoded by symphonia (Rust; symphonia-opus for
  Opus), played by `aplay` on the `tagtagtagsound` card; no ALAC; HE-AAC is played without its
  SBR part (muffled sound, right duration). Decoding runs in a child process, nabd-rs itself (`nabd-rs decode`, hidden,
  internal), as `nobody`, with `no_new_privs` and an address space limited to 48 MiB; nabd-rs
  opens the file and gives it on the child's standard input. Radios go through `curl`, also as
  `nobody`. A panic or a forged file ends that sound only (module `nabd-rs/src/hw/sound.rs`).
  Bass and treble can be set for every sound (`tone` packet): two shelving filters, at 200 Hz
  and 4 kHz, from −6 to +6 dB, kept in `/var/lib/nabz/tone.json` (path via `NABD_TONE_FILE`);
  see `nabd-rs/src/tone.rs`.
- **Button**: GPIO 17 read every 5 ms (the GPIO driver's edge events lose presses on the Pi
  Zero).
- **NFC**: `/dev/nfc0`, pynfcdev's nfcdev protocol, ported. The NFC reader of the 2022 cards
  is paused while listening and during a microphone take (pynab #413); it starts again right
  after.
- **RFID** (2019 cards): `/dev/rfid0`, protocol of the cr14 driver (pynab: `nabd/rfid_dev.py`),
  when `/dev/nfc0` does not exist. The CR14 reads ST25TB/SRI tags only (the ztamps): the same
  `rfid_event` events, the same writing (`rfid_write`, technology `st25tb`), the same pause as
  the NFC reader. A tag is removed after 2 s without seeing it (the driver polls every
  0.51 s); a tag taken off before it was read is only reported removed, as in pynab. Module
  `nabd-rs/src/nfc/cr14.rs`, not yet tried on a rabbit.
- **Tag writing** (`rfid_write`, both readers): `timeout` shortened to 30 s at most, four
  writes waiting at most (the next one answers `NFCWriteError`).
- **Voice commands**: button held while idle, `arecord` on the same card, recognition by
  `nabz-kws listen` in a separate process, then `asr_event` to the services (`asr/<app>`).
  Only if `nabz-kws` and its model are installed (otherwise `hold` remains a `button_event`);
  paths, threshold and microphone channel via `NABD_KWS`, `NABD_KWS_MODEL`, `NABD_KWS_CLASSES`,
  `NABD_KWS_THRESHOLD`, `NABD_KWS_CHANNEL`. See [kws/README.en.md](kws/README.en.md) (table of
  variables).
- **Microphone**: for the "Microphone" page of nabweb-rs, recordings (`mic_test`: amixer for
  the duration of the recording, `arecord`, measurement by `nabz-kws micro measure`) and
  setting (`mic_apply`, `mic_restore`: `mixer.conf` of tagtagtag-mixerd, channel in
  `/var/lib/nabz/micro.json`); paths via `NABD_MIXER_CONF`, `NABD_MIXERD_PID`,
  `NABD_MICRO_FILE` (table of variables in [kws/README.en.md](kws/README.en.md)); see also
  its section "Setting the microphone". During a recording, tagtagtag-mixerd is paused
  (SIGSTOP); it resumes at the end of the recording, even an abandoned one, and
  `nabd-rs.service` restarts it when nabd-rs stops (`ExecStopPost`).
- **Songs**: for nabz's "What's this song?" application, a 10 s listening
  (`song_signature`, NFC reader paused) of which nabd-rs only gives back the signature in
  Shazam's format, computed off the loop (`nabd-rs/src/signature.rs`, after SongRec,
  GPL-3.0); the sound never leaves nabd-rs. See [docs/en/morceau.md](../docs/en/morceau.md).

Intended differences: keywords instead of free phrases (Kaldi, Snips); the new intent
`nabradio/play` (the first radio of the list); the failure sound before returning to
idle; choreography palette 7 (outside the list, a crash in Python) is picked at random; a
sleep request queued behind others no longer loops; a triple click shuts the rabbit down even
during a radio; a malformed tag write request gets an error instead of stopping the queue;
ID3v2 tags are skipped before decoding (symphonia failed on those of the radio jingles); a
written tag is not rediscovered: the reader waits for its removal, without announcing it again
(pynab #389, the sleep tag sent the rabbit to sleep as soon as it was written); the LED
breathing follows a cosine in 40 steps of 50 ms, 2 s in each direction (pynab #458: 10
visible linear steps).

`nabd-rs test leds|ears|sound FICHIER|button|nfc` checks the hardware by hand, with nabd
stopped.

`nabd-rs boot start|stop` replaces pynab's nabboot (`nabboot.py`): at boot
(`nabboot.service`), the small green LED of the Raspberry Pi off (`ACT` from kernel 6, `led0` before), five magenta
LEDs, then, if neither `/dev/nfc0` nor `/dev/rfid0` exists, the reader present on the I2C bus
(st25r391x or cr14, read over SMBus at address 0x50) is enabled in `config.txt`
(`/boot/firmware/config.txt` if it exists, Trixie, otherwise `/boot/config.txt`, Raspbian 11) and the
rabbit reboots (blue LEDs); at shutdown (`nabboot.shutdown`, run by systemd-shutdown), LEDs
off. A nabd-rs subcommand rather than one more binary: same LED driver (`ws281x-sys`), same
settings, nothing more to install. Intended difference: when the reader's `dtoverlay=` line is
missing, the other one is also commented out (pynab left both active until a second reboot).

## Languages

The code, its comments and its logs are in English. The documentation is in French (the
reference) and in English (`*.en.md`, `docs/en/`); the scripts and the systemd units in French.

## Building

Everything happens in Docker on the server, nothing is installed: image
`ghcr.io/rust-cross/rust-musl-cross:arm-musleabihf`, pinned by digest. Without
`--workspace`, cargo only handles the root crate (`nabz`).

Every Docker image of the scripts is pinned by digest in a single file,
[epingles.sh](epingles.sh) (`IMAGE_RUST` for this one), read by the scripts and by
`dev/compose.yaml`. The copies left where it cannot be read (`paquet/github-release.yml`, the
two workflows of the forge's CI, nabz-voix's Dockerfile) are **to be changed with it**: the `epingles` step of `batterie.sh` checks that every digest of the
repository is one of its own, and that no image is taken without a digest.

```sh
./build.sh                                              # ARMv6 binaries (nabz, nabd-rs, nabz-kws, nabz-wifi…): target/arm-unknown-linux-musleabihf/release/
./build.sh test --workspace --target x86_64-unknown-linux-gnu
./build.sh clippy --workspace --all-targets --target arm-unknown-linux-musleabihf -- -D warnings
./build.sh fmt --all
./test-armv6.sh                                         # ARMv6 binaries under qemu-arm -cpu arm1176
nabweb-rs/test-web.sh                                   # nabweb-rs with PostgreSQL 17, 15 and 13
nabzctl/test-sauvegarde.sh                              # backup and restoration, 17, 15, 13
./test-garenne.sh                                       # the Warren: three rabbits on a local Nostr relay
paquet/test-paquet.sh && paquet/test-systemd.sh         # the package, dry, then under a real systemd
```

The images of PostgreSQL (17, that of the SD card image under Trixie; 15; 13, that of the
rabbit under Raspbian 11), in `epingles.sh` too: their psql must know `\restrict` (13.22, 15.14
and 17.6 at least), with which nabzctl opens a restoration.

`test-armv6.sh` runs the binaries under emulation of the Pi Zero's processor (ARMv6, no
NEON): startup, Argon2 password, login to nabweb-rs, TLS handshake (ring) against a local
server, and the drawing of hard grids by `nabz-sudoku` (average time shown). An ARMv7
instruction stops the program there. The CI runs it after the ARMv6 build.

The Pi Zero W is **ARMv6**: the target is `arm-unknown-linux-musleabihf` (static binary, no
dependency on the rabbit's glibc). An ARMv7 binary (`armv7-…`, the target of tutorials for
Pi 3/4) crashes on it with "Illegal instruction". TLS: rustls (no OpenSSL to build).

Test names: one language per file, that of the tests already there (French or English); a test
of nabz that needs PostgreSQL has `postgres` in its name: `nabweb-rs/test-web.sh` picks them so.

Testing the `nabd-rs` protocol without hardware, on the server (port 10543 free):

```sh
./build.sh build -p nabd-rs --target x86_64-unknown-linux-gnu
target/x86_64-unknown-linux-gnu/debug/nabd-rs run --pidfile /tmp/nabd.pid &
python3 nabd-rs/tests/protocole.py
```

Logs: `RUST_LOG` sets those of `nabz` and `nabd-rs` (`tracing` syntax, for example `debug` or
`nabd_rs=debug`; `info` by default), to be placed in the unit (`Environment=`) or on the
command line.

## nabzctl

What [docs/en/nabzctl.md](../docs/en/nabzctl.md) does not tell the owner of the rabbit: the format
of the archive, the steps of the restoration and what protects them, the tests.

**The archive** (`nabzctl/src/archive.rs`): a tar with GNU headers (a long name in a
`././@LongLink` member), compressed with gzip, holding regular files only:
`database/pynab.sql` (the `pg_dump` as SQL, without owners nor privileges),
`data/<folder>/…` (the folders written by the services, `WRITTEN_FOLDERS`, each file with its
permissions, 0755 at most), `settings/<name>` (the settings, `SETTINGS`), and last
`manifest.json`: format (`nabzctl-backup`, version 1), version of nabz, date (UTC, RFC 3339),
folders saved, size and SHA-256 of every file. When read, in raw mode: long name bounded
(4 KiB), PAX header, link, folder or device refused, path checked (neither absolute, nor `..`,
nor `.`, nor control character, 16 levels at most under a known folder), text from the archive
sanitised before it is shown, decompressed size bounded. `WRITTEN_FOLDERS` is the copy of the
folders that the end of `installer-paquet.sh` creates with another owner than root; the test
`dossiers_ecrits_de_l_installation` compares them, and compares those of nabz with the
`ReadWritePaths` of `nabz.service`.

**The restoration** (`restore.rs`, `database.rs`, `files.rs`), in this order:

1. lock of `nabz-upgrade` (`/run/nabz-upgrade.lock`, 0600, non-blocking `flock`: 20 tries
   50 ms apart, one second in all, then exit code 75; `upgrade_lock` of `system.rs`, the same as
   `nabzctl backup`); source refused if another
   user than root can change it; first reading, whole (sums, paths, content of the settings:
   Argon2 hash, JSON, `key: value` or `key = value` lines; SQL filtered), bounded by the free
   space of the disks; version of nabz compared with that of the rabbit; free space;
2. recovery of an interrupted restoration (see below);
3. from here on, SIGINT, SIGTERM and SIGHUP set a flag instead of killing nabzctl; second
   reading: each folder written beside (`<name>.nabzctl-new`, 0700 while written, each file
   bounded by its size in the manifest), owners set at the end; the dump goes from the archive
   to psql without a copy; then, loaded or not, what it may have set with dynamic SQL is reset
   by the administrator (`ALTER DATABASE … RESET ALL`, connections allowed, `ALTER ROLE pynab
   IN DATABASE … RESET ALL` on `pynab`, `pynab_restore` and `pynab_before_restore`, `ALTER ROLE
   pynab RESET ALL`: pg_dump writes none of them, nor does the installation of nabz or of
   pynab); the services stopped, no connection to `pynab` left; flag set: given up, nothing
   changed;
4. the witness: a random token (16 bytes of `/dev/urandom`) written to
   `/var/lib/nabzctl/restoration` (0600, folders of root alone), synced with its folder; the
   swap, one transaction of the administrator: `COMMENT ON DATABASE pynab_restore IS 'nabzctl:
   restoration not finished <token>'`, `pynab_before_restore` → `pynab_discarded` (nothing is
   dropped before the end: `DROP DATABASE` is no part of a transaction), `pynab` →
   `pynab_before_restore`, `pynab_restore` → `pynab` (refused: nothing changed, the witness and
   what was prepared beside are removed); then each folder and setting (`target` →
   `.nabzctl-old`, or a mark `.nabzctl-absent` if there was none; `.nabzctl-new` → `target`);
   then `nabweb-rs migrate`. A failure: each folder goes back (`target` → `.nabzctl-discard`,
   `.nabzctl-old` → `target`, synced, then `.nabzctl-discard` removed), then the database, then
   the file of the witness;
5. the comment is cleared (connected to the database `postgres`), then the file of the witness
   (the restoration is done), then `pynab_discarded` is dropped, then the old folders are
   removed (renamed `.nabzctl-discard` first) and the services started again.

The witness is not the comment alone: the dump is played by the owner of the databases, who can
write that comment with dynamic SQL (`EXECUTE 'COMMENT ON DATA' || 'BASE …'`); were it enough,
`nabzctl recover` would take the database in service for that of a cut restoration, and drop
it. No service can write the file of root, nor guess its token.

A cut anywhere leaves a state that `nabzctl recover` can finish, in the direction the witness
gives: the file and the same token on `pynab`, a cut after the swap, a complete way back
(services stopped, old folders and settings put back, `pynab` → `pynab_restore` dropped,
`pynab_before_restore` → `pynab`, `pynab_discarded` → `pynab_before_restore`, file removed);
the file alone, a cut before the swap or after the comment was cleared, the leftovers are
removed (in both cases, no folder waits to go back), as is a `pynab_discarded` left by a
restoration done; the comment alone, nothing (said, nothing removed). A witness file that is
not of root alone, or without a token, is refused. A place with a folder above it no longer of
root alone (`check_parents`) is skipped and reported: what is beside could be a link put by a
service; during a way back, the database and the witness then wait (refused, to run again once
the permissions are right). If clearing the witness fails at the end, the old folders stay
beside: `recover` can still go either way. Never "the target exists, so the old one goes"
during a way back. A removal cut leaves
only a `.nabzctl-discard`, never a half-emptied folder under a name that matters.
`renameat2(RENAME_EXCHANGE)` was left aside: between the exchange and the next rename, the old
content would bear the name `.nabzctl-new`, and a recovery could no longer tell which to keep.
`nabzctl-reprise.service` runs `nabzctl recover` at boot, after PostgreSQL and the recovery of
an upgrade, before nabz, nabweb.service and NabBlockly (not before nabweb.socket: a cycle); the
services it starts again are started without waiting (`--no-block`). nabd-rs waits neither for
PostgreSQL nor for the recovery (1.17.0): if it runs when an interrupted restoration must be
undone, `recover` stops it and starts it again, as the others. Its psql is the one of the newest
version of PostgreSQL (`/usr/lib/postgresql/<version>/bin/psql`), not Debian's `/usr/bin/psql`
(pg_wrapper, in Perl: 1.4 s more per call on a Pi Zero W); pg_dump stays Debian's, which follows
the version of the server.

**The SQL**: the administrator of PostgreSQL (psql run as `postgres`) plays only the statements
of nabzctl. The dump is played by a psql connected as the role `pynab`, run as `nabweb` (never
root), opened by `\restrict` and a random key (32 hexadecimal digits, from `/dev/urandom`):
psql then runs none of its own commands. pg_dump runs as `nabweb` too. Both start without the
environment of root: `PATH`, the language (`LANG`, `LANGUAGE`, `LC_*`) and their `PG*` only.
Every program started by nabzctl runs in a session of
its own (`setsid`: no terminal, so no TIOCSTI), found in a fixed `PATH`
(`/usr/sbin:/usr/bin:/sbin:/bin`) whatever the caller's; the database and the role go through
`PGDATABASE` and `PGUSER`, never as arguments. The filter (`database::filter`) follows the
lexicon of psql (strings, identifiers, dollar quotes, comments, over several lines) and judges
whole statements: it drops the statements on a database and the `\connect`, `\restrict` and
`\unrestrict` of pg_dump, refuses any other command of psql (even in the middle of a line), the
changes of role or of session, `set_config` (but the `search_path` of pg_dump), the statements on
roles, the word `DATABASE` anywhere else, a COPY other than `FROM stdin`,
`standard_conforming_strings` other than `on`, in the bodies of functions too; a `$` or an `E'`
right after a number opens a string, as for psql. A safeguard: dynamic SQL (`EXECUTE 'ALTER
DATA' || 'BASE …'`) gets round it; the guarantee comes from the role, `\restrict`, the witness
of root and the reset of the settings.

**The dry run**: `NABZCTL_RACINE` (another folder than `/`) prefixes every path and enables the
variables `NABZCTL_SYSTEMCTL`, `NABZCTL_JOURNALCTL`, `NABZCTL_PSQL`, `NABZCTL_PSQL_OWNER`,
`NABZCTL_PG_DUMP`, `NABZCTL_MIGRATE`, `NABZCTL_COUPURE` (a point where nabzctl kills itself with
SIGKILL) and `NABWEB_*`; without it, they are ignored.

**`--host`**: `ssh -W 127.0.0.1:10543 -- HOST` rather than `ssh -L` (no local port to choose) or
`nc` on the rabbit. The name is checked (letters, digits, `.-_:`, one `@`, never a leading dash),
then given after `--`. ssh stays in the process group of the terminal, so that it can ask for a
password; Ctrl+C reaches it too, and `monitor` does not count a connection lost at the same time
as a failure.

**`volume`**: the `nabz-volume` tool of tagtagtag-mixerd, as the Services page. `mixer.conf` is
not written: nabd-rs writes the microphone there, and two writers would lose each other's
changes.

**The tests**:

- `cargo test -p nabzctl`: the filter (the cases of the review: `SELECT 1; \! id`, `SET  ROLE`,
  `SET` then `ROLE` on two lines, `/**/SET ROLE`, `set_config('role'…)`, `DO $$ … RESET ROLE …
  $$`, COPY in a comment or a string followed by `\!`…), the archive (truncated, damaged,
  hostile paths, links, PAX, name too long, too deep, invalid setting), the services (unit
  absent, `activating`), backup and restoration with a fake PostgreSQL with states
  (`tests/faux/psql`: one database per folder), the recovery under witness, the comment alone
  or of another token (no effect), the swap refused (nothing changes, `pynab_before_restore`
  kept), the version, the lock;
- `nabzctl/tests/coupures.rs`: the binary killed (SIGKILL) once the witness file is written
  (before the swap), after the swap of the databases, between two folders, before migrate,
  during the way back, between clearing the comment and removing the file, before dropping
  `pynab_discarded` (with a database kept by the restoration before, also given back by a way
  back), during the clean-up, then `recover` or a new restoration; a witness comment without a
  file; SIGINT during the preparation (given up), SIGTERM, SIGHUP and SIGINT after the swap
  (normal end);
- `nabzctl/test-sauvegarde.sh`: end to end against PostgreSQL 17 and 15 (rule `peer map=nabz` of
  install.sh, the dump played by the user `nabweb`) and 13 (`trust`, as a rabbit installed with
  pynab), reference database of a pynab rabbit migrated; database, files and settings compared;
  cuts and `recover`; the dump of pynab_cli; a dump trapped with dynamic SQL (a fake witness on
  the database in service, read only, a timeout of one millisecond for `pynab`): settings
  cleared, the fake witness without effect on `recover`;
- `paquet/test-systemd.sh`: `nabzctl-reprise.service` under a real systemd 247, without an
  ordering cycle, done before nabz; on Trixie, the real `nabzctl recover` and its psql;
- nabd-rs replays the 22 files of pynab_cli (resources present, answers, ears, sleep).

Only on the rabbit: the real `systemctl` and accounts `postgres`, `nabweb` and `nabz`, the free
space of the SD card, the time taken on a Pi Zero, Dropbear for `--host`.

## Publishing, deploying, contributing

These parts have left this README for the documentation for contributors,
[docs/en/dev/](../docs/en/dev/README.md):

- [Publishing a release](../docs/en/dev/publier.md): the package (`paquet/`), the update
  (`nabz-upgrade`), nabz-bt and nabz-wifi during the update, release signing;
- [Deploying by hand](../docs/en/dev/deployer-a-la-main.md): the first setup of
  `nabz-upgrade`, the PostgreSQL settings for the Pi Zero, moving from "trust" to "peer", and
  moving a rabbit from pynab to nabz binary by binary ("Deploying");
- [The battery](../docs/en/dev/batterie.md) (`batterie.sh`) and
  [the Docker environment](../docs/en/dev/environnement.md) (`dev/compose.yaml`);
- [Contributing](../CONTRIBUTING.en.md).
