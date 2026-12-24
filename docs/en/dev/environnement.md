**English** · [Français](../../dev/environnement.md)

# The Docker environment

`nabz-rs/dev/compose.yaml` brings together, in Docker, what you need to work on nabz without
installing anything else: building for the rabbit, running the tests that need PostgreSQL, and
opening the web interface against a database and nabd-rs started without hardware.

[Back to contents](README.md)

## Prerequisites

- Docker and its `compose` plugin (`docker compose version`).
- The cargo cache volume, shared with `build.sh`, once: `docker volume create nabz-cargo` (it
  already exists if `./build.sh` has run).
- If your user id is not 1000 (`id -u`), give it, so that the built files belong to you:
  `export NABZ_UID=$(id -u) NABZ_GID=$(id -g)`.

The commands run in `nabz-rs/dev/`.

## Building

```sh
docker compose run --rm cargo                     # the ARMv6 binaries, like ../build.sh
docker compose run --rm cargo test --workspace --locked --target x86_64-unknown-linux-gnu
docker compose run --rm cargo clippy --workspace --all-targets --locked -- -D warnings
```

The `cargo` service is `cargo` itself, in the same image as `build.sh` (`rust-musl-cross`,
pinned by the same digest), the repository mounted the same way, the same cache. The binaries
come out in the same place: `nabz-rs/target/arm-unknown-linux-musleabihf/release/`. `./build.sh`
stays the shortest; the service is for whoever prefers to go through compose for everything.

## The tests with PostgreSQL

```sh
docker compose run --rm tests
docker compose --profile tests down               # stop the test database
```

`tests` runs, like `nabweb-rs/test-web.sh`, the tests of nabweb-rs marked `#[ignore]` and those
of nabz whose name holds `postgres`, on PostgreSQL 17. Its database, `base-tests`, is in memory,
loaded at startup with the reference database of a rabbit installed with pynab
(`nabweb-rs/migrations/reference-pynab.sql`). `test-web.sh` also does PostgreSQL 15 and 13, and
the schema comparison: it is the one that counts before a pull request
([the battery](batterie.md)).

## The interface without a rabbit

```sh
docker compose up                                 # then http://localhost:8080/
docker compose down                               # stop (the database is kept)
docker compose down -v                            # stop and erase everything
```

`up` starts, in order:

| Service | What it does |
|---|---|
| `binaires` | Builds `nabd-rs` and `nabweb-rs` for the machine (x86_64), then stops. Fast once the first build is done. |
| `donnees` | Copies the repository's `donnees/` into the `donnees` volume, the first time, then stops. It is the rabbit's data directory, `/opt/nabz/donnees`. Also prepares the `etat` volume, the state of nabd-rs (`/var/lib/nabz`: microphone channel, bass and treble), and creates the folders nabweb-rs and the services write to (remembered tags, choreographies…). |
| `base` | PostgreSQL 17, database `pynab` empty at first, like a new rabbit, kept in the `base` volume; reachable through its local socket only, as on the rabbit. |
| `nabd` | The real `nabd-rs`, **without hardware**: no LEDs, no ears, no button, no sound, no NFC reader (it says so in its log), but it serves the protocol on 127.0.0.1:10543 as on the rabbit: queue, states, sleep, choreographies, answers. |
| `nabweb` | `nabweb-rs migrate` (the schema), then the interface on 127.0.0.1:8000, in the network of `nabd`. |
| `nginx` | The rabbit's nginx site (`nabweb-rs/nginx-site.conf`), but for three lines (port 8080, no IPv6, nabweb-rs over TCP), with the repository's static files. |

The interface only listens on the machine (`127.0.0.1:8080`): it has no password. A change to
the code or the templates (compiled into nabweb-rs) needs `docker compose up` again, which
rebuilds what changed. A static file (CSS, JS) shows by reloading the page.

### What works, what does not

- **Works**: the pages, in French and in English; the cards of the services and saving them
  to the database; the choreographies, saved in the `donnees` volume, and their preview
  (nabd-rs plays it, without LEDs); sleep and wake-up; bass and treble, kept in the `etat`
  volume (with no sound to hear).
- **Does not work**: playing a sound (no sound card: nabd-rs answers an error); everything that
  goes through sudo (reloading nabz, password, volume, time zone, SSH, upgrade, backup,
  third-party applications), whose failure nabweb's log reports. nabz does not run in this
  environment: a service does not react to its card. No NFC tag, no microphone.
- After a change in the repository's `donnees/`: `docker compose down -v`, then `up`.

### Seeing what happens

```sh
docker compose logs -f nabd nabweb                # the logs
RUST_LOG=debug docker compose up                  # more detail in the logs
docker compose exec base psql -U pynab pynab      # the database
```

## An emulated rabbit

An SD card image of the rabbit (a `nabz-….img.xz` published with a release, or built: see
[The image](image.md)) under `qemu-system-arm`, with the network. It is not an imitation:
the kernel, DietPi, nabz and its services are the image's. The `lapin` service only starts
with its profile:

```sh
NABZ_IMAGE=/some/folder/nabz-X.Y.Z-….img.xz docker compose --profile lapin up lapin
# then http://localhost:8081/ ; SSH: ssh -p 2222 root@127.0.0.1
docker compose --profile lapin stop lapin        # turn it off (its SD card is kept)
docker volume rm nabz-dev_lapin                  # erase its card, to start again from the image
```

- **The first start** decompresses the image into the `lapin` volume, then the rabbit makes
  its first boot, like a new card: nabz, then DietPi's installation, which downloads its
  packages (count 25 to 40 minutes). The System page says so while it installs. Later
  starts go on from the same card.
- **Its serial console** is the service's log: `docker compose logs -f lapin`. After a few
  seconds, DietPi only lets the kernel's serious errors through there: the rest is in the
  rabbit's journal (`journalctl`, over SSH).
- **What it lacks**: no Wi-Fi, no Bluetooth, no TagTagTag board (sound, ears, LEDs, NFC
  reader): nabd-rs says so in its log, `tagtagtag-mixerd` and `nabz-wifi` restart in a
  loop. A single emulated ARMv6 processor: an update that rebuilds the drivers takes long
  there. For now, this is the case of an update to 1.10.1 from an older image (1.5.0, the
  last published ARMv6 image): its last step rebuilds the board's drivers, and the rabbit
  hardly answers meanwhile. A coming image will have all the drivers already installed.
- **The container** is built once (`../image/qemu-lapin.Dockerfile`, image
  `nabz-dev-lapin`): the same Debian image as `image/essai-qemu.sh`, with qemu installed.
  The preparation of the card (device tree, USB network) is that of
  `image/qemu-lapin.sh`, shared with `essai-qemu.sh --reseau`.

## The images

Every image is pinned by digest in `nabz-rs/epingles.sh`, the file the test scripts read too:
rust-musl-cross (`IMAGE_RUST`), PostgreSQL 17 (`IMAGE_POSTGRES_17`), nginx 1.18 (`IMAGE_NGINX`).
Compose reads it through `nabz-rs/dev/.env`, a link to that file: hence `docker compose` run in
`nabz-rs/dev/`. A digest is changed in `epingles.sh`, and in the few copies left (workflows); the
`epingles` step of the [battery](batterie.md) checks that they are the same.

## Towards ARMv7

Nothing is in place for ARMv7. When the time comes, a `cargo-armv7` service modelled on
`cargo`, with an image of that target pinned the same way and its linker: see
[Building and testing the image](image.md#towards-armv7).
