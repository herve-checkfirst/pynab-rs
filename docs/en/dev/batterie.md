**English** · [Français](../../dev/batterie.md)

# The test battery

`nabz-rs/batterie.sh` runs the full test battery (except the full image build, the switchovers and
the Warren: see below), one step at a time, in order, and stops at the first one that fails.
This is what must pass before a pull request and before each release.

[Back to contents](README.md)

## Running it

You need Docker and `shellcheck` on the machine; the rest runs in containers (images pinned by
digest). The `image` and `image-zero2` steps need a privileged container (loop devices), like building the image.

```sh
cd nabz-rs
./batterie.sh                    # every step
./batterie.sh tests web          # only those, in that order
./batterie.sh --rapide           # the quick steps (about 8 min)
./batterie.sh --sans-image       # all but fabrication, image and image-zero2 (about 30 min)
./batterie.sh --liste            # the steps
CARGO_BUILD_JOBS=4 ./batterie.sh # fewer parallel compilations (memory)
```

- **Log** of each step: `nabz-rs/target/batterie/<step>.log`.
- **Summary** (step, code, duration): `nabz-rs/target/batterie/resume.txt`.
- **Exit code**: 0 if every step passes; otherwise that of the first failing step, whose last
  20 log lines are shown; 64 for an unknown step.

**When to run what**:

- **while working and after a merge**: `--rapide` (pins, fmt, x86 clippy, tests, `simule`,
  shellcheck); a slower step only if the change touches it (`web` for the web, `paquet` for
  the package…);
- **before a release without an image**: `--sans-image`, once, on the final version;
- **before a release that publishes an image** (the image or what it installs changed): every
  step, once.

**Replaying a step**: `./batterie.sh <step>`. The steps after `arm` read the binaries of
`target/arm-unknown-linux-musleabihf/release/`, and `image` reads the package of `fabrication`:
after a code change, replay `arm` (and `fabrication`) first. Run without `arm` before them,
`fabrication`, `image` and `image-zero2` refuse to start if the binaries are older than the Rust sources or
the templates: `./batterie.sh arm fabrication image`.

## The steps

Indicative durations on an 8-core PC, cargo's cache already filled; the first build takes much
longer.

