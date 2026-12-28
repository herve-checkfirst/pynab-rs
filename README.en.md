**English** · [Français](README.md)

# Nabz: the Nabaztag in Rust

[![Version](https://img.shields.io/github/v/release/herve-checkfirst/pynab-rs?label=version)](https://github.com/herve-checkfirst/pynab-rs/releases)
[![Release](https://github.com/herve-checkfirst/pynab-rs/actions/workflows/release.yml/badge.svg)](https://github.com/herve-checkfirst/pynab-rs/actions/workflows/release.yml)
[![License GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue)](LICENSE)
[![Rust 1.88 or later](https://img.shields.io/badge/Rust-1.88%2B-orange?logo=rust)](nabz-rs)
[![Raspberry Pi Zero W and Zero 2 W](https://img.shields.io/badge/Raspberry%20Pi-Zero%20W%20%C2%B7%20Zero%202%20W-c51a4a?logo=raspberrypi)](docs/en/installation.md#which-image-for-which-board)
[![Signed versions (Ed25519)](https://img.shields.io/badge/versions-signed%20Ed25519-2ea44f)](docs/en/mise-a-jour.md#signed-versions)

Fork of [pynab](https://github.com/nabaztag2018/pynab) (via the
[f-laurens](https://github.com/f-laurens/pynab) fork) for Nabaztag and Nabaztag:tag rabbits
fitted with a TagTagTag board and a Raspberry Pi Zero W (or Zero 2 W).

> **Getting started.** Download the SD card image from the
> [image page](https://github.com/herve-checkfirst/pynab-rs/releases/tag/v1.5.0) (the
> `nabz-….img.xz` file), write it to a micro-SD card (with Raspberry Pi Imager or balenaEtcher),
> then follow [Installing from the image](docs/en/installation.md#installing-from-the-image): the
> rabbit then moves to the latest version from the System page. The rest of this page is about what
> is inside the rabbit and the repository.
>
> **Raspberry Pi Zero 2 W:** its own image is on the
> [1.9.2 page](https://github.com/herve-checkfirst/pynab-rs/releases/tag/v1.9.2) (the
> `nabz-1.9.2-…-armv7-….img.xz` file). Rabbits have run on it since 1.9.2: radio, audiobooks, NFC
> tags, the button and the web interface work; voice commands are still under investigation
> ([issue #3](https://github.com/herve-checkfirst/pynab-rs/issues/3)). Tell us how it goes for you
> in the [issues](https://github.com/herve-checkfirst/pynab-rs/issues).
> [Which image for which board](docs/en/installation.md#which-image-for-which-board).

Everything that runs on the rabbit is rewritten in Rust: the daemons, the web settings interface,
Wi-Fi, boot, upgrades. No more Python or Django on the rabbit. It does the same things as pynab,
with keyword voice commands and a few extra services, for a fraction of the memory:

| | pynab (Python) | Nabz (Rust) |
|---|---|---|
| nabd (hardware, protocol) | 157 MB with voice, 18 MB without | **2.3 MB** (`nabd-rs`) |
| The services (clock, weather, radio...) | ≈ 239 MB, 14 processes | **4 MB**, one process (`nabz`) |
| Pi Zero RAM used (477 MB) | ≈ 350 MB, swap full | **≈ 100 MB** |

The RAM used is the figure shown by the `/etat` command of the [Telegram](docs/en/telegram.md)
bot: total memory minus available memory.

**Documentation for rabbit owners is in [docs/en/](docs/en/README.md)**: web interface and
password, microphone tuning, Telegram, voice commands, messages, birthdays, podcasts, Wi-Fi,
upgrades, installation, `nabzctl`, building. **Documentation for contributors is in
[docs/en/dev/](docs/en/dev/README.md)** (architecture, writing a service, security, tests,
publishing); to propose a change: [CONTRIBUTING.en.md](CONTRIBUTING.en.md).

The [`python`](https://github.com/herve-checkfirst/pynab-rs/tree/python) branch keeps the Python
fork as it was before the switch to Rust: a snapshot, without its history; the original history is
at [f-laurens](https://github.com/f-laurens/pynab) and [nabaztag2018](https://github.com/nabaztag2018/pynab).

## The interface

The rabbit is set up from a browser, on a computer or a phone at home
([docs](docs/en/interface-web.md)). The Rabbit page shows what it is doing, its hours and its
voice, with everyday actions one click away:

![The Rabbit page of the web interface, light theme: the drawn rabbit, its bottom LED lit purple, is awake; wakes up at 07:00, goes to bed at 22:00, nobody at home; buttons Tai chi, Play a mood, Tell the weather, Have a message said, Go to sleep; below, the clock settings.](docs/images/lapin-light-en-1.11.png)

Three themes to choose from, at the top of every page: light, dark and Psyché, more colourful.

<img src="docs/images/lapin-dark-en-1.11.png" width="49%" alt="The same Rabbit page in the dark theme."> <img src="docs/images/lapin-psyche-en-1.11.png" width="49%" alt="The same Rabbit page in the Psyché theme: cream background, drawn rainbows, flowers and mushrooms, thick-edged buttons.">

On a phone, the menu moves to the top and the buttons stack up:

<img src="docs/images/telephone-lapin-en-1.11.png" width="260" alt="The Rabbit page on a phone: the menu at the top, the drawn rabbit and its state, then the buttons one below the other."> <img src="docs/images/telephone-services-en.png" width="260" alt="The Services page on a phone: one row per service, with its switch.">

Each service fits on one row, with its switch; open it to set it up. Here the welcome home,
with two known phones:

![The Welcome home row of the Services page, open: the switch on, two saved phones (Léa and Tom) with their Bluetooth address, and the form to add another one.](docs/images/services-accueil-en.png)

The Choreographies page composes a dance of the LEDs and ears, which you watch on a drawn
rabbit before having the real one play it ([docs](docs/en/choregraphies.md)).

## What changes compared with pynab

- **Web interface** open on the home network, as with pynab; an optional password protects it,
  chosen on the System page ([docs](docs/en/interface-web.md)).
- **Keyword voice commands** (`nabz-kws`, 10 MB for the duration of one listen) instead of Kaldi
  and Snips (about 150 MB, in swap on the Pi Zero) ([docs](docs/en/commandes-vocales.md)).
- **Microphone page**: checks the microphone and searches for the best setting
  ([docs](docs/en/micro.md)).
- **New services**: Telegram bot ([docs](docs/en/telegram.md)), messages read out by the rabbit,
  also at a scheduled time ([docs](docs/en/messages.md)), birthdays
  ([docs](docs/en/anniversaires.md)), podcasts ([docs](docs/en/podcasts.md)), Welcome home
  (Bluetooth) ([docs](docs/en/accueil.md)).
- **Wi-Fi through `nabz-wifi`** instead of comitup ([docs](docs/en/wifi.md)).
- **Third-party applications**: programs that add their own page to the rabbit, behind the
  same login as the interface, starting with a **Sudoku** the rabbit plays along with
  ([docs](docs/en/applications-tierces.md), [Sudoku](docs/en/sudoku.md)).
- **Signed upgrades** from published releases, with automatic rollback and resumption after a
  power cut ([docs](docs/en/mise-a-jour.md)).
- **`nabzctl`**, the rabbit from the command line in place of the scripts of pynab_cli: state,
  ears, packets of the protocol, services, logs, volume, complete backup and restoration
  (database, data, settings), from a dump of pynab too ([docs](docs/en/nabzctl.md)).
- Fixes made along the way (pynab bugs): tomorrow's weather announces tomorrow's maximum; tai chi
  and Surprise are scheduled right from startup; aqicn.org is queried over HTTPS; the Magic 8 Ball
  hands control back after 10 s; choreography palette 7 no longer crashes; a pending sleep
  request no longer loops; a triple click turns the rabbit off even while the radio is playing.
- The interface volume goes through `tagtagtag-mixerd` (the rabbit's `nabz-volume` tool): setting
  the mixer directly was immediately undone by that daemon.

## What runs on the rabbit

| Program | Language | Role |
|---|---|---|
| `nabd-rs` | Rust | Drives the hardware (LEDs, ears, button, sound, NFC reader, microphone) and serves the [nabd protocol](PROTOCOL.en.md) on `127.0.0.1:10543`. |
| `nabz` | Rust | The 23 services: clock, weather, air quality, tai chi, Surprise (moods), radio, webhook, IFTTT, Magic 8 Ball, books, Mastodon (the 11 from pynab), and our 12 additions: Welcome home, Bluetooth speaker, birthdays, podcasts, audio books (LibriVox), What's this song?, messages (voice, scheduled, voices prepared in advance), Telegram, the Warren (families of rabbits over Nostr), the MQTT link with Home Assistant, the automations (n8n, Node-RED…) and nabblockly. Plus the room (temperature and humidity), on the Rabbit page. |
| `nabz-bt` | Rust | The presence of the phones over Bluetooth, for the welcome: a small daemon that keeps a single capability (`CAP_NET_RAW`), the only one to touch the chip, started on demand; neither history nor log of the comings and goings. |
| `nabz-kws` | Rust | Voice commands (keywords), started by nabd-rs for the duration of one listen. |
| `nabweb-rs` | Rust | The web interface: one settings row per service, NFC tags, choreographies, connections, system (upgrade included), microphone. Runs as the `nabweb` user, started on demand (`nabweb.socket`), stopped after 15 min without a request; its privileged actions go through sudo (`nabz-rs/nabweb-rs/nabweb.sudoers`). It owns the database schema (`nabweb-rs migrate`). |
| `nabz-wifi` | Rust | Wi-Fi, replacing comitup: networks known to NetworkManager, otherwise a `Nabaztag-<nnn>` access point and portal. |
| `nabboot.service` | Rust (`nabd-rs boot`) | The LEDs at boot and shutdown, the NFC reader driver. |
| `nabz-upgrade` | sh | Upgrades from published, signed releases, with automatic rollback. |
| `nabzctl` | Rust | The rabbit from the command line (replaces pynab_cli): nabd protocol, services, logs, volume, backup and restoration ([docs](docs/en/nabzctl.md)). |
| PostgreSQL | | The settings, shared by `nabweb-rs` (which writes) and `nabz` (which reads). |
| `nabz-sudoku` | Rust | The [Sudoku](docs/en/sudoku.md), first [third-party application](docs/en/applications-tierces.md): page under `/applis/sudoku/`, behind the same login as the interface, without privileges (`DynamicUser`), stopped by default, started from the Services page. |
| NabBlockly | Erlang | Block programming of choreographies ([separate repository](https://github.com/pguyot/nabblockly), port 8080). |

When a settings row is saved, `nabweb-rs` writes to PostgreSQL then sends SIGUSR1 to
`nabz.service` (`systemctl kill`, through sudo): `nabz` reloads the settings of its services.

## The repository

| Directory | Contents |
|---|---|
| `docs/` | Documentation for rabbit owners. |
| `nabz-rs/` | The Rust workspace (`nabz`, `nabd-rs/`, `kws/`, `nabweb-rs/`, `nabz-wifi/`, `nabchor/`, `nabtags/`, `nabclient/`, `nabzctl/`, `nabweb-settings/`, `ws281x-sys/`), the third-party applications (`applis/`), `paquet/` (release archive, installation, upgrade, Python removal) and `image/` (SD card image). See [nabz-rs/README.en.md](nabz-rs/README.en.md). |
| `donnees/` | The services' sounds and choreographies (`donnees/<service>/sounds`, `donnees/<service>/choreographies`), installed in the rabbit's data directory, `/opt/nabz/donnees/<service>/` (read by `nabd-rs`, `nabz` and `nabweb-rs`). |
| `nabz-voix/` | The message server (Python, Docker): it turns texts into speech for the Messages service. See [nabz-voix/README.en.md](nabz-voix/README.en.md). |
| `comitup-callback.sh` | The comitup (Wi-Fi) callback, kept on the rabbit as long as comitup is installed or `/etc/nabz-wifi.conf` calls it; `nabz-wifi` now does its job itself. |
| `PROTOCOL.md`, `PROTOCOL.en.md` | The JSON protocol between `nabd-rs` and the services. |
| `pyproject.toml` | The `ruff` configuration for the Python code that remains, outside the rabbit. |
| `outils/` | The author's tools: export of this repository (`export-public.sh`), generation of the error sounds (`sons-erreur.py`). Only in the author's working copy. |
| `.forgejo/` | The author's CI (checks on every push, releases), only in the author's working copy; `.github/` publishes the releases of this repository. |

## Hardware

Tested on a Nabaztag:tag with the 2022 TagTagTag board (st25r391x NFC reader) and a
Pi Zero W:

- **on Raspbian 11** (DietPi, Debian 11), with pguyot's drivers:
  [wm8960 sound](https://github.com/pguyot/wm8960/tree/tagtagtag-sound),
  [ears](https://github.com/pguyot/tagtagtag-ears),
  [NFC st25r391x](https://github.com/pguyot/st25r391x) (or [CR14](https://github.com/pguyot/cr14),
  2019 boards, not tested in Rust). They build against kernel 5.15: keep
  `raspberrypi-kernel` and `raspberrypi-kernel-headers` held (`apt-mark hold`);
- **on Debian 13 Trixie** (the [image](nabz-rs/image/README.en.md), kernel 6), with the forks of
  [Wulfaz](https://github.com/Wulfaz) ported to kernel 6 (branch `kernel-6.18`):
  [wm8960](https://github.com/Wulfaz/wm8960),
  [tagtagtag-ears](https://github.com/herve-checkfirst/tagtagtag-ears) and
  [st25r391x](https://github.com/herve-checkfirst/st25r391x) (our forks of his, branch `nabz`,
  fixed after a review), and [cr14](https://github.com/Wulfaz/cr14), pinned in [pilotes.txt](nabz-rs/paquet/pilotes.txt) and rebuilt for each kernel.

The Maker Faire 2018 board (no microphone, no NFC) has not been tested.

## Installing, upgrading

- **New rabbit, from the image**: an SD card to flash, DietPi (Debian 13 Trixie) with nabz
  installed and the drivers built. Tried on a rabbit; the NFC reader, Bluetooth and the
  microphone remain to be checked. See
  [docs/en/installation.md](docs/en/installation.md#installing-from-the-image).
- **New rabbit**: `install.sh`, in the archive of a published release, with nabz-wifi instead
  of comitup. Not yet tried on a rabbit. See [docs/en/installation.md](docs/en/installation.md).
- **Upgrade**: the "Upgrade" page of the interface (`nabz-upgrade`), from published, signed
  releases. See [docs/en/mise-a-jour.md](docs/en/mise-a-jour.md).
- **Rabbit installed with pynab**: the switch is done piece by piece, each with its own way back
  (see [docs/en/installation.md](docs/en/installation.md) and
  [Deploying by hand](docs/en/dev/deployer-a-la-main.md#deploying)); once everything is validated,
  `retrait-python.sh` removes Python, Django and their units (all of `/opt/pynab`), keeping the
  data, which an upgrade from 0.1.3 or earlier moved to `/opt/nabz/donnees`.

## Building and testing

Nothing to install on the build server apart from Docker:

```sh
cd nabz-rs
./build.sh                                              # static ARMv6 binaries
./build.sh test --workspace --target x86_64-unknown-linux-gnu       # Rust tests
./build.sh clippy --workspace --all-targets --target arm-unknown-linux-musleabihf -- -D warnings
./build.sh fmt --all
./test-armv6.sh                                         # ARMv6 binaries under qemu (arm1176)
nabweb-rs/test-web.sh                                   # database, schema, adoption of a pynab database
nabweb-rs/test-bascule.sh                               # interface switchover, dry run
nabweb-rs/test-nginx.sh                                 # nginx site of the third-party applications (nginx 1.18)
nabz-wifi/test-bascule.sh                               # Wi-Fi switchover, dry run
paquet/test-paquet.sh                                   # archive and upgrade, dry run
./batterie.sh                                           # every test, one step at a time
cd dev && docker compose up                             # the interface without a rabbit: http://localhost:8080/
```

The battery and its steps: [docs/en/dev/batterie.md](docs/en/dev/batterie.md); the Docker
environment (building, tests with PostgreSQL, interface against nabd-rs without hardware):
[docs/en/dev/environnement.md](docs/en/dev/environnement.md).

The Pi Zero W is **ARMv6**: the target is `arm-unknown-linux-musleabihf` (static binary). An
ARMv7 binary crashes on it ("Illegal instruction"). See
[docs/en/compilation.md](docs/en/compilation.md), with what is possible (and untried) for
other Raspberry Pis.

`nabz-rs/nabd-rs/tests/protocole.py` checks the protocol against a `nabd-rs` started on the
server, with no hardware. CI checks every push: formatting, clippy, tests, ARMv6 build and a run
under qemu on the Rust side; `ruff check` for the remaining Python (`nabz-rs/kws/entrainer.py`,
`protocole.py`, `outils/`). Django and pynab's Python code left the repository after 0.1.3: the
tests (`test-web.sh`) use a frozen snapshot of the database Django created on a rabbit instead
(`nabz-rs/nabweb-rs/migrations/reference-pynab.sql`); the `python` branch still has them.

## Branches

| Branch | Contents |
|---|---|
| `main` | This repository: all Rust on the rabbit. |
| `python` | The Python fork before the switch to Rust (Python daemons, voice). |
| `release` | The f-laurens base (pynab `fl`), to track upstream. |

## Thanks

- **Violet**, who created the Nabaztag, and **Olivier Mével** ([omevel](https://github.com/omevel)),
  the mother of the rabbits: without that idea and that tenderness, no rabbit would ever have
  wiggled its ears.
- **Paul Guyot** ([pguyot](https://github.com/pguyot)) and the contributors of
  [pynab](https://github.com/nabaztag2018/pynab): pynab, which nabz rewrites; and, from Paul
  Guyot, the TagTagTag board and the original drivers (sound, ears, NFC and RFID readers).
- **[Wulfaz](https://github.com/Wulfaz)**: the port of the drivers to kernel 6, and
  [Wulfaz/pynab](https://github.com/Wulfaz/pynab) (branch `trixie`), which showed the way to
  Debian 13; the `nabz-pilotes` hook takes up its `pynab-drivers`, and the English weather takes
  up its classification of the skies.
- **F. Laurens** ([f-laurens](https://github.com/f-laurens)): the fork
  [f-laurens/pynab](https://github.com/f-laurens/pynab) (branch `fl`), the original base of nabz;
  contributions to pynab (PR #434, #441, #443, #444, #445…); and
  [pynab_cli](https://github.com/f-laurens/pynab_cli), whose scripts and test packets `nabzctl`
  takes up ([nabz-rs/nabzctl/tests/pynab_cli/](nabz-rs/nabzctl/tests/pynab_cli/README.md)).
- **[sgillott](https://github.com/sgillott)**: the rendered Nabaztag of the Rabbit and
  Choreographies pages, modelled in Blender from photos of a real Nabaztag:tag, with ears that turn
  about their sloping shaft like those of the real rabbit (PR #6; images under GPL 3 or later).
- **[DietPi](https://dietpi.com/)** ([MichaIng](https://github.com/MichaIng)): the system of the
  image.
- **Clara** ([ClaraVnk](https://github.com/ClaraVnk)) and
  [Le Terrier](https://github.com/ClaraVnk/nabaztag): a server and clients that bring the original
  Nabaztag rabbits back to life, superb work; nabz 1.13 welcomes its client as a third-party
  service (sounds kept on the rabbit, soft-float programs), and our exchanges shaped it.
- **[LibriVox](https://librivox.org/)** and its volunteers, whose recordings of public-domain
  books the rabbit reads ([Audio books](docs/en/livres-audio.md)), and
  [archive.org](https://archive.org/), which hosts them.
- And, credited where they serve: the LED driver
  [rpi_ws281x](https://github.com/jgarff/rpi_ws281x) (BSD), the
  [nostr](https://github.com/rust-nostr/nostr) crate (MIT) and the French
  [BIP-39](https://github.com/bitcoin/bips/blob/master/bip-0039/french.txt) list (MIT) for the
  [Warren](docs/en/garenne.md#credits), the access point configuration of
  [comitup](https://github.com/davesteele/comitup) (GPL 2 or later) for nabz-wifi.

## Licence

GPL 3.0, like pynab ([LICENSE](LICENSE)). The C LED driver (`nabz-rs/ws281x-sys/vendor/`) is
under a BSD licence ([its licence](nabz-rs/ws281x-sys/vendor/LICENSE)). The kernel drivers
(pguyot, Wulfaz) are under GPL 2: they are not copied into this repository, but cloned at their
pinned commit on installation (see
[the image](nabz-rs/image/README.en.md#the-drivers-thanks-to-wulfaz)).
