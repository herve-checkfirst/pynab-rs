**English** · [Français](../../dev/demarrage.md)

# Boot time: measurements and optimisations

What was done, version after version, so that the rabbit (a Raspberry Pi Zero W: a single ARMv6
core, 512 MB, an SD card) is ready sooner after being switched on. For each step: what changed,
the measurement behind it, and the measured gain. The startup as the owner sees it (LEDs, NFC
reader) is in [Startup and shutdown](../demarrage.md).

[Back to contents](README.md)

## Measuring

Always **from cold**: cut the power, plug it back, then wait two minutes for everything to start.
A `reboot` is not enough: the card cache and the clean shutdown skew the measurement. Then, as
root on the rabbit:

```sh
systemd-analyze                                     # kernel + userspace
systemd-analyze critical-chain nabd-rs.service      # what held nabd-rs back
systemd-analyze critical-chain nabz.service         # what held nabz back
systemd-analyze blame | head -n 25                  # time taken by each unit (wall clock)
journalctl -b -o short-monotonic --no-pager |
  grep -E 'nabd ready|nabz started|postgresql@|nabzctl-reprise|Startup finished'
```

- The timestamps of `journalctl -o short-monotonic` are seconds since power-on: they are the
  ones this document quotes.
- **Rabbit ready**: "nabd ready" (nabd-rs listens, the rabbit reacts to the button and to tags);
  **nabz ready**: "nabz started" (the services: clock, Telegram…).
- `blame` gives the wall-clock time of each unit, not the processor it uses: on a single core, a
  slow unit is often a unit waiting for its turn. Only `critical-chain` says what really holds a
  service back.
- The processor time used by a unit: `systemctl show -p CPUUsageNSec UNIT`.

## The steps

### pynab, then nabd-rs and nabz (November 2026)

pynab started about ten Python daemons (nabd, one per service, the Django interface). nabd-rs
(nabd in Rust) then nabz (all the services in a single Rust process) replaced them: static
binaries, a single thread per program (tokio `current_thread`), built for size (`opt-level="s"`,
LTO). No startup figures were kept from that time.

### Settings by hand (2026-12-15)

Measured on the rabbit, before they went into the package:

- **ifupdown-pre**: DietPi makes it wait for `udevadm settle` (every device), although ifupdown
  manages no interface (NetworkManager does). An override (`zz-nabz.conf`) restores Debian's
  rule: **−5 s**.
- **PostgreSQL without `After=network.target`**: PostgreSQL only listens on the loopback and on
  its socket, it does not need to wait for the network. A drop-in cannot remove an `After=`: a
  copy of Debian's unit without that line. **nabd ready: 58.7 → 46.9 s**.

### 1.9.3 (2026-12-19)

Both settings go into the package (`installer-paquet.sh`, so the image too), with:

- **nginx without `network-online.target`**: the Trixie unit waited for the network (6.1 s on the
  rabbit), although the site listens on every address and hands everything to Unix sockets. Same
  copy of the unit as for PostgreSQL (`copie_sans_reseau`).
- **`nabzctl recover` with a single psql**: `nabzctl-reprise.service` runs at every boot, before
  the services (10.8 s on a Pi Zero W); it started four psql, it now starts only one.
- **dpkg-db-backup and logrotate** are no longer caught up at boot after a power cut
  (`Persistent=false`), but a quarter of an hour later.
- **nabd** gives the Wi-Fi one minute before lighting the network-problem LED.

Measured on a Pi Zero W with the first two settings: **nabd ready: 68.1 → 59.9 s**.

### 1.10.0 (netplan)

Raspberry Pi's NetworkManager ran `netplan generate` (Python, 10.7 s) then
`systemctl daemon-reload` (5.2 s) at every boot, although nabz has no netplan file. The package
diverts `/usr/sbin/netplan` to a script that returns at once when there is no `.yaml` file. Tried
on a rabbit: **startup from 58.7 to 46.1 s**.

