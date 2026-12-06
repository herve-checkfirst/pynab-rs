**English** · [Français](README.md)

# Nabz: the Nabaztag in Rust

Fork of [pynab](https://github.com/nabaztag2018/pynab) (via the
[f-laurens](https://github.com/f-laurens/pynab) fork) for Nabaztag and Nabaztag:tag rabbits
fitted with a TagTagTag board and a Raspberry Pi Zero W.

Everything that runs on the rabbit is rewritten in Rust: the daemons, the web settings interface,
Wi-Fi, boot, upgrades. No more Python or Django on the rabbit. It does the same things as pynab,
with keyword voice commands and a few extra services, for a fraction of the memory:

| | pynab (Python) | Nabz (Rust) |
|---|---|---|
| nabd (hardware, protocol) | 157 MB with voice, 18 MB without | **2.3 MB** (`nabd-rs`) |
| The services (clock, weather, radio...) | ≈ 239 MB, 14 processes | **4 MB**, one process (`nabz`) |
| Pi Zero RAM used (477 MB) | ≈ 350 MB, swap full | **≈ 60 MB** |

**Documentation for rabbit owners is in [docs/en/](docs/en/README.md)**: web interface and
password, microphone tuning, Telegram, voice commands, messages, birthdays, podcasts, Wi-Fi,
upgrades, installation, building.

The `python` branch keeps the Python fork as it was before the switch to Rust; `release` is the
original f-laurens base.

## What changes compared with pynab

- **Password-protected web interface**, changeable from the home page
  ([docs](docs/en/interface-web.md)).
- **Keyword voice commands** (`nabz-kws`, 10 MB for the duration of one listen) instead of Kaldi
  and Snips (about 150 MB, in swap on the Pi Zero) ([docs](docs/en/commandes-vocales.md)).
- **Microphone page**: checks the microphone and searches for the best setting
  ([docs](docs/en/micro.md)).
- **New services**: Telegram bot ([docs](docs/en/telegram.md)), messages read out by the rabbit
  ([docs](docs/en/messages.md)), birthdays ([docs](docs/en/anniversaires.md)), podcasts
  ([docs](docs/en/podcasts.md)).
- **Wi-Fi through `nabz-wifi`** instead of comitup ([docs](docs/en/wifi.md)).
- **Signed upgrades** from published releases, with automatic rollback and resumption after a
  power cut ([docs](docs/en/mise-a-jour.md)).
- Fixes made along the way (pynab bugs): tomorrow's weather announces tomorrow's maximum; tai chi
  and moods are scheduled right from startup; aqicn.org is queried over HTTPS; the magic 8-ball
  hands control back after 10 s; choreography palette 7 no longer crashes; a pending sleep
  request no longer loops; a triple click turns the rabbit off even while the radio is playing.
- The interface volume goes through `tagtagtag-mixerd` (the rabbit's `nabz-volume` tool): setting
  the mixer directly was immediately undone by that daemon.

## What runs on the rabbit

| Program | Language | Role |
|---|---|---|
| `nabd-rs` | Rust | Drives the hardware (LEDs, ears, button, sound, NFC reader, microphone) and serves the [nabd protocol](PROTOCOL.en.md) on `127.0.0.1:10543`. |
| `nabz` | Rust | The 16 services: clock, weather, air quality, tai chi, surprises, radio, webhook, IFTTT, magic 8-ball, books, Mastodon (the 11 from pynab), and our 5 additions: Telegram, voice messages, birthdays, podcasts, and the MQTT link with Home Assistant. |
| `nabz-kws` | Rust | Voice commands (keywords), started by nabd-rs for the duration of one listen. |
| `nabweb-rs` | Rust | The web interface: one settings card per service, NFC tags, system, microphone, upgrade. Runs as the `nabweb` user, started on demand (`nabweb.socket`), stopped after 15 min without a request; its privileged actions go through sudo (`nabz-rs/nabweb-rs/nabweb.sudoers`). It owns the database schema (`nabweb-rs migrate`). |
| `nabz-wifi` | Rust | Wi-Fi, replacing comitup: networks known to NetworkManager, otherwise a `Nabaztag-<nnn>` access point and portal. |
| `nabboot.service` | Rust (`nabd-rs boot`) | The LEDs at boot and shutdown, the NFC reader driver. |
| `nabz-upgrade` | sh | Upgrades from published, signed releases, with automatic rollback. |
| PostgreSQL | | The settings, shared by `nabweb-rs` (which writes) and `nabz` (which reads). |
| NabBlockly | Erlang | Block programming of choreographies ([separate repository](https://github.com/pguyot/nabblockly), port 8080). |

When a settings card is saved, `nabweb-rs` writes to PostgreSQL then sends SIGUSR1 to
`nabz.service` (`systemctl kill`, through sudo): `nabz` reloads the settings of its services.

## The repository

| Directory | Contents |
|---|---|
| `docs/` | Documentation for rabbit owners. |
| `nabz-rs/` | The Rust workspace (`nabz`, `nabd-rs/`, `kws/`, `nabweb-rs/`, `nabz-wifi/`, `nabchor/`, `nabtags/`, `ws281x-sys/`) and `paquet/` (release archive, installation, upgrade, Python removal). See [nabz-rs/README.en.md](nabz-rs/README.en.md). |
| `nab*/sounds`, `nab*/choreographies` | The services' sounds and choreographies, installed in `/opt/pynab/<app>/` (read by `nabd-rs`, `nabz` and `nabweb-rs`). |
| `nab*/`, `nabweb/`, `nabcommon/`, `manage.py`, `requirements.txt` | The old Django interface, kept **only as a reference**: its migrations are the source of the schema's starting point (`nabz-rs/nabweb-rs/migrations/reference-django.sh`), and `nabz-rs/nabweb-rs/test-web.sh` uses it to check that a rabbit installed with pynab is adopted. The nabz interface has not followed it since 0.1.2. None of this goes on the rabbit. |
| `comitup-callback.sh` | The comitup (Wi-Fi) callback, as long as comitup is installed; `nabz-wifi` does what it did by itself. |
| `PROTOCOL.md`, `PROTOCOL.en.md` | The JSON protocol between `nabd-rs` and the services. |

## Hardware

Tested on a Nabaztag:tag with the 2022 TagTagTag board (st25r391x NFC reader), a
Pi Zero W and DietPi (Debian 11). The pynab drivers are still required:
[wm8960 sound](https://github.com/pguyot/wm8960/tree/tagtagtag-sound),
[ears](https://github.com/pguyot/tagtagtag-ears),
[NFC st25r391x](https://github.com/pguyot/st25r391x) (or [CR14](https://github.com/pguyot/cr14),
2019 boards, not tested in Rust). They build against kernel 5.15: keep
`raspberrypi-kernel` and `raspberrypi-kernel-headers` held (`apt-mark hold`).

The Maker Faire 2018 board (no microphone, no NFC) has not been tested.

## Installing, upgrading

- **New rabbit**: `install.sh`, in the archive of a published release, with nabz-wifi instead
  of comitup. Not yet tried on a rabbit. See [docs/en/installation.md](docs/en/installation.md).
- **Upgrade**: the "Upgrade" page of the interface (`nabz-upgrade`), from published, signed
  releases. See [docs/en/mise-a-jour.md](docs/en/mise-a-jour.md).
- **Rabbit installed with pynab**: the switch is done piece by piece, each with its own way back
  (see [docs/en/installation.md](docs/en/installation.md) and
  [nabz-rs/README.en.md](nabz-rs/README.en.md), "Deploying"); once everything is validated,
  `retrait-python.sh` removes Python, Django and their units, keeping the data.

## Building and testing

Nothing to install on the build server apart from Docker:

```sh
cd nabz-rs
./build.sh                                              # static ARMv6 binaries
./build.sh test --workspace --target x86_64-unknown-linux-gnu       # Rust tests
./build.sh clippy --workspace --all-targets --target arm-unknown-linux-musleabihf -- -D warnings
./build.sh fmt --all
./test-armv6.sh                                         # ARMv6 binaries under qemu (arm1176)
nabweb-rs/test-web.sh                                   # database, schema, adoption of a Django database
nabweb-rs/test-bascule.sh                               # interface switchover, dry run
nabz-wifi/test-bascule.sh                               # Wi-Fi switchover, dry run
paquet/test-paquet.sh                                   # archive and upgrade, dry run
```

The Pi Zero W is **ARMv6**: the target is `arm-unknown-linux-musleabihf` (static binary). An
ARMv7 binary crashes on it ("Illegal instruction"). See
[docs/en/compilation.md](docs/en/compilation.md), with what is possible (and untried) for
other Raspberry Pis.

`nabz-rs/nabd-rs/tests/protocole.py` checks the protocol against a `nabd-rs` started on the
server, with no hardware. CI checks every push: formatting, clippy, tests, ARMv6 build and a run
under qemu on the Rust side; `ruff check` for the remaining Python (Django reference,
`nabz-rs/kws/entrainer.py`). The Django tests were removed along with the Python on the rabbit.

## Branches

| Branch | Contents |
|---|---|
| `main` | This repository: all Rust on the rabbit. |
| `python` | The Python fork before the switch to Rust (Python daemons, voice). |
| `release` | The f-laurens base (pynab `fl`), to track upstream. |

## Licence

GPL 3.0, like pynab ([LICENSE](LICENSE)). The C LED driver (`nabz-rs/ws281x-sys/vendor/`) is
under a BSD licence ([its licence](nabz-rs/ws281x-sys/vendor/LICENSE)).
