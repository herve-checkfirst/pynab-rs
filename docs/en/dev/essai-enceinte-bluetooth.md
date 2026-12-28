**English** · [Français](../../dev/essai-enceinte-bluetooth.md)

# Trial of the Bluetooth speaker

The trial plan of the [design note](enceinte-bluetooth.md), on a real rabbit, step by step: what
to run, what to look at, and how to undo everything. It tells whether the recommended option
holds on a Pi Zero W (memory, CPU, sound and Wi-Fi dropouts, Welcome home) before writing the
code.

[Back to the contents](README.md)

## What the trial needs

- The everyday rabbit, on **Raspbian 13 Trixie** (ARMv6; the nabz image or DietPi Trixie), its
  Bluetooth prepared (the image does it; otherwise `activer-bluetooth.sh`, see
  [Welcome home](../accueil.md#setting-up-bluetooth-once)). The trial is done on it (decision 1
  of the note): the script is reversible, and `defaire` puts everything back as before.
- Welcome home set up with at least one phone (step 7).
- A phone to play music, a second one if possible (iPhone and Android, at best).
- A PC on the same network, with a big file (100 MB at least) to load the Wi-Fi.
- SSH as root on the rabbit (`ssh root@nabaztag.local`, or its address, such as `192.0.2.10`).

The trial script, `nabz-rs/nabz-bt/essai-enceinte.sh`, **is not in the nabz package**. It changes
nothing in the rabbit's boot: `bluetoothd`, `bluealsa` and `bluealsa-aplay` run in transient units
(`systemd-run`), which a reboot stops. It notes what it adds (packages, masks, pairings) in
`/var/lib/nabz/essai-enceinte`, so that `defaire` removes only that. The sound goes **straight to
the card** (`bluealsa-aplay`), without nabd-rs: while the phone plays, the rabbit cannot say
anything else (that is step 6).

From the repository, on the PC:

```sh
scp -O nabz-rs/nabz-bt/essai-enceinte.sh root@nabaztag.local:/root/
```

`-O`: the old protocol of `scp`; the rabbit has no `sftp-server`, which `scp` uses otherwise.

Its commands: `preparer` (prepare), `demarrer` (start), `appairer` (pair), `etat` (state),
`mesurer [SECONDS]` (measure), `oublier` (forget), `arreter` (stop), `defaire` (undo). `mesurer`
writes a line every 10 s: the time, the rabbit's available memory, then for each unit its memory
(MB) and its share of one core (%); the units followed are the trial's (`aplay`, `bluealsa`,
`bluetoothd`), `nabd-rs` and `nabz-bt`; last, the chip's scan (`PSCAN`: connectable, `ISCAN`:
discoverable) and the number of streams playing. At the end: Wi-Fi latency to the router (a ping
every 0.5 s) and the number of sound card underruns. Keep each measurement:
`… mesurer 300 | tee /root/mesure-X.txt`.

**Paste neither Bluetooth addresses nor phone names into a report**: the script writes none in
its measurements; `bluetoothd`'s journal may (step 8).

## 0. The reference, before anything

```sh
/root/essai-enceinte.sh mesurer 300 | tee /root/mesure-0-repos.txt
```

Then the same **during a radio** (a tag, the voice command "radio", or the Services page): that
is the cost of nabd-rs's chain (decoder, bass and treble, `aplay`), which the recommended option
will reuse (a raw Bluetooth stream will cost less to decode than an MP3):

```sh
/root/essai-enceinte.sh mesurer 300 | tee /root/mesure-0-radio.txt
```

## 1. Installing BlueALSA

Checked on 2026-12-27 on Hervé's rabbit: Raspbian 13 Trixie, `armv6l`, `bluez-alsa-utils`
4.3.1-3 available. A quick check before installing, changing nothing:

```sh
grep PRETTY_NAME /etc/os-release; uname -m
LC_ALL=C apt-cache policy bluez-alsa-utils | grep Candidate
```

Expected: `Raspbian GNU/Linux 13 (trixie)`, `armv6l`, `4.3.1-3` (or newer). Then:

```sh
df -h /
/root/essai-enceinte.sh preparer
df -h /
```

