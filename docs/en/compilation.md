**English** · [Français](../compilation.md)

# Building nabz

For those who want to build the rabbit's programs themselves, rather than install a published
release. Everything happens in Docker, on a Linux computer: nothing else to install.

[Back to contents](README.md)

## Prerequisites

- Docker, usable by your account.
- The repository, cloned.
- An Internet connection the first time: the build image and the Rust dependencies are
  downloaded, then kept.

## ARMv6: the Raspberry Pi Zero W

This is the rabbit's target, and the only one set up in the repository.

### Building

```sh
cd nabz-rs
./build.sh
```

Without arguments, `build.sh` runs, in Docker:

```sh
cargo build --release --workspace --locked --target arm-unknown-linux-musleabihf
```

- **The image** is `ghcr.io/rust-cross/rust-musl-cross`, pinned by its digest (sha256) in
  `build.sh`: the same toolchain every time. The same digest is copied into the other scripts
  and into the CI workflows; it is changed everywhere at once (the list is in
  [nabz-rs/README.en.md](../../nabz-rs/README.en.md), "Building").
- **The target** `arm-unknown-linux-musleabihf` produces **static ARMv6** binaries (musl): they
  do not depend on the libraries of the rabbit's system.
- **The release profile** optimises for size, with link-time optimisation (LTO), a single
  codegen unit per crate, stripped symbols, and abort on panic (`[profile.release]` in
  `nabz-rs/Cargo.toml`). This is what makes the binaries small, at the cost of a longer and
  more memory-hungry build.
- **The cache**: downloaded dependencies stay in the Docker volume `nabz-cargo`, the build in
  `nabz-rs/target/`. Subsequent builds are much faster.

The binaries come out in `nabz-rs/target/arm-unknown-linux-musleabihf/release/`: `nabz`,
`nabd-rs`, `nabz-kws`, `nabweb-rs`, `nabz-wifi`, `nabz-bt` (the Bluetooth of the
[Welcome home](accueil.md)) and `nabz-sudoku` (the [Sudoku](sudoku.md), a
[third-party application](applications-tierces.md)).

### Time and memory

The repository gives no measurement of time or memory: they depend on the machine. On a
machine short of memory, limit the number of parallel build jobs:

```sh
CARGO_BUILD_JOBS=2 ./build.sh
```

`build.sh` passes `CARGO_BUILD_JOBS` to cargo, in the container.

### Any other cargo command

With arguments, `build.sh` runs `cargo` with those arguments, in the same image:

```sh
./build.sh test --workspace --target x86_64-unknown-linux-gnu        # the tests, on the machine
./build.sh clippy --workspace --all-targets --target arm-unknown-linux-musleabihf -- -D warnings
./build.sh fmt --all
./build.sh build -p nabd-rs --target x86_64-unknown-linux-gnu        # a single program, for the machine
```

The tests are built and run for the machine (`x86_64-unknown-linux-gnu`), not for the rabbit.
Without `--workspace`, cargo only handles the root crate (`nabz`).

### Checking the binaries under emulation

```sh
./test-armv6.sh
```

The script runs the ARMv6 binaries under `qemu-arm -cpu arm1176`, the emulation of the Pi Zero
W's processor (ARMv6, without NEON). An ARMv7 instruction stops the program there: that is the
classic trap, an ARMv7 binary crashes on the Pi Zero with "Illegal instruction". It checks:

- the startup of `nabd-rs`, `nabz` and `nabweb-rs`;
- in `nabweb-rs`: password hashing, the server, logging in, and a TLS handshake against a local
  server.

Without `qemu-arm` on the machine, it reruns itself in the `build.sh` image. The CI runs it
after every ARMv6 build.

### Making a release archive

```sh
nabz-rs/paquet/fabriquer-paquet.sh 0.2.0
```

From the binaries in `target/arm-unknown-linux-musleabihf/release/`, the script writes into
`nabz-rs/target/paquet/`:

- `nabz-0.2.0-armv6.tar.gz`: the programs, systemd units, interface files, voice command
  model, installation scripts;
- `nabz-donnees-0.2.0.tar.gz`: the sounds and choreographies, for a new rabbit;
- `SHA256SUMS`: the checksums of the two archives.

