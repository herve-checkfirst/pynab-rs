**English** · [Français](../nabzctl.md)

# nabzctl: the rabbit from the command line

`nabzctl` runs the rabbit from a terminal: its state, its ears and LEDs, the packets of the
[nabd protocol](../../PROTOCOL.en.md), the services of nabz and their logs, the volume, the
backup and the restoration. It replaces the useful scripts of
[pynab_cli](https://github.com/f-laurens/pynab_cli), written for pynab. Shipped with nabz (from
1.2.0 on): `/opt/nabz/bin/nabzctl`, and the command `nabzctl` for root and sudo
(`/usr/local/sbin/nabzctl`).

[Back to contents](README.md)

## In short

```
sudo nabzctl state                  # the state of the rabbit
sudo nabzctl ears 5 10              # the ears at 5 and 10
sudo nabzctl send surprise.json     # a file of packets
sudo nabzctl services restart       # restart the services of nabz
sudo nabzctl backup /root/rabbit.tar.gz
sudo nabzctl restore /root/rabbit.tar.gz
nabzctl --help                      # every command
```

As the user `dietpi` without sudo, the program is `/opt/nabz/bin/nabzctl`: the commands of the
rabbit (state, ears…) work, the administration ones need root. Exit status: 0 if all went well,
1 on a failure, 2 for a wrongly written command, 75 (`EX_TEMPFAIL`) when an upgrade, a
restoration or a backup already holds the lock (try again later).

Through SSH straight to the rabbit (`ssh root@rabbit nabzctl …`), Dropbear does not put
`/usr/local/sbin` in the PATH: the command `nabzctl` is not found there. Use
`/usr/local/sbin/nabzctl`, `sudo nabzctl` or an interactive session.

## From pynab_cli to nabzctl

| pynab_cli | nabzctl | What it does |
|---|---|---|
| `nabaztag` (no option), `nabaztag -g` | `nabzctl state` | The state of the rabbit, and what nabd says of it (`gestalt` packet: connections, uptime, hardware, ears). |
| `nabaztag … HOST` | `nabzctl --host HOST …` | The rabbit from another computer, through SSH (see below). |
| `nabaztag -m` | `nabzctl monitor` | Shows the events (voice commands, button, ears, NFC tags) until Ctrl+C. |
| `nabaztag -e`, `nabaztag -l` | `nabzctl test ears`, `nabzctl test leds` | The test of the ears or of the LEDs. |
| `nabaztag -s`, `nabaztag -w` | `nabzctl sleep`, `nabzctl wakeup` | Puts the rabbit to sleep, or wakes it up. |
| `nabaztag -p L.R`, `nabaztag -r` | `nabzctl ears L R`, `nabzctl ears --random` | The ears at a position (0 to 16, refused beyond) or at random. |
| `nabaztag -c FILE` | `nabzctl send FILE` | Sends a file of packets and shows the answers. |
| `nabaztag -c reboot.json`, `nabaztag -c shutdown.json` | `nabzctl reboot`, `nabzctl shutdown` | Reboots or shuts the rabbit down, once confirmed (or `--yes`). |
| `pynab` (no option), `pynab -status`, `-start`, `-stop`, `-restart` | `nabzctl services status`, `start`, `stop`, `restart` | The services of nabz. |
| `pynab -log N` | `nabzctl logs [SERVICE] [-n N] [-f]` | Their logs (journalctl). |
| `backup_pynab_db` | `nabzctl backup FILE` | Saves the database, the folders written by the services and the settings. |
| `restore_pynab_db` | `nabzctl restore FILE` | Restores a backup of nabzctl, or a dump of `backup_pynab_db`. |

New: `nabzctl volume [LEVEL]` reads or sets the volume of the speaker, as the Rabbit page does.

