**English** · [Français](../installation.md)

# Installation

Two cases: installing nabz on a new rabbit, or moving a rabbit that already runs pynab to nabz.
The commands are run over SSH on the rabbit, as root.

[Back to contents](README.md)

## The hardware

nabz was developed on a Nabaztag:tag with the 2022 TagTagTag board (st25r391x NFC reader), a
Raspberry Pi Zero W and DietPi (Debian 11). pynab's drivers are still needed (sound, ears, NFC
reader); they are built against the 5.15 kernel, which must be kept on hold:

```sh
apt-mark hold raspberrypi-kernel raspberrypi-kernel-headers
```

Not tried: the 2019 board with a CR14 RFID reader, and the Maker Faire 2018 board (without
microphone or NFC reader).

## New rabbit

> **Warning.** `install.sh` has not yet been tried on a real rabbit. What requires the hardware
> (sound card, drivers, LEDs, ears, NFC reader, Wi-Fi) could not be checked.

### What you need

- A Raspberry Pi Zero W running DietPi or Raspberry Pi OS 11, connected to the Internet, with
  SSH access as root.
- The four files of a published release (Releases page of the public repository), in the same
  folder:
  - `nabz-X.Y.Z-armv6.tar.gz`: the programs;
  - `nabz-donnees-X.Y.Z.tar.gz`: the sounds and choreographies;
  - `SHA256SUMS` and `SHA256SUMS.sig`: the checksums and their signature.

### Checking the signing key

The installation checks the signature of the archives with the public key contained in the
archive itself. Trust therefore rests on that key: before installing, compare its fingerprint
with the one in the public repository.

```sh
tar -xzf nabz-X.Y.Z-armv6.tar.gz && cd nabz-X.Y.Z
sha256sum share/nabz-upgrade/signature-versions.pub
```

