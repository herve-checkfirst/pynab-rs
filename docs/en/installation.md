**English** · [Français](../installation.md)

# Installation

Three cases: flashing an SD card with the nabz image (the simplest for a new rabbit),
installing nabz on a system already in place, or moving a rabbit that already runs pynab to
nabz. With the image, the commands are run on your computer until the first boot; after that,
as in the other cases, over SSH on the rabbit, as root.

[Back to contents](README.md)

## The hardware

nabz was developed on a Nabaztag:tag with the 2022 TagTagTag board (st25r391x NFC reader), a
Raspberry Pi Zero W and DietPi (Debian 11). The board's drivers are still needed (sound, ears,
NFC reader):

- on Debian 11 (Raspbian 11), pguyot's, built against the 5.15 kernel, which must be kept on
  hold:

  ```sh
  apt-mark hold raspberrypi-kernel raspberrypi-kernel-headers
  ```

- on Debian 13 Trixie (the nabz image, or `install.sh` on DietPi Trixie), the forks by
  [Wulfaz](https://github.com/Wulfaz) ported to kernel 6, pinned by commit; the `nabz-pilotes`
  hook rebuilds them for each kernel apt installs: nothing to hold. A nabz upgrade (or its
  rollback) that changes the commit moves them to it and rebuilds them (except a folder
  changed by hand, which is reported); they are used from the next reboot. It only rebuilds
  them for the running kernel and the newest installed one, the one that will boot: not for
  the old kernel apt keeps after a kernel upgrade (9 minutes saved on a Pi Zero W).

Not tried: the 2019 board with a CR14 RFID reader, and the Maker Faire 2018 board (without
microphone or NFC reader).

## Installing from the image

> **Warning.** The image has been tried on a real rabbit, but not everything yet: the NFC
> reader, Bluetooth and the microphone remain to be checked.

The image `nabz-X.Y.Z-dietpi-trixie-armv6-YYYYMMDD-COMMIT.img.xz` (see
[Downloading the image](#downloading-the-image), with its `.sha256`; the name holds the build
date and the commit, so that two images are never mixed up) is DietPi for Raspberry Pi Zero W
(Debian 13 Trixie; for a Zero 2 W, see [Which image for which board](#which-image-for-which-board))
with nabz already installed, the board's drivers built and Bluetooth prepared. It
holds nothing unique: the keys (SSH, interface) are generated at each rabbit's first boot. How it is
made: [nabz-rs/image/README.en.md](../../nabz-rs/image/README.en.md).

### Which image for which board

There is one image per Raspberry Pi model, and **an SD card prepared for one does not boot the
other**:

| The rabbit's Raspberry Pi | Image | In Raspberry Pi Imager |
|---|---|---|
| Raspberry Pi Zero W (the usual case) | `nabz-X.Y.Z-dietpi-trixie-armv6-….img.xz` | Raspberry Pi Zero |
| Raspberry Pi Zero 2 W | `nabz-X.Y.Z-dietpi-trixie-armv7-….img.xz` | Raspberry Pi Zero 2 W |

The model is printed on the Raspberry Pi board, inside the rabbit: "Raspberry Pi Zero W" or
"Raspberry Pi Zero 2 W" (on the Zero 2 W, the chip is under a square metal cover). Once
installed, it is the same nabz, with the same updates.

> **The Zero 2 W image**: rabbits have run on it since 1.9.2: radio, audiobooks, NFC tags, the
> button and the web interface work; voice commands are still under investigation
> ([issue #3](https://github.com/herve-checkfirst/pynab-rs/issues/3)). It is published since 1.9.2
> and is built with `fabriquer-image.sh --carte zero2`
> ([nabz-rs/image/README.en.md](../../nabz-rs/image/README.en.md#which-board)).

### What you need

- A microSD card and a card reader: 4 GB are enough to flash, 8 GB are advised.
- A computer with [Raspberry Pi Imager](https://www.raspberrypi.com/software/), to write the
  card (see below; [balenaEtcher](https://etcher.balena.io/) will do too).
- A phone, and the name and password of your router's Wi-Fi. The rabbit only receives
  **2.4 GHz** Wi-Fi (a router set to 5 GHz only will not show).

Nothing is to be edited on the card.

### Downloading the image

The image depends on the Raspberry Pi of the rabbit (see [Which image for which board](#which-image-for-which-board)):

- **Raspberry Pi Zero W** (the usual case): on this page,
  **<https://github.com/herve-checkfirst/pynab-rs/releases/tag/v1.5.0>** (the file
  `nabz-1.5.0-dietpi-trixie-armv6-20261212-1afee95.img.xz`);
- **Raspberry Pi Zero 2 W**: on this page,
  **<https://github.com/herve-checkfirst/pynab-rs/releases/tag/v1.9.2>** (the file
  `nabz-1.9.2-dietpi-trixie-armv7-….img.xz`). Rabbits have run on it since 1.9.2: radio,
  audiobooks, NFC tags, the button and the web interface work; voice commands are still under
  investigation ([issue #3](https://github.com/herve-checkfirst/pynab-rs/issues/3)). Your feedback
  is welcome in the [issues](https://github.com/herve-checkfirst/pynab-rs/issues).

The `.sha256` file next to it is for checking the image (optional): see
[Checking the image](#checking-the-image-optional).

The image is a base to install from: a new version does not always come with one. After the
installation, the rabbit moves to the latest version from the System page (the last step of the
guide below).

On that page, at the very bottom, under **Assets**, click the file whose name ends in
`.img.xz`: it downloads. Do not open or unzip it, Raspberry Pi Imager does that.

### Writing the card with Raspberry Pi Imager

1. Put the microSD card in the card reader of the computer, then open Raspberry Pi Imager.
2. If it asks for the Raspberry Pi model, choose the rabbit's: **Raspberry Pi Zero** for a
   Raspberry Pi Zero W, **Raspberry Pi Zero 2 W** for a Zero 2 W (see
   [Which image for which board](#which-image-for-which-board)).
3. For the operating system, scroll to the very bottom of the list and choose **Use custom**.
   Then choose the `.img.xz` file you have just downloaded.
4. For the storage, choose the microSD card. Check that it really is the card (look at its
   size): everything on it will be erased.
5. Click **Next**. Imager asks whether you want to customise the system (name, Wi-Fi, SSH):
   answer **No**. The rabbit chooses its name and its Wi-Fi by itself, and these settings could
   get in the way of its installation.
6. Imager warns you that the card will be erased: accept. It writes the card, then checks it;
   this takes a few minutes.
7. When Imager says it is done, take the card out of the computer.

### Step by step

1. **Put the written card** in the rabbit, plug it in. The body lights
   up magenta; while the rabbit installs itself, the small green LED of its board beats like a
   heart (if you can see it: the shell often hides it).
2. After one or two minutes, **the nose turns red**: the rabbit has opened its own Wi-Fi
   network, `Nabaztag-123` (the number differs from one rabbit to another).
3. On the phone, in the Wi-Fi settings, join **`Nabaztag-123`** (no password). A page opens
   by itself; else open any `http://` address in the browser.
4. Choose your router in the list, type its Wi-Fi password, then **Connect**. The page tells
   where you will find the rabbit: **`http://nabaztag.local/`** (with several rabbits at home:
   `http://nabaztag-123.local/`, see [The address of the
   rabbit](interface-web.md#the-address-of-the-rabbit)).
5. The nose turns **orange** (the rabbit tries), then **green** (it is on your router). The
   phone goes back to your router by itself.
6. The rabbit **installs itself**: 15 to 20 minutes after the Wi-Fi is chosen (real
   trials: 14 and 18 minutes, 23 to 25 minutes in all from plugging it in). Meanwhile, an animation
   of the LEDs comes back every 30 seconds. **Do not unplug it.** At the end, it may reboot once by
   itself. The interface already opens, with a banner "Installation in progress" (it may be slow,
   while the rabbit installs its software); the upgrade there waits for the end of the installation.
7. When it is done, **it says hello** (a sound and a green nose), and the interface's banner
   becomes "Ready!". Open
   `http://nabaztag.local/` (with several rabbits: `http://nabaztag-123.local/`; else, the
   rabbit's address in your router's list of devices).
   The interface is open: set the language and the services.
8. **Upgrade the rabbit**: **System** page, Upgrade section, click **Upgrade now**. The image
   installs an older version, the page offers the latest one. Do not unplug the rabbit during
   the upgrade (a few minutes); if there is nothing to upgrade, the page says so.

**If the Wi-Fi password was wrong**, or the router off: orange nose, then the `Nabaztag-123`
network comes back after about a minute (red nose). Join it again with the phone: the page
tells why; try again. No need to write the card again. The same goes later, if the rabbit
loses the Wi-Fi (new router, new password).

**If your router has no Internet access** (subscription cut, network of a hotel or a station
that asks you to log in): the rabbit cannot finish installing itself. After about three
minutes, it makes a short sound, its nose turns orange, and the `Nabaztag-123` network comes
back. Join it again with the phone: the page tells that this network has no Internet; choose
another one (or check the router), without writing the card again.

**If the power is cut during the installation**, just plug the rabbit in again: it goes on
where it was (the wait is only longer). After ten attempts without success, the nose turns
red and the rabbit makes a short sound every 30 seconds: write the card again.

### Going further (optional)

- **Interface password.** By default, any device of your network can open the interface, as
  with pynab. To protect it: System page, row "Interface password". It is removed at the
  same place.
- **SSH.** It is off: it only starts if you enable it, System page, folded section "Advanced
  access (SSH)". The account `root` (and `dietpi`) has the password of DietPi's image,
  `dietpi`, until you choose one, at the same place, where you can also paste your public SSH
  key. Choose it **before** enabling SSH.
- **Wi-Fi set in advance, time zone, country.** The image sets the country `FR` (the Wi-Fi
  channels of France from boot) and the time zone `Europe/Paris` (the time zone can be changed in
  the interface too). The card's `dietpi-wifi.txt` is not read: the Wi-Fi goes through the
  `Nabaztag-<nnn>` network (nabz-wifi, see
  [nabz-rs/nabz-wifi/README.en.md](../../nabz-rs/nabz-wifi/README.en.md)).
- **Bluetooth** is ready from the first boot: Welcome home is set on the Services
  page (see [Welcome home](accueil.md)). The microphone: [Microphone](micro.md).
- **What happens on the first boot**: keys of this rabbit and name `nabaztag-<nnn>`
  (`nabz-premier-demarrage`), DietPi grows the partition, network by nabz-wifi, then DietPi's
  update (`nabz-attente-reseau` holds it until the Wi-Fi, and starts it again after a
  failure), shown by `nabz-suivi-installation`. Details:
  [nabz-rs/image/README.en.md](../../nabz-rs/image/README.en.md).

Later upgrades go through the Upgrade section of the System page, as for any rabbit.

### Checking the image (optional)

For the Zero 2 W image, `armv7` instead of `armv6` in the file names below.

In the download folder, the checksum (the file is not damaged):

```sh
sha256sum -c nabz-X.Y.Z-dietpi-trixie-armv6-YYYYMMDD-COMMIT.img.xz.sha256         # Linux
shasum -a 256 -c nabz-X.Y.Z-dietpi-trixie-armv6-YYYYMMDD-COMMIT.img.xz.sha256      # macOS
```

On Windows (PowerShell), compare the value shown with the one in the `.sha256` file:

```powershell
Get-FileHash nabz-X.Y.Z-dietpi-trixie-armv6-YYYYMMDD-COMMIT.img.xz -Algorithm SHA256
```

Then, if the version has its `.sha256.sig`, the signature (whoever publishes nabz
checked this image and took it as their own): it is checked with the repository's public key,
[`nabz-rs/paquet/signature-versions.pub`](../../nabz-rs/paquet/signature-versions.pub), the
one that also signs updates, and OpenSSL 3 (Linux; on macOS, Homebrew's `openssl@3`):

```sh
openssl pkeyutl -verify -pubin -inkey signature-versions.pub -rawin \
  -in nabz-X.Y.Z-dietpi-trixie-armv6-YYYYMMDD-COMMIT.img.xz.sha256 \
  -sigfile nabz-X.Y.Z-dietpi-trixie-armv6-YYYYMMDD-COMMIT.img.xz.sha256.sig
```

The expected answer: `Signature Verified Successfully`. The signature covers the `.sha256`
file, not the image: it says this checksum comes from the nabz publisher, and the checksum
that the image is that very one, whole. Both are needed. Without `.sha256.sig`, the checksum
alone says the download is not damaged, not where the image comes from.

### Moving to a new card

To change the memory card (a card that wears out, a new image) without losing anything, with
neither SSH nor the command line (since 1.9.3):

1. On the old rabbit, bring nabz to the last version (System page, Upgrade section): a backup
   made by a nabz newer than the one of the new card is refused.
2. System page, Backup section: **Download a backup…**. Keep the file
   (`nabz-sauvegarde-….tar.gz`) in a safe place: it holds your tokens and passwords.
3. Turn the rabbit off and **put the old card aside, untouched**. Write the image on the new
   card and follow the [step by step](#step-by-step).
4. On the new rabbit, System page, Backup section: **Restore a backup…**, choose the file, tick
   the box, then **Restore**. The rabbit checks the archive, restores it, then restarts. Then log
   in with the interface password of the old rabbit.

What comes back with the backup: the settings of the rabbit and of its services (Telegram,
Mastodon, weather…), the welcome and the birthdays (their voices are made again by nabz from the
texts), the choreographies, the remembered NFC tags, the messages, the podcast episodes, the
channel of the microphone, the bass and treble, and the key of the [Warren](garenne.md): the
rabbit stays in its family. If you added its public key to a private relay, nothing to change:
it is the same. What does not come back: the known Wi-Fi networks (the step by step asks for
them again), the volume, the SSH access.

If the old card still runs **pynab** (without nabz), the backup is made with `backup_pynab_db`:
see [The database](#the-database).

### Moving a rabbit from Raspbian 11 to the image

A rabbit already running nabz on Raspbian 11 (Debian 11, PostgreSQL 13, pguyot's drivers)
moves to the image (Debian 13 Trixie, PostgreSQL 17) with its settings and data through a
[nabzctl](nabzctl.md#backup-and-restoration) backup:

1. Upgrade the old rabbit to the latest version (Upgrade section…), the same as the new rabbit's
   after step 8 of the step by step; a backup from a newer nabz is refused. Then back it up straight
   to your computer (user `pi` on Raspbian 11; the archive goes through the standard output, nothing
   is left on the rabbit):

   ```sh
   ssh pi@nabaztag.local sudo nabzctl backup - > lapin.tar.gz    # from your computer
   ```

   It holds the rabbit's secrets (interface password, tokens): keep it safe.
2. Turn the rabbit off and **set the old card aside, untouched**. Flash the image on another
   card, and follow the steps above. Then, System page, "Advanced access (SSH)": choose
   root's password (or paste your public key), and enable SSH.
3. On the new rabbit, restore the backup:

   ```sh
   scp -O lapin.tar.gz root@nabaztag-123.local:/root/   # from your computer (-O: the rabbit has no sftp-server)
   nabzctl restore /root/lapin.tar.gz                # on the rabbit, as root
   ```

   The PostgreSQL 13 database is loaded into PostgreSQL 17, then updated by
   `nabweb-rs migrate`; the services' files (NFC tags, choreographies, podcasts…), the session
   key and the interface password come back with it: no need to choose that password again.
   Then delete the archive (`rm /root/lapin.tar.gz`) and reboot the rabbit (`reboot`).
4. Check the interface, the services and the NFC tags. The image's empty database stays as
   `pynab_before_restore` until the next restore.

**Way back: the old card, as it is, and nothing else.** A backup made under PostgreSQL 17 does
not load into PostgreSQL 13 (the SQL of a recent `pg_dump` is not understood by an older
PostgreSQL): what the rabbit learns on the new card will not go back to the old one. Keep the
old card until the new rabbit has proved itself.

## New rabbit, without the image

> **Warning.** `install.sh` has not yet been tried on a real rabbit. What requires the hardware
> (sound card, drivers, LEDs, ears, NFC reader, Wi-Fi) could not be checked.

### What you need

- A Raspberry Pi Zero W running DietPi or Raspberry Pi OS 11, or DietPi on Debian 13 Trixie,
  connected to the Internet, with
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
   [Deploying by hand](dev/deployer-a-la-main.md#postgresql-settings-for-the-pi-zero));
6. puts the sounds and choreographies in place;
7. installs the programs and creates the database schema;
8. enables and starts the services;
9. sets up the Wi-Fi with nabz-wifi, replacing comitup.

It can safely be run again: each step checks what has already been done.

### After the installation

1. Optional: protect the interface with a password (System page, see
   [Web interface](interface-web.md)).

2. If the script asks for it, restart the rabbit (`reboot`): to load the drivers, or for
   nabz-wifi to take over.
3. If the rabbit knew no Wi-Fi network through NetworkManager (Raspberry Pi OS Lite, for
   example: the network from `wpa_supplicant.conf` is not carried over), it opens its access
   point `Nabaztag-<nnn>` on restart, red nose: give it the network on the portal, see
   [Wi-Fi](wifi.md).
4. Open the address given by the Wi-Fi portal (`http://nabaztag.local/`, or
   `http://nabaztag-<nnn>.local/`): the rabbit's
   page opens at once, without a password. Set the language and the services.
5. Optional: set up the microphone (see [Microphone](micro.md)).

Under DietPi, if `wlan0` is declared in `/etc/network/interfaces`, NetworkManager leaves it
aside and nabz-wifi can do nothing: the script reports it, and the line must be removed by
hand.

The interface's volume goes through `/usr/local/sbin/nabz-volume`, installed if missing
(`nabz-rs/paquet/nabz-volume`): it sets the speaker through tagtagtag-mixerd (key
`speaker-base` of `/var/lib/tagtagtag-sound/mixer.conf`, kept after a reboot). A rabbit that
already has its own keeps it.

The installation also hands the Raspberry Pi's watchdog to systemd
(`/etc/systemd/system.conf.d/nabz-chien-de-garde.conf`). The watchdog is a hardware timer that
reboots the Pi when the system stops answering: if the system freezes so badly that systemd
itself no longer answers, the rabbit reboots on its own after one minute, instead of staying
silent until someone unplugs it. It does not cover a service that hangs while the system runs
(nabd-rs, nabz): systemd only restarts a service that stops. The watchdog takes effect as soon
as it is installed. A nabz upgrade puts this file back: to turn the watchdog off for good,
create `/etc/systemd/system.conf.d/zz-sans-chien-de-garde.conf` (read after the nabz one) with
the two lines `[Manager]` and `RuntimeWatchdogSec=0`, then run `sudo systemctl daemon-reload`.

Later updates go through the Upgrade section of the System page: see [Upgrades](mise-a-jour.md).

## Moving a rabbit from pynab to nabz

For a rabbit running pynab, the move is done **piece by piece**, each with its own rollback, so
that you can check at each step that everything works. The detailed procedure, with the
commands, is in [Deploying by hand](dev/deployer-a-la-main.md#deploying). In order:

| Step | What changes | Rollback |
|---|---|---|
| Services | `nabz` replaces the fourteen Python daemons (stopped, masked, units removed). | None planned: the Python units are removed. |
| Hardware | `nabd-rs` replaces nabd. | `systemctl disable --now nabd-rs && systemctl enable --now nabd.socket nabd.service` |
| Startup | `nabboot` in Rust (see [Startup](demarrage.md)). | See [Deploying by hand](dev/deployer-a-la-main.md#nabboot). |
| Voice commands | `nabz-kws` and its model, optional. | Remove the files, then `systemctl restart nabd-rs`. |
| Web interface | `nabweb-rs` replaces Django, with a password. | `bascule.sh retour` |
| Wi-Fi | `nabz-wifi` replaces comitup, with the rabbit connected. | `bascule.sh retour` |
| Upgrade | `nabz-upgrade` and the first signed release, by hand. | See [Deploying by hand](dev/deployer-a-la-main.md#first-setup-on-the-rabbit). |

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
new rabbit. The procedure is in
[Deploying by hand](dev/deployer-a-la-main.md#postgresql-from-trust-to-peer-on-an-existing-rabbit).