### 1.14.1 (issue #26)

nabz-wifi sends SIGUSR1 to nabz when the Wi-Fi connects. Until nabz had installed its handler,
several seconds after its start on a Pi Zero, that signal killed it, and systemd restarted it. The
unit now makes it ignore the signal until then. In 1.14.0, nabz was killed at 44.9 s, restarted
at 53.0 s, ready at 53.9 s; in 1.16.3, it is ready at 51.7 s, with no restart: **nabz ready:
about 54 → 52 s**.

### 1.17.0

A study of the 1.14.0 startup, then a measurement of 1.16.3 (see the results below). The finding:
from `basic.target` (24.9 s) to the start of nabd-rs (44.8 s), the whole startup waited for
PostgreSQL then for nabzctl's recovery, and almost all of that time came from Debian's Perl
scripts. Measured afterwards on a rabbit upgraded from 1.16.3 to 1.17.0, from cold: **nabz
ready at 41.0 s instead of 51.7 s** (−10.7 s), nabd ready at 31.6 s, its settings read at 37.6 s,
the Telegram bot ready at 46.7 s instead of 52.8 s. The `systemd-analyze` total goes up (57.2 s):
it waits for `graphical.target`, held back by the network (NetworkManager and its wait), which no
longer delays the rabbit.

- **PostgreSQL started without `pg_ctlcluster`.** PostgreSQL took 14 to 15 s, but according
  to its own log it is ready in **0.4 s**: `pg_ctlcluster` (Perl, postgresql-common modules)
  spent 10.1 s before starting it and 3.7 s after. Debian's binary can tell systemd it is
  "ready". The package's systemd generator
  ([`nabz-postgresql-generator`](../../../nabz-rs/paquet/nabz-postgresql-generator), in
  `/etc/systemd/system-generators`) overrides, at every boot and every `daemon-reload`, the
  instance of each automatically started cluster: `Type=notify`, the `postgres` binary of its
  version, "fast" shutdown (SIGINT), reload by SIGHUP, and no startup timeout, as in Debian's
  unit (`TimeoutStartSec=infinity`): "ready" only comes at the end of the recovery, when
  PostgreSQL replays its log after a power cut.
  - A generator rather than an override written once and for all: the list of clusters is read
    again at every boot, as Debian's own generator does. A version change
    (`pg_upgradecluster`, a Debian upgrade), a cluster stopped, recreated or added are followed
    without redoing anything. Nothing is written in `/etc`.
  - A cluster that is not as `pg_createcluster` makes it (options in `pg_ctl.conf` or
    `environment`, `stats_temp_directory` of PostgreSQL 14 and older, a binary without
    libsystemd, data owned by root, one of the settings read redefined in `conf.d` or in another
    included file…) stays with `pg_ctlcluster`.
  - `pg_ctlcluster 17 main stop|start|restart`, as root, goes through systemctl: nothing
    changes. PostgreSQL's log goes to `journalctl -u postgresql@17-main`, no longer to
    `/var/log/postgresql` (nothing in nabz read it).
  - Rolling back: the generator depends on no nabz file. The rollback done by the `nabz-upgrade`
    of a 1.16.3 leaves it in place, and it keeps working on its own; that of a 1.17.0 or later
    removes it. To go back to `pg_ctlcluster`: delete the file, `systemctl daemon-reload`.
  - Expected gain: **about −13 s**, plus the processor freed for NetworkManager and nginx.
