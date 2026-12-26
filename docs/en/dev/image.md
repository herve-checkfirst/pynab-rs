**English** · [Français](../../dev/image.md)

# Building and testing the image

The summary for whoever touches the SD card image. The details (steps, checks, pins, updating
the DietPi image, acceptance on a rabbit) are in
[nabz-rs/image/README.en.md](../../../nabz-rs/image/README.en.md); installation by the owner, in
[docs/en/installation.md](../installation.md#installing-from-the-image).

[Back to contents](README.md)

## In short

```sh
cd nabz-rs
./build.sh && paquet/fabriquer-paquet.sh 1.6.0          # a local package, in target/paquet
image/fabriquer-image.sh --emulation --paquet target/paquet --sortie /a/folder
image/essai-qemu.sh /a/folder/nabz-1.6.0-dietpi-trixie-armv6-YYYYMMDD-COMMIT.img.xz 20
image/test-image.sh --paquet target/paquet --sortie /a/folder   # the interruptions
image/fabriquer-image.sh --carte zero2 --paquet target/paquet --sortie /a/folder  # Zero 2 W
```

- **What you need**: Docker, about 8 GiB free, three quarters of an hour on an 8-core PC.
- **What happens**: the official DietPi image (checked by its checksum and its signature),
  enlarged, mounted through loop devices in a **privileged** container, then
  `install.sh --image` in a confined ARM chroot (bubblewrap) under the machine's `qemu-arm`
  emulation (`--emulation`, once per PC boot), then the checks, the shrinking and the
  compression.
- **The result**: `nabz-X.Y.Z-dietpi-trixie-armv6-YYYYMMDD-COMMIT.img.xz` and its checksum
  (`armv7` with `--carte zero2`, for the Raspberry Pi Zero 2 W).
- **The version**: that of the repository (`nabz-rs/Cargo.toml`) or that of the local package
  given by `--paquet`.

## Known pitfalls

- **The partition names**: sfdisk names the partitions of the work file `FILE1` and `FILE2`
  because its name (`.img.travail`) does not end with a digit; otherwise it would be `FILEp1`.
  Do not rename this file without changing how the partitions are read (`dans-conteneur.sh`).
- **The container's DNS** sometimes fails (DietPi download, apt, git of the drivers): run the
  build again. The cache (`SORTIE/cache`) keeps what is already downloaded.
- **Stopping a build**: Ctrl-C, or `docker stop nabz-image` from another terminal. The container
  unmounts and releases its loop devices; the image already in the output stays intact. Never
  `docker kill -s KILL`: it leaves the loop devices attached (to detach by hand, `losetup -d`).
  One build at a time: the name `nabz-image` is fixed.
- **Do not change the repository during a build**: the image's name carries the commit, read at
  the start (`git rev-parse`, followed by "+ modifié" if the working copy has changes); a change
  along the way would give an image that no longer matches its name.
- **logind broken at the end of DietPi's installation**: `systemctl reboot` then fails.
  `nabz-suivi-installation` falls back on `systemctl start reboot.target
  --job-mode=replace-irreversibly` (`image/suivi-installation.sh`, tried by
  `test-attente-reseau.sh`). Any reboot asked at the end of the installation must keep this
  fallback.
- **The Pi's clock**: the Pi Zero has no battery. Until network time, it starts again from the
  date saved by `fake-hwclock`, which the image sets to the build date (`finir-image.sh`). A date
  check (certificate, signature) before network time must take it into account.
- **The Wi-Fi country**: `cfg80211.ieee80211_regdom=FR` in `cmdline.txt`, from boot (channels 12
  and 13); without it, the kernel stays in "world" mode until NetworkManager.
- **Everything pynab installed must be ported**: a flashed rabbit only has what the image
  installs. NabBlockly, for example, is cloned at its pinned commit and built with Trixie's
  Erlang (`dans-image.sh`), installed stopped, without root. Before adding or removing a piece,
  compare with what pynab's installation did.
- **Raspberry Pi Imager** offers to "customise" the image: answer No (not tried).

## The tests

| Test | What it sees | What it does not see |
|---|---|---|
| `test-image.sh --syntaxe` | The syntax of the scripts, in a few seconds. | Everything else. |
| `test-image.sh` | An interrupted build (failure, Ctrl-C, terminal closed) leaves no loop device, container or work file. | A complete image. |
| The build | Its checks: what the installation installed, the confinement. | The first boot. |
| `essai-qemu.sh` | The kernel, systemd, the first boot of DietPi and of nabz, without hardware (`NABZ_SIMULE=1`: on the simulated hardware of nabd-rs, see [Working without a rabbit](sans-lapin.md#a-simulated-rabbit)). | Wi-Fi, Bluetooth, sound, ears, LEDs, NFC. |
| A real rabbit | Everything: [the acceptance](../../../nabz-rs/image/README.en.md#acceptance-on-a-real-rabbit). | |

## The Raspberry Pi Zero 2 W (ARMv7)

`fabriquer-image.sh --carte zero2` builds the Zero 2 W image, in 32 bits: the ARMv7 DietPi
image (Debian armhf), its `rpi-v7` kernel (`kernel7.img`), the drivers built for it. What
depends on the board is only in `image/cartes.sh`; everything else is shared with the Zero W
image. There is **only one package**: the ARMv6 binaries (`arm-unknown-linux-musleabihf`) run
on ARMv7, so no `armv7` Rust target, no `-armv7` archive, and `nabz-upgrade` does not change.
`essai-qemu.sh` boots the image under `-M raspi2b` (Cortex-A7), with the Pi 2 B device tree:
qemu does not emulate the Zero 2 W.

Rabbits have run on a real Zero 2 W since 1.9.2: radio, audiobooks, NFC tags, the button and the
web interface work; voice commands are still under investigation
([issue #3](https://github.com/herve-checkfirst/pynab-rs/issues/3)). Not confirmed yet: the ears,
the LED driver (`ws281x-sys`, which depends on the Pi model) and Bluetooth (see the acceptance in
[nabz-rs/image/README.en.md](../../../nabz-rs/image/README.en.md#acceptance-on-a-real-rabbit)).
See also [Building nabz](../compilation.md#armv7-raspberry-pi-zero-2-w-pi-3-and-pi-4-in-32-bits).