New too, for a simulated rabbit (`nabd-rs run --simulated`, refused by a real rabbit):
`nabzctl sim button ACTION…` presses the button (`down`), releases it (`up`) or clicks it
(`click`), one action after the other (`click click` is a double click); `nabzctl sim ear
left|right POSITION` turns an ear by hand (0 to 16), the rabbit then looking for its position;
`nabzctl sim tag UID [--tech st25tb|iso14443a_t2t]` puts a tag on the nose (an ST25TB by default,
`--tech t2t` for an NFC sticker), as it was last taken off (written meanwhile by `rfid_write`),
blank the first time, and `nabzctl sim tag --remove` takes it off; `nabzctl sim gesture GESTURE`
makes a gesture of the accelerometer (`tilt_left`, `tilt_right`, `tilt_forward`, `tilt_back`,
`tap` or `double_tap`).
What the services get shows in `nabzctl monitor` (`sim` packets of
[PROTOCOL.en.md](../../PROTOCOL.en.md#sim-packets)).

Deliberately without equivalent:

- `pynab -public` (opening port 10543 to the network): the protocol of nabd has no
  authentication; any device of the network could make the rabbit talk, shut it down or write
  its tags. To drive the rabbit from another computer, see
  [From another computer](#from-another-computer).
- `pynab -local`: nabd only ever listens on 127.0.0.1, nothing to close.
- `pynab -enable`, `-disable`: `systemctl enable|disable` does the same, service by service.
- `tagtagtag-sound`: it reads and sets the low and high bounds of the volume (`-m`, `-M`) in the
  settings file of the daemon of the mixer, and fixes the microphone (`-p`). nabzctl does not
  write that file (see [The volume](#the-volume)); the microphone is set on the [Micro](micro.md)
  page.
- the development tools of pynab (Django, Python, translations, tests) and the virtual rabbit
  in Docker (`nabaztag -v`): irrelevant under nabz.

Replaced elsewhere: `upgrade_pynab` by the [Upgrade](mise-a-jour.md) section of the System page,
`install_pynab` by [the installation of nabz](installation.md), `migrate_pynab_models` by
`nabweb-rs migrate` (run by the upgrade and by `nabzctl restore`); `rebuild_pynab_drivers` is
irrelevant: nabz does not touch the kernel drivers installed with pynab.

## The commands of the rabbit

They talk to nabd (`nabd-rs`), on the rabbit or from another computer (`--host`), without any
particular right. `--timeout SECONDS` bounds the wait for each answer, from the request to the
answer (30 seconds by default; for `send`, no limit without the option).

- **`state`**: one line per item of nabd (`state: idle`, `connections: 3`, `uptime: …`,
  `hardware.model: …`, `hardware.left_ear_status: ok`…).
- **`monitor`**: switches to `idle` mode with the events `asr/*`, `button`, `ears`, `rfid/*`
  (those of pynab_cli), checks that nabd accepts, and shows each packet received, as JSON, one
  line per packet. If nabd restarts, nabzctl connects again, waiting longer each time (1 s,
  2 s… up to 30 s).
- **`test ears|leds`**, **`sleep`**, **`wakeup`**: the answer of nabd is awaited; a refusal (rabbit
  busy…) is an error. `sleep` waits for the rabbit to fall asleep: if it plays something long,
  raise `--timeout`.
- **`ears L R`**: each position from 0 to 16 (refused beyond, nothing sent);
  **`ears --random`**: two random positions. Unlike pynab_cli, the packet does not ask for an
  `ears_event`: the services (the marriage of ears through Mastodon) do not take it for a move by
  hand.
- **`send FILE`**: one JSON packet per line, as the `json/*.json` files of pynab_cli, accepted as
  they are (`FILE` or `FILE.json`). The whole file is checked before anything is sent: a faulty
  line is named and nothing leaves. The packets leave one after the other while nabzctl reads
  what nabd sends; it awaits the answer of each packet that has a `request_id` and shows
  everything. If nabzctl stops before (`--timeout` passed, nabd gone), nabd drops what it still
  had to play for it. The summary goes to the standard error; the exit status is 1 if an answer
  reports a failure (`"status": "error"` or `"failure"`) or if an answer is missing.
- **`reboot`**, **`shutdown`**: ask for a confirmation (`--yes` to skip it; without a terminal,
  `--yes` is required). The `shutdown` packet of nabd: magenta LEDs, ears down, then the stop. A
  rabbit shut down starts again only when plugged in again.

## The administration

`services`, `logs`, `volume`, `backup`, `restore` and `recover` run **on the rabbit, as root**
(`sudo nabzctl …`); otherwise nabzctl refuses and says so. From another computer:
`ssh -t rabbit sudo nabzctl …`.

### The services

In their order of start: `nabd-rs` (the others talk to it), `nabz-bt` if its socket is installed
(the Bluetooth of [Welcome home](accueil.md), which `nabz` asks; its socket is only
enabled once Bluetooth is set up), `nabz`, `nabweb` (its socket, which
starts the interface at the first request), `nabblockly` if its unit is installed, the
[third-party applications](applications-tierces.md) (their socket), and `nabz-wifi` last, as
`nabz-upgrade` restarts it, if its unit is installed. nabz-wifi is installed by the package but
enabled (started with the rabbit) only once the switch from comitup is made: until then,
`services start` does not start it. Never the old units of pynab, masked by the installation.

- **`services status`**: one line per unit: its state (`active`, `inactive`, `failed`…) and
  whether it starts with the rabbit (`enabled`, `disabled`…).
- **`services start`**: starts what starts with the rabbit: a third-party application stopped
  from the interface stays stopped.
- **`services stop`**: stops what runs (or is starting), the last first, the socket before its
  service; tries every unit, then checks that everything stopped. `nabz-wifi` stopped leaves the
  network as it is.
- **`services restart`**: stops what runs, then starts it again, with what starts with the
  rabbit.

### The logs

`nabzctl logs` shows the last 20 lines of the log of every service, in the order above;
`nabzctl logs nabz -n 100` the last 100 of `nabz`; `-f` follows the new lines until Ctrl+C. The
name is that of the service, without `.service` or `.socket` (`nabd-rs`, `nabz-bt`, `nabz`,
`nabweb`, `nabblockly`, `nabz-wifi`, `nabz-appli-sudoku`…).

### The volume

`nabzctl volume` shows the volume of the speaker (0 to 100), `nabzctl volume 60` sets it (it
lasts after a reboot), through the `nabz-volume` tool of tagtagtag-mixerd, as the Rabbit page does.
The tool must belong to root and be writable by root only (its folder too), otherwise nabzctl
refuses to run it.

## Backup and restoration

### Backing up

```
sudo nabzctl backup /root/rabbit-2026-12-07.tar.gz
```

The backup is made **while the services run** (`pg_dump` takes a consistent snapshot of the
database). The archive is written in mode 0600 under a temporary name, then renamed: never an
archive half written under the name given, never an existing file replaced. Its folder, and
those above it, must belong to root (`/root`, `/var/backups`), otherwise another user could
divert what root writes there. The free space is checked first. Ctrl+C, SIGTERM or a closed SSH
session stop the backup cleanly (`pg_dump` included) and remove its temporary files; what a
killed backup (SIGKILL, power cut) left (`.nabzctl-…`) is removed by the next one. The phones of the
[Welcome home](accueil.md#privacy) go into it with their settings only, never their state
nor its times: a backup carries nothing of the comings and goings; a restoration forgets any
state too. The history of the [room](interface-web.md#the-room) (table `nabd_climate_reading`) does
not go into it either: it fills up again; its settings do.

> **The archive holds the secrets of the rabbit**: the key and the password of the interface,
> the tokens of Telegram, Mastodon and MQTT (in the database), the password of the Wi-Fi access
> point. Keep it safe, do not publish it.

`sudo nabzctl backup - > FILE` writes the same archive to the standard output (never to a
terminal): only the dump of the database goes through the disk, in a private folder of
`/var/backups`, removed at the end, also when the reader goes away or the backup is cancelled
(SIGTERM; only a killed backup leaves that folder: the next one removes it). Nothing is written to the standard output before the dump is
done: a refusal (space, database, lock) leaves it empty. The free space (the size of the database
and 64 MiB) is checked before the dump.

One backup at a time, and none during an upgrade or a restoration: nabzctl takes the lock of
`nabz-upgrade` (`/run/nabz-upgrade.lock`), as `nabzctl restore` does; if it is already
taken, nabzctl exits with the code 75.

**From the web interface**: System page, Backup section, **Download a backup…** (the password of
the interface is asked again). nabweb-rs runs `nabzctl backup -` through sudo, with a fixed-argument
rule (`nabweb.sudoers`: `/opt/nabz/bin/nabzctl backup -`, nothing else), and sends the archive
to the browser as it is written, named `nabz-sauvegarde-YYYYMMDD-HHMM.tar.gz`. See
[Web interface](interface-web.md).

**What is saved**:

- **the `pynab` database** (PostgreSQL): every setting of the services, the Telegram accounts,
  the Mastodon marriage, MQTT, the podcasts followed, the bookmarks of the books…;
- **the folders written by the services** in `/opt/nabz/donnees`, with the permissions of each
  file: the choreographies saved and their use (`nabchor/choreographies/nabchor`,
  `nabchor/etat`), the tags remembered (`nabtags/etat`), the Nostr key of the
  [Warren](garenne.md) (`nabwarrend/etat`), the messages received and the episodes of the
  podcasts (often the largest). The rest of the folder (the sounds and choreographies of the
  services) comes with nabz;
- **the settings** outside the database: the key of the sessions and the password of the
  interface (`/etc/pynab/secret_key`, `/etc/pynab/nabweb-password`), the access point of nabz-wifi
  (`/etc/nabz-wifi.conf`) and the identifier of the rabbit that names it
  (`/var/lib/nabz/wifi.json`), the channel of the microphone (`/var/lib/nabz/micro.json`) and the
  bass and treble (`/var/lib/nabz/tone.json`), the source of the upgrades
  (`/etc/nabz/upgrade.conf`, if it exists). A backup made before 1.9.3 has neither the microphone
  nor the bass and treble: restoring it keeps those of the rabbit.

**Skipped and reported** (`not saved: …`): a symbolic link, a hard link, a pipe, a socket or a
device found in a folder written by the services (never followed: nabz or nabweb could otherwise
make root read another file), a name not in UTF-8, a folder more than 16 levels deep. A setting
that is a link makes the backup fail.

**Not saved**: the volume (kept by the daemon of the mixer), the known Wi-Fi networks (kept by NetworkManager), the time zone of the system, NabBlockly
(an application apart, with its own data), the program itself (the upgrade puts it back), the
voices prepared in advance (`nabbirthdayd/sounds/nabbirthdayd/voices`: wishes, scheduled
messages, phrases of the welcome), which nabz makes again from their texts, kept in the
database (without a message server, the rabbit prepares them again itself, at night: a few
minutes each). Restoring a backup made by an older version, which has them, puts them back;
otherwise the restoration leaves those of the rabbit. Nor the Piper voice of the rabbit
(`voix-piper`, 1.23.0): it is downloaded again, and the restoration leaves the rabbit's (an
archive that holds one is refused).

### Restoring

Without SSH, the System page does it too (Backup section, **Restore a backup…**, since 1.9.3:
see [Web interface](interface-web.md)). Over SSH:

```
sudo nabzctl restore /root/rabbit-2026-12-07.tar.gz
```

> **Restore only your own backups.** An archive installs the session key and the password of
> the interface (`secret_key`, `nabweb-password`): whoever made it has the web interface in hand
> (its sessions, its password, hence also the re-authentication asked for the sensitive pages),
> and the SQL of its database is executed (see below).

nabzctl asks for a confirmation (`--yes` to skip it). The file must belong to root and be
writable by root only (otherwise, copy it first: `sudo install -m 600 FILE /root/`). What
happens:

1. **Everything is checked before anything is touched**: the whole archive (format, sums, paths,
   content of the settings, SQL of the database), the free space. A restoration or an upgrade
   already running makes it refuse.
2. **A backup made by a newer nabz than that of the rabbit** (or of a version that cannot be
   compared, `1.2.0-rc1`…) is refused: its database could hold what this nabz does not know.
   Upgrade nabz first, or force it with `--force`.
3. The folders, the settings and the database are prepared **beside**, the services still
   running, then the services are stopped (not `nabz-wifi`: the network stays). A service that
   does not stop, a connection to the database left, or Ctrl+C: nothing changed, the services are
   started again.
4. **The swap**: the new database, then the folders and settings, take the place of the old
   ones, then `nabweb-rs migrate` brings the database up to date (a backup of an older nabz).
   **If anything fails, everything goes back** as before. From there on, Ctrl+C or a closed SSH
   session no longer interrupts nabzctl: it goes to the end.
5. The services are started again (those that ran, and those that start with the rabbit),
   nabz-wifi too if its settings changed. **The old database stays** as
   `pynab_before_restore`, until the next restoration; to free its space:
   `sudo -u postgres psql -c 'DROP DATABASE pynab_before_restore'`.

A folder or a setting absent from the backup stays as it is on the rabbit.

**After a power failure** during a restoration: at the next start, before the services,
`nabzctl-reprise.service` (`nabzctl recover`) puts everything back as before the restoration cut:
the old database, the old folders and settings. The services never start on a mix of the old and
the new. Then run the restoration again. Without a reboot, `sudo nabzctl recover` does the same,
and `nabzctl restore` does it first. A restoration in progress is known by its witness, a file of
root (`/var/lib/nabzctl/restoration`) whose token is also set as the comment of the database:
both are needed. A comment alone, which the SQL of a backup could have written, has nothing
removed (`recover` says so).

**The SQL of a backup is executed**: restore only backups you know the origin of. It is played by
the owner of the database (`pynab`), never by the administrator of PostgreSQL, nor by root; psql
runs none of its own commands in it (`\!` would start a shell). A filter also refuses what has no
business in a backup (commands of psql, changes of role…): a safeguard, not a guarantee. Once
the database is loaded, the settings this SQL could have set on the databases of nabz or on the
role `pynab` (read only…) are reset.

### From pynab to nabz, keeping its settings

A dump of the database of pynab made by `backup_pynab_db` of pynab_cli (a `pg_dump` as SQL of the
`pynab` database) is restored the same way, on a rabbit already under nabz (decompress it first
if it is a `.sql.gz`):

```
sudo install -m 600 /home/dietpi/pynab.db.sql /root/
sudo nabzctl restore /root/pynab.db.sql
```

nabzctl recognises it and restores the database alone: `nabweb-rs migrate` then adopts the
database of pynab and adds the tables of nabz to it. The folders and settings of the rabbit stay
as they are.

On a rabbit installed by nabz (not by pynab), the restoration plays the dump as `pynab` under the
user `nabweb`: the rule of `pg_hba.conf` that `install.sh` writes must name the database
`pynab_restore` (`local pynab,pynab_restore pynab peer map=nabz`); nabzctl says so otherwise.

## From another computer

The commands of the rabbit (`state` … `shutdown`) work from a computer that has a `nabzctl`
(built for it, see [Building](compilation.md)) and an SSH access to the rabbit:

```
nabzctl --host dietpi@rabbit.local state
NABZCTL_HOST=dietpi@rabbit.local nabzctl monitor
```

nabzctl runs `ssh -W 127.0.0.1:10543 -- HOST`: the SSH server of the rabbit (Dropbear) links the
connection to nabd, without any program on the rabbit nor any port opened, with the SSH keys and
configuration of the user. The host name is checked (`[user@]name`): neither an option nor a
command. If Dropbear refuses forwarding (option `-j`), `ssh -t rabbit sudo nabzctl state` does
the same from the rabbit.

## Going further

- [The nabd protocol](../../PROTOCOL.en.md): the packets `send` sends.
- [nabz-rs/README.en.md](../../nabz-rs/README.en.md#nabzctl): the format of the archive, the
  steps of the restoration in detail, what is tried and how.
- `retrait-python.sh` (the removal of the Python code of pynab) asks for its confirmation with
  `--oui`, not `--yes` as nabzctl.