- **nabzctl calls the real psql.** `/usr/bin/psql` is Debian's pg_wrapper, in Perl: 1,442 ms
  for `psql --version`, against 93 ms for `/usr/lib/postgresql/17/bin/psql`. nabzctl's
  recovery, a single query, took 3.1 s in 1.14.0 and 5.3 s in 1.16.3. nabzctl takes the psql of
  the newest PostgreSQL version (the one the wrapper would choose), `psql` otherwise, and talks
  to the server of nabz, nabd-rs and nabweb-rs (Debian's socket, port 5432); pg_dump stays the
  wrapper's, which follows the server's version. Expected gain: **2.5 to 4.5 s**, on
  the way to nabz.
- **nabd-rs no longer waits for PostgreSQL.** Neither `After=postgresql.service`, nor
  nabzctl's recovery before it. nabd-rs already starts with its default settings (French, purple
  heartbeat) and reads them again after 1 s, then 2, 4, 8, and then every 10 s until PostgreSQL
  answers (10 s after it at most); it says so in the log ("setting read"). A pending recovery
  (after a power cut during a restore, rarely) stops it and starts it again itself. At shutdown,
  the order does not matter: nabd-rs only reads the database. Expected gain: **nabd ready about
  15 s sooner**, right after nabboot.
  It then started before the rabbit's drivers (1.17.0: the sound card at 32.2 s, nabd-rs at
  29.9 s, no more tag reader); since 1.17.1, it waits for what the overlays of the device tree
  announce (sound card, ears, `/dev/nfc0` or `/dev/rfid0`) before opening the hardware and
  reading the model (`wait_for_drivers`, nabd-rs/src/hw/mod.rs); the LEDs light up before.
  A driver that never comes is waited for while the system has been up for less than 90 s, then
  nabd-rs goes on without it; if it restarts later (upgrade, restore), it no longer waits for it
  at all. nabboot makes the same bet on the order (it looks for `/dev/nfc0` or `/dev/rfid0`
  before their driver is loaded): no effect when config.txt is right, as the overlay of the chip
  found is already enabled and nothing changes.