- The script repeats the system and the candidate version, then masks `bluealsa.service` and
  `bluealsa-aplay.service` **before** installing `bluez-alsa-utils` (otherwise the package starts
  them), then lists the added packages and their size.
- **To note**: the list and the size; the space taken (`df`). Should the package be missing
  (another rabbit, a misconfigured repository), the script says so and stops without changing
  anything.

## 2. Starting the speaker, Welcome home off

In the interface, Services page, **Welcome home** row: turn the switch off (this erases the
phones' states; they come back in a minute when it is turned on again). Then:

```sh
/root/essai-enceinte.sh demarrer
/root/essai-enceinte.sh etat
```

- Expected: the three units `active`; `hciconfig` shows `UP RUNNING PSCAN` (connectable, not
  discoverable); `Discoverable: no`, `Pairable: no`.
- **To note**: the memory of each unit at rest (`etat`). If the kernel does not count memory per
  control group (Raspberry Pi kernels often turn that counter off), the script adds up the
  resident memory of the unit's processes: a `~` before the figure says so.

## 3. Pairing a phone

```sh
/root/essai-enceinte.sh appairer
```

For 2 minutes, on the phone: Settings, Bluetooth, tap **Nabaztag** (another name:
`ESSAI_NOM="Living room rabbit" /root/essai-enceinte.sh demarrer`, after `arreter`).

- **To note**: does the phone see "Nabaztag" right away? Does it ask anything (Android: "Pair?")?
  How long does pairing take? Does the phone list it as a speaker (icon)?
- After the window, `etat` says `Discoverable: no` and the number of paired phones. If pairing
  fails, `/run/essai-enceinte/appairage.log` says why.

## 4. Listening, measuring

Play some music on the phone, 1 or 2 metres from the rabbit, and meanwhile:

```sh
/root/essai-enceinte.sh mesurer 300 | tee /root/mesure-4-musique.txt
```

- **To note**: does the sound come out, clean? Dropouts (how many in 5 minutes)? The CPU share of
  `bluealsa` and `aplay`, their memory, the rabbit's available memory; Wi-Fi latency compared to
  the reference.
- Volume: do the phone's buttons change the rabbit's volume? Does the rabbit's volume (Rabbit
  page) apply? Then the same with volume over AVRCP: `/root/essai-enceinte.sh arreter`, then
  `ESSAI_BLUEALSA=--a2dp-volume /root/essai-enceinte.sh demarrer`, and play again.
- Delay: with a video on the phone, is the sound annoyingly late?
- The stream format: `etat` during music shows `Format`, `Channels` and `Sampling` (the rate,
  44,100 or 48,000 Hz) and the selected codec; note them, nabd-rs will read them (`decode
  --raw`).

## 5. Wi-Fi under load, distance

On the PC, in a folder holding a big file (for instance `gros.bin`):

```sh
python3 -m http.server 8000
```

On the rabbit, in a second SSH terminal, first **without music**, then **with**:

```sh
curl -o /dev/null -w '%{speed_download} bytes/s\n' http://192.0.2.20:8000/gros.bin
```

