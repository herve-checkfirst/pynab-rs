**English** · [Français](../../dev/sans-lapin.md)

# Working without a rabbit

Almost everything can be tried on a Linux PC with Docker. This page says what, with which tool,
and what needs a real rabbit.

[Back to contents](README.md)

## What can be tried without a rabbit

| What | How | Page |
|---|---|---|
| The code, its tests | `./build.sh test --workspace --target x86_64-unknown-linux-gnu` | [Building](../compilation.md) |
| The tests with a database | `docker compose run --rm tests` in `nabz-rs/dev/`, or `nabweb-rs/test-web.sh` | [Environment](environnement.md) |
| The web interface | `docker compose up` in `nabz-rs/dev/`, then `http://localhost:8080/` | [Environment](environnement.md) |
| The nabd-rs protocol | nabd-rs without hardware and `nabd-rs/tests/protocole.py` (below) | [PROTOCOL.en.md](../../../PROTOCOL.en.md) |
| The Pi Zero binaries | `./test-armv6.sh`: under `qemu-arm -cpu arm1176` | [The battery](batterie.md) |
| Installation, upgrade | `paquet/test-paquet.sh` (dry run), `paquet/test-systemd.sh` (real systemd) | [The battery](batterie.md) |
| The SD card image | `image/essai-qemu.sh`, under `qemu-system-arm -M raspi0` (`raspi2b` for the Zero 2 W image) (below) | [The image](image.md) |
| A whole rabbit, its interface, its updates | The emulated rabbit: an image under qemu, with the network (below) | [Environment](environnement.md#an-emulated-rabbit) |
| The Warren | `./test-garenne.sh`: three rabbits on a local Nostr relay | [The Warren](../garenne.md) |

## nabd-rs without hardware

`nabd-rs` runs on a PC: it finds no LEDs, no ears, no button, no NFC reader, says so in its log,
and serves the protocol all the same. It is not an imitation: it is the same program, with the
same queue and the same states. In the Docker environment, it is the `nabd` service. By hand,
in `nabz-rs/` (port 10543 must be free):

```sh
./build.sh build -p nabd-rs --target x86_64-unknown-linux-gnu
target/x86_64-unknown-linux-gnu/debug/nabd-rs run --pidfile /tmp/nabd.pid &
python3 nabd-rs/tests/protocole.py           # the packets of pynab's services, and their answers
```

The data directory is missing off the rabbit: nabd-rs says so, and plays neither the sounds nor
the choreographies of the services. A smaller fake nabd exists in the Rust tests (`fake_nabd` of
`nabweb-rs/src/nabd.rs`, of `nabclient`, of nabz): it answers what the test makes it answer.

## The image under qemu

```sh
nabz-rs/image/essai-qemu.sh /a/folder/nabz-X.Y.Z-dietpi-trixie-armv6-YYYYMMDD-COMMIT.img.xz 20
```

Boots a copy of the image under the emulation of the Raspberry Pi Zero, in an ordinary
container, for 20 minutes, then checks what the boots left (machine-id, first boot keys, rabbit
identifier, name). The serial consoles go into files next to the image. See
[nabz-rs/image/README.en.md](../../../nabz-rs/image/README.en.md#the-tests).

With `--reseau`, the image has the network (a qemu USB Ethernet card): DietPi's first boot
gets past the network wait and goes to the end (count 40 minutes or more), the rabbit's
interface is on `http://127.0.0.1:8081/` and SSH on port 2222 during the test, and the
rabbit's journal is written next to the image at the end:

```sh
nabz-rs/image/essai-qemu.sh --reseau /a/folder/nabz-X.Y.Z-….img.xz 60
```

## An emulated rabbit

The same image, under qemu with the network, as a service of the Docker environment, which
keeps its SD card from one start to the next: its interface, its settings, its
choreographies, its updates from the System page, as on a rabbit. See
[Environment](environnement.md#an-emulated-rabbit).

## The limits

- **qemu** (`raspi0`, `raspi2b`) has **no Wi-Fi, no Bluetooth, no TagTagTag board** (sound, ears, NFC,
  LEDs): without `--reseau`, DietPi's first boot waits for the network there, as expected.
  Without the board, `tagtagtag-mixerd` and `nabz-wifi` restart in a loop there. systemd does
  not mount the boot partition on `/boot/firmware` there (cause unknown): to check on a
  rabbit. The emulated rabbit has a single ARMv6 processor: an update that rebuilds the
  drivers takes long there, and it barely answers meanwhile.
- **qemu-arm** (`test-armv6.sh`) only checks the instruction set and the startup, not the
  hardware.
- **The Docker environment** has neither sudo nor nabz: privileged actions fail, and a saved
  card changes nothing on the rabbit.
- **Only a real rabbit** tells whether the sound, the ears, the LEDs, the NFC reader, the
  microphone, the Wi-Fi (access point, portal) and Bluetooth work, and how much memory and time
  each thing takes on a Pi Zero. The acceptance of an image on a rabbit:
  [nabz-rs/image/README.en.md](../../../nabz-rs/image/README.en.md#acceptance-on-a-real-rabbit).
