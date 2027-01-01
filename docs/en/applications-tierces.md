**English** · [Français](../applications-tierces.md)

# Third-party applications

A **third-party application** is a program added to the rabbit: a web **page** (the
[Sudoku](sudoku.md) is the first one) or, since 1.2.0, a **service** that runs all the time, with
or without a page. It is **delivered with nabz**, or **installed from an address** in the
interface: published and signed by its author, verified by the rabbit; the latter is only a
**service without a page** (see [Security](#security): a page is served from the same origin as
the interface). It has nothing to do with
the *applications of NFC tags* (`nabtags`, "application 16"…): in the code and on disk,
third-party applications are called **applis** (`/opt/nabz/applis`, `/applis/<name>/`,
`nabz-appli-<name>`).

They all follow the contract described here: a manifest, systemd units without privileges, a
page served by nginx behind the same login as the web interface, and a generic row on the
Services page (or Connections for those installed from an address). NabBlockly, which came
earlier, has not moved to it yet: it keeps its own row (Connections page) and port 8080.

[Back to contents](README.md)

- [Vocabulary](#vocabulary)
- [What the user sees](#what-the-user-sees)
- [The contract](#the-contract)
  - [The files](#the-files)
  - [The manifest](#the-manifest)
  - [The systemd units](#the-systemd-units)
  - [The web page and nginx](#the-web-page-and-nginx)
  - [What the program must do](#what-the-program-must-do)
  - [The row and the sudo tool](#the-row-and-the-sudo-tool)
  - [Talking to the rabbit: the nabd client](#talking-to-the-rabbit-the-nabd-client)
- [Security](#security)
  - [PostgreSQL: switching to "peer"](#postgresql-switching-to-peer)
- [Writing an application](#writing-an-application)
- [Is my application compliant?](#is-my-application-compliant)
- [Installing from an address](#installing-from-an-address)
- [Publishing an application](#publishing-an-application)
- [The trust model](#the-trust-model)
- [Installing an application by hand](#installing-an-application-by-hand)
- [Upgrades and rollbacks](#upgrades-and-rollbacks)

## Vocabulary

| Term | Meaning |
|---|---|
| third-party application, appli | A program added to the rabbit that follows this contract: a page or a service. |
| type | What the application is (field `type` of the manifest): **page** or **service**. |
| page | The original type (the Sudoku): a web page, whose program only runs while it is used. |
| service | The type that runs all the time once started, with or without a web page. |
| origin | Where the application comes from: **delivered with nabz** (`/opt/nabz/applis`) or **installed from an address** (`/opt/nabz-applis`). |
| delivered with nabz | In the release archive of nabz (the Sudoku): installed and updated with nabz. |
| installed from an address | Installed by the user from the Connections page, from its publication; always a service without a page; called **external** in the code and on disk (`externes.rs`, `applis-externes.conf`). |
| publication | The four files an author puts online: the archive, `SHA256SUMS`, its signature, the public key. |
| fingerprint | The digest of the author's public key, which the rabbit shows and keeps. |
| `<name>` | The short name of the application: its folder, its units, the address of its page. |
| manifest | `manifeste.json`, what the Services page shows about the application. |
| socket | The unit `nabz-appli-<name>.socket`: the file `/run/nabz-appli-<name>.sock` nginx sends requests to; the first request starts the program. |
| service unit | The unit `nabz-appli-<name>.service`: the program, without privileges. |
| `nabweb-appli` tool | The small program, run through sudo, that starts, stops, installs or uninstalls an application for the Services page, and enables or disables SSH for the System page. |
| nabd | The daemon that drives the rabbit, listening on `127.0.0.1:10543`, or, for a third-party service, on its Unix socket `/run/nabd-applis.sock` ([PROTOCOL.en.md](../../PROTOCOL.en.md)). |

## What the user sees

Each installed application has its row: on the **Services** page, **Games and surprises**
category, for those delivered with nabz (the Sudoku) or installed by hand; on the **Connections**
page for those installed from an address. The row shows its name and description in the
language of the interface, its version, its state
(**Started** or **Stopped**, starts with the rabbit or not), the **Start** and **Stop** buttons
and, once started, an **`Open <display name>`** link (`http://<rabbit>/applis/<name>/`, in a new
tab).

Applications are **stopped by default**. *Started* means that the socket is listening: the
program only runs from the first visit to its page and stops by itself after a while without
use, so it only takes memory while someone is using it. *Stop* frees everything, and the
application no longer starts with the rabbit.

A **service** that is started runs all the time, and starts with the rabbit; *Stop* stops it,
and the rabbit does exactly what it did without it. Its row says "Service", and its **Open**
link only shows if it has a page.

An application installed from an address also shows on its row its author, its project page,
the fingerprint of its author's key and an **Uninstall** button (which asks for confirmation).
The last row of the **Connections** page, **Install from an address**, installs them: see
[Installing from an address](#installing-from-an-address). An update cut short (power) leaves a
"not fully installed" row: restarting the rabbit puts the previous version back; it can also be
uninstalled.

Its page opens as the interface does: freely if the interface has no password, otherwise after
logging in (without an open session, you land on the login page).

## The contract

### The files

For an application named `<name>`:

| File | Purpose |
|---|---|
| `/opt/nabz/applis/<name>/manifeste.json` | The manifest (below). |
| `/opt/nabz/applis/<name>/nabz-<name>` | Its program. |
| `/etc/systemd/system/nabz-appli-<name>.socket` | Its socket, `/run/nabz-appli-<name>.sock` (a page, or a service with a page: delivered with nabz only). |
| `/etc/systemd/system/nabz-appli-<name>.service` | Its program, without privileges. |

An application installed from an address has its folder elsewhere, and a few more files, all
written by the `nabweb-appli` tool (as root):

| File | Purpose |
|---|---|
| `/opt/nabz-applis/<name>/` | The content of its archive: manifest, program, other files. Outside `/opt/nabz`: nabz upgrades do not touch it. |
| `/etc/nabz/applis-cles/<name>.pub` | The public key of its author, kept at the first installation. |
| `/etc/nabz/applis-cles/<name>.oubliee` | The fingerprint of that key, kept at the uninstallation (see [The trust model](#the-trust-model)). |
| `/etc/nabz/applis-externes.conf` | The settings, in the format of `/etc/nabz/upgrade.conf`: `install_from_address=yes\|no` and `private_addresses=yes\|no` (`no` without the file). |
| `/var/lib/nabz/nabweb-appli.log` | The log of the tool (applications and SSH), dated as `nabz-upgrade`'s, 64 KiB at most. |

Its units are **written by nabz** from its name and kind, never taken from the archive (see [The
systemd units](#the-systemd-units)).

The nginx site, the sudo rule and the `nabweb-appli` tool are shared and installed by the nabz
package. The **folder name is the application's identity**; neither the folder nor the manifest
may be a symbolic link (both nabweb-rs and the tool refuse them).

### The manifest

JSON, like the other files shared by the Rust programs (`usages.json`, `tags.json`), with exactly
these fields (an unknown field gets the manifest rejected). A page:

```json
{
  "title": {"fr": "Sudoku", "en": "Sudoku"},
  "description": {"fr": "Des grilles sur trois niveaux…", "en": "Grids on three levels…"},
  "version": "1.0.0"
}
```

A service: the example one,
[`nabz-rs/exemples/clignote/manifeste.json`](../../nabz-rs/exemples/clignote/manifeste.json), as it
is (without `homepage` nor `web`, optional):

```json
{
  "type": "service",
  "title": {
    "fr": "Clignote",
    "en": "Blink"
  },
  "description": {
    "fr": "Exemple de service : un double appui sur la tête du lapin fait clignoter ses LED en jaune quelques secondes. Il ne prend ni le micro, ni les oreilles, ni les tags.",
    "en": "Example of a service: a double press on the head of the rabbit makes its LEDs blink yellow for a few seconds. It takes neither the microphone, nor the ears, nor the tags."
  },
  "version": "1.0.1",
  "author": "nabz"
}
```

| Field | Rule |
|---|---|
| `title` | Display name, in French (`fr`) and English (`en`), 1 to 40 characters each, no control characters nor invisible formatting characters (Unicode category Cf: zero-width spaces, text direction…). |
| `description` | One or two sentences, in French and English, 1 to 400 characters each, the same characters refused (no line breaks). Short preferably: it also shows in the row of the Services page, where a long one is cut. |
| `version` | 1 to 20 characters among digits, ASCII letters, `.`, `+`, `-`; for an update from an address, `MAJOR.MINOR.PATCH` (semver) newer than the installed one. For an application of this repository, the version of its crate (a test checks it). |
| `type` | Optional: `"page"` (without the field, as before 1.2.0) or `"service"`. Installed from an address: `"service"`, required. |
| `web` | Optional, for a service delivered with nabz only: `true` if it has a web page (its socket, as a page). Refused for a page, which always has one, and for an application installed from an address. |
| `author` | Optional: the author, 1 to 80 characters, the same characters refused. |
| `homepage` | Optional: the address of the project, `https://…`, 200 characters at most, without space, quote, angle bracket or backslash. |

The name is not in it: it is the folder's, `[a-z][a-z0-9-]{0,30}` (a lowercase letter, then up
to 30 lowercase letters, digits or hyphens). Nor is the program: it is `nabz-<name>`, named by
the service's `ExecStart`. The file is 16 KiB at most.

An invalid manifest is ignored (and logged by nabweb-rs): the application gets no row. Texts
are always shown as text, never as HTML. The checks live in `nabz-rs/nabweb-rs/src/applis.rs`.

### The systemd units

The Sudoku's units are the full template:
[`nabz-rs/applis/sudoku/nabz-appli-sudoku.socket`](../../nabz-rs/applis/sudoku/nabz-appli-sudoku.socket)
and
[`nabz-rs/applis/sudoku/nabz-appli-sudoku.service`](../../nabz-rs/applis/sudoku/nabz-appli-sudoku.service);
start from these two files and replace `sudoku` with `<name>`.

**The socket**, `nabz-appli-<name>.socket`:

```ini
[Socket]
ListenStream=/run/nabz-appli-<name>.sock
SocketUser=www-data
SocketGroup=www-data
SocketMode=0600

[Install]
WantedBy=sockets.target
```

Only nginx (`www-data`) can connect to it; the program doesn't need to, as systemd hands it the
socket already open (`LISTEN_FDS`, as for nabweb-rs). This is the unit the row enables and
disables.

**The service**, `nabz-appli-<name>.service`, has no `[Install]` section (the socket starts it):

- `Requires=nabz-appli-<name>.socket`; `ExecStart=/opt/nabz/applis/<name>/nabz-<name> …`;
- `DynamicUser=yes`: a user created by systemd for this service alone, with no rights over the
  rest of the rabbit (no access to the database, the settings or the sounds);
- `StateDirectory=nabz-appli-<name>`: its only writable folder, given in the `STATE_DIRECTORY`
  variable; with `DynamicUser`, it actually lives in `/var/lib/private/nabz-appli-<name>`, and
  `/var/lib/nabz-appli-<name>` is a link to it;
- hardening stricter than `nabz.service`'s (see the template): `NoNewPrivileges`,
  `ProtectSystem=strict`, `PrivateTmp`, `PrivateDevices`, `ProtectKernel*`,
  `ProtectProc=invisible`, `ProcSubset=pid`, an empty `CapabilityBoundingSet=`,
  `RestrictAddressFamilies=AF_UNIX AF_INET`, `IPAddressAllow=localhost` and `IPAddressDeny=any`
  (only nabd, locally, can be reached), `MemoryDenyWriteExecute`,
  `SystemCallFilter=@system-service`, `PrivateUsers`… (all tried on the rabbit);
- `InaccessiblePaths=-/run/postgresql -/var/run/postgresql`: the socket of PostgreSQL out of
  reach (a rabbit installed with pynab trusts every local connection, see
  [PostgreSQL](#postgresql-switching-to-peer));
- `InaccessiblePaths=-/run/avahi-daemon -/var/run/avahi-daemon`: the socket of avahi-daemon
  (mDNS) out of reach, as it would give the names and addresses of the local network;
- `InaccessiblePaths=-/run/dbus -/var/run/dbus`: the D-Bus system bus out of reach
  (avahi-daemon, NetworkManager… answer there); the dynamic user does not depend on it;
- `InaccessiblePaths=-/run/nabz`: the folder of nabz out of reach, with the socket of the
  address of the automations, kept for nginx;
- `TimeoutStopSec=10s`;
- `Restart=no`: stopping when idle is a normal exit, and a program that fails at once is not
  restarted in a loop; the socket starts it again at the next request.

The `applis_du_depot` test of nabweb-rs checks these lines for the applications of the
repository (the function `check_units` of `src/applis.rs`).

**A service** only has a service unit (and its socket if it has a page), with the same sandbox and
a few differences:

- `[Install]` with `WantedBy=multi-user.target`: once started, it starts with the rabbit;
- `Restart=on-failure`, `RestartSec=10`, and a limit: `StartLimitBurst=5` within
  `StartLimitIntervalSec=300` (beyond, systemd leaves it stopped; its row shows it stopped);
- outgoing network: the Internet over IPv4, but **neither the rabbit itself nor the local
  network**: `RestrictAddressFamilies=AF_UNIX AF_INET` (no IPv6: the global IPv6 addresses of the
  rabbit and of the local network fit in no range to deny), `IPAddressDeny=localhost` (the
  loopback: SSH, nginx, PostgreSQL over TCP, nabd over TCP…), the private ranges (10/8,
  172.16/12, 192.168/16, 100.64/10, fc00::/7), `link-local` and `multicast`; nabd is reached
  through its **Unix socket** `/run/nabd-applis.sock` (see [Security](#security)); no
  `IPAddressAllow=` (an allowed address would win);
- names: `BindReadOnlyPaths=/opt/nabz/share/applis/resolv.conf:/etc/resolv.conf`, the
  `resolv.conf` of nabz (installed by its package) in place of the rabbit's: **fixed public
  resolvers** over IPv4, Quad9 (`9.9.9.9`, `149.112.112.112`) then Cloudflare (`1.1.1.1`),
  without a search domain (see [Security](#security)); without this file, the service does not
  start;
- `TasksMax=16`;
- `Wants=` and `After=network-online.target`, `After=nabd-rs.service`; with a page,
  `Requires=` and `After=` its socket.

**Written by nabz**: for an application installed from an address, the tool writes its service
unit from its name only (function `external_unit` of `src/applis.rs`, checked by `check_units`
before being written), **never a socket** (no page): the author chooses neither the user, nor
the sandbox, nor the command (`ExecStart=/opt/nabz-applis/<name>/nabz-<name>`, without
argument). The one of the example service is in
[`nabz-rs/exemples/clignote/unites/`](../../nabz-rs/exemples/clignote/unites/) (a test checks
that it is the one nabz writes), the IPv4 ranges shortened, without their final zero
bytes (`192.168/16`): the public repository does not accept these addresses written in full;
`paquet/test-systemd.sh` writes them in full again, runs them through `systemd-analyze verify` and
`systemd-analyze security` (exposure 2.5 at most, required by the test), then starts them under a
real systemd 247.

### The web page and nginx

The rabbit's nginx site (`nabz-rs/nabweb-rs/nginx-site.conf`) serves every application with a
single rule:

- `/applis/<name>/…` goes to the socket `/run/nabz-appli-<name>.sock` **with the address
  unchanged**: the application serves its pages under `/applis/<name>/` (relative links are
  enough);
- `/applis/<name>` redirects to `/applis/<name>/`;
- before each request, nginx asks nabweb-rs whether it carries a session and whether the
  application is **delivered with nabz** (`auth_request` to the `/session` route of nabweb-rs, as
  a GET, with the header `X-Nabz-Appli`: the `<name>` nginx read in the normalised address; 204,
  401 without session, 403 for any other application, one installed from an address included);
  on 401, nginx answers **303 to `/login`**;
- nginx adds the `X-Nabz-Locale` header with the rabbit's language (`fr_FR`, `en_US`…), as given
  by nabweb-rs, so the application can use the language of the interface without reading the
  database; a header of the same name sent by the browser is replaced;
- nginx **does not pass the session cookie** to the application, drops its `Set-Cookie`, ignores
  its `X-Accel-*` headers (no internal redirect to another page of the rabbit) and adds the
  policy `frame-ancestors 'none'; object-src 'none'; base-uri 'none'` (on top of the
  application's own, if any: browsers enforce both);
- responses are not buffered (event streams, SSE); a stopped or missing application answers 502.

The session cookie of nabweb-rs has `Path=/`, so it covers `/applis/`. It is `SameSite=Strict`.

**End of session**: once the session has expired, nginx answers *every* request of the
application with a 303 to `/login`, `fetch` calls and event streams included. `fetch` follows the
redirect and gets the login page as HTML, so the application's page must spot it (a redirected
response of type `text/html`) and go to `/login`; an event stream simply fails.

### What the program must do

A page:

1. Serve on the **socket handed over by systemd** (`LISTEN_FDS`, file descriptor 3), and open no
   other.
2. Serve all its pages and its API under **`/applis/<name>/`**, with relative addresses, and **no
   external resources** (no CDN: the rabbit is not always online).
3. Speak the language of **`X-Nabz-Locale`**: French if it starts with `fr`, English otherwise;
   **French without the header** (nabweb-rs's default).
4. **Refuse changes coming from elsewhere**: for any request other than GET, an `Origin`, when
   present, equal to `http://` or `https://` followed by the `Host` header; JSON bodies only (see
   [Security](#security)).
5. **Stop by itself** after a while without requests (the socket will start it again), **closing
   its event streams**, or systemd would wait for them to end. An open stream must not count as
   activity.
6. Keep its state in **`STATE_DIRECTORY`**, written in one go (a file next to it, then renamed).
7. Stay **light on memory** (a few tens of MB at most): on the rabbit, nothing caps the memory of
   a service (nabz sets none, and on a Pi Zero W the firmware turns this kernel control off, see
   [Boot time](dev/demarrage.md#1170)); the whole rabbit has about 400 MB free.
8. Work **without the rabbit**: nabd missing or restarting must not break the page.

A service:

1. **Run without end**, without argument; stop cleanly on `SIGTERM` (systemd, *Stop* on the row)
   within 10 s (`TimeoutStopSec`). An exit in error restarts it (five times in five minutes at
   most).
2. **Stay in `idle` mode** and only subscribe to the events it needs (`mode` with `events`): take
   neither the `interactive` mode, nor the microphone, nor the ears, nor the tags unless the user
   wants it (a setting of the service). nabz already uses the click (`click`) and the long press
   (`click_and_hold`). The double press (`double_click`) is free, except when
   [What's this song?](morceau.md) is on (1.10.0): nabz then takes it to listen to the song, and
   a service that uses it too reacts to the same press.
3. Reach nabd through its **Unix socket** `/run/nabd-applis.sock` (`nabclient::APPLIS_SOCKET`,
   given to `Link::spawn`): TCP port 10543 is on the loopback, closed to a service. **Connect
   again** when nabd restarts (`nabclient::Link` does it).
4. Reach the Internet over **IPv4** only. Names resolve as usual (`getaddrinfo`, or a resolver
   that reads `/etc/resolv.conf`), but through the fixed public resolvers of nabz, not through
   the rabbit's DNS server, which is closed to it (see [Security](#security)): a name only the
   local network knows does not resolve, and would not be reachable anyway.
5. Write its infos as nabd reads them: `tempo` in **tens of milliseconds**, colours `rrggbb` (see
   [PROTOCOL.en.md](../../PROTOCOL.en.md#info-packets)); send them again at each reconnection
   (nabd removes the infos of a closed connection); 64 infos at most per connection.
   **An info is a lasting state, not an immediate signal**: when idle, nabd shows the infos in
   turn, 15 s each, in the order they came, and starts again from the top of the list when one
   of them changes; those of nabz (weather, air quality, podcasts) are set at start-up, so the
   info of a service comes after them, and an info removed after a few seconds may never be
   shown. To react at once (to a press, to a message received), send a **command**
   ([`command`](../../PROTOCOL.en.md#command-packets) packet) with a choreography: nabd plays it
   as soon as it is idle, between two infos, then shows the infos again. The choreography can be
   given inline, as `data:application/x-nabaztag-mtl-choreography;base64,…` (the crate
   `nabchor` encodes it: `Choreography::data_uri`), as the example
   [`clignote`](../../nabz-rs/exemples/clignote/src/main.rs) does.
6. Keep its state in **`STATE_DIRECTORY`**, stay light on memory (a few tens of MB at most:
   nothing caps it on the rabbit) and fit in 16 tasks.
   Its own sounds (messages received, a voice) stay on the rabbit: it puts them in
   **`$STATE_DIRECTORY/sons/`** and gives them to nabd as `"file:<path>"` in `audio`, on its
   Unix socket only; nabd reads only that folder, the one of the service at the other end,
   without symbolic links, 16 MiB per file at most; the service deletes its files when it wants
   (see [PROTOCOL.md](../../PROTOCOL.en.md#the-sounds-of-a-third-party-service)).
7. With a page (`"web": true`, delivered with nabz only): everything asked of a page above,
   except stopping when idle.
8. Be a **static program**: no library of the system, not even the libc (musl,
   `arm-unknown-linux-musleabihf`); a dynamic program (asking for a loader, `PT_INTERP`) is
   refused when installed from an address. ARMv6 or earlier (ARMv5, ARMv4T…), with its
   `.ARM.attributes` section (kept by `strip`). Hard float (`armhf`) or soft float (`armel`):
   a static program meets no library of the rabbit, both work. No code generated on the fly
   (`MemoryDenyWriteExecute`): no JIT, no Node.js, no Java. A script (Python, shell) is not
   accepted: the program is an ARM ELF executable.

### The row and the sudo tool

The Services (applications delivered with nabz) and Connections (applications installed from
an address) pages build one row per installed application (`/services/applis/<name>` in
nabweb-rs, template `templates/applis/card.html`). The state is read without privileges on its
**main unit**: the socket of a page, the service unit of a service (`systemctl show`). Start,
Stop, Install and Uninstall go through `sudo -n` to **the tool `/usr/local/sbin/nabweb-appli`**,
with a rule that takes no argument:

```
nabweb ALL=(root) NOPASSWD: /usr/local/sbin/nabweb-appli ""
```

The request comes on standard input, as one line, `<action> <argument>`: a wildcard in sudoers
would accept spaces and extra arguments. The script only **filters the words**: a known action, a
name that matches `[a-z][a-z0-9-]{0,30}`, nothing more. It then runs, through
`systemd-run --wait --pipe --collect --quiet`, `nabweb-rs appli-tool <action> <argument>` (the
program of the interface, in Rust, with fixed paths, nothing read from the environment) in a
**transient unit of its own**: out of the cgroup of `nabweb.service`, the tool finishes what it
started even if nabweb-rs stops (nabz upgrade, timeout); its outputs may be closed without
killing it. (`--wait` and `--pipe` need the system bus, D-Bus, there for NetworkManager; without
it, the tool is run directly.) The tool checks that the application exists (folder and manifest,
neither a symbolic link, main unit present); the application delivered with nabz
(`/opt/nabz/applis/<name>`) wins over one installed from an address (`/opt/nabz-applis/<name>`).

| Action | What the tool does |
|---|---|
| `start <name>` | `systemctl enable --now` of its main unit. |
| `stop <name>` | `systemctl disable --now` of its socket (if it exists) and, for a service, of its service unit, then `systemctl stop` of its service unit (even if a disabling failed; the failure is reported). |
| `install <name>` | Installs or updates an application from an address; the publication follows the line (see [Installing from an address](#installing-from-an-address)). A version that is not newer is refused. |
| `reinstall <name>` | The same, a version equal or older accepted (a box ticked in the interface). |
| `uninstall <name>` | Uninstalls it: units, folder, state, key (its fingerprint kept). |
| `ssh on`, `ssh off` | Starts and enables, or stops and disables, the SSH server (System page). |
| `install_from_address yes\|no`, `private_addresses yes\|no` | The settings of the installation from an address. |

When the rabbit starts, `nabz-upgrade-reprise.service` runs `nabweb-rs appli-tool recover-all`
(not through `nabweb-appli`): the applications a cut left half installed, updated or uninstalled
are put back in order. Everything the tool does, and what it refuses, goes to its log; the rows
show its end, the event translated (installed, updated, started…), the detail as the tool writes
it, in English (names, versions, addresses, fingerprints, reasons).

### Talking to the rabbit: the nabd client

An application talks to the rabbit just like the services do, with nabd's protocol
([PROTOCOL.en.md](../../PROTOCOL.en.md)): one JSON packet per line on `127.0.0.1:10543`, or,
for a service installed from an address, on the Unix socket `/run/nabd-applis.sock` nabd-rs
opens for them (`nabclient::APPLIS_SOCKET`: an address starting with `/` is a Unix socket). The
`nabz-rs/nabclient` crate does it for you; it is also nabz's own client (the code was moved out
of nabz, which uses it unchanged):

- `Event`: the packets received (`state`, `button_event`, `response`, `rfid_event`,
  `asr_event`…);
- `Nabd` and `Reader`: a single connection, which ends when nabd goes away (nabz then lets
  systemd restart it);
- `Link`: a **persistent** connection for applications, reopened a few seconds after nabd stops
  or restarts and subscribed again to its events (`mode` `idle` with `events`) each time;
  `connected()` tells whether the rabbit can be reached, `state()` its state (`idle`,
  `asleep`…); packets sent while it is away are dropped (the application sends again whatever
  must last, such as its `info`, on each reconnection).

A line from nabd longer than 64 KiB closes the connection.

**Infos go with their connection**: nabd-rs removes the infos (`info_id`) set by a connection when
it closes (pynab's kept them: a stopped service left its LEDs on). A service stopped or dead shows
nothing any more; an application sends its info again at each connection (`Link::connected`), as
nabz does when it starts (weather, air quality, podcasts) and the Sudoku at each reconnection.

## Security

- **A page is trusted like an administrator: only those delivered with nabz have one.** An
  application with a page is served from **the same origin** as the interface
  (`http://<rabbit>/`): its JavaScript can, like a page of the interface, read the pages of
  nabweb-rs (the CSRF token, the settings of the services: Telegram token, Mastodon access…) and
  act there on behalf of the logged-in user, including during the 5 minutes when the password,
  given again, is not asked any more, and read the password the browser fills in by itself on a
  login page it would show. This is why **an application installed from an address can only be a
  service, without a page**: nabweb-rs and the tool refuse the manifest of a page or of a service
  with `web` (`externes::verify`, hence `nabweb-rs verify-appli` too), the tool never writes a
  socket for it, nabweb-rs does not show it (the manifest is refused when read), `recover-all`
  stops such an application put there otherwise and removes its units, and nginx only serves
  `/applis/<name>/` for an application delivered with nabz (`/session` answers 403 for the
  others). Pages are kept for those the signed releases of nabz deliver (the Sudoku). nginx also
  limits what a page can do on its own (no session cookie received, no `Set-Cookie`, no internal
  redirect, no framing). Serving pages on a separate port (another origin) would isolate them;
  that is a possible future change, not done yet.
- **Privileges**: each application has its own user (`DynamicUser`), no write access outside its
  state folder, no capabilities; it sees neither the database (nor its socket: see
  [PostgreSQL](#postgresql-switching-to-peer)), nor `/etc/pynab`, nor the other applications or
  their processes.
- **Network**: a page (delivered with nabz) only reaches the rabbit itself over IP
  (`IPAddressAllow=localhost`). A service reaches the Internet over IPv4, **never the rabbit
  itself nor the local network**: the loopback (`localhost`), the private ranges, `link-local` and
  multicast are refused by its unit, and IPv6 too (`RestrictAddressFamilies`), whose global
  addresses, those of the rabbit and of the local network included, fit in no range to deny. So
  it reaches neither SSH (DietPi's root password, if it was not changed), nor nginx, nor
  nabweb-rs, nor PostgreSQL over TCP. It reaches **nabd** through its Unix socket
  (`/run/nabd-applis.sock`, open to every program of the rabbit as port 10543 is): it can drive
  the rabbit through the protocol (ears, LEDs, sounds, interactive mode), write an NFC tag,
  change settings nabd knows, and **switch it off** (`shutdown` packet). systemd 247 does not
  filter by port: the loopback is closed as a whole, and nabd is reached outside IP. **Names**:
  the rabbit's DNS server is usually the router (local network) or a local resolver (loopback),
  both closed to a service. A service therefore resolves through **fixed public resolvers**,
  over IPv4: Quad9 (`9.9.9.9`, `149.112.112.112`) then Cloudflare (`1.1.1.1`), in the
  `resolv.conf` of nabz (`/opt/nabz/share/applis/resolv.conf`) that its unit mounts read-only as
  `/etc/resolv.conf`. Its DNS queries go **neither through the router nor through a local
  filter** (AdGuard Home, Pi-hole…): that filter neither sees nor blocks them, and these public
  resolvers see the names the service asks for. `/etc/hosts` and `/etc/nsswitch.conf` stay the
  rabbit's, with no effect on the rest: `/etc/hosts` usually only gives the rabbit itself
  (loopback, denied), and `mdns4_minimal` (Raspbian) does not reach avahi-daemon, whose socket
  is hidden: names in `.local` do not resolve.
- **Access**: its socket only accepts nginx; nginx only passes on requests that carry a session of
  the interface. nabd's port (127.0.0.1:10543) and its Unix socket for the third-party services
  stay open to every process of the rabbit, as before. Every program on that socket counts as a
  third-party application, recognised or not (1.21): neither the house, nor the music of a phone,
  nor any `file:` sounds but those of the recognised service.
- **Sounds of a service**: nabd, as root, reads the sounds a service puts in its folder `sons/`;
  it reads **nothing else** for it. The service is known by the socket (its unit, and the owner
  of its state folder, which a reused process number cannot fool). The file is opened beneath
  that folder without following any link (`openat2`), without waiting (a pipe or a device is
  refused at once), a regular file of 16 MiB at most, then decoded as the other sounds by the
  unprivileged decoder. A hard link to a file of the system cannot be made: only its folder is
  writable for the service, on a mount of its own. The unit of the service is not relaxed: nabd
  is outside its sandbox.
- **Requests from other sites**: the session cookie is `SameSite=Strict`, so another site cannot
  get the browser to send an authenticated request. The application must still refuse a change
  coming from elsewhere by itself (nginx only asks nabweb-rs about the session): `Origin`, when
  present, equal to `http://` or `https://` followed by the `Host` header; JSON bodies only (a form
  on another site cannot send one without a CORS preflight, which the application never allows).
- **Sudo**: a single rule, without arguments; the script only lets valid words through, the tool
  can only act on `nabz-appli-*` units (and, for SSH, on `dropbear.service`, `ssh.socket` and
  `ssh.service`).
- **Applications installed from an address**: see [The trust model](#the-trust-model).
- **Page**: no external resources; the Sudoku sends a `Content-Security-Policy` that only allows
  the rabbit (`default-src 'self'`, no inline script), `X-Frame-Options: DENY` and `nosniff`.

### PostgreSQL: switching to "peer"

A rabbit installed with pynab trusts **every local connection** to PostgreSQL (`local all all
trust` in `pg_hba.conf`): any program of the rabbit can read and change the database (the settings
of nabz, the Telegram password…). The units of the applications hide the socket of PostgreSQL,
and close the loopback to them (PostgreSQL over TCP); on top of that, the tool **refuses to allow
the installation from an address**, to install and to start an application installed from an
address while the `pg_hba.conf` in use (the one PostgreSQL gives, `SHOW hba_file`, else those of
`/etc/postgresql/*/main/`) has an active line of method `trust`, local or over TCP: it reads it
again each time (the file may have changed since the installation was allowed). The switch to
"peer" is not done automatically; the procedure (as root, with its way back) is in
[Deploying by hand](dev/deployer-a-la-main.md#postgresql-from-trust-to-peer-on-an-existing-rabbit).
A new rabbit (`install.sh`) is already in "peer".

## Writing an application

In Rust, the easiest way is to start from the Sudoku (`nabz-rs/applis/sudoku`):

1. a crate of the Cargo workspace in `nabz-rs/applis/<name>`, program `nabz-<name>`, built with
   the rest ([building](compilation.md));
2. a server on systemd's socket (`listenfd`), all its routes under `/applis/<name>/`, its static
   files embedded in the program, the language read from `X-Nabz-Locale`;
3. the origin check on changes (see [Security](#security));
4. its state in `STATE_DIRECTORY`, written in one go (a file next to it, then renamed);
5. stopping when idle, with the event streams closed;
6. the rabbit through `nabclient::Link`;
7. `manifeste.json` (at the crate's version) and its two units in its folder; the
   `applis_installees` and `applis_du_depot` tests of nabweb-rs check that they follow the
   contract;
8. nothing more to ship it with nabz: `nabz-rs/paquet/fabriquer-paquet.sh` takes every folder of
   `nabz-rs/applis` that has a manifest.

An application can be written in another language, as long as it follows the files, units and
behaviours above.

## Is my application compliant?

For a page (and, for a service, see the end of the list):

- [ ] The folder `/opt/nabz/applis/<name>` matches `[a-z][a-z0-9-]{0,30}`, is not a symbolic
      link, and holds `manifeste.json` (not a link) and `nabz-<name>`.
- [ ] The manifest has `title`, `description` and `version`, valid, and if needed the optional
      fields (`type`, `web`, `author`, `homepage`).
- [ ] `nabz-appli-<name>.socket`: `ListenStream=/run/nabz-appli-<name>.sock`, `www-data`, `0600`,
      `WantedBy=sockets.target`.
- [ ] `nabz-appli-<name>.service`: `Requires=` the socket, `DynamicUser=yes`,
      `StateDirectory=nabz-appli-<name>`, the template's hardening (PostgreSQL hidden included),
      `TimeoutStopSec`, `Restart=no`, no `[Install]`.
- [ ] Everything is served under `/applis/<name>/`, with no external resources.
- [ ] The language comes from `X-Nabz-Locale`, French by default.
- [ ] Requests other than GET from another origin are refused; bodies are JSON.
- [ ] The page notices the end of the session (303 to `/login`).
- [ ] The program stops by itself when unused, streams closed.
- [ ] It works without nabd, and sends its info again at each connection.

For a service installed from an address, `nabweb-rs verify-appli` says whether the publication is
accepted; what is left to check: it stays `idle` without taking what the user did not want,
reaches nabd through its Unix socket and connects again to it, stops within 10 s on `SIGTERM`,
fits in 64 MB, does without the local network, the loopback, IPv6 and the rabbit's DNS (it
resolves through the public resolvers of nabz), and works under the
sandbox of the example's unit (try them as they are on a test
rabbit).

## Installing from an address

On the **Connections** page, the last row, **Install from an address**:

1. **Forbidden by default.** It explains the risk; tick "I understand the risk", give the
   password of the interface, then **Allow installation from an address**. The setting
   (`install_from_address`) is written by the tool, as root; while it is `no`, the interface
   refuses to check or install (403, said in the row), and the tool refuses to install. It is
   refused while PostgreSQL trusts every local connection (see
   [PostgreSQL](#postgresql-switching-to-peer)), as is every installation and every start of an
   application installed from an address. Before allowing it: change the rabbit's root password
   (DietPi's default one), System page, section
   [Advanced access (SSH)](interface-web.md#advanced-access-ssh): a service does not reach SSH,
   but any other program of the rabbit can. Applications already installed stay, and can
   still be started, stopped, uninstalled. **Forbid installation from an address** puts the
   setting back.
2. Paste the **address of the publication** (`https://…`, the folder that holds `SHA256SUMS`, or
   the address of `SHA256SUMS` itself), then **Check**. The rabbit downloads `SHA256SUMS`,
   `SHA256SUMS.sig` and `auteur.pub`, checks the signature, then downloads the archive and checks
   everything (below), **without writing anything to the SD card**. One check at a time.
3. The **confirmation screen** shows the name, the title and description, the author and their
   project page, the version (and the one already installed, for an update), the type, the
   **fingerprint of the author's key** and what the rabbit knows of it (a new key, the key kept,
   or the key of an application of this name uninstalled before: the same, or another one, with a
   warning), the address, the files that will be written (and their size) and the unit nabz will
   write. Compare the fingerprint with the one the author publishes separately (their page, a
   message).
4. **Install** (the password, if it was not given in the last 5 minutes; a box to tick for a
   version that is not newer than the installed one): the tool checks everything again,
   installs, and the application shows up, stopped, with its row (reload the page); an update of
   an application that was running starts it again. Start it from its row.

**What is checked** (in nabweb-rs before the confirmation screen, then again as root by the
tool, which gets the publication on its standard input, not a folder someone else could change
meanwhile; the same code, `externes::admit`):

- the address: `https://` only, redirections included (five at most); no user, query or fragment;
  500 characters at most; no proxy. **The rabbit cannot be used as a relay into its network**
  (server-side request forgery): every address reached (written as such, or obtained through a name
  resolved or a redirection, at each connection) must be public; the local network (private and
  shared addresses, IPv4 inside IPv6, tunnels…) is only accepted if **Allow the addresses of the
  local network** is chosen (the password asked), and the rabbit itself (loopback, and the addresses
  of its interfaces: the one on the local network, its public IPv6) and the link-local ranges
  (`169.254/16`, `fe80::/10`) never. A failure to connect does not say why (refused, timed out…):
  the page cannot be used to probe the ports of the network;
- the sizes: `SHA256SUMS`, the signature and the key 4 KiB each, the archive 16 MiB, its content
  32 MiB (read as it goes), 256 entries, 8 levels, 100 bytes per name; a connection within 10 s,
  each file within 120 s;
- the Ed25519 **signature** of `SHA256SUMS` by `auteur.pub`, and, if the application is already
  installed, **the same key** as the one kept (another one is refused);
- the sum of the archive; its name, `<name>-<version>.tar.gz`;
- the **archive** (gzip tar, in one member or several): one folder `<name>/`, plain files and
  folders only (no symbolic or hard link, no special file; the global pax headers, which
  `git archive` writes, are ignored), relative paths made of `[A-Za-z0-9._+-]`, without `..`,
  `.`, `//` nor a name starting with a dot, no duplicate;
- the **name**: valid, and not that of an application delivered with nabz (the Sudoku…);
- the **manifest**: the rules above, a **service without a page** (`"type": "service"`, without
  `web`: a page is refused, see [Security](#security)), and the version of the archive's name;
  for an update, a newer version (unless the box is ticked);
- the **program** `nabz-<name>`: a 32-bit little-endian ELF executable, ARM, EABI 5, hard or
  soft float, **static** (no `PT_INTERP`), whose `.ARM.attributes` section says ARMv6 at most
  (not ARMv6T2, ARMv7, Cortex-M…); without that section, refused;
- the unit written by nabz, checked by `check_units` before being written.

**The installation** is done by the tool, under a lock (`/opt/nabz-applis/.verrou`, which
`nabz-upgrade` also holds during an upgrade of nabz), one at a time: the content is written next
to it, the key kept, the previous version (for an update) stopped **without being disabled** and
moved aside, the new one put in its place by a rename, then the units written. If a step fails,
the previous version comes back and is started again if it was running. Cut short (power,
signal), the installation leaves nothing half done: at the next action of the tool on that name,
or at the next boot of the rabbit (`recover-all`), the application is fully there (the old or the
new version), or not at all. The steps in detail are in `src/appli_tool.rs`; its tests cut the
installation at each of them.

**Uninstall** (its row, twice): stopped and disabled, its folder moved aside, units removed, its
state (`/var/lib/private/nabz-appli-<name>` and its link), its key (its fingerprint kept in
`<name>.oubliee`): nothing of it is left. An uninstallation cut short is finished by the next
action or the next boot. Everything is logged in `/var/lib/nabz/nabweb-appli.log`, whose end the
row shows.

## Publishing an application

What an author does, for instance for a service that links the rabbit to a server of theirs:

1. **Write the program** as said above ([What the program must
   do](#what-the-program-must-do)), most simply in Rust with `nabclient`: the example service
   [`nabz-rs/exemples/clignote`](../../nabz-rs/exemples/clignote/src/main.rs) (about a hundred
   lines) stays `idle`, subscribes to the button, and, at a double press on the head while the
   rabbit is idle, sends a command whose choreography makes its LEDs blink yellow for 3 s
   (without sound, without info). In another language: any ARMv6 ELF program that speaks the [protocol of
   nabd](../../PROTOCOL.en.md).
2. **Build it for ARMv6** (Pi Zero W): `arm-unknown-linux-musleabihf`, static (the rabbit refuses
   a dynamic program). In this repository, `nabz-rs/build.sh` does it for the whole workspace;
   `test-armv6.sh` checks under qemu (arm1176 processor) that no ARMv7 instruction is in it.
3. **The folder** `<name>/`: `manifeste.json` (with `"type": "service"`, without `web`: an
   application installed from an address has no page; `author`, `homepage`) and the program
   `nabz-<name>`; other files if needed (read, never written: the program only writes
   to `STATE_DIRECTORY`).
4. **A key** Ed25519, once and for all, kept safe (an update signed by another key is refused by
   the rabbits that have the first one):
   `openssl genpkey -algorithm ed25519 -out ~/.config/nabz/cle-appli.pem`.
5. **Sign**: [`nabz-rs/exemples/publier-appli.sh`](../../nabz-rs/exemples/publier-appli.sh)
   `<folder> <output>` (the key: `NABZ_CLE_APPLI`, by default the one above) makes the archive
   `<name>-<version>.tar.gz` (reproducible: order, root, fixed date; it refuses a manifest that
   is not that of a service without a page), `SHA256SUMS`, its signature
   `SHA256SUMS.sig` (`openssl pkeyutl -sign -rawin`, OpenSSL 3) and `auteur.pub`, checks the
   signature and shows the key's fingerprint.
6. **Check as the rabbit does**: `nabweb-rs verify-appli <output>` (the program of the interface,
   built for the PC) does all the rabbit's checks again and shows what would be written, the unit
   included.
7. **Publish** the four files together under one `https://` address: a GitHub or Forgejo release
   will do (its files are under `…/releases/download/<tag>/`, which the user pastes), as will a
   plain folder of a web server. Publish **the fingerprint** separately, on the project's page,
   for the user to compare.
8. **Update**: a newer version in the manifest (`MAJOR.MINOR.PATCH`), the same key, a new address
   (or the same one); the user pastes it and confirms; the rabbit checks that the key is the
   same.

## The trust model

- **Trust on first use**: the first installation keeps the author's key (its fingerprint is shown
  before); afterwards, only a publication signed by that key can update the application, and only
  to a newer version (unless explicitly asked: no forced return to a vulnerable version).
  Changing keys takes uninstalling (which forgets the key and erases the state), then installing
  again, knowingly.
- **The tombstone**: at the uninstallation, the fingerprint of the key is kept; a new installation
  under the same name with **another key** is shown with a strong warning (perhaps not the same
  author), and logged.
- **What the signature proves**: that the archive comes from whoever holds the key, and was not
  changed on the way (by the server, a mirror, the network). Not that the application is
  harmless: only install what comes from someone you trust.
- **What the application can do**: its program runs under a user made for it (`DynamicUser`),
  without capabilities, without write access outside its state folder, without seeing the database
  (nor its socket), the settings (`/etc/pynab`), the other applications or their processes, without
  reaching the local network nor the other ports of the rabbit. But it can drive the rabbit through
  nabd (ears, LEDs, sounds, interactive mode, NFC tags, switching it off) and reach the Internet. It
  has **no page**: it is never served in the interface (see [Security](#security)).
- **What the author does not choose**: their name never replaces an application of nabz; its unit is
  written by nabz (user, sandbox, command), without a socket; nothing of the archive is run during
  the installation, nor written outside `/opt/nabz-applis/<name>/`.
- **Forbidden by default**, allowed with a warning and the password; local network addresses are
  refused by default, those of the rabbit always.
- **nabweb-rs keeps no privilege**: it downloads and checks, but the tool, as root, in a unit of
  its own, checks again and writes, from the publication received on its standard input.

## Installing an application by hand

Without the interface, as root on the rabbit, for a page `<name>` whose program (built for ARMv6),
manifest and two units you have:

```sh
install -d -m 755 /opt/nabz/applis/<name>
install -m 644 manifeste.json /opt/nabz/applis/<name>/
install -m 755 nabz-<name> /opt/nabz/applis/<name>/
install -m 644 nabz-appli-<name>.socket nabz-appli-<name>.service /etc/systemd/system/
systemctl daemon-reload
```

Everything belongs to root and nobody else can change it. The row shows up on the Services page
(**Games and surprises** category) right away, with the application stopped. To remove it: stop
it from its row, then delete these
files and run `systemctl daemon-reload`; its state stays in `/var/lib/private/nabz-appli-<name>`.

For a **service**, a single unit: start from the example's
([`nabz-rs/exemples/clignote/unites/`](../../nabz-rs/exemples/clignote/unites/), IPv4 ranges to
write again with their four bytes), or from the one `nabweb-rs verify-appli` shows for its
publication, with `/opt/nabz/applis/<name>/nabz-<name>` in `ExecStart`, then
`install -m 644 nabz-appli-<name>.service /etc/systemd/system/` and `systemctl daemon-reload`. It
is started from its row.

Before installing, read the units (they decide what the program may do), and only take a program
from a source you trust (see the [trust model](#the-trust-model)).

## Upgrades and rollbacks

The applications delivered with nabz (the Sudoku) are part of the release archive: their folder and
units are installed by `installer-paquet.sh`, without enabling or starting anything. At the end of
an upgrade, the program of those that are running is restarted on its new version
(`systemctl try-restart`). Before a rollback, their program is stopped; their socket is left as
it is and, on the next request, starts the program that was put back. If the previous version did
not have the application, its files are removed; a socket that had been started then keeps
listening until the rabbit restarts (to no avail: 502).

Applications installed by hand are left alone by upgrades, except that their program is restarted
if it is running (and stopped before a rollback).

Applications installed from an address (`/opt/nabz-applis`) do not depend on the version of nabz:
an upgrade or a rollback of nabz neither restarts nor removes them. Three exceptions:

- during an upgrade, `nabz-upgrade` holds the lock of the tool: an installation in progress
  finishes first, none starts meanwhile;
- a version of nabz that delivers an application of the **same name** as one installed from an
  address is refused by `installer-paquet.sh`, without changing anything: uninstall the
  application (Services page), then run the upgrade again;
- a rollback to a version **before 1.2.0**, which does not know them (neither row nor tool to
  stop them), **stops and disables** them; they stay installed, and the Services page of 1.2.0
  starts them again after a new upgrade.