(replacing the address with the PC's), while a `mesurer 120` runs in the first one.

- **To note**: throughput without and with music; sound dropouts during the download; Wi-Fi
  latency.
- Then music alone, the phone at 5 metres, then in another room: from where does the sound
  stutter?
- Optional: the same after `iw wlan0 set power_save off` (undone at reboot).

## 6. Edge cases

| Trial | To note |
|---|---|
| Pause on the phone, then play | Does the sound come back? How long does `etat` show the stream "playing" after the pause? |
| The phone goes out of range, then comes back | Does the phone switch to its own speaker? Does it reconnect by itself on return, or must it be chosen by hand? |
| The phone's Bluetooth off then on | Reconnects by itself? |
| A second phone (`appairer` again), both play | Expected (decision 4, `--single-audio`): the first one playing is heard. Does the second take over when the first stops, or must it start again? |
| During music, Rabbit page, **Surprise** | Expected: no sound from the rabbit (card busy); `journalctl -u nabd-rs --since -2min` says why. |
| A radio plays, then the phone starts its music | Expected: no sound from the phone; `journalctl -u essai-enceinte-aplay --since -2min`. |
| A phone call during music | Does the call stay on the phone? Does the music come back afterwards? |
| `systemctl restart nabd-rs` during music | Does the music go on (it does not go through nabd-rs in the trial)? |

## 7. Welcome home during the speaker

Music stopped, phone still connected, turn **Welcome home** on again in the interface and wait
2 minutes, then:

```sh
/root/essai-enceinte.sh etat
```

- Expected (this is what the design must change): `PSCAN` is gone, because `nabz-bt` makes the
  chip not connectable at each question. The connected phone stays connected.
- Play music again, and `mesurer 300 | tee /root/mesure-7-accueil.txt`: **does the sound stutter
  at each Welcome home question** (one per phone of the list, about every minute)? Is the phone
  that plays shown **At home** on the row?
- Disconnect the phone (in its Bluetooth settings), then try to reconnect it: expected, it cannot
  while `PSCAN` is missing. Note it.
- A pairing window (`appairer`) with Welcome home on: does it stay open 2 minutes? (Expected: no,
  closed at the first question.)

## 8. The journal and privacy

```sh
journalctl -u essai-enceinte-bluetoothd -u essai-enceinte-bluealsa -u essai-enceinte-aplay |
  grep -cE '([0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}'
journalctl -u essai-enceinte-bluetoothd -u essai-enceinte-bluealsa -u essai-enceinte-aplay |
  grep -vE '([0-9A-Fa-f]{2}:){5}' | tail -n 40
```

- **To note**: how many lines contain a Bluetooth address, and which ones (the kind of message
  only: "connection", "new stream"…, without copying the address); do the phones' names appear?

## 9. Rebooting, then undoing everything

```sh
reboot
```

After the reboot: the trial's units are gone (`/root/essai-enceinte.sh etat`), and Welcome home
works as before (Welcome home row: phones **At home** in about a minute). That proves the trial
does not touch the boot.

To undo:

1. On each phone: Bluetooth, **Nabaztag**, **Forget this device**.
2. On the rabbit:

   ```sh
   /root/essai-enceinte.sh defaire
   reboot
   ```

   `defaire` forgets the phones (after a reboot of the rabbit, `bluetoothd` no longer runs:
   `demarrer` first, then `defaire`), stops the units, erases what appeared in
   `/var/lib/bluetooth` and `/var/lib/bluealsa` during the trial, removes the added packages
   (`apt-get` asks for confirmation: check the list), unmasks the two units it had masked.
3. After the reboot, check:

   ```sh
   dpkg -l bluez-alsa-utils          # no longer installed
   ls /etc/systemd/system/ | grep -i bluealsa   # nothing
   readlink /etc/systemd/system/bluetooth.service   # /dev/null: still masked
   hciconfig hci0                    # after a Welcome home question: UP RUNNING, without PSCAN or ISCAN
   rm /root/essai-enceinte.sh /root/mesure-*.txt
   ```

## The results to report

| Measurement | Zero W | Zero 2 W |
|---|---|---|
| Packages added, space taken | | |
| System, version of `bluez-alsa-utils` | Raspbian 13, armv6l, 4.3.1-3 | |
| Memory at rest: `bluetoothd`, `bluealsa`, `aplay` (MB) | | |
| During music: CPU of `bluealsa` and `aplay` (%) | | |
| nabd-rs during a radio (%, MB): the chain the recommended option reuses | | |
| The rabbit's available memory, before and during | | |
| Dropouts in 5 min: phone at 1 m, at 5 m, another room | | |
| Dropouts during a download; Wi-Fi throughput without and with music | | |
| Wi-Fi latency (average, beyond 100 ms, beyond 500 ms): reference, music | | |
| Volume: phone, rabbit, `--a2dp-volume` | | |
| Stream format: codec, `Format`, `Channels`, `Sampling` | | |
| Welcome home: `PSCAN` lost? dropouts at each question? playing phone at home? | | |
| Journal: addresses, names | To do (1.15: meanwhile, `LogLevelMax=crit` in both units) | |
| Edge cases (step 6) | | |

With these results, the design is settled: the decisions are taken (see the note), and
[what will be coded after the trial](enceinte-bluetooth.md#what-will-be-coded-after-the-trial)
says what each measurement confirms.
