**English** · [Français](../../dev/architecture.md)

# Architecture

The programs of the rabbit, who talks to whom, where the data is, and who runs as root. Each
statement points to the file that sets it: when in doubt, the file is right.

[Back to contents](README.md)

## Overview

```text
browser ──HTTP :80──▶ nginx ──/run/nabweb.sock──▶ nabweb-rs ──sudo──▶ root tools
                        │                          │    │             (systemctl, nabz-upgrade…)
                        │ /applis/<name>/          │    └──SIGUSR1──▶ nabz
                        ▼                          │                   │
               third-party application             │ settings          │ settings
                        │                          ▼                   ▼
                        │                   ┌──────────────────────────────┐
                        │                   │ PostgreSQL (database pynab)  │
                        │                   └──────────────────────────────┘
                        │ /run/nabd-applis.sock
                        ▼
                 ┌─────────────┐ ◀──TCP 127.0.0.1:10543── nabz, nabweb-rs, nabz-wifi,
                 │   nabd-rs   │                          NabBlockly, nabzctl
                 └─────────────┘
                  hardware: LEDs, ears, button, sound, NFC reader, microphone
                  children: arecord and nabz-kws, sound decoder and curl (nobody)

nabz ──/run/nabz-bt.sock──▶ nabz-bt (Bluetooth)
nabz ──D-Bus──▶ bluetoothd and BlueALSA of the speaker (root, only when on)
nabz ──/run/nabz/aide-distance──▶ nabz-aide-distance (root, closed list)
nabz ──HTTP(S)──▶ webhook of the automations (never the rabbit)
nginx ──/api/command──▶ /run/nabz/automatisations.sock ──▶ nabz (token)
```

nabd-rs also reads the rabbit's language from PostgreSQL. Each arrow is described below.

## The processes

| Program | Unit | User | Role |
|---|---|---|---|
| `nabd-rs` | `nabd-rs.service` | root | The hardware and the [nabd protocol](../../../PROTOCOL.en.md). |
| `nabd-rs boot` | `nabboot.service`, `nabboot.shutdown` | root | The LEDs at boot and shutdown, the choice of the NFC reader's driver. |
| `nabz-kws` | none (child of nabd-rs) | that of nabd-rs | Keyword recognition, for the time of one listening. |
| `nabz` | `nabz.service` | `nabz` | The twenty-three services, in one process. |
| `nabweb-rs` | `nabweb.socket`, `nabweb.service` | `nabweb` | The web interface and the database schema. |
| nginx | `nginx.service` (Debian) | `www-data` | Port 80: static files, interface, third-party applications. |
| `nabz-wifi` | `nabz-wifi.service` | root | The Wi-Fi: known networks, else access point and portal. |
| `nabz-bt` | `nabz-bt.socket`, `nabz-bt.service` | dynamic (`DynamicUser`) | Phone presence over Bluetooth. |
| `nabz-upgrade` | `nabweb-upgrade.service`, `nabz-upgrade-reprise.service` | root | The upgrade, and its resumption at boot. |
| `nabzctl` | `nabzctl-reprise.service` (resumption only) | root | Command-line administration. |
| `nabz-aide-distance` (sh) | `nabz-aide-distance.path`, `.service` | root | Remote help: the upgrade, or restarting a service, when nabz asks. |
| bluetoothd (BlueZ) | `nabz-enceinte-bluetoothd.service` | root | The Bluetooth speaker, off by default; its D-Bus policy, `nabz-enceinte-dbus.conf`. |
| BlueALSA | `nabz-enceinte-bluealsa.service` | root | The music of the phone, decoded, for nabd-rs; bound to bluetoothd. |
| `enceinte.sh allumer` | `nabz-enceinte-allumer.service` | root | Turns the speaker on (installs BlueALSA the first time), through sudo from the Services page. |
| NabBlockly | `nabblockly.service` | `nabz` | Block programming (Erlang), port 8080, stopped by default. |
| third-party applications | `nabz-appli-<name>.socket`, `.service` | dynamic | Added programs ([third-party applications](../applications-tierces.md)). |
| PostgreSQL | `postgresql.service` (Debian) | `postgres` | The `pynab` database: the settings. |