The value must be the same as that of `nabz-rs/paquet/signature-versions.pub` in the repository
(`sha256sum` on the file downloaded from the repository's web page). `install.sh` also shows it
at the start.

### Installing

In the unpacked folder:

```sh
./install.sh ../nabz-donnees-X.Y.Z.tar.gz
```

The script:

1. checks the signature and checksums of the archives and of their contents;
2. installs the system packages: PostgreSQL, nginx, NetworkManager, sound tools, what is
   needed to build the drivers;
3. builds and installs the kernel drivers (sound, ears, NFC or RFID reader);
4. creates the system users and the interface's secret key;
5. creates the PostgreSQL database, accessible only to the nabz programs, and tunes PostgreSQL
   for the Pi Zero (less memory, fewer writes to the SD card: see
   [nabz-rs/README.en.md](../../nabz-rs/README.en.md), "PostgreSQL: settings for the Pi Zero");
6. puts the sounds and choreographies in place;
7. installs the programs and creates the database schema;
8. enables and starts the services;
9. sets up the Wi-Fi with nabz-wifi, replacing comitup.

It can safely be run again: each step checks what has already been done.

### After the installation

1. Choose the web interface password (see [Web interface](interface-web.md)):

   ```sh
   /opt/nabz/bin/nabweb-rs password
   ```

2. If the script asks for it, restart the rabbit (`reboot`): to load the drivers, or for
   nabz-wifi to take over.
3. If the rabbit knew no Wi-Fi network through NetworkManager (Raspberry Pi OS Lite, for
   example: the network from `wpa_supplicant.conf` is not carried over), it opens its access
   point `Nabaztag-<nnn>` on restart, red nose: give it the network on the portal, see
   [Wi-Fi](wifi.md).
4. Open `http://nabaztag.local/`, log in, set the language and the services.
5. Optional: set up the microphone (see [Microphone](micro.md)).

Under DietPi, if `wlan0` is declared in `/etc/network/interfaces`, NetworkManager leaves it
aside and nabz-wifi can do nothing: the script reports it, and the line must be removed by
hand.

The volume tool `/usr/local/sbin/nabz-volume` (from tagtagtag-sound) is not part of this
repository: without it, the interface's volume setting is unavailable.

Later updates go through the Upgrade section of the System page: see [Upgrades](mise-a-jour.md).

## Moving a rabbit from pynab to nabz

For a rabbit running pynab, the move is done **piece by piece**, each with its own rollback, so
that you can check at each step that everything works. The detailed procedure, with the
commands, is in [nabz-rs/README.en.md](../../nabz-rs/README.en.md), section "Deploying". In
order:

| Step | What changes | Rollback |
|---|---|---|
| Services | `nabz` replaces the fourteen Python daemons (stopped, masked, units removed). | None planned: the Python units are removed. |
| Hardware | `nabd-rs` replaces nabd. | `systemctl disable --now nabd-rs && systemctl enable --now nabd.socket nabd.service` |
| Startup | `nabboot` in Rust (see [Startup](demarrage.md)). | See "Deploying". |
| Voice commands | `nabz-kws` and its model, optional. | Remove the files, then `systemctl restart nabd-rs`. |
| Web interface | `nabweb-rs` replaces Django, with a password. | `bascule.sh retour` |
| Wi-Fi | `nabz-wifi` replaces comitup, with the rabbit connected. | `bascule.sh retour` |
| Upgrade | `nabz-upgrade` and the first signed release, by hand. | See [nabz-rs/README.en.md](../../nabz-rs/README.en.md). |

### The switches

The web interface and the Wi-Fi are changed with a `bascule.sh` script, which checks before
acting, and rolls back in one command:

- **Web interface** (`nabz-rs/nabweb-rs/bascule.sh`): `mot-de-passe` (choose the password: the
  switch refuses to happen without it), `verifier`, `installer`, `etat`, `retour`. Django stays
  installed during the observation period. See
  [nabz-rs/nabweb-rs/README.en.md](../../nabz-rs/nabweb-rs/README.en.md), "Switchover (phase 4)".
- **Wi-Fi** (`/opt/nabz/share/nabz-wifi/bascule.sh` once put in place by a release): `etat`,
  `verifier`, `activer`, `retour`. See [Wi-Fi](wifi.md).

### Removing Python

Once everything is validated, `retrait-python.sh` removes Python, Django, their units and their
environment, along with all of `/opt/pynab`. It is in the unpacked folder of a release archive (and
in `nabz-rs/paquet/` in the repository). As root:

```sh
./retrait-python.sh          # says what it will delete, then asks for confirmation
./retrait-python.sh --oui    # without asking
```

It refuses to do anything if nabz is not installed and active, if an upgrade is running, if the
database has not been taken over by nabz (`nabweb-rs migrate`), if the web server does not yet
serve the nabz interface, or if some data is left in `/opt/pynab` (a folder not moved yet, or a
link in place of a data folder: to sort out by hand). It reports the files in `/etc` that still
mention `/opt/pynab`, without refusing. The first upgrade from 0.1.3 or earlier
moves the sounds, the choreographies, the remembered tags, the podcast episodes and NabBlockly
to `/opt/nabz/donnees` (see [Upgrades](mise-a-jour.md#moving-the-data)), so it must be done
first.

It keeps:

- the data (`/opt/nabz/donnees`, NabBlockly included) and the NabBlockly unit;
- the database, the key and the interface password;
- everything nabz-wifi uses, and `comitup-callback.sh` (alone in `/opt/pynab`) as long as
  comitup is installed or `/etc/nabz-wifi.conf` calls it.

There is no rollback through this script: to go back to pynab, you would have to reinstall it
(`python` branch of the repository). That is why it is only run by hand, once everything has
been checked.

### The database

A rabbit installed by pynab leaves its database open to all system users ("trust" access).
Once Python is removed, it can be restricted to the nabz programs only ("peer" access), as on a
new rabbit. The procedure is in [nabz-rs/README.en.md](../../nabz-rs/README.en.md),
"PostgreSQL: from "trust" to "peer" on an existing rabbit".
