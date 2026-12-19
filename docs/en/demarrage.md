**English** · [Français](../demarrage.md)

# Startup and shutdown

At startup, before the services, the rabbit turns on its LEDs and checks that the driver of its
NFC (or RFID) reader is the right one. At shutdown, it turns its LEDs off. This is what nabboot
did in pynab; nabz does it in Rust, with the same LED driver as the rest of the rabbit.

[Back to contents](README.md)

## What you see

| Moment | LEDs |
|---|---|
| Startup | All five LEDs in magenta; the Raspberry Pi's LED goes off. |
| Reader driver change (rare, see below) | The LEDs in blue, then the rabbit restarts by itself. |
| Shutdown, at the very end | The LEDs go off. |

After that, `nabd-rs` takes over the LEDs, and the Wi-Fi gives its colour to the nose (see
[Wi-Fi](wifi.md)).

## The NFC or RFID reader

Depending on the boards, the rabbit has an NFC reader (st25r391x, TagTagTag board) or an RFID
reader (CR14). The two drivers cannot be active together. At startup:

1. if one of the two drivers has found its reader, there is nothing to do;
2. otherwise, the rabbit looks at which reader answers on the board's bus;
3. it enables the right driver in `config.txt` and comments out the other one
   (`/boot/firmware/config.txt` on Debian 13 Trixie, `/boot/config.txt` on Raspbian 11);
4. it restarts (blue LEDs) to load the right driver; not while DietPi installs itself
   (`/boot/dietpi/.install_stage` present and other than `2`), which a restart would cut
   short: with the nabz image, the restart is then deferred to the end of the installation
   (`nabz-suivi-installation`, which restarts once only: DietPi itself does not restart at the
   end), otherwise the right driver is used from the next restart.

This happens only once, for example after a board change. A copy of the old file is kept next to it,
in `config.txt.nabz-bak`, and the new one is written in such a way that a half-written file
is never left behind, even in case of a power cut.

Difference with pynab: when the line for the right driver is missing, the other one is commented
out as well. pynab left both active until a second restart.

Since 1.9.3, the installation and every upgrade also set the bus of the board (I2C: the NFC
reader and the sound) to 400 kHz instead of 100 kHz: the line `dtparam=i2c_arm_baudrate=400000`
is added right after `dtparam=i2c_arm=on`, from the next restart. The NFC reader, which polls all
the time, spends four times less time on it. A copy of the old file is kept once, in
`config.txt.avant-i2c-400k`. A speed already written in `config.txt` is kept: to go back to
100 kHz, replace the line with `dtparam=i2c_arm_baudrate=100000`.

Since 1.10.0, the installation and every upgrade also replace `/usr/sbin/netplan`. Raspberry Pi's
NetworkManager runs `netplan generate` at every boot (about fifteen seconds on a Pi Zero W, with
the Wi-Fi waiting), while nabz has no netplan file: the Wi-Fi is saved in
`/etc/NetworkManager/system-connections`. The real netplan is set aside
(`/usr/sbin/netplan.debian`, by `dpkg-divert`: its upgrades go there), and the nabz one returns at
once when there is no `.yaml` file in `/etc/netplan`, `/run/netplan`, `/lib/netplan` or
`/usr/lib/netplan`; in every other case, it runs the real one. Boot goes from 58.7 to 46.1 s, and
the Wi-Fi connects 12 s earlier. To go back to the real one, as root:
`rm /usr/sbin/netplan && dpkg-divert --rename --remove /usr/sbin/netplan` (the next nabz upgrade
puts it back).

## Checking the hardware by hand

To check a part of the rabbit, as root, with the hardware program stopped:

```sh
systemctl stop nabz nabd-rs
/opt/nabz/bin/nabd-rs test leds                  # the LEDs
/opt/nabz/bin/nabd-rs test ears                  # the ears
/opt/nabz/bin/nabd-rs test sound FICHIER.mp3     # the loudspeaker
/opt/nabz/bin/nabd-rs test button                # the button
/opt/nabz/bin/nabd-rs test nfc                   # the NFC reader
systemctl start nabd-rs nabz
```

From the web interface, the "System" page also offers a test of the LEDs and ears,
without stopping anything.

## Shutting the rabbit down

- Triple click on the button: the rabbit shuts down, even while the radio is playing (pynab
  ignored it during the radio).
- From the web interface: "System" page, "Power" section, **Shut down** button.
- From Telegram: `/eteindre` (see [Telegram](telegram.md)).

Once it is off, you turn it back on by unplugging it and then plugging it back in.

The technical details are in [nabz-rs/README.en.md](../../nabz-rs/README.en.md), "nabd-rs: the
hardware".