The archives are reproducible: same sources, same archives. A release installable through the
Upgrade section of the System page must also be signed (`SHA256SUMS.sig`) with the author's key: see
[Publishing a release](dev/publier.md#release-signing). A rabbit refuses an
unsigned release, or one signed with a key other than the one it has.

### Making the SD card image

```sh
nabz-rs/image/fabriquer-image.sh --emulation --version 1.11.0          # the published version
nabz-rs/image/fabriquer-image.sh --emulation --paquet nabz-rs/target/paquet   # a local package
```

The script writes into `nabz-rs/target/image/` (or `--sortie FOLDER`)
`nabz-1.11.0-dietpi-trixie-armv6-YYYYMMDD-COMMIT.img.xz` and its checksum: the official DietPi image
for Raspberry Pi Zero W (Debian 13 Trixie), with nabz installed, the TagTagTag board's drivers built
for its kernel and Bluetooth prepared, with nothing unique. Everything happens in Docker, in a
**privileged** container (loop devices to mount the image's partitions); `--emulation` registers ARM
emulation in the machine's `binfmt_misc`, for as long as it stays on. An image can be built from 1.5
on. Allow about 45 minutes and 8 GiB free. The details (steps, checks, pins, updating the DietPi
image): [nabz-rs/image/README.en.md](../../nabz-rs/image/README.en.md).

### What the CI does

On every push: format, clippy for the ARMv6 target, tests on x86_64, ARMv6 build, test under
qemu, and `ruff check` for the little Python left in the repository (test scripts, model
training, tools; Django left it after 0.1.3). On a `vX.Y.Z` tag of the public repository, the
release workflow (`nabz-rs/paquet/github-release.yml`, placed as
`.github/workflows/release.yml`) reruns the tests, builds, makes the archive and creates a draft
release; signing is then done outside the CI. Proposed, not enabled yet:
`nabz-rs/image/github-image.yml` (`.github/workflows/image.yml`), which builds a version's SD
card image when it is published (signed), and attaches it to its release; its checksum is
then signed outside the CI (`signer-version.sh --image`).

## ARMv7: Raspberry Pi Zero 2 W, Pi 3 and Pi 4 in 32 bits

No build of its own for these boards: the ARMv6 package serves them too. For the Raspberry Pi
Zero 2 W, the SD card image exists (`nabz-rs/image/fabriquer-image.sh --carte zero2`, see
[nabz-rs/image/README.en.md](../../nabz-rs/image/README.en.md#which-board)).

- **The ARMv6 binaries run there as they are** under a 32-bit system: the ARMv7 instruction set
  includes the ARMv6 one, and the binaries are static. This was seen under emulation, when
  building the Zero 2 W image (`nabzctl`, `nabd-rs`) then at its first boot under
  `qemu-system-arm -M raspi2b` (Cortex-A7, the image's `rpi-v7` kernel: `nabz-wifi`), and is
  seen on real rabbits (below).
- **A native ARMv7 build** would target `armv7-unknown-linux-musleabihf`. It is not set up: it
  would need an image or a toolchain for that target (the rust-musl-cross project publishes
  some for other targets, to be checked and pinned yourself), passing the target to
  `build.sh`, and giving cargo the linker for that target (as `build.sh` does with
  `CARGO_TARGET_ARM_UNKNOWN_LINUX_MUSLEABIHF_LINKER` for ARMv6). The expected gain is small for
  the rabbit.
- **The hardware**: rabbits have run on a Pi Zero 2 W since 1.9.2: radio, audiobooks, NFC
  tags, the button and the web interface work there; voice commands are still under
  investigation ([issue #3](https://github.com/herve-checkfirst/pynab-rs/issues/3)). Not
  confirmed yet on the Zero 2 W: the ears and the LEDs (their driver depends on the Pi model).
  On a Pi 3 or a Pi 4, nothing has been tried.
- **The published archives and the upgrade** only know ARMv6: the Upgrade section of the System page
  always downloads `nabz-X.Y.Z-armv6.tar.gz`.

## AArch64: 64-bit system

Not configured either. A build for `aarch64-unknown-linux-musl` would need, as for ARMv7,
another image and another linker. Moreover, the C LED driver (`nabz-rs/ws281x-sys`) is only
built for the 32-bit ARM architecture: elsewhere, opening the LEDs always fails. A 64-bit
system that can run 32-bit programs could also run the ARMv6 binaries; this has not been
tried.

## Going further

- [nabz-rs/README.en.md](../../nabz-rs/README.en.md): building, testing the protocol without
  hardware.
- [Documentation for contributors](dev/README.md): the test battery, the Docker
  environment, deploying by hand, publishing a release.
- [nabz-rs/nabweb-rs/README.en.md](../../nabz-rs/nabweb-rs/README.en.md): the tests of the
  interface, and those of nabz, with a PostgreSQL database (`test-web.sh`).
- [nabz-rs/kws/README.en.md](../../nabz-rs/kws/README.en.md): training a voice command model.
