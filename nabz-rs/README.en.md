**English** · [Français](README.md)

# nabz-rs: the Nabaztag daemons in Rust

Cargo workspace of sixteen crates:

| Crate | Binary | Role |
|---|---|---|
| `nabz` (root) | `nabz` | The 18 services (11 from pynab, 7 added), in a single process. |
| `nabd-rs` | `nabd-rs` | The hardware daemon: LEDs, ears, button, sound, NFC reader, voice commands, and the [nabd protocol](../PROTOCOL.en.md). |
| `kws` | `nabz-kws` | Keyword spotting (tract): training on the server, listening on the rabbit; see [kws/README.en.md](kws/README.en.md). |
| `nabweb-rs` | `nabweb-rs` | The web interface (replacing Django) and the database schema (`nabweb-rs migrate`): see [nabweb-rs/README.en.md](nabweb-rs/README.en.md). |
| `nabz-wifi` | `nabz-wifi` | Wi-Fi, replacing comitup: networks known to NetworkManager, otherwise access point and captive portal; see [nabz-wifi/README.en.md](nabz-wifi/README.en.md). |
| `nabchor` | | The choreographies of the Choreographies page: model, MTL encoding, and the file contract between nabweb-rs (which writes) and nabz (which reads); no I/O. |
| `nabtags` | | The NFC tags shared by nabd-rs, nabz and nabweb-rs: the application table (including `nabchor`, 14, `nabshutdown`, 15, and `nabpodcastd`, 16, specific to nabz), the shutdown mode, the uid, and the tags remembered by the rabbit (file contract between nabweb-rs, which writes, and nabd-rs, which reads); no I/O. |
| `nabclient` | | The client of the nabd protocol (taken out of nabz, which uses it), `Link`, a connection taken up again when nabd restarts, for the third-party applications, `Packets` and `script`, the packets as they are and the files of packets (nabzctl), and `colours`, the rule of the colours of the infos (shared with nabd-rs). |
| `nabzctl` | `nabzctl` | The administration of the rabbit from the command line, in place of pynab_cli: packets of the protocol (through `nabclient`, or from a PC through `ssh -W`), services, logs, volume, backup and restoration (database, folders written by the services, settings); see [docs/en/nabzctl.md](../docs/en/nabzctl.md) and [nabzctl](#nabzctl) below. |
| `nabweb-settings` | | The settings of nabweb-rs that nabzctl shares, without input nor output: paths, database, volume tool. |
| `applis/sudoku` | `nabz-sudoku` | The [Sudoku](../docs/en/sudoku.md), first [third-party application](../docs/en/applications-tierces.md): generator and solver written for nabz, embedded web page, the rabbit plays along. |
| `exemples/clignote` | `nabz-clignote` | The example service of a [third-party application](../docs/en/applications-tierces.md#publishing-an-application) installed from an address: stays `idle` and, at a double press on the head, sends a command whose choreography makes the LEDs blink yellow for 3 s (not an info: nabd shows those in turn); its unit, as nabz writes it, in `unites/`; published by `exemples/publier-appli.sh`. |
| `nabz-bt` | `nabz-bt` | The Bluetooth of the welcome by phone: a small daemon, the only one to touch the chip (Remote Name Request on a raw HCI socket, call timeout 2 s, one question at a time, spaced), started by its socket under a dynamic user with `CAP_NET_RAW` only; `nabz-bt up`, run as root by systemd just before, powers the controller on; see [docs/en/accueil.md](../docs/en/accueil.md). |
| `nabpresence` | | The contract of the welcome by phone, shared by nabz-bt, nabz and nabweb-rs, without input or output: Bluetooth address, protocol of the socket of nabz-bt, settings of the row, states and problems, retention of 24 hours. |
| `hci-sys` | | The four system calls of the raw HCI socket (socket, bind, filter, `HCIDEVUP`) behind a safe interface, for nabz-bt. |
| `ws281x-sys` | | The C LED driver (rpi_ws281x, commit 4b41a83) behind a small facade. With `hci-sys`, the only `unsafe` code. |

Why: each Python daemon weighed 11 to 47 MB (Python, Django, a PostgreSQL connection), and
nabd 157 MB with speech recognition (Kaldi, Snips), out of the Pi Zero's 477 MB. The static
Rust binaries of the daemons (`nabz`, `nabd-rs`) take 2 to 4 MB each; `nabz-kws` is only
loaded during a voice command (10 MB at most, a few seconds). comitup (Python, 18 MB
permanently) is replaced by `nabz-wifi`, which only opens its web portal in access point
mode.

## nabz: the services

- Ours: **nabtelegramd** (Telegram bot), **nabmessagesd** (messages from the message server),
  **nabbirthdayd** (birthdays), **nabpodcastd** (podcasts, pynab #22: `src/podcasts/`, Podcasts
  row, `nabpodcastd_config` and `nabpodcastd_feed` tables: see `docs/en/podcasts.md`; episodes
  in mp3, AAC, Ogg Vorbis or FLAC, never fetched from the local network, tried again after 1, 2,
  4... hours on failure; an episode is listened to only if it is the one played to the end),
  **MQTT and Home Assistant** (`src/mqtt/`, MQTT row, `nabmqttd_config` table: see
  `docs/en/mqtt.md`), and **the welcome by phone** (`src/presence/`, its row,
  `nabpresenced_config` and `nabpresenced_phone` tables: see `docs/en/accueil.md`; nabz asks
  nabz-bt whether each phone answers, one question at a time, 6 s apart, every phone every 60 s
  ± 15 % whatever its state, gone after 3 misses in a row; a failure is never a departure;
  greeting after the absence set, outside quiet hours and with a synchronised clock, never for
  the first state; nothing of a person in the log, no state kept more than 24 h). Telegram and
  MQTT perform the same actions through `src/actions.rs` (sleep, tai chi, mood, dance, weather,
  podcast, shutdown).
- pynab's: **nabclockd** (bedtime, wake-up, chime), **nabweatherd** (weather),
  **nabairqualityd** (air quality), **nabtaichid** (tai chi), **nabsurprised** (Surprise: moods),
  **nabradio**, **nabwebhook** and **nabiftttd** (NFC tags), **nab8balld** (Magic 8 Ball),
  **nabbookd** (interactive books, with bookmarks: a book left unfinished resumes at the start
  of its chapter, table `nabbookd_bookmark` per book and voice of 64 characters at most, pynab
  #121; no bookmark at chapter 1, a bookmark beyond the last chapter is forgotten),
  **nabmastodond** (rabbit marriage via Mastodon).
- Nostr in the core (`src/nostr_hub/`: one connection to the relays shared by the services, the
  key of the rabbit, the check of the messages received, NIP-17 and NIP-04) and its first
  service, the **Warren** (`src/warren/`, Warren row, tables `nabwarrend_*`): see
  `docs/en/nostr.md` and `docs/en/garenne.md`.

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
playing the stream of the first radio tag (identifier order), and does nothing without a
stream. Weather (pynab #371, #442, #292): an unknown sky description falls back to the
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
- **Sound**: mp3, wav, AAC-LC (m4a or ADTS), Ogg Vorbis (including the chained Ogg streams of
  radios) and FLAC, decoded by symphonia (Rust), played by `aplay` on the `tagtagtagsound`
  card; no ALAC, no Opus; HE-AAC is played without its SBR part (muffled sound, right
  duration). Decoding runs in a child process, nabd-rs itself (`nabd-rs decode`, hidden,
  internal), as `nobody`, with `no_new_privs` and an address space limited to 48 MiB; nabd-rs
  opens the file and gives it on the child's standard input. Radios go through `curl`, also as
  `nobody`. A panic or a forged file ends that sound only (module `nabd-rs/src/hw/sound.rs`).
- **Button**: GPIO 17 read every 5 ms (the GPIO driver's edge events lose presses on the Pi
  Zero).
- **NFC**: `/dev/nfc0`, pynfcdev's nfcdev protocol, ported.
- **Voice commands**: button held while idle, `arecord` on the same card, recognition by
  `nabz-kws listen` in a separate process, then `asr_event` to the services (`asr/<app>`).
  Only if `nabz-kws` and its model are installed (otherwise `hold` remains a `button_event`);
  paths, threshold and microphone channel via `NABD_KWS`, `NABD_KWS_MODEL`, `NABD_KWS_CLASSES`,
  `NABD_KWS_THRESHOLD`, `NABD_KWS_CHANNEL`. See [kws/README.en.md](kws/README.en.md) (table of
  variables). The NFC reader is not paused while listening.
- **Microphone**: for the "Microphone" page of nabweb-rs, recordings (`mic_test`: amixer for
  the duration of the recording, `arecord`, measurement by `nabz-kws micro measure`) and
  setting (`mic_apply`, `mic_restore`: `mixer.conf` of tagtagtag-mixerd, channel in
  `/var/lib/nabz/micro.json`); paths via `NABD_MIXER_CONF`, `NABD_MIXERD_PID`,
  `NABD_MICRO_FILE` (table of variables in [kws/README.en.md](kws/README.en.md)); see also
  its section "Setting the microphone". During a recording, tagtagtag-mixerd is paused
  (SIGSTOP); it resumes at the end of the recording, even an abandoned one, and
  `nabd-rs.service` restarts it when nabd-rs stops (`ExecStopPost`).

Intended differences: keywords instead of free phrases (Kaldi, Snips); the new intent
`nabradio/play` (the radio of the first radio tag); the failure sound before returning to
idle; choreography palette 7 (outside the list, a crash in Python) is picked at random; a
sleep request queued behind others no longer loops; a triple click shuts the rabbit down even
during a radio; a malformed tag write request gets an error instead of stopping the queue;
ID3v2 tags are skipped before decoding (symphonia failed on those of the radio jingles); a
written tag is not rediscovered: the reader waits for its removal, without announcing it again
(pynab #389, the sleep tag put the rabbit to sleep as soon as it was written); the LED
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

This image's digest is copied into nine files, **to be changed together**:
`build.sh`, `test-armv6.sh`, `nabweb-rs/test-web.sh`, `nabweb-rs/test-bascule.sh`,
`nabz-wifi/test-bascule.sh`, `paquet/test-paquet.sh`, `paquet/github-release.yml`, and the two
workflows of the forge's CI (`ci.yaml` and `release.yaml`).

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
rabbit under Raspbian 11) are pinned by digest in `nabweb-rs/test-web.sh` and
`nabzctl/test-sauvegarde.sh`, **to be changed together**; their psql must know `\restrict`
(13.22, 15.14 and 17.6 at least), with which nabzctl opens a restoration.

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
an upgrade, before nabd-rs, nabz, nabweb.service and NabBlockly (not before nabweb.socket: a
cycle); the services it starts again are started without waiting (`--no-block`).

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
  ordering cycle, done before nabd-rs and nabz;
- nabd-rs replays the 22 files of pynab_cli (resources present, answers, ears, sleep).

Only on the rabbit: the real `systemctl` and accounts `postgres`, `nabweb` and `nabz`, the free
space of the SD card, the time taken on a Pi Zero, Dropbear for `--host`.

## Publishing a release, updating the rabbit

The rabbit updates itself from the published and signed releases of the public repository,
without Python, git or token. The files are in `paquet/` (the SD card image is in `image/`:
see [image/README.en.md](image/README.en.md)):

| File | Role |
|---|---|
| `fabriquer-paquet.sh VERSION` | The archive `nabz-VERSION-armv6.tar.gz` (folder `nabz-VERSION/`: `bin/` the binaries (`nabz-wifi` and `nabzctl` included) and `nabz-upgrade`, `share/nabweb/static`, `share/kws`, `share/nabz-upgrade/signature-versions.pub`, `share/nabz-wifi/` (`bascule.sh` and `nabz-wifi.conf`, the default configuration), `share/applis/resolv.conf` (the public DNS resolvers of the third-party services), `systemd/` the units (`nabz-wifi.service` included, and `nabblockly.service.d/nabz.conf`, the override of NabBlockly's unit for its new folder), `systemd-shutdown/nabboot`, `nginx/nabz`, `applis/` the third-party applications (each folder `nabz-rs/applis/<name>` that has a manifest: manifest and program `nabz-<name>`, their units in `systemd/`), `sbin/` the tools (`nabweb-appli` included, and `nabzctl`, which runs `/opt/nabz/bin/nabzctl`), `sudoers/`, `donnees/` the sounds added since the data archive (`sons-paquet.txt`), the installation scripts, `VERSION`, `SHA256SUMS` of the contents), `nabz-donnees-VERSION.tar.gz` (sounds and choreographies of the repository's `donnees/`, unpacked into `/opt/nabz/donnees` on a new rabbit) and `SHA256SUMS` of both. Reproducible. Fails without the public key (`signature-versions.pub`). The voice command model (`kws/modele/kws-v1.onnx` and `.json`, or the `MODELE_KWS` folder) is optional, as it is absent from the public repository: without it, no `share/kws` in the archive ("paquet sans commandes vocales"), and the update keeps the model already installed on the rabbit. |
| `installer-paquet.sh` | Installs the contents of an unpacked archive: the sudo rules are checked by visudo first, each file is written next to its destination then renamed into place, `VERSION` last; the volume tool `/usr/local/sbin/nabz-volume` (`paquet/nabz-volume`) only if it is missing, the volume rule only if it is owned by root alone; `/etc/nabz-wifi.conf` (600) only if it does not exist yet, never overwritten. Enables `nabz-upgrade-reprise.service` and `nabzctl-reprise.service`, nothing else: neither nabz-wifi nor the third-party applications, which are installed stopped. First, it **moves the data** still in `/opt/pynab` (rabbits up to 0.1.3) to the data directory `/opt/nabz/donnees`: the `sounds`, `choreographies` and `etat` folders of each `nab*/`, and the whole of `nabblockly`, each with `mv` (atomic, permissions kept). Everything is checked before anything is stopped or moved: same file system, no destination already there (nothing is overwritten), folders to move (NabBlockly included) modifiable only by root and the owner of `/opt/pynab`. Root never walks the folders that nabz and nabweb write (received messages, wishes, episodes, `nabchor/`, `nabtags/`). nabz and nabweb (service and socket) are stopped during the move, and NabBlockly too if it is running; nabweb's socket is started again (`--no-block`) when the script exits, whether it succeeded or not, nabz by the caller, and NabBlockly by a transient unit (`systemd-run … flock /run/nabz-upgrade.lock systemctl start --no-block nabblockly.service`) that waits for the end of the upgrade, 0.1.3 rollback included: it then starts from the right folder. Only the absolute links of NabBlockly's release are rewritten (`find -P -xdev … -exec`), and only if some are left; the sounds and choreographies of the services become root's (as root only); a link that leads nowhere, a link left in place of a data folder (never moved) and `/opt/pynab` still written in NabBlockly are reported in the log, without control characters. When run again, it picks up where it stopped. The Python code stays. It also creates the folders written by nabz and nabweb (the only list of the package, which the `ReadWritePaths` of `nabz.service` and the `WRITTEN_FOLDERS` of nabzctl match, compared by a test). `--liste` lists the paths it replaces or creates, and the data to move at their current location (`/opt/pynab/…`), after checking that `/var/backups` has room to copy them (the backup of a `nabz-upgrade` of 0.1.3 or earlier copies them, and its rollback restores them); `--donnees-pynab` lists the live data still in `/opt/pynab` (for `retrait-python.sh`). |
| `nabz-upgrade` | The update (POSIX sh, as root, run by `nabweb-upgrade.service`): latest release via the API (HTTPS only), comparison with `/opt/nabz/VERSION`, download, **signature** of `SHA256SUMS` checked by the installed `nabweb-rs` and public key (`verify-signature`), archive checksum, archive refused if it contains a link, an absolute path or `..`, checksums of the contents, backup of the current version in `/var/backups/nabz-<old>` (readable by root only; the last two are kept; the data directory `/opt/nabz/donnees` is left out, and the rollback never empties it), installation, `nabweb-rs migrate`, restart of nabd-rs then nabz, nabweb stopped (its socket starts it again on demand), `nginx -t` and reload, then, last, nabz-wifi if it is enabled (never a switch from comitup: see below); then 20 s of monitoring (4 checks): nabd-rs, nabz, nabz-wifi if enabled, and `nabweb.socket` must be active at every check, without any automatic restart (`NRestarts`), and a request to `http://127.0.0.1/` through nginx must get an answer. Otherwise, it rolls back to the backup automatically: the data moved by the installation is first moved back to `/opt/pynab` with `mv` (`ramener`), NabBlockly's links rewritten back, and `tar` never writes in `/opt/pynab`. In practice, the upgrade that follows 0.1.3 is run by the `nabz-upgrade` of 0.1.3, which does not know about the move: its backup copies the listed data, and its rollback (which empties `/opt/nabz`) restores that copy; this script only moves data back when, at boot, it resumes an installation cut off after it was itself put in place. A marker (`/var/lib/nabz/upgrade-en-cours`) covers an interrupted installation (power cut, signal): the backup is restored at the next run or at boot (`nabz-upgrade reprendre`, via `nabz-upgrade-reprise.service`). Only one runs at a time (lock `/run/nabz-upgrade.lock`, root's alone, which `nabzctl restore` and `nabzctl backup` take too). Log: `/var/lib/nabz/nabz-upgrade.log` (outside `/var/log`, which DietPi's RAMlog empties every hour; opened in append mode), ending with "Échec à l'étape n : …" after a failure. `nabz-upgrade verifier` (without root) gives the installed version and the latest published one (Upgrade section of the System page). |
| `nabz-upgrade-reprise.service` | At boot (without the default dependencies, which made an ordering cycle with `nabweb.socket`; see `test-systemd.sh`), before nginx, the services (nabz-wifi included), their sockets and NabBlockly: recreates `/var/log/nginx` (DietPi's RAMlog) and restores the backup of an interrupted update. Replaces `nabweb-boot.service`. |
| `signer-version.sh vX.Y.Z` | On the publisher's PC: signs and publishes the CI draft; with `--image`, then signs the SD card image's checksum (see "Release signing"). |
| `signature-versions.pub` | The releases' public key (Ed25519, PEM), shipped in the archive. |
| `test-paquet.sh` | The dry run (Docker): version comparison, reproducible archive, update on a throwaway tree with a fake forge (fake `curl`), fake `systemctl`, `nginx`, `visudo`, `psql` and `nabweb-rs verify-signature` (simulated with OpenSSL 3), and a throwaway signing key: signature missing, from another key or of a modified `SHA256SUMS`, installed `nabweb-rs` too old; refused archives (checksum, truncated, wrong version or folder, link, `..`, http address); rollbacks (services down or looping, silent interface, `migrate`, visudo, `nginx -t`); package without the voice command model (the installed model is kept, rollback included); nabz-wifi (files installed, configuration never overwritten, restarted and checked only if enabled, no switch, rollback with or without a previous configuration); installation killed then resumed; SIGTERM; two updates at once; backup rotation; moving the data from a 0.1.3 rabbit whose `nabz-upgrade` is the 0.1.3 one as released (`essais/nabz-upgrade-0.1.3`): owners, permissions and links kept, NabBlockly's links rewritten, rollback by the old and by the new `nabz-upgrade`, power cut then resume by either, half-done move or rollback finished, destination already full (nothing overwritten), data neither copied nor touched by later updates; `retrait-python.sh` and `export-public.sh` dry runs. |
| `test-systemd.sh [UNIT]` | The run under a real systemd (privileged Debian 11 container, systemd 247 as on the rabbit, image pinned by digest, removed at the end; needs the network): a rabbit at 0.1.3 (units, data in `/opt/pynab`, NabBlockly enabled, fake nginx and binaries), backup and marker as 0.1.3 makes them, real installation (`installer-paquet.sh` from a `fabriquer-paquet.sh` archive), then six times a power cut (`docker kill`) and a boot (`docker start`): resume done, no "ordering cycle" in the journal, no job left, system "running", NabBlockly started from `/opt/pynab`; then an installation followed by the 0.1.3 rollback: NabBlockly started afterwards, in `/opt/pynab`. `UNIT` tries another resume unit: `essais/nabz-upgrade-reprise-0.1.3.service` (the 0.1.3 one) makes it fail. |
| `install.sh` | Installation of a new rabbit, without Python, from the unpacked archive and the data archive (signature checked by the archive's `nabweb-rs` and key, checksums): system packages (NetworkManager included, installed without being started if missing), kernel drivers, users, key, PostgreSQL ("peer" access), programs, `migrate`, data (in `/opt/nabz/donnees`), services, and nabz-wifi enabled instead of comitup (started immediately if the rabbit is already a Wi-Fi client of NetworkManager, otherwise at reboot; the rabbit's identifier is generated by nabz-wifi itself). Can be rerun. With `--image` (in the chroot of the image build): nothing is started, the signature is not checked again (the build did it), the kernels are those of `/lib/modules`, PostgreSQL is stopped on exit. Not yet tried on a rabbit; what requires the hardware (sound card, drivers, LEDs…) has not been tried. |
| `nabz-pilotes`, `pilotes.txt` | Under Debian 13 Trixie, the kernel hook (`/etc/kernel/postinst.d` and `header_postinst.d`, installed from `/opt/nabz/share/nabz-pilotes` by `installer-paquet.sh`) that rebuilds the TagTagTag board's drivers for each kernel apt installs, and the list of those drivers, each pinned by commit (also read by `install.sh` and the image build). `--strict`: non-zero exit code on any failure (`install.sh`). |
| `nabz-cle-secrete` | The interface's secret key (`/etc/pynab/secret_key`), generated if missing: by `install.sh`, or at the first boot of a rabbit flashed with the image. |
| `retrait-python.sh` | For a rabbit moved from pynab to nabz: to be run from the unpacked archive folder (it uses `installer-paquet.sh --donnees-pynab`, the same rule as the move); refuses if an upgrade is running (same lock), if the database has not been adopted by `nabweb-rs migrate`, if nginx does not serve the static files from `/opt/nabz`, if `/opt/nabz/donnees` is missing, if live data is left in `/opt/pynab` (move not done: upgrade nabz first; or a link in place of a data folder, to sort out by hand) or a link in `/opt/nabz/donnees` points to `/opt/pynab` (checked again just before removing), reports the files in `/etc` that still mention `/opt/pynab`, states what it will remove (Python units, and all of `/opt/pynab`: Python code, `venv`, `venv.avant-main`), asks for confirmation (`--oui` to not ask), keeps the data (`/opt/nabz/donnees`, NabBlockly and its unit included), `comitup-callback.sh` (alone in `/opt/pynab`) as long as comitup is there or `/etc/nabz-wifi.conf` calls it, the database; touches nothing nabz-wifi uses (`/var/lib/comitup`, NetworkManager). To be run by hand, once everything is validated. |
| `github-release.yml` | The public repository's workflow (`.github/workflows/release.yml`): on a `v*` tag, tests, ARMv6 binaries, archive, GitHub release **as a draft** with the `GITHUB_TOKEN`. |

The API queried by default is
`https://api.github.com/repos/herve-checkfirst/pynab-rs/releases/latest`; another one (HTTPS)
can be set in `/etc/nabz/upgrade.conf` (`releases_url=…`) or by `NABZ_RELEASES_URL`. The
private forge's CI builds the same archive on a `v*` tag (with the same tests) and attaches it
to a forge pre-release: those releases are for private testing, they are not signed and
`nabz-upgrade` does not take them. Its job token is usually enough; if it is refused (403),
create a "write:repository" token on the forge and the repository secret `RELEASE_TOKEN`,
which is then used instead.

Why a shell script rather than Rust: the update chains system commands (`curl`, `sha256sum`,
`tar`, `install`, `systemctl`, `nginx -t`), replaces the Rust binaries themselves, and can be
dry-run like `bascule.sh`. The script reads the API's JSON with `sed` (fields `tag_name` and
`browser_download_url`, common to GitHub and Forgejo) and refuses any tag that is not `X.Y.Z`
or `vX.Y.Z`.

Schema migrations are not rolled back: a version must keep a schema readable by the previous
one (see `nabweb-rs/README.en.md`, "Database schema").

### nabz-bt and the update

Each release holds nabz-bt: its binary, its units (`nabz-bt.socket`, `nabz-bt.service`) and
`/opt/nabz/share/nabz-bt` (`activer-bluetooth.sh` and the udev rule `99-nabz-serial1.rules`).
The update neither enables nor starts anything, installs no package and touches neither DietPi's
blacklist nor udev: `activer-bluetooth.sh`, run by hand once, sets Bluetooth up and enables the
socket (see [docs/en/accueil.md](../docs/en/accueil.md)); the SD card image runs it at build
time (`activer-bluetooth.sh --image`). A running nabz-bt is stopped before
nabz restarts: its socket starts the new one at the next question, and is started again if it is
enabled (after a rollback that left it stopped, for instance). A rollback stops socket and
service before putting the files back, then starts the socket again (`--no-block`) if the
version put back knows it and it is enabled; a version that does not know it leaves it stopped.

### nabz-wifi and the update

Every release contains nabz-wifi; the update replaces its binary, its unit and
`/opt/nabz/share/nabz-wifi/bascule.sh`, installs `/etc/nabz-wifi.conf` (600) if it is missing
and never overwrites it. It **never switches** from comitup to nabz-wifi by itself:

- **nabz-wifi enabled** (switch already done): it is restarted after all the other services
  and after nginx, then checked like them (active at each check, `NRestarts`). The restart does
  not cut the Wi-Fi the update often goes through: when stopped, nabz-wifi leaves the network
  as it is; when restarted, it finds the active connection and only monitors it.
- **comitup in place**: the files are installed, nothing is enabled or started (the log says
  so). The switch remains manual, with the rabbit connected:
  `/opt/nabz/share/nabz-wifi/bascule.sh activer` (see
  [nabz-wifi/README.en.md](nabz-wifi/README.en.md)).

The monitoring never looks at the network: the processes (active, `NRestarts`) and the local
interface (`http://127.0.0.1/`). A brief Wi-Fi reconnection therefore does not cause a
rollback: nabz-wifi stays active meanwhile, waits 30 s for NetworkManager to reconnect, and
only stops nginx (which would make the request fail) in access point mode, after scanning and
trying the known networks, usually after the monitoring has ended. A long outage at the same
moment may cause a rollback, harmlessly. A nabz-wifi crashing in a loop causes a rollback:
better the old one than a rabbit that could no longer open its access point. The rollback
restores the old binary and the old unit, and the configuration as it was (removed if the
undone version had created it).

### Release signing

Every published release carries `SHA256SUMS.sig`, the Ed25519 signature of its `SHA256SUMS`.

- **Signing**: on the publisher's PC, never in CI (the private key never leaves it), with
  `openssl` 3 (`pkeyutl -sign -rawin`), no minisign.
- **Verification on the rabbit**: by `nabweb-rs verify-signature CLÉ FICHIER SIGNATURE`
  (exit code 0 if valid, 1 otherwise), not by openssl: Raspbian 11's OpenSSL 1.1.1 lacks
  `pkeyutl -rawin` and cannot verify Ed25519 on the command line. `nabz-upgrade` uses the
  **already installed** `nabweb-rs` and public key (`/opt/nabz/bin/nabweb-rs`,
  `/opt/nabz/share/nabz-upgrade/signature-versions.pub`), never those of the downloaded
  archive, before any extraction; it refuses an unsigned or badly signed release, and also
  when the installed `nabweb-rs` does not yet know `verify-signature`: the first signed
  release is installed by hand (`installer-paquet.sh`, see "First setup on the rabbit").
- **Fresh installation** (`install.sh`): `SHA256SUMS.sig` is mandatory, verified by the
  `nabweb-rs` and public key **of the archive** itself. Trust therefore rests on that key:
  before running `install.sh`, compare its fingerprint (also displayed by `install.sh`) with
  the one in the public repository:

  ```sh
  sha256sum share/nabz-upgrade/signature-versions.pub     # in the unpacked archive
  sha256sum nabz-rs/paquet/signature-versions.pub          # in the repository (or its web page)
  ```

Once, create the key (a passphrase is requested), store it safely, and put the public key in
the repository:

```sh
mkdir -p ~/.config/nabz
openssl genpkey -algorithm ed25519 -aes-256-cbc -out ~/.config/nabz/signature-versions.pem
chmod 600 ~/.config/nabz/signature-versions.pem
# Back it up off the PC (USB stick, password manager): without it, no more releases
# that the rabbits accept.
openssl pkey -in ~/.config/nabz/signature-versions.pem -pubout -out nabz-rs/paquet/signature-versions.pub
```

Then, for each release:

1. `vX.Y.Z` tag pushed to the public repository: the CI (`github-release.yml`) creates the
   release **as a draft** with the archives and `SHA256SUMS`;
2. on the PC: `nabz-rs/paquet/signer-version.sh vX.Y.Z` (requires `gh` logged in, OpenSSL 3
   at least, `sha256sum`; `NABZ_CLE_SIGNATURE` points to another key). It downloads the draft,
   checks the checksums, signs, verifies the signature with `signature-versions.pub`, attaches
   `SHA256SUMS.sig` and publishes the draft. The rabbits then see it;
3. if the SD card image is built (`github-image.yml`, once enabled): when it is attached to the
   release, `nabz-rs/paquet/signer-version.sh --image vX.Y.Z` downloads the image, checks its
   checksum, signs its `.sha256` and attaches `.sha256.sig` (docs/en/installation.md,
   "Checking the image").

Changing the key: the new public key must first reach the rabbits in a release signed by the
old one.

### First setup on the rabbit

Previously, the Upgrade page ran pynab's `upgrade.sh`. Copy `paquet/nabz-upgrade`,
`paquet/signature-versions.pub`, `paquet/nabz-upgrade-reprise.service`,
`nabweb-rs/nabweb-upgrade.service`, `nabweb-rs/nabweb.sudoers` and
`nabweb-rs/nabweb-volume.sudoers`, then, as root:

```sh
install -m 755 nabz-upgrade /opt/nabz/bin/nabz-upgrade
install -d /opt/nabz/share/nabz-upgrade
install -m 644 signature-versions.pub /opt/nabz/share/nabz-upgrade/signature-versions.pub
install -m 644 nabweb-upgrade.service nabz-upgrade-reprise.service /etc/systemd/system/
visudo -c -f nabweb.sudoers && install -m 440 nabweb.sudoers /etc/sudoers.d/nabweb
# The volume rule has its own file: only if the tool belongs to root alone (root, no w
# for group or others, its folder too).
ls -ld /usr/local/sbin /usr/local/sbin/nabz-volume
visudo -c -f nabweb-volume.sudoers && install -m 440 nabweb-volume.sudoers /etc/sudoers.d/nabweb-volume
systemctl daemon-reload && systemctl enable nabz-upgrade-reprise.service
/opt/nabz/bin/nabz-upgrade verifier     # installed version and latest published one
```

Without `/opt/nabz/VERSION`, the installed version counts as 0.0.0. The rabbit's `nabweb-rs`
must know `verify-signature`: otherwise `nabz-upgrade` refuses every release ("nabweb-rs
installé trop ancien"), and the first signed release is installed by hand, after verifying its
`SHA256SUMS.sig` with the archive's `nabweb-rs` (as root, in the unpacked folder, the
published files in the parent folder):

```sh
./bin/nabweb-rs verify-signature /opt/nabz/share/nabz-upgrade/signature-versions.pub ../SHA256SUMS ../SHA256SUMS.sig &&
  (cd .. && sha256sum -c --ignore-missing SHA256SUMS) && sha256sum -c --quiet SHA256SUMS &&
  ./installer-paquet.sh . && /opt/nabz/bin/nabweb-rs migrate &&
  systemctl restart nabd-rs nabz && systemctl stop nabweb && systemctl reload nginx
```

The following ones go through the Upgrade section of the System page. Rollback: remove
`/etc/systemd/system/nabweb-upgrade.service` (pynab's, in `/lib`, takes over again),
`systemctl disable nabz-upgrade-reprise.service`, and restore the old `/etc/sudoers.d/nabweb`
(remove `/etc/sudoers.d/nabweb-volume`).

### PostgreSQL: settings for the Pi Zero

PostgreSQL's default settings target a server (128 MB of buffers, 100 connections,
replication ready). [`paquet/postgresql-nabz.conf`](paquet/postgresql-nabz.conf) scales them
down to the rabbit's size: 16 MB of buffers, 20 connections, no replication (`wal_level =
minimal`), checkpoints every 15 minutes and autovacuum every 10 minutes, for fewer writes to
the SD card. Data safety does not change (`fsync` and `synchronous_commit` keep their values).
Each value is commented in the file.

`install.sh` installs it on a new rabbit. On an existing rabbit, as root:

```sh
D=$(ls -d /etc/postgresql/*/main/conf.d)
install -m 644 -o postgres -g postgres postgresql-nabz.conf "$D/nabz.conf"
systemctl restart postgresql      # nabz loses its connection and restarts by itself within 5 s
runuser -u postgres -- psql -At -c 'show shared_buffers' -c 'show wal_level'   # 16MB, minimal
```

Measured on a rabbit (9.5 MB database): PostgreSQL goes from 25.4 to 18.1 MB of actual memory
(PSS, shared memory counted once), the system's shared memory from 22 to 14 MB.
Rollback: delete `"$D/nabz.conf"` and `systemctl restart postgresql`.

### PostgreSQL: from "trust" to "peer" on an existing rabbit

`install.sh` sets new rabbits' access to "peer": only the system users nabz, nabweb and root
(map `nabz` in `pg_ident.conf`) get into the `pynab` role, in the databases `pynab` and
`pynab_restore` (that of a restoration of nabzctl in progress), through the local socket, as nabz,
nabd-rs and nabweb-rs do (`host=/var/run/postgresql user=pynab dbname=pynab`). A rabbit
installed with pynab is in `local all all trust`. To switch it to "peer" (not done
automatically, to be done by hand once Python is removed, as root):

```sh
H=$(ls /etc/postgresql/*/main/pg_hba.conf); I=$(ls /etc/postgresql/*/main/pg_ident.conf)
cp "$H" "$H.trust"
sed -i '1i local   pynab,pynab_restore   pynab   peer map=nabz' "$H"
printf 'nabz nabz pynab\nnabz nabweb pynab\nnabz root pynab\n' >> "$I"
sed -i -E 's/^(local +all +all +)trust$/\1peer/' "$H"
systemctl reload postgresql
runuser -u nabz -- psql -U pynab -c 'select 1' pynab        # must answer
runuser -u nabweb -- psql -U pynab -c 'select 1' pynab
systemctl restart nabz nabd-rs && systemctl stop nabweb     # then open the interface
```

Rollback: `cp "$H.trust" "$H"`, remove the three lines from `pg_ident.conf`, `systemctl reload
postgresql`.

## Deploying

The manual steps for moving a rabbit from pynab to nabz, before `nabz-upgrade`; once that is in
place, it is the Upgrade section of the System page that installs a whole release (see above).
After 0.1.3, the repository's units (`nabz.service`…) expect the data in `/opt/nabz/donnees`:
on a rabbit whose data is still in `/opt/pynab`, first move it by installing an archive, whose
`installer-paquet.sh` does the move (see "First setup on the rabbit"); the paths below are those
after the move. This section puts the binaries, their units, the nabboot shutdown hook and the
voice command model onto the rabbit, into `/opt/nabz/bin/`, `/opt/nabz/share/kws/`,
`/etc/systemd/system/` and `/lib/systemd/system-shutdown/`. The rabbit has neither `scp` nor
`sftp`: from the server (in `nabz-rs/`), copy the nine files into the rabbit's `/tmp/nabz/`,
then compare the checksums:

```sh
L=root@lapin.local                                      # the rabbit (adapt)
R=target/arm-unknown-linux-musleabihf/release
F="$R/nabz $R/nabd-rs $R/nabz-kws nabz.service nabd-rs/nabd-rs.service nabd-rs/nabboot.service nabd-rs/nabboot.shutdown kws/modele/kws-v1.onnx kws/modele/kws-v1.json"
ssh $L 'mkdir -p /tmp/nabz'
for f in $F; do
  ssh $L "cat > /tmp/nabz/$(basename $f)" < $f
done
sha256sum $F | sed 's|  .*/|  |'                        # short names, as on the rabbit
ssh $L 'cd /tmp/nabz && sha256sum nabz nabd-rs nabz-kws nabz.service nabd-rs.service nabboot.service nabboot.shutdown kws-v1.onnx kws-v1.json'
```

The following commands are run as root on the rabbit, in `/tmp/nabz/`.

### nabz

Run by `nabz.service` (in `/etc/systemd/system`) as the system user `nabz`, with systemd
hardening (read-only system, no new privileges…). `nabz check` checks PostgreSQL, nabd and
HTTPS. First installation:

```sh
cd /tmp/nabz
/usr/sbin/useradd --system --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin nabz
install -d /opt/nabz/bin
install -m 755 nabz /opt/nabz/bin/nabz
install -m 644 nabz.service /etc/systemd/system/
systemctl daemon-reload
chown -R nabz:nabz /opt/nabz/donnees/nabmessagesd/sounds/nabmessagesd/received \
                   /opt/nabz/donnees/nabbirthdayd/sounds/nabbirthdayd/voices
# The podcast episodes: written by nabz alone.
install -d -o nabz -g nabz /opt/nabz/donnees/nabpodcastd/sounds/nabpodcastd/episodes
# The replaced Python daemons: stopped, masked, units removed (no more switch).
S="nabtelegramd nabmessagesd nabbirthdayd nabclockd nabweatherd nabairqualityd nabtaichid nabsurprised nabradio nabwebhook nabiftttd nab8balld nabbookd nabmastodond"
systemctl disable --now $S; systemctl mask $S
for s in $S; do rm -f /lib/systemd/system/$s.service; done
systemctl enable --now nabz
```

### nabd-rs

Run by `nabd-rs.service` as root (access to `/dev/mem` for the LEDs, to GPIO, to the ears, to
the NFC reader, and system shutdown). It replaces `nabd.service` and `nabd.socket`
(Conflicts=):

```sh
cd /tmp/nabz
install -d /opt/nabz/bin
install -m 755 nabd-rs /opt/nabz/bin/nabd-rs
install -m 644 nabd-rs.service /etc/systemd/system/
systemctl daemon-reload
systemctl disable nabd.service nabd.socket
systemctl enable --now nabd-rs          # stops nabd and nabd.socket
```

### nabboot

Replaces the Python unit of the same name (the one in `/etc` masks the one in `/lib`) and the
shutdown script `nabboot.py`:

```sh
cd /tmp/nabz
install -m 644 nabboot.service /etc/systemd/system/nabboot.service
install -m 755 nabboot.shutdown /lib/systemd/system-shutdown/nabboot
rm -f /lib/systemd/system-shutdown/nabboot.py
systemctl daemon-reload && systemctl enable nabboot
```

Rollback: `rm /etc/systemd/system/nabboot.service /lib/systemd/system-shutdown/nabboot`,
restore `nabboot.py` (`python` branch) and `systemctl daemon-reload`.

### nabz-wifi

Run by `nabz-wifi.service` as root, like comitup, which it replaces (Conflicts=). Its files do
not go through `/tmp/nabz/` but through `/root/nabz-wifi/` (reserved to root), with their
checksums (`SHA256SUMS`), which `bascule.sh` verifies before installing anything. From the
server, with `L` and `R` as above:

```sh
F_WIFI="$R/nabz-wifi nabz-wifi/nabz-wifi.service nabz-wifi/nabz-wifi.conf nabz-wifi/bascule.sh"
ssh $L 'install -d -m 700 /root/nabz-wifi'
for f in $F_WIFI; do
  ssh $L "cat > /root/nabz-wifi/$(basename $f)" < $f
done
sha256sum $F_WIFI | sed 's|  .*/|  |' | ssh $L 'cat > /root/nabz-wifi/SHA256SUMS'
```

On a rabbit where `nabz-upgrade` has already installed nabz-wifi, nothing to copy: the switch
is `/opt/nabz/share/nabz-wifi/bascule.sh activer`. Otherwise, the switch is done with the
rabbit connected, by `/root/nabz-wifi/bascule.sh installer` (comitup is disabled, not
uninstalled), and the rollback by
`/opt/nabz/share/nabz-wifi/bascule.sh retour`: see
[nabz-wifi/README.en.md](nabz-wifi/README.en.md), with troubleshooting for an unreachable
rabbit.

### Voice commands (nabz-kws)

Optional: without these files, nabd-rs works without voice commands (see
[kws/README.en.md](kws/README.en.md)). nabd-rs looks for them at startup:

```sh
cd /tmp/nabz
install -d /opt/nabz/bin /opt/nabz/share/kws
install -m 755 nabz-kws /opt/nabz/bin/nabz-kws
install -m 644 kws-v1.onnx /opt/nabz/share/kws/kws.onnx
install -m 644 kws-v1.json /opt/nabz/share/kws/kws.json
/opt/nabz/bin/nabz-kws listen < /dev/null   # one JSON line, silence class
systemctl restart nabd-rs
```

Back to the Python nabd, if it is still installed:

```sh
systemctl disable --now nabd-rs && systemctl enable --now nabd.socket nabd.service
```

Updating an already installed binary: `install -m 755` as above, then
`systemctl daemon-reload` (if the unit changed) and `systemctl restart nabz` or `nabd-rs`.

`nabz` exits when nabd closes the connection and systemd restarts it: nothing to do on its
side.
