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
| The nabd-rs protocol | nabd-rs without hardware or simulated and `nabd-rs/tests/protocole.py` (below); the `simule` step of the battery | [PROTOCOL.en.md](../../../PROTOCOL.en.md) |
| The button, the ears, the tags, the LEDs, the accelerometer | simulated nabd-rs: `nabzctl sim …` (below) | [PROTOCOL.en.md](../../../PROTOCOL.en.md#sim-packets) |
| The Pi Zero binaries | `./test-armv6.sh`: under `qemu-arm -cpu arm1176` | [The battery](batterie.md) |
| Installation, upgrade | `paquet/test-paquet.sh` (dry run), `paquet/test-systemd.sh` (real systemd) | [The battery](batterie.md) |
| The SD card image | `image/essai-qemu.sh`, under `qemu-system-arm -M raspi0` (`raspi2b` for the Zero 2 W image), without simulation (`NABZ_SIMULE=1` to have it) (below) | [The image](image.md) |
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

## A simulated rabbit

`nabd-rs run --simulated`, or the variable `NABD_SIMULATED=1` (only `1` asks for it): nabd-rs
runs on simulated hardware, a 2022 rabbit (`2022_NFC`) without a microphone. It is the same
program, only the devices are models:

- **the ears** take the commands and turn at nearly the speed of the real ones (a turn in 4 s,
  against 4.5 s measured on a real rabbit), with the encoder and its search for the position;
- **the LEDs** keep what nabd-rs makes them show, with no strip to light: `gestalt` reports them
  (`"leds"`), and the Rabbit page shows them and follows the rabbit live, as a real one
  (`watch`);
- **the button** is read like the real one, its gestures (click, double click, hold) come from
  the same state machine;
- **the NFC reader** reads and writes the tags put on it like the real one (ST25TB and NTAG),
  remembered tags included;
- **the accelerometer** sends the gestures it is made to make (tilt, tap), by the same path as
  those of the real chip; `gestalt` reports it (`{"gravity": null}`);
- **the sound** is decoded as on the rabbit, then played at its pace without being heard: a
  command lasts as long as its sounds, and nabd-rs logs each sound it starts.

It simulates neither the ears' chip, nor the reader's radio, nor the sound card: nabd-rs simulates
what it sees of them. No microphone (no voice command, no Microphone page), and `shutdown` does
not turn the machine off. `gestalt` has `"simulated": true` (`nabzctl state`). **Safeguard**: on a
real rabbit (ears, reader, the rabbit's sound card, the rabbit's overlay), the simulation is
refused even when asked: nabd-rs logs it as an error and runs on the real hardware, with
`"simulated": false`.

Where it runs simulated, and the switch of each:

| Where | Switch | Without hardware |
|---|---|---|
| The `nabd` service of the [Docker environment](environnement.md) | `NABD_SIMULATED`, that of nabd-rs (default `1`) | `NABD_SIMULATED=0 docker compose up` (nabd-rs logs that it ignores the variable: expected) |
| The [emulated rabbit](environnement.md#an-emulated-rabbit) (qemu) | `NABZ_SIMULE`, that of `image/qemu-lapin.sh` (default `1`; `essai-qemu.sh` passes `0`) | `NABZ_IMAGE=… NABZ_SIMULE=0 docker compose --profile lapin up lapin` |

Under qemu, `NABZ_SIMULE=1` adds `systemd.setenv=NABD_SIMULATED=1` to the kernel command line,
which `image/qemu-lapin.sh` builds at each start: the card carries none of it (the image and
`essai-qemu.sh` check it). It needs an image of version 1.11 or later, or one built from the
repository: the images published up to 1.10.1 have a nabd-rs without simulation. By hand, in
`nabz-rs/`:

```sh
target/x86_64-unknown-linux-gnu/debug/nabd-rs run --simulated --pidfile /tmp/nabd.pid &
python3 nabd-rs/tests/protocole.py --simulated   # with /opt/nabz/donnees/nabd, for the sound
```

**Hands on the rabbit**: the `sim` packet ([PROTOCOL.en.md](../../../PROTOCOL.en.md#sim-packets)),
refused by a rabbit that is not simulated (`NotSimulated`), and `nabzctl sim`, on the rabbit or
with `--host`:

```sh
nabzctl sim button click              # a click; "click click": a double click
nabzctl sim button down               # pressed, until "nabzctl sim button up"
nabzctl sim ear left 8                # the left ear turned by hand to 8 (0 to 16)
nabzctl sim tag d0:02:1b:05:04:03:02:01            # a ztamp (ST25TB) put on the nose
nabzctl sim tag 04:76:5a:12:34:56:78 --tech t2t   # an NFC sticker (NTAG)
nabzctl sim tag --remove              # the tag taken off
nabzctl sim gesture tilt_left         # tilted to the left, then straight again (tilt_right,
                                      # tilt_forward, tilt_back, tap, double_tap)
nabzctl monitor                       # what the services get
nabzctl state                         # the state, the ears and the LEDs (gestalt)
```

Three clicks in a row turn the rabbit off, as on a real one: nabd-rs plays nothing any more,
it has to be restarted.

`nabd-rs/test-simule.sh` (the `simule` step of the [battery](batterie.md)) plays
`protocole.py` in a container, without hardware then simulated: a tag put on and a remembered
tag (`rfid_event`), a click that cancels a command (`canceled`), a choreography that turns the
ears (their positions in `gestalt`), a sound played at its pace.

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
choreographies, its updates from the System page, as on a rabbit. With an image of version
1.11 or later, its nabd-rs is simulated (above), and nabz should answer the tags and the button
there as on a rabbit: not yet seen end to end. See
[Environment](environnement.md#an-emulated-rabbit), and the test to run there by hand.

## The limits

- **qemu** (`raspi0`, `raspi2b`) has **no Wi-Fi, no Bluetooth, no TagTagTag board** (sound, ears,
  NFC, LEDs: nabd-rs simulates them, see above): without `--reseau`, DietPi's first boot waits for
  the network there, as expected. Without the board, `tagtagtag-mixerd` and `nabz-wifi` restart in
  a loop there. systemd does not mount the boot partition on `/boot/firmware` there (cause
  unknown): to check on a rabbit. The emulated rabbit has a single ARMv6 processor: an update that
  rebuilds the drivers takes long there, and it barely answers meanwhile.
- **qemu-arm** (`test-armv6.sh`) only checks the instruction set and the startup, not the
  hardware.
- **The Docker environment** has neither sudo nor nabz: privileged actions fail, and a saved
  card changes nothing on the rabbit.
- **The simulated rabbit** does not tell whether the real hardware follows: its models take
  what nabd-rs sees of the driver, not the chip, and its sound cannot be heard.
- **Only a real rabbit** tells whether the sound, the ears, the LEDs, the NFC reader, the
  microphone, the Wi-Fi (access point, portal) and Bluetooth work, and how much memory and time
  each thing takes on a Pi Zero. The acceptance of an image on a rabbit:
  [nabz-rs/image/README.en.md](../../../nabz-rs/image/README.en.md#acceptance-on-a-real-rabbit).
