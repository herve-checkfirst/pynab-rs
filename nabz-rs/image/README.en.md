**English** · [Français](README.md)

# The nabz SD card image

`fabriquer-image.sh` builds a ready-to-flash image for the rabbit:
`nabz-X.Y.Z-dietpi-trixie-ARCH-YYYYMMDD-COMMIT.img.xz` and its `.sha256` checksum. It is the
official [DietPi](https://dietpi.com/) image (Debian 13 Trixie) of the rabbit's Raspberry Pi, one
per board (`--carte`, see [Which board](#which-board)), with:

- nabz installed (`install.sh --image` from the package: programs, sounds, PostgreSQL and its
  database, nginx, services enabled);
- the four drivers of the TagTagTag board (wm8960 sound, ears, st25r391x NFC and cr14 RFID
  readers) built for the kernel the image boots, with their overlays, and the `nabz-pilotes` hook
  that rebuilds them for each new kernel apt installs;
- the latest kernel of the Raspberry Pi repository on the build day: the headers
  meta-package, which `install.sh` installs, pulls it in; DietPi's kernel stays installed,
  without the drivers (it no longer boots);
- Bluetooth prepared for Welcome home (`activer-bluetooth.sh --image`): nothing to run
  after flashing, its switch on the Services page still needs turning on;
- Wi-Fi by nabz-wifi and NetworkManager: access point `Nabaztag-<nnn>` and portal on the
  first boot (see "Wi-Fi" below);
- the SSH server (Dropbear) stopped: it only starts if enabled in the interface (System
  page, "Advanced access (SSH)");
- the Wi-Fi country (`cfg80211.ieee80211_regdom=FR` in `cmdline.txt`) from boot;
- logrotate, which bounds the logs of `/var/log` (kept on the card, not in memory);
- nothing unique: no SSH host key, no machine-id (empty file), no secret key for the
  interface, no PostgreSQL certificate, no rabbit identifier; they are generated
  at the rabbit's first boot (`nabz-premier-demarrage.service`, then DietPi and systemd).

To install a rabbit from the image (writing the card, access point, first boot), see
[docs/en/installation.md](../../docs/en/installation.md#installing-from-the-image).

## Which board

| `--carte` | Raspberry Pi | DietPi image | Kernel booted | Image name |
|---|---|---|---|---|
| `zero` (default) | Zero W (ARMv6) | `DietPi_RPi1-ARMv6-Trixie` (Raspbian) | `kernel.img`, `rpi-v6` | `…-trixie-armv6-…` |
| `zero2` | Zero 2 W, in 32 bits (ARMv7) | `DietPi_RPi2-ARMv7-Trixie` (Debian armhf) | `kernel7.img`, `rpi-v7` | `…-trixie-armv7-…` |

An SD card prepared for one does not boot the other: the kernel and the DietPi image differ.
The nabz package is the same (`nabz-X.Y.Z-armv6.tar.gz`: ARMv7 runs the ARMv6 binaries), and so
are its updates (System page, `nabz-upgrade`). What depends on the board is in one place only,
[cartes.sh](cartes.sh): the DietPi image and its checksum, the kernel variant, the kernel file
booted, the device tree, the Wi-Fi and Bluetooth firmware. Everything else (drivers, nabz-wifi,
Bluetooth, DietPi settings, cleanup) is shared.

The `zero2` image: rabbits have run on it since 1.9.2: radio, audiobooks, NFC tags, the button and
the web interface work; voice commands are still under investigation
([issue #3](https://github.com/herve-checkfirst/pynab-rs/issues/3)) (see [Limits](#limits)).

## The drivers: thanks to Wulfaz

pguyot's drivers stop at kernel 5.15 (Raspbian 11). The image uses the forks by
[Wulfaz](https://github.com/Wulfaz), ported to kernel 6 (branch `kernel-6.18`):
[wm8960](https://github.com/Wulfaz/wm8960),
[tagtagtag-ears](https://github.com/herve-checkfirst/tagtagtag-ears) and
[st25r391x](https://github.com/herve-checkfirst/st25r391x) (our forks of his, branch `nabz`),
and [cr14](https://github.com/Wulfaz/cr14).
The `nabz-pilotes` hook follows his `pynab-drivers`
([Wulfaz/pynab](https://github.com/Wulfaz/pynab), branch `trixie`). These drivers are under
the GPL 2: they are not copied into this repository but cloned at build time, each at its
pinned commit ([pilotes.txt](../paquet/pilotes.txt)), into the image's
`/opt/<driver>`, where the hook finds them; their sources and licence are therefore in the
image.

## Building the image

You need Docker and about 8 GiB free. Everything happens in a Debian 13 container pinned by
digest, **privileged**: it needs loop devices to mount the image's partitions. It only uses
the ones it creates on its own file, and always releases them. The installation runs in an
ARM chroot, through the machine kernel's `qemu-arm` emulation (`binfmt_misc`), which
`--emulation` registers (pinned `tonistiigi/binfmt` image, until the machine next reboots).

```sh
# The repository's version (nabz-rs/Cargo.toml), published (signature checked with
# nabz-rs/paquet/signature-versions.pub):
nabz-rs/image/fabriquer-image.sh --emulation

# A local package (./build.sh then paquet/fabriquer-paquet.sh):
nabz-rs/image/fabriquer-image.sh --emulation --paquet nabz-rs/target/paquet --sortie /some/folder

# The Raspberry Pi Zero 2 W image (same package):
nabz-rs/image/fabriquer-image.sh --carte zero2 --paquet nabz-rs/target/paquet --sortie /some/folder
```

Without `--sortie`, the image goes to `nabz-rs/target/image`; downloads (DietPi image,
published version) are kept in `SORTIE/cache`. A local package without `SHA256SUMS.sig` is
checked by its checksums alone, and `nabz-image.txt` (boot partition) says so: "non signé"
(unsigned). A local package keeps the voice command model if it has one; for an image to
publish, build it without (`MODELE_KWS=/rien`, a folder that does not exist), as the CI does.

The image is always the one of the repository's version (or of the local package): for
another version, check out the repository at its tag (from 1.5 on).
Duration on an 8-core computer: about 45 minutes, mostly the emulated driver build (for two
kernels) and package installation. Size: about 670 MB compressed, 3 GB uncompressed. For
`zero2` (build of 2026-12-13): about an hour, 810 MB compressed, 3.3 GB uncompressed. In both
cases, 4 GB is enough to flash it, 8 GB is recommended (DietPi then enlarges the partition to
the whole card). A GitHub release file is limited to 2 GiB.

One build at a time on the machine: the container has a fixed name, `nabz-image`, which
Docker refuses to give twice. Ctrl-C, SIGTERM or SIGHUP (closed terminal) stop it cleanly
(`docker run --init` passes the signal to everything running inside): the container unmounts,
releases its loop devices, and the image already in the output folder is left untouched (an
image is only written at the end of a successful build). Only a container killed outright
(`docker kill -s KILL`) leaves its loop devices: detach them by hand (`losetup -d
/dev/loopN`, in a privileged container).

### Publishing

For a published version, the CI ([github-image.yml](github-image.yml), a proposal not yet
enabled) builds the image from the published, signed archives, then attaches
`nabz-X.Y.Z-dietpi-trixie-armv6-YYYYMMDD-COMMIT.img.xz` and its `.sha256` to the release (the
`zero` image only; one image per version: if the release already has one, nothing is attached). Then, on the
publisher's computer, `nabz-rs/paquet/signer-version.sh --image vX.Y.Z` downloads the image, checks
its checksum (a single line, in the right format), signs the `.sha256` file and attaches the
signature, `.sha256.sig`. Whoever flashes it checks the checksum, then the signature with the
repository's public key, `nabz-rs/paquet/signature-versions.pub`: see
[docs/en/installation.md](../../docs/en/installation.md), "Checking the image".

### The steps

[fabriquer-image.sh](fabriquer-image.sh) reads the options and starts
[dans-conteneur.sh](dans-conteneur.sh), which:

1. downloads the DietPi image and checks its **checksum** (pinned) and its **GPG signature**
   (DietPi's key from the repository, [dietpi-michaing.asc](dietpi-michaing.asc), pinned by
   fingerprint), then the nabz package (signature and checksums);
2. decompresses the image into a work file, enlarges it, mounts its
   two partitions through two loop devices (offset and size of each partition in the file);
3. makes the image the root of a chroot **confined** by
   [bubblewrap](https://github.com/containers/bubblewrap) (Debian 13 package): `pivot_root`
   (the container's tree is no longer visible, not even through `/proc/1/root`), minimal
   `/dev` (no disk of the machine), read-only `/proc/sys` and `/sys`, its own PID, IPC and
   hostname namespaces (any process left behind is killed on exit), `no_new_privs`, and only
   the capabilities apt and the package scripts need (no `CAP_SYS_CHROOT`, `CAP_SYS_ADMIN` or
   `CAP_MKNOD`: see `CAPACITES_CHROOT` in dans-conteneur.sh). Residual risk, accepted (only
   signed packages run there): no seccomp filter, the container's network, the machine's
   kernel shared. The chroot runs [dans-image.sh](dans-image.sh) there:
   `install.sh --image` (kernel headers, drivers, nabz), `activer-bluetooth.sh --image`,
   first boot service; then [finir-image.sh](finir-image.sh), still in the chroot: `dietpi.txt` (see below), SSH stopped, Wi-Fi country, removal of everything unique or
   specific to the build. The container writes nothing into the image afterwards;
4. **checks** what the installation set up (failure otherwise), and the confinement itself;
5. unmounts, shrinks the filesystem and partition to fit (DietPi enlarges them at first boot),
   compresses (xz) and writes the checksum.

### The checks

At the end, with the image mounted, the build fails if one of these checks fails.
`finir-image.sh` checks what it cleans itself (`fstab`, keys, logs, histories…);
`dans-image.sh` fails if a copy fails: the checks cover what depends on the packages, on
DietPi or on the build. The image's files are read from
the container through their resolved path, refused if it leads out of the image (a link left
by a package reads nothing from the container).

- nothing unique left by the installation: neither secret key nor password for the
  interface; no `policy-rc.d`;
- the board: the DietPi image's kernel and all the installed kernels are of the board's
  variant (`rpi-v6`, `rpi-v7`); `config.txt` without `arm_64bit=1`; the board's device tree puts
  Bluetooth on the PL011 UART (`serial1`), like the Zero W one that `activer-bluetooth.sh
  --image` reads, and the udev rule `99-nabz-serial1.rules` is in place; the board's Wi-Fi and
  Bluetooth firmware is there (`CARTE_MICROCODES`);
- the drivers: the kernel booted (`kernel.img`, or `kernel7.img` for `zero2`) is one of the
  installed kernels, the newest one (`sort -V`); the six modules of the four drivers, for that
  kernel exactly (`vermagic`: not for the DietPi kernel it replaces, which will not boot), in
  `modules.dep`; for that kernel, the `nabz-pilotes` marker (`/var/lib/nabz/pilotes/<kernel>`) holds the commits of
  `pilotes.txt`; the four overlays in `/boot/firmware/overlays` (kept after the
  `z50-raspi-firmware` hook, which runs after `nabz-pilotes`) and their lines in `config.txt`
  (st25r391x commented out: nabboot enables the right reader at first boot);
  `/boot/overlays`, a link to `firmware/overlays`; the `nabz-pilotes` hooks, links to the one
  in `/opt/nabz`; the drivers' sources in `/opt`, each at the commit of `pilotes.txt`;
- the services: units enabled (nabboot, nabd-rs, nabz, nabweb, nabz-bt, the nabz-upgrade and
  nabzctl resumes, first boot, installation follow-up, nabz-wifi, NetworkManager,
  tagtagtag-mixerd, hciuart); netplan, if there: `/usr/sbin/netplan` is the nabz one
  (`nabz-netplan`), the real one diverted to `/usr/sbin/netplan.debian`; bluetoothd masked; `dropbear` neither enabled nor started by a
  SysV link; logrotate and its timer; `systemd-analyze verify` of the nabz units (systemd
  257, the image's);
- `dietpi.txt`: its network, time and language settings, and a single copy (none on the FAT
  partition); `cmdline.txt` holds `cfg80211.ieee80211_regdom=FR`;
- `nabzctl --version` and `nabd-rs --version` run under emulation; `/opt/nabz/VERSION`;
  DietPi not started yet (`.install_stage` at `-1`);
- the confinement, seen from inside: first a positive check (`/proc/1/root` is the image's
  root), then effective and permitted capabilities exactly those of `CAPACITES_CHROOT`, and
  `no_new_privs` (the bounding set stays full: bubblewrap started by root does not reduce it,
  and `no_new_privs` makes it ineffective); refused: seeing the container's `/depot` or `/sortie` (directly or through
  `/proc/1/root`), a chroot within the chroot (the call itself, `chroot` exit code 125),
  `mknod`, `mount`, opening `/proc/sys/kernel/hostname`, `/proc/sysrq-trigger` or
  `/sys/kernel/uevent_helper` for writing, seeing a disk of the machine in `/dev`. The dry
  run `PANNE=confinement` (see "The tests") proves that each of these checks fails when the
  confinement is missing;
- after shrinking: DOS partition table, the root ends at the end of the file, its filesystem
  has the size of the partition.

### What the image sets in dietpi.txt

| Setting | Value | Why |
|---|---|---|
| `AUTO_SETUP_AUTOMATED` | `1` | First boot without questions (the rabbit has no screen). |
| `AUTO_SETUP_NET_HOSTNAME` | `nabaztag` | Replaced on first boot by `nabaztag-<nnn>` (`http://nabaztag-<nnn>.local/`), the number of the access point. |
| `AUTO_SETUP_NET_ETHERNET_ENABLED` | `0` | The Pi Zero W and Zero 2 W have no Ethernet; DietPi leaves the network alone. |
| `AUTO_SETUP_NET_WIFI_ENABLED` | `0` | The Wi-Fi belongs to nabz-wifi (NetworkManager), not to DietPi. |
| `AUTO_SETUP_BOOT_WAIT_FOR_NETWORK` | `0` | The boot does not wait for the network (the access point may wait long). |
| `AUTO_SETUP_NET_WIFI_COUNTRY_CODE` | `FR` | Nothing to edit on the card. |
| `AUTO_SETUP_TIMEZONE` | `Europe/Paris` | Likewise; can be changed in the interface too. |
| `AUTO_SETUP_LOCALE` | `fr_FR.UTF-8` | The system in French (dates, messages). |
| `AUTO_SETUP_KEYBOARD_LAYOUT` | `fr` | French keyboard, if one is plugged in. |
| `CONFIG_NTP_MODE` | `4` | Network time kept for good (systemd-timesyncd never stops): nabz's Clock recognises it. With `2` (DietPi), timesyncd stops once the clock is set. |
| `AUTO_SETUP_LOGGING_INDEX` | `0` | `/var/log` on the card (no DietPi-RAMlog): the systemd journal is kept across boots (40 MB at most, `/etc/systemd/journald.conf.d/nabz.conf`), for troubleshooting. DietPi-RAMlog, present in DietPi's image, is removed by `finir-image.sh` (`tmpfs /var/log` line of the `fstab`, `dietpi-ramlog` unit): otherwise the journal of the installation boot, in memory, would be lost. |
| `CONFIG_SERIAL_CONSOLE_ENABLE` | `0` | As in Wulfaz's pynab image: no serial console. |
| `SURVEY_OPTED_IN` | `0` | No statistics sent to DietPi. |

`AUTO_SETUP_GLOBAL_PASSWORD` stays `dietpi`: the password of `root` and `dietpi` is the one of
DietPi's image until someone chooses one in the interface (System page, "Advanced access
(SSH)", tool `nabweb-ssh` through sudo). The SSH server is stopped in the image: it only
starts if enabled on that page (choose a password first). SSH is for geeks only: nothing to
read on the card, nothing to edit.

A single copy of `dietpi.txt`, in `/boot`: the one on the FAT partition is removed from the
image (DietPi would take it back on first boot if it were newer; missing, it is ignored).

On first boot, `nabz-premier-demarrage` (before `dietpi-firstboot`) asks `nabz-wifi hostname`
for the name (which draws the rabbit's identifier if there is none yet,
`/var/lib/nabz/wifi.json`, the one of the `Nabaztag-<nnn>` access point), writes it to
`/etc/hostname` and `/etc/hosts`, then puts `AUTO_SETUP_NET_HOSTNAME=nabaztag-<nnn>` in
`dietpi.txt` (as long as DietPi has not started): the portal, the interface and the hello all
give the same name. The boot partition is mounted with `fmask=0077,dmask=0077` (set in the
image's `fstab`): only root can read its files.

During its installations (after the Wi-Fi), DietPi stops the services it knows
(`dietpi-services stop`); nginx and PostgreSQL are excluded
(`/boot/dietpi/.dietpi-services_include_exclude`, lines `- nginx` and `- postgresql`): the
interface answers during the whole installation.

### Wi-Fi: nabz-wifi, and the rest of DietPi waits for it

The path: DietPi does the local part of its first boot (partition, keys, name); nabz-wifi knows
no network and opens the `Nabaztag-<nnn>` access point (red nose) and its portal; the router
and its password are given there; the rabbit joins it (green nose); the rest of DietPi
(update, packages) then starts.

- **DietPi kept off the network**: DietPi's Wi-Fi and Ethernet at `0` (`dietpi-firstboot.bash`,
  lines 282 to 284, DietPi v10.9.3: nothing written to `/etc/network/interfaces`,
  NetworkManager manages `wlan0`). DietPi's Wi-Fi blacklist
  (`/etc/modprobe.d/dietpi-disable_wifi.conf`, empty) is removed from the image: present at
  the end of the first boot, it would set `dtoverlay=disable-wifi` (`dietpi-software`, line
  15834).
- **The rest waits for the Wi-Fi**: it is only started by root's autologin on tty1
  (`dietpi-login`). `nabz-attente-reseau.service` runs before `getty@tty1` (drop-in
  `getty@tty1.service.d/nabz-attente-reseau.conf`) and returns only once DietPi's ping
  succeeds (`CONFIG_CHECK_CONNECTION_IP`).
- **Recovery without a screen**: at each boot while DietPi installs, `dpkg --configure -a` (a
  power cut during apt); if `dietpi-login` gave up (`Prompt_on_Failure`: a question on tty1,
  `AUTO_SETUP_AUTOMATED=0`, autologin removed), everything is put back, then
  `apt-get -f install` once the network is there. During the boot itself,
  `nabz-suivi-installation` sees the failure (`/tmp/.dietpi-login_firstrun_setup_err`) and runs
  `nabz-attente-reseau --relancer`, which kills the question: getty starts tty1 again with the
  autologin. Beyond ten attempts, failure sign (see below).
- **A network without Internet** (a router without subscription, a public network asking to
  log in): the rabbit is connected but the ping never succeeds. After about three minutes,
  `nabz-attente-reseau` forgets that network: nabz-wifi opens its access point again, and the
  portal says that this network has no Internet.
- **Signs**: nabz-wifi's nose (red: access point; orange, green); during the installation, an
  animation every 30 s; at the end, hello (a sound and a green nose), once. Failed
  installation (too many attempts): red nose **and** a short sound every 30 s; network without
  Internet: orange nose and a short sound. A single reboot, at the end, if a kernel installed
  during that boot or the reader's driver chosen by nabboot must be taken
  (`nabz-suivi-installation`). The interface shows "Installation in progress…" while DietPi's
  stage is not 2.
- `dietpi-wifi.txt` is not read. `dietpi-config` (Network Options) would hand the Wi-Fi back to
  DietPi: avoid it.

Dry runs: [test-attente-reseau.sh](test-attente-reseau.sh) (fake ping, systemctl, dpkg, apt-get,
nabzctl).

## Updating the DietPi image

DietPi republishes its images under the same name. The build then refuses the downloaded image
(checksum different from the board's `DIETPI_SHA256_EPINGLEE`, in [cartes.sh](cartes.sh)). To
move to the new one, board by board:

1. try it without changing anything: `DIETPI_SHA256=<new checksum> fabriquer-image.sh --carte …`
   (the checksum is in `https://dietpi.com/downloads/images/<image>.sha256`, for instance
   `DietPi_RPi1-ARMv6-Trixie.img.xz.sha256` or `DietPi_RPi2-ARMv7-Trixie.img.xz.sha256`; the GPG
   signature is still checked with the pinned key);
2. if the image is good (checks, then a real rabbit), copy the checksum and date into the
   board's `DIETPI_SHA256_EPINGLEE`, and the kernel into the comment;
3. if the kernel changes branch (6.18 to 6.19…), check that the drivers still build (the build
   checks say so), otherwise take the commits of a newer branch of Wulfaz's forks
   ([pilotes.txt](../paquet/pilotes.txt)).

DietPi's key is in the repository ([dietpi-michaing.asc](dietpi-michaing.asc)): the build does
not download it. If it changes, cross-check the new one on `https://github.com/MichaIng.gpg`,
on two key servers (keys.openpgp.org, keyserver.ubuntu.com) and in DietPi's documentation
before replacing the file and `DIETPI_CLE_EMPREINTE`.

## The pins

| What | Where |
|---|---|
| DietPi images, one per board (2026-11-23, kernel 6.18.60) | `DIETPI_SHA256_EPINGLEE`, [cartes.sh](cartes.sh) |
| DietPi key (MichaIng) | [dietpi-michaing.asc](dietpi-michaing.asc), checked against `DIETPI_CLE_EMPREINTE` (dans-conteneur.sh) |
| Build Docker image | `IMAGE_DOCKER`, [../epingles.sh](../epingles.sh) |
| ARM emulation | `IMAGE_BINFMT`, [../epingles.sh](../epingles.sh) |
| Drivers (wm8960, tagtagtag-ears, st25r391x, cr14) | [paquet/pilotes.txt](../paquet/pilotes.txt) |

The values are only in these places (not copied here).

The ARM emulation is registered in the machine's kernel with the `POCF` flags, for the whole
machine until its next reboot: any ARM program goes through qemu-arm, and the `C` flag makes a
setuid ARM program run with its privileges (setuid). Worth knowing on a shared machine;
`--emulation` is only needed once per boot.

The Debian packages are those of the build day (Raspbian repositories for `zero`, Debian for
`zero2`, and Raspberry Pi): two builds do not give byte-identical images.

## The tests

Without a full build, [test-image.sh](test-image.sh) checks the scripts' syntax (`sh -n`,
`bash -n`) and `boucles.sh` on a fake `/sys` (paths with `[1]`, literal comparison), then:

- makes the build fail at three steps (`PANNE=boucles`, `montage`, `chroot`);
- runs the dry run of the confinement checks (`PANNE=confinement`): on a weakened chroot
  (the container's `/dev`, `/proc` and `/sys`, `/depot` and `/sortie` visible, all
  capabilities), each one must fail;
- partitions mounted, checks that a second build is refused (the container's name is
  taken), then interrupts it with a Ctrl-C to the process group (as the terminal does);
- interrupts it, partitions mounted, with SIGHUP (closed terminal).

After each: no loop device, container, work file or `.nouveau` file must be left, and the
image already there stays untouched. A few minutes per test (DietPi's image is uncompressed
each time). `--carte zero2` runs the same tests on the Zero 2 W's DietPi image. `--syntaxe` only
runs the part without Docker (a few seconds), including [cartes.sh](cartes.sh): both boards, an
unknown board refused (by `fabriquer-image.sh` too, before Docker).

```sh
nabz-rs/image/test-image.sh --syntaxe
nabz-rs/image/test-image.sh --paquet nabz-rs/target/paquet --sortie /some/folder
nabz-rs/image/test-image.sh --carte zero2 --paquet nabz-rs/target/paquet --sortie /some/folder
```

[essai-qemu.sh](essai-qemu.sh) boots a **copy** of a built image under `qemu-system-arm`, in
an ordinary (unprivileged) container, then checks what the boots left (all the
checks, whatever happens): no "System cannot boot" and no "preset" on the console (machine-id
empty, not missing), `/etc/machine-id` written by systemd (33 bytes), the keys of nabz's first
boot (interface key, SSH key), its marker, nothing in the root partition's `/boot/firmware`
folder (hidden under the mount: a file there would prove a write without the boot partition
mounted), the rabbit's identifier (`wifi.json`) and the name `nabaztag-<nnn>` in `dietpi.txt`.
Without Wi-Fi or a TagTagTag board in qemu, the rest of DietPi's first boot waits for the
network (`nabz-attente-reseau`): this is expected.

With `--reseau`, a qemu USB Ethernet card (`usb-net`) gives the image the network: the
board's `dwc2` overlay is applied to the device tree (Linux's USB driver, which qemu
emulates; with `dwc_otg`, the Raspberry Pi one, the boot stays stuck at the detection of the
network card), NetworkManager takes it by itself (`usb0`, qemu's DHCP), and DietPi's first
boot goes to the end. The interface and SSH are forwarded to `127.0.0.1:8081` and
`127.0.0.1:2222` during the test; at the end, the rabbit's journal is read on the copy
(`IMAGE.journal.txt`), and one more check verifies that the network wait was lifted. The
preparation (machine, device tree, kernel command line, network) is in
[qemu-lapin.sh](qemu-lapin.sh), shared with the emulated rabbit of `dev/compose.yaml`
([environment](../../docs/en/dev/environnement.md#an-emulated-rabbit)).

The emulated machine follows the kernel of the boot partition: `kernel.img` (`zero`), `-M
raspi0` and the Zero W device tree; `kernel7.img` (`zero2`), `-M raspi2b` (Cortex-A7, 1 GB) and
the Pi 2 B device tree (`bcm2709-rpi-2-b.dtb`). qemu does not emulate the Zero 2 W (its BCM2837
only exists in 64 bits in qemu, `raspi3b`): under `raspi2b`, the kernel, the system and nabz
are the image's, only the device tree is another board's.

Known qemu limit: systemd does not mount the boot partition on `/boot/firmware` there (yet
`fstab` names the right volume, and `dietpi-fs_partition_resize` manages to mount it itself),
the cause is unknown. Under `raspi0` (test of 2026-12-24, image 1.5.0, `--reseau`), the
rabbit's journal can be read on the copy after qemu stops, and nabz's services start: the
interface answers. Under `raspi2b` (test of 2026-12-13, systemd journal read on the copy), the boot partition's device
does not show up (`dev-disk-by-uuid-….device`, timed out): `local-fs.target` fails and systemd
goes to emergency mode, right after `nabz-premier-demarrage`. nabz's services therefore do not
start there; the checks of `essai-qemu.sh` cover what happens before. On a real
rabbit, check that systemd mounts it (acceptance below, item 1).

```sh
nabz-rs/image/essai-qemu.sh /some/folder/nabz-X.Y.Z-dietpi-trixie-armv6-YYYYMMDD-COMMIT.img.xz 20
nabz-rs/image/essai-qemu.sh --reseau /some/folder/nabz-X.Y.Z-dietpi-trixie-armv6-YYYYMMDD-COMMIT.img.xz 60
```

## Acceptance on a real rabbit

What neither the build nor qemu can see, to check on a rabbit before publishing an image:

1. a full first boot, nothing edited on the card: access point `Nabaztag-<nnn>`, portal, a
   wrong then a right password, red, orange, green nose; animation during the installation,
   hello at the end; `http://nabaztag-<nnn>.local/` open without a password;
   `findmnt /boot/firmware` shows the boot partition; a power cut during the installation:
   recovered alone;
2. if the reader's driver must change, `nabboot` does not reboot during DietPi's first run:
   `/var/lib/nabz/redemarrage-differe` is set, then `nabz-suivi-installation` reboots the
   rabbit **once**, at the end of the installation (`/var/lib/nabz/redemarrage-fait`,
   `journalctl -u nabz-suivi-installation`); a network without Internet given to the portal:
   access point opened again, the portal's sentence, orange nose; SSH closed until enabled
   (`ssh dietpi@nabaztag-<nnn>.local` refused);
3. `/etc/machine-id` identical from one boot to the next (`cat /etc/machine-id` before and
   after a `reboot`);
4. if the first boot installs a kernel, a single rebuild of the drivers
   (`/var/lib/nabz/pilotes`), then, after rebooting, `lsmod` shows wm8960, tagtagtag-ears and
   the reader's driver;
5. sound, ears, LEDs, NFC reader, Welcome home (Bluetooth under kernel 6.18).

For the `zero2` image, on a Zero 2 W, the same acceptance, plus: `uname -m` gives `armv7l` and
`uname -r` a `-rpi-v7` kernel; Wi-Fi (chip 43436, 43436s or 43430b0 depending on the batch:
`dmesg | grep brcmfmac`), its access point and the FR country; Bluetooth (`hciuart`, then
`hciconfig hci0`); the LEDs (the `ws281x` driver depends on the Pi model); the board's green
LED (ACT, on GPIO 29 of the Zero 2 W) beating during the installation, then off.

## Limits

- Tried on a real rabbit; still to be checked: the NFC reader, Bluetooth under kernel 6.18
  (chip attached by `hciuart` or by the kernel) and the microphone.
- The `zero2` image has run on real Zero 2 W boards since 1.9.2 (radio, audiobooks, NFC tags,
  button, web interface); voice commands are still under investigation
  ([issue #3](https://github.com/herve-checkfirst/pynab-rs/issues/3)), the ears and LEDs not
  confirmed yet (acceptance above).
- Raspberry Pi Imager offers to "customise" the image (name, Wi-Fi, SSH): answer **No**. Its
  settings go through a first-boot script the image does not know (not tried with the image
  yet).
- If DietPi's first boot upgrades the kernel, the `nabz-pilotes` hook rebuilds the drivers on
  the rabbit (about a quarter of an hour), then a reboot is needed.