| Step | What it checks | Duration |
|---|---|---|
| `epingles` | The Docker images are pinned by digest in `nabz-rs/epingles.sh`, read by the scripts and by `dev/compose.yaml`. The step checks that the copies left (workflows, nabz-voix's Dockerfile, a comment) carry the same digests, and that no `image:`, `FROM` or `docker run` line takes an image without a digest (images built on the spot aside). | 1 s |
| `fmt` | `cargo fmt --all -- --check`: the code is formatted. | 2 s |
| `clippy-x86` | `cargo clippy` on the whole workspace, tests included, for the machine, without a single warning (`-D warnings`). | 30 s to 1 min |
| `tests` | `cargo test --workspace` on the machine (the tests that need PostgreSQL are skipped: see `web`). | 2 min |
| `simule` | `nabd-rs/test-simule.sh`: the nabd-rs protocol end to end (`nabd-rs/tests/protocole.py`), nabd-rs started in a container without hardware, then simulated: a tag put on the nose (and a remembered tag), a click that cancels a command, a choreography that turns the ears, a sound played at its pace. Built for the architecture of the Docker engine (aarch64 on an Apple Silicon Mac, even with `DOCKER_DEFAULT_PLATFORM=linux/amd64`: the sound decoder fails now and then under Rosetta). | 30 s, plus a first aarch64 build of a few minutes on an arm64 engine |
| `piper` | `test-piper.sh`: the phonemes of nabz-piper, the local voice, compared with those of Piper itself, phrase by phrase, on the corpus `nabz-piper/corpus` (numbers, dates, first names, apostrophes, emojis, English words, punctuation), in Debian 13 with its espeak-ng 1.52 (the rabbit's); the known differences (different espeak-ng dictionaries) are listed in `corpus/ecarts-connus.txt`. `test-piper.sh --refaire` makes the corpus again with piper-tts, the voice server's. | 1 min |
| `clippy-arm` | `cargo clippy` for the rabbit (`arm-unknown-linux-musleabihf`), without warnings. | 1 min |
| `arm` | `./build.sh`: the rabbit's ARMv6 binaries, in release. | 3 to 8 min |
| `armv6` | `test-armv6.sh`: the ARMv6 binaries under `qemu-arm -cpu arm1176` (the Pi Zero's processor): startup, Argon2, login, TLS, Sudoku, signed publication of an application. An ARMv7 instruction stops the program there. | 20 s |
| `shellcheck` | The scripts of the rabbit and of the image in full (`shellcheck -x`), the test scripts for warnings only (`-S warning`). | 40 s |
| `web` | `nabweb-rs/test-web.sh`: the tests that need PostgreSQL (17 and 15), and the schema of `nabweb-rs migrate` compared with that of a pynab rabbit (17, 15, 13). | 1 to 3 min |
| `nginx` | `nabweb-rs/test-nginx.sh`: the rabbit's nginx site (nginx 1.18), third-party applications and backup included. | a few s |
| `paquet` | `paquet/test-paquet.sh`: the archive and the upgrade, dry run (signature, rollbacks, power cuts, moving the data). | 1 min |
| `attente-reseau` | `image/test-attente-reseau.sh`: waiting for the network and following the image's installation, dry run. | a few s |
| `systemd` | `paquet/test-systemd.sh`: the installation and its resumptions under a real systemd 247 (privileged Debian 11 container), then PostgreSQL, nabd-rs and nabz at boot under Debian 13 Trixie. | 6 min |
| `sauvegarde` | `nabzctl/test-sauvegarde.sh`: backup and restoration end to end, PostgreSQL 17, 15 and 13. | 2 min |
| `fabrication` | `paquet/fabriquer-paquet.sh`: the archive of the repository's version, in `target/batterie/paquet`. | a few s |
| `image` | `image/test-image.sh`: building the image, interrupted at each stage (failure, Ctrl-C, terminal closed), leaves nothing behind. The DietPi image is kept in `target/batterie/cache`. | several minutes per test, six tests |
| `image-zero2` | `image/test-image.sh --carte zero2`: the same tests on the DietPi image of the Raspberry Pi Zero 2 W (ARMv7), kept in the same cache. | several minutes per test, six tests |

## What the battery does not do

- **The full image build** (three quarters of an hour) and its run under qemu:
  [Building and testing the image](image.md).
- **The dry runs of the switchovers** (`nabweb-rs/test-bascule.sh`, `nabz-wifi/test-bascule.sh`)
  and **the Warren** (`./test-garenne.sh`, three rabbits on a local Nostr relay): to run when
  touching those parts.
- **The real rabbit**: sound, ears, LEDs, NFC, microphone, Wi-Fi, Bluetooth, and the gestures
  of the accelerometer: facing the rabbit, tilting the rabbit to your left must show "Tilt it to
  your left" in the Gestures section of the Rabbit page (otherwise, swap `tilt_left` and
  `tilt_right` in the table `SHOWN` of `nabweb-rs/src/pages/gestures.rs`, and nowhere else);
  "towards you" and "away from you" likewise; a gesture set does its action while idle, nothing
  while the rabbit plays, and only once for two taps a few seconds apart.
  The sensor of the room: the Room section shows a measure (and "The rabbit has just started:
  the measure will be right in about N minutes." for the 45 minutes after the start), the
  correction typed from a thermometer changes the measure and the chart, **Tell the
  temperature** speaks, `nabd_climate_reading` gains a row a minute once the measure is settled;
  on a board without a sensor, a single line, and the journal of nabd-rs says so once.

One build at a time on the machine: the battery, `build.sh` and the image build compile into the
same `target/` folder and the same `nabz-cargo` volume.