- **nabz no longer waits for the network** (`network-online.target`). The network is missing
  anyway when the Wi-Fi is off or at first boot (nabz-wifi's access point): each service that
  needs it retries on its own, the clock waits for its synchronisation. Tried without a network
  (`test-systemd.sh`): no service fails. Expected gain: a few seconds (waiting for
  NetworkManager-wait-online, 8.4 s in 1.16.3, no longer holds nabz back).
- **One PostgreSQL process fewer**: `max_logical_replication_workers = 0` in
  `postgresql-nabz.conf` (the rabbit does no replication; 1.5 MB). Put by `install.sh`, hence on
  a new rabbit or a 1.17.0 image; the package does not touch the PostgreSQL settings of an
  existing rabbit: on an upgraded rabbit, the file is put again by hand
  ([Deploying by hand](deployer-a-la-main.md#postgresql-settings-for-the-pi-zero)), otherwise
  this process stays.
- **`/boot/firmware` mounted on demand** (image; **withdrawn in 1.17.1**: the Zero W image of
  1.17.0 did not start on a real rabbit, and it was the only change that touched the boot order of
  nabboot): `x-systemd.automount` in `fstab`.
  `local-fs.target`, hence the whole startup, waited for this mount: the device (udev, busy
  loading the Wi-Fi, Bluetooth and sound, creates it late), then the fsck of the FAT partition
  (1.1 s, kept). The root was ready at 14.2 s, this mount done at 21.3 s. The first access is
  nabboot's (`RequiresMountsFor=/boot/firmware`), which waits for the mount; DietPi,
  nabz-pilotes, the kernel hooks and `activer-bluetooth.sh` then find it mounted, or get it
  mounted by reading it. The device has 5 minutes to appear (`x-systemd.device-timeout=5min`,
  90 s by default): under qemu, at first boot, DietPi growing the root delays udev by more than
  90 s, and the mount, hence nabboot, failed instead of waiting. Expected gain: **up to 4 s**.
- **What uses the processor at the wrong time**:
  - `dietpi-motd.service` (DietPi's SSH banner): 1.55 s of processor at 44.4 s in 1.14.0 (3.4 s
    wall clock in 1.16.3), when nabd-rs and nabz start. Disabled in the image; on other rabbits,
    the package moves it to the lowest priority (`Nice=19`, an override that a rollback removes).
  - `epmd.service` (Erlang, for NabBlockly, off by default): disabled in the image, its socket
    (on 127.0.0.1) starts it when NabBlockly needs it. Not on rabbits already installed: depending
    on how NabBlockly was put there, its socket may not be enabled, and an epmd started by Erlang
    itself would listen on every address.
- **The `MemoryMax=` lines removed from nabz units.** On a Pi Zero W, the firmware adds
  `cgroup_disable=memory` to the kernel command line (before `root=`, not in `cmdline.txt`):
  `/sys/fs/cgroup/cgroup.controllers` only lists `cpu io pids`. The memory limits of nabz,
  nabd-rs, nabweb, nabz-wifi, nabz-bt, the speaker and third-party applications were silently
  ignored, while the documentation presented them as a protection. They are removed everywhere,
  the third-party application contract included (a `MemoryMax=` in an application's unit is still
  allowed, with no effect on a Pi Zero W). `TasksMax=` works (`pids` controller) and stays.
  What really protects memory: the bounded sizes in the code (HTTP responses, archives) and, for
  nabd-rs's sound decoder, its address-space limit (`RLIMIT_AS`, 48 MB). They are removed for the
  Zero 2 W too, without a measurement: if its firmware did not add this parameter, nothing would
  cap memory there either (a choice: the same contract for every rabbit).

- **The SD card read in chunks of 1 MB** (1.17.2): `read_ahead_kb` of `mmcblk0` goes from 128 KB
  to 1 MB (`paquet/udev-nabz-lecture-anticipee.rules`). The startup mostly waits for the card,
  not the processor: 155 MB read, in 4,373 reads of 36 KB on average (2.4 MB/s), the card busy
  65 s out of the first 115 seconds (`/sys/block/mmcblk0/stat`); `nabzctl recover`, 0.25 s at
  rest, took 10 s there. Most files read are read whole (measured with `mincore` just after a
  startup): libraries 37 MB, our binaries 30 MB, other programs 13 MB, PostgreSQL 11 MB.
  Measured: startup 52.5 → 48.3 s, nabz started 2.5 s sooner, network online 4.3 s sooner (one
  measurement).
- **The check of the available kernel at the lowest priority** (1.17.2): after the `apt-get update`
  DietPi runs just after the startup (`CONFIG_CHECK_APT_UPDATES=1`), `nabz-systeme noter`
  (apt-cache, about one minute of processor and 62 MB) runs with `nice -n 19 ionice -c 3`.

## Results

Cold starts (power cut) of a Pi Zero W under DietPi Trixie, in seconds since power-on.

| Version (date of the measurement) | Startup (`systemd-analyze`) | PostgreSQL | nabzctl-reprise | nabd-rs started | nabd ready | nabz ready |
|---|---|---|---|---|---|---|
| 1.14.0 (2026-12-27) | 4.0 + 42.5 = 46.5 s | 14.2 s | 3.1 s | 44.8 s | 46.0 s | 53.9 s (killed by SIGUSR1, restarted) |
| 1.16.3 (2026-12-29) | 4.04 + 47.55 = 51.59 s | 15.06 s | 5.27 s | 48.2 s | not noted | 51.7 s |
| 1.17.0 (2026-12-29, upgraded rabbit) | 4.05 + 53.15 = 57.20 s | 7.49 s | 2.1 s | 29.9 s | 31.6 s | 41.0 s |
| 1.17.1 (2026-12-30, upgraded rabbit) | 4.06 + 48.39 = 52.46 s | 6.15 s | 4.73 s | 28.2 s | 30.9 s (drivers waited 0.86 s) | 38.4 s |

In 1.16.3, `blame` also gave: the root device 12.96 s, NetworkManager 8.6 s,
NetworkManager-wait-online 8.4 s, dietpi-preboot 4.6 s, nginx 4.5 s, dietpi-motd 3.4 s,
tagtagtag-mixerd 2.95 s, avahi-daemon 2.9 s, nabboot 2.9 s. Memory right after: 58 MB used out
of 474, swap empty.

In 1.17.1, the `systemd-analyze` total waits for NetworkManager (14.2 s, then wait-online 7 s: the
network around 51 s), more than for our services. The critical path (`critical-chain`, times
counted from the start of systemd, at 4.1 s): the boot partition only gets its device at 19.7 s
after power-on, for lack of udev earlier; `basic.target` at 24.8 s. The processor, at 1 GHz all
along (`initial_turbo=20`, ondemand), is saturated: small units take 1 to 2.5 s each
(kmod-static-nodes 2.45 s, the modprobe@ 2.2 to 2.3 s, fake-hwclock-load 2.4 s), and
systemd-udevd took 7.3 s of processor. The Telegram bot is ready at 47 s, without the network yet:
it retries on its own. Memory just after: 59 MB used.

## Ruled out, and why

- **Processor priorities during the startup** (`StartupCPUWeight=`, tried on 1.17.1): the network
  and nabd-rs up, nginx, avahi, DietPi and our secondary services down. The network came 8 s
  sooner, but nabz 9 s later; all our path up, worse everywhere. The processor is not the
  bottleneck: the SD card is, and these weights change nothing there.
- **The memory of the Rust daemons**: 15 MB of real memory (PSS) for all five, less than 2 MB of
  anonymous memory, 400 MB free. Another allocator, fewer threads in nabd-rs or another build
  profile would only save KB, at the cost of a dependency or of code.
- **`shared_buffers` from 16 to 8 MB**: 8 MB nobody needs.
- **`ssl = off`, `jit = off`** in PostgreSQL: zero or negligible cost, and a departure from
  Debian with no measurable gain.
- **postgresql.service** (`/bin/true`, 0.9 s under load): doing without it would mean pointing
  our units at `postgresql@17-main`, hence at the version; without `pg_ctlcluster`, the
  processor is free and this cost melts away.
- **The 64 MB CMA**: the cache reuses it; shrinking it touches sound and Wi-Fi for nothing.
- **The 1.5 GB swap file** (swappiness 1): never used, it is a safety net during upgrades; zram
  would bring nothing.
- **journald** (persistent, 40 MB at most): well tuned, off the critical path.
- **keyboard-setup, console-setup, systemd-binfmt** (2.5 s, 0.7 s, 1.4 s wall clock, in parallel,
  off the critical path): masking them would get in the way the day a screen is plugged in.
- **Dropping the fsck of `/boot/firmware`** (1.1 s): `config.txt` lives there, and the rabbit is
  often unplugged.
- **`gpu_mem`**: already at the minimum (16).
- **NetworkManager plugins**: loading them costs a few tens of ms.
- **avahi-daemon and tagtagtag-mixerd** (about 2.9 s each in `blame` in 1.16.3): no nabz unit
  waits for them, they are not on the path of nabd-rs or nabz. Nothing is cut without proof that
  they use the processor at the wrong time (`CPUUsageNSec`, to be read).

## Remaining leads

- **dietpi-preboot** (4.6 s, before `network-pre.target`, so before NetworkManager): taking it
  off the Wi-Fi path would need a copy of DietPi's unit, updated separately. To be measured again
  after 1.17.0, with the processor less busy at that moment.
- **systemd's 3 s before the first job** (from 4.8 to 7.8 s: 13 generators, 313 units read from
  the card): cause to be found with a boot with `systemd.log_level=debug` in `cmdline.txt`, then
  `journalctl -b -o short-monotonic | grep -i generator` (remove the parameter afterwards).
- **nabz-upgrade-reprise** (1.5 s before `sockets.target`, so before every service): to be timed
  command by command; nothing to do if the gain is under 0.5 s.
- **NetworkManager** (8.6 s): to be looked at between "NetworkManager (version) is starting" and
  "startup complete" (`journalctl -b -u NetworkManager -o short-monotonic`).