The units are in the repository: `nabz-rs/nabz.service`, `nabz-rs/nabd-rs/*.service`,
`nabz-rs/nabweb-rs/nabweb.{socket,service}` and `nabweb-upgrade.service`,
`nabz-rs/nabz-wifi/nabz-wifi.service`, `nabz-rs/nabz-bt/nabz-bt.{socket,service}`,
`nabz-rs/nabz-bt/nabz-enceinte-*.service`, `nabz-rs/paquet/nabz-upgrade-reprise.service`,
`nabz-rs/paquet/nabz-aide-distance.{path,service}`, `nabz-rs/nabzctl/nabzctl-reprise.service`,
`nabz-rs/image/nabblockly.service`, `nabz-rs/applis/<name>/`.

### nabd-rs: the hardware

- Listens on **TCP 127.0.0.1:10543** (never the network: `nabclient::ADDRESS`,
  `nabd-rs/src/nabd.rs`) and on the Unix socket **`/run/nabd-applis.sock`** (0666), through
  which third-party applications, whose loopback is closed, reach it.
- Root: `/dev/mem` for the LEDs, the GPIO, the ears, the NFC reader, shutting the system down
  (`nabd-rs.service`).
- Its children do not have its rights when it is root: sound decoding (`nabd-rs decode`) and
  `curl` (radios, audio books) run as `nobody` (`nabd-rs/src/hw/sound.rs`); nabd-rs itself
  writes the audio-book cache, `/var/cache/nabz/livres/` (`nabd-rs/src/hw/cache.rs`). Voice commands start `arecord`
  and `nabz-kws listen` (`nabd-rs/src/voice.rs`).
- Reads the rabbit's language from PostgreSQL, through the local socket
  (`nabd-rs/src/config.rs`).

### nabz: the services

- Connects to nabd-rs on 127.0.0.1:10543; the interactive services (Magic 8 Ball, books) and
  Mastodon each open their own connection (`nabz-rs/src/services/interactive.rs`).
- Reads its settings from PostgreSQL (socket `/var/run/postgresql`, role `pynab`, database
  `pynab`: `nabz-rs/src/db.rs`), and writes there what its services keep themselves (last
  check, state of the welcome…).
- **SIGUSR1**: reads the settings of all its services again (`nabz-rs/src/main.rs`). nabweb-rs
  sends it after each save.
- Asks nabz-bt whether a phone answers, through `/run/nabz-bt.sock` (root:nabz, 0660:
  `nabz-bt.socket`); for the Bluetooth speaker, also asks it to hide the rabbit (`hide`).
- The Bluetooth speaker (`nabz-rs/src/speaker`): connected to the D-Bus system bus (`zbus`,
  policy `nabz-enceinte-dbus.conf`); speaks to BlueZ and BlueALSA only while they are there (the
  speaker on).
- **Address of the automations** (`nabz-rs/src/automations/api.rs`): nabz listens on
  `/run/nabz/automatisations.sock` (`RuntimeDirectory=nabz` of `nabz.service`); nginx passes it
  `POST /api/command` without a session of the interface (`nginx-site.conf`, a body of 4 KiB at
  most, cookie removed). The socket is open to all so that nginx reaches it: nabz only accepts
  www-data, root and itself (`SO_PEERCRED`), then checks the token (its SHA-256 hash in the
  database), 30 requests a minute at most. Off by default.
- **Webhook of the automations** (`nabz-rs/src/automations/webhook.rs`): sends the events,
  signed (HMAC-SHA256), to the address of the Automations row; a machine at home is allowed, the
  rabbit itself never, by a name as by an address, with no redirection (`nabz-rs/src/http.rs`,
  `to_the_owner`).
- **Remote help** (`nabz-rs/src/commands/remote.rs`): nabz writes a single word in
  `/run/nabz/aide-distance` (a tmpfs, never backed up); `nabz-aide-distance.path` starts the root
  unit, which moves the request out of the folder of nabz before reading it and compares it with
  a closed list (`nabz-rs/paquet/nabz-aide-distance`: `upgrade`, or restarting nabz, nabd-rs,
  nabweb, nabz-bt). It is the most sensitive boundary: nabz reads the Internet (Nostr).
- Read-only system except its folders (`ReadWritePaths` of `nabz.service`).
- The birthdays (`nabz-rs/src/birthdays/`) wait for the network time, and the last song
  performed (`played`, in `schedule.rs`) is kept in memory only, not in the database: a clock
  set back followed by a restart of nabz just before the planned time can make the same song be
  sung twice (known limit).
- The voices prepared in advance (`nabz-rs/src/messages/prepare.rs`, service "voices
  prepared"): all of them, birthday wishes, scheduled messages and phrases of the welcome, in
  one folder, `nabbirthdayd/sounds/nabbirthdayd/voices`, under a name taken from the text and
  the tone (crate `nabvoices`, shared with nabweb-rs); a voice is ready when its file is there,
  without a state table. One worker, one request to the message server at a time, at most 10 an
  hour and 30 a day; requests being made and failures kept in memory only (a restart of nabz
  asks again, once, for the voice being made). The cleaning deletes the files no text asks for
  any more, whatever the clock and the enrolment say.
- The scheduled messages (`nabz-rs/src/scheduled/`, service "scheduled messages",
  `nabmessagesd_scheduled` table): nothing before the network time; at the time, the prepared
  voice if it is there, otherwise a chime, without asking anything of the network; a message
  said is marked (`said`) and never said again, even if the clock goes back; the rows of a day
  gone by are deleted, said or not.

### nabweb-rs: the interface

- nginx gets port 80 and passes the requests to `/run/nabweb.sock`. The socket belongs to
  `www-data:nabweb`, 0660: only nginx and the nabweb group connect to it (`nabweb.socket`). The
  first request starts `nabweb.service`; it stops after 15 minutes without requests
  (`NABWEB_IDLE_EXIT_S=900`).
- Writes the settings to PostgreSQL, then sends SIGUSR1 to nabz with
  `sudo systemctl kill --signal=SIGUSR1 --kill-who=main nabz.service`.
- Talks to nabd-rs (127.0.0.1:10543) to play a sound or a choreography, read or write a tag,
  tune the microphone, send the rabbit to sleep or shut it down.
- **Owns the database schema**: `nabweb-rs migrate` applies the migrations of
  `nabz-rs/nabweb-rs/migrations/` (see [Writing a service](ecrire-un-service.md)).
- Its privileged actions go through sudo, with fixed commands (see
  [Security model](securite.md#sudo-the-privileged-actions)).
- Static files do not go through it: nginx serves them from `/opt/nabz/share/nabweb/static`
  (`nabz-rs/nabweb-rs/nginx-site.conf`).

### The others

- **nabz-wifi** (root, like comitup, which it replaces): NetworkManager over D-Bus, access point
  `Nabaztag-<nnn>` and its portal on port 80 (nginx is stopped in access point mode), dnsmasq as
  a child; the nose colour through nabd-rs; stops NabBlockly when the access point opens and
  starts it again on return if it was enabled (`nabz-rs/nabz-wifi/src/host.rs`). See
  [nabz-wifi/README.en.md](../../../nabz-rs/nabz-wifi/README.en.md).
- **nabz-bt**: started by its socket, under a dynamic user with the single capability
  `CAP_NET_RAW`; `nabz-bt up`, run as root just before (`ExecStartPre=+`), powers the
  controller on. No IP address at all (`IPAddressDeny=any`).
- **nabz-upgrade** (sh, root): nabweb-rs starts it with
  `sudo systemctl start --no-block nabweb-upgrade.service`; at boot,
  `nabz-upgrade-reprise.service` restores the backup of an interrupted upgrade. See
  [Publishing a release](publier.md#the-package-and-the-update).
- **nabzctl**: as root, by hand; nabweb-rs only asks it for the backup
  (`sudo /opt/nabz/bin/nabzctl backup -`). `nabzctl-reprise.service` finishes an interrupted
  restoration at boot. See [docs/en/nabzctl.md](../nabzctl.md).
- **NabBlockly**: as `nabz`, port 8080, reaches nabd-rs on 127.0.0.1:10543; its Erlang
  distribution only listens on 127.0.0.1 (`ERL_EPMD_ADDRESS`, `nabz-rs/image/nabblockly.service`).
  Stopped by default; the nabblockly row of the Connections page starts it through sudo.
- **Third-party applications**: nginx serves their page under `/applis/<name>/` after asking
  nabweb-rs for the session; they reach nabd-rs through `/run/nabd-applis.sock`. See
  [Third-party applications](../applications-tierces.md).

## Who talks to whom

| From | To | Through |
|---|---|---|
| browser | nginx | HTTP, port 80 (nabz-wifi's portal in access point mode) |
| nginx | nabweb-rs | `/run/nabweb.sock` |
| nginx | third-party application | `/run/nabz-appli-<name>.sock`, after nabweb-rs's `/session` |
| nabweb-rs, nabz, nabz-wifi, NabBlockly, nabzctl | nabd-rs | TCP 127.0.0.1:10543 ([protocol](../../../PROTOCOL.en.md)) |
| third-party application | nabd-rs | `/run/nabd-applis.sock` |
| nabweb-rs | PostgreSQL | socket `/var/run/postgresql`, role `pynab` (writes the settings) |
| nabz, nabd-rs | PostgreSQL | same socket (nabz reads and writes; nabd-rs reads the language) |
| nabweb-rs | nabz | SIGUSR1, through `sudo systemctl kill` |
| nabweb-rs | root | sudo, rules of `nabz-rs/nabweb-rs/*.sudoers` |
| nabz | nabz-bt | `/run/nabz-bt.sock` |
| nginx | nabz | `/run/nabz/automatisations.sock` (`POST /api/command`, token) |
| nabz | webhook of the automations | HTTP or HTTPS, never the rabbit |
| nabz | bluetoothd, BlueALSA | D-Bus system bus (`nabz-enceinte-dbus.conf`) |
| nabz | `nabz-aide-distance` (root) | the file `/run/nabz/aide-distance` |
| nabd-rs | nabz-kws, decoder, curl | child processes |

From a PC, `nabzctl --host` goes through `ssh -W 127.0.0.1:10543`: nabd's port is never open
to the network ([docs/en/nabzctl.md](../nabzctl.md)).

## Where the data is

| Path | Contents | Written by |
|---|---|---|
| `/opt/nabz/bin/` | The binaries, `nabz-upgrade` | the installation |
| `/opt/nabz/share/` | Interface static files, voice command model (`kws/`), release public key (`nabz-upgrade/`), `nabz-wifi/`, `nabz-bt/`, `applis/resolv.conf`, `nabz-pilotes` | the installation |
| `/opt/nabz/applis/<name>/` | The third-party applications delivered with nabz (manifest and program) | the installation |
| `/opt/nabz/VERSION` | The installed version, written last | the installation |
| `/opt/nabz/donnees/` | The data directory: sounds and choreographies of each service (`<service>/sounds`, `<service>/choreographies`), composed choreographies (`nabchor/`), remembered tags and their names (`nabtags/`), NabBlockly | the installation; nabz and nabweb-rs for their folders |
| `/opt/nabz-applis/<name>/` | The applications installed from an address | the `nabweb-appli` tool (root) |
| `/etc/pynab/secret_key`, `/etc/pynab/nabweb-password` | Session key, Argon2 hash of the password | `nabz-cle-secrete`, `nabweb-password` (root) |
| `/etc/nabz-wifi.conf` | nabz-wifi's settings (0600) | the installation, never overwritten |
| `/etc/nabz/upgrade.conf` | Address of the releases (optional) | the administrator |
| `/var/lib/nabz/` | Rabbit identifier (`wifi.json`), microphone channel (`micro.json`), bass and treble (`tone.json`), marker and log of the upgrade | nabz-wifi, nabd-rs, nabz-upgrade |
| `/var/lib/nabzctl/restoration` | The marker of a restoration in progress (root only) | nabzctl |
| `/var/backups/nabz-<version>/` | The last two versions, for the rollback | nabz-upgrade |
| PostgreSQL, database `pynab` | The settings of each service (`<service>_config`…) | nabweb-rs, nabz |

The folders nabz writes are exactly its `ReadWritePaths`: received messages, prepared voices,
podcast episodes, Warren state (`nabz.service`). The same list is in `installer-paquet.sh`
(which creates them) and in nabzctl's `WRITTEN_FOLDERS` (which backs them up, all but the
prepared voices, made again from their texts); a test compares them. Up to 0.1.3, the data was
in `/opt/pynab`: see [docs/en/mise-a-jour.md](../mise-a-jour.md#moving-the-data).

## Who runs as root

| Root | Why |
|---|---|
| `nabd-rs`, `nabboot` | The hardware (`/dev/mem`, GPIO, drivers), shutting the system down. |
| `nabz-wifi` | NetworkManager, systemd, the portal's port 80, dnsmasq. |
| `nabz-upgrade`, `nabzctl` | Installing system files, stopping and starting the services. |
| `nabz-bt up` | Powering the Bluetooth controller on (the daemon itself only has `CAP_NET_RAW`). |
| `nabz-aide-distance` | The upgrade and `systemctl try-restart`, on a word of a closed list. |
| bluetoothd, BlueALSA, `enceinte.sh` | The Bluetooth speaker: the chip, apt on the first turning on, the D-Bus policy. |
| the sudo tools | One action each, on checked words (see [security](securite.md)). |

Without root: `nabz` (`nabz`), `nabweb-rs` (`nabweb`), NabBlockly (`nabz`), nginx (`www-data`
for its worker processes), `nabz-bt` and the third-party applications (dynamic users), the
children of nabd-rs that read data from outside (`nobody`).

## The logs

Each daemon of nabz (nabz, nabd-rs, nabweb-rs, nabz-wifi, nabz-bt, the applications of the
workspace) writes its lines through the `nablog` crate (`nablog::init`), on its standard output,
which systemd sends to the journal: the level at the head ("ERROR", "WARN", "INFO"), with
neither date (journald dates the lines) nor colour. Since 1.22, when the output is the journal
(`JOURNAL_STREAM`), each line starts with its syslog priority, the sd-daemon way: `<3>` an
error, `<4>` a warning, `<6>` an information, `<7>` a detail. journald takes it off the line and
files the line at that priority (`SyslogLevelPrefix=`, on by default):

```sh
journalctl -p warning -u nabz -u nabd-rs   # only the warnings and the errors
journalctl -p err -b                       # the errors since the rabbit was turned on
```

Elsewhere (a terminal, a test, a pipe), the line stays the same, without that prefix, coloured
in a terminal.

An event always takes one line only: a newline inside it (a text come from a server, a panic) is
written `\n`, a carriage return `\r`. Otherwise journald would read what follows as another line,
filed by how it starts (`<0>`: an emergency), and `/journal` could see a false error in it. A
Rust panic is written as an error ("ERROR panic:"), then as Rust writes it, on the standard
error, as "info".

Before 1.22, everything arrived as "info": `journalctl -p warning` did not see the errors of
nabz. `/journal` ([the remote help](../garenne.md#the-remote-help)) still looks for the words
"WARN" and "ERROR" at the head of the line (`nabz-aide-distance`). That word is there whatever
way the line took, while its priority stays "info" for the lines from before the upgrade or from
an output that is not the journal. `/journal` also reads the priority, to tell the level of what
systemd writes about a unit ("Failed with result…").

## The languages of the code

The code, its comments and its logs are in English; the documentation is in French (the
reference) and in English, aligned; the scripts and the systemd units are commented in French.
