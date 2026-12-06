**English** · [Français](../applications-tierces.md)

# Third-party applications

A **third-party application** is a program that adds its own web page to the rabbit; the
[Sudoku](sudoku.md) is the first one. It has nothing to do with the *applications of NFC tags*
(`nabtags`, "application 16"…): in the code and on disk, third-party applications are called
**applis** (`/opt/nabz/applis`, `/applis/<name>/`, `nabz-appli-<name>`).

They all follow the contract described here: a manifest, systemd units without privileges, a
page served by nginx behind the password of the web interface, and a generic card on the
Services page. NabBlockly, which came earlier, has not moved to it yet: it keeps its own card and
port 8080.

[Back to contents](README.md)

- [Vocabulary](#vocabulary)
- [What the user sees](#what-the-user-sees)
- [The contract](#the-contract)
  - [The files](#the-files)
  - [The manifest](#the-manifest)
  - [The systemd units](#the-systemd-units)
  - [The web page and nginx](#the-web-page-and-nginx)
  - [What the program must do](#what-the-program-must-do)
  - [The card and the sudo tool](#the-card-and-the-sudo-tool)
  - [Talking to the rabbit: the nabd client](#talking-to-the-rabbit-the-nabd-client)
- [Security](#security)
- [Writing an application](#writing-an-application)
- [Is my application compliant?](#is-my-application-compliant)
- [Installing an application from elsewhere](#installing-an-application-from-elsewhere)
- [Upgrades and rollbacks](#upgrades-and-rollbacks)

## Vocabulary

| Term | Meaning |
|---|---|
| third-party application, appli | A program added to the rabbit, with its own web page, that follows this contract. |
| `<name>` | The short name of the application: its folder, its units, the address of its page. |
| manifest | `manifeste.json`, what the Services page shows about the application. |
| socket | The unit `nabz-appli-<name>.socket`: the file `/run/nabz-appli-<name>.sock` nginx sends requests to; the first request starts the program. |
| service | The unit `nabz-appli-<name>.service`: the program, without privileges. |
| `nabweb-appli` tool | The small program, run through sudo, that starts or stops an application for the Services page. |
| nabd | The daemon that drives the rabbit, listening on `127.0.0.1:10543` ([PROTOCOL.en.md](../../PROTOCOL.en.md)). |

## What the user sees

On the **Services** page, after the rabbit's own services, each installed application gets a
card: its name and description in the language of the interface, its version, its state
(**Started** or **Stopped**, starts with the rabbit or not), the **Start** and **Stop** buttons
and, once started, an **Open <display name>** link (`http://<rabbit>/applis/<name>/`, in a new
tab).

Applications are **stopped by default**. *Started* means that the socket is listening: the
program only runs from the first visit to its page and stops by itself after a while without
use, so it only takes memory while someone is using it. *Stop* frees everything, and the
application no longer starts with the rabbit.

Its page asks for the same password as the interface: without an open session, you land on the
login page.

## The contract

### The files

For an application named `<name>`:

| File | Purpose |
|---|---|
| `/opt/nabz/applis/<name>/manifeste.json` | The manifest (below). |
| `/opt/nabz/applis/<name>/nabz-<name>` | Its program. |
| `/etc/systemd/system/nabz-appli-<name>.socket` | Its socket, `/run/nabz-appli-<name>.sock`. |
| `/etc/systemd/system/nabz-appli-<name>.service` | Its program, without privileges. |

The nginx site, the sudo rule and the `nabweb-appli` tool are shared and installed by the nabz
package. The **folder name is the application's identity**; neither the folder nor the manifest
may be a symbolic link (both nabweb-rs and the tool refuse them).

### The manifest

JSON, like the other files shared by the Rust programs (`usages.json`, `tags.json`), with exactly
these fields (an unknown field gets the manifest rejected):

```json
{
  "title": {"fr": "Sudoku", "en": "Sudoku"},
  "description": {"fr": "Des grilles à solution unique…", "en": "Grids with a single solution…"},
  "version": "1.0.0"
}
```

| Field | Rule |
|---|---|
| `title` | Display name, in French (`fr`) and English (`en`), 1 to 40 characters each, no control characters. |
| `description` | One or two sentences, in French and English, 1 to 400 characters each, no control characters (no line breaks). |
| `version` | 1 to 20 characters among digits, ASCII letters, `.`, `+`, `-`. For an application of this repository, the version of its crate (a test checks it). |

The name is not in it: it is the folder's, `[a-z][a-z0-9-]{0,30}` (a lowercase letter, then up
to 30 lowercase letters, digits or hyphens). Nor is the program: it is `nabz-<name>`, named by
the service's `ExecStart`. The file is 16 KiB at most.

An invalid manifest is ignored (and logged by nabweb-rs): the application gets no card. Texts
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
socket already open (`LISTEN_FDS`, as for nabweb-rs). This is the unit the card enables and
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
  (only nabd, locally, can be reached), `MemoryDenyWriteExecute`, `SystemCallFilter=@system-service`,
  `PrivateUsers`… (all tried on the rabbit);
- a `MemoryMax` cap;
- `Restart=on-failure`: stopping when idle is a normal exit.

The `applis_du_depot` test of nabweb-rs checks these lines for the applications of the
repository.

### The web page and nginx

The rabbit's nginx site (`nabz-rs/nabweb-rs/nginx-site.conf`) serves every application with a
single rule:

- `/applis/<name>/…` goes to the socket `/run/nabz-appli-<name>.sock` **with the address
  unchanged**: the application serves its pages under `/applis/<name>/` (relative links are
  enough);
- `/applis/<name>` redirects to `/applis/<name>/`;
- before each request, nginx asks nabweb-rs whether it carries a session (`auth_request` to the
  `/session` route of nabweb-rs, as a GET: 204 or 401); on 401, nginx answers **303 to
  `/login`**;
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
7. Stay within its **`MemoryMax`** (32 MB for the Sudoku).
8. Work **without the rabbit**: nabd missing or restarting must not break the page.

### The card and the sudo tool

The Services page builds one card per installed application (`/services/applis/<name>` in
nabweb-rs, template `templates/applis/card.html`). The state is read without privileges
(`systemctl show nabz-appli-<name>.socket`). Start and Stop go through `sudo -n` to **the tool
`/usr/local/sbin/nabweb-appli`**, with a rule that takes no argument:

```
nabweb ALL=(root) NOPASSWD: /usr/local/sbin/nabweb-appli ""
```

The request comes on standard input, as one line, `start <name>` or `stop <name>`: a wildcard in
sudoers would accept spaces and extra arguments. The tool refuses any other action, a name that
does not match `[a-z][a-z0-9-]{0,30}`, any extra word, a folder or manifest that is a symbolic
link, and an application whose manifest or socket is missing; then it runs:

| Action | Commands |
|---|---|
| `start` | `systemctl enable --now nabz-appli-<name>.socket` |
| `stop` | `systemctl disable --now nabz-appli-<name>.socket`, then `systemctl stop nabz-appli-<name>.service` (even if the first one failed; the failure is reported) |

### Talking to the rabbit: the nabd client

An application talks to the rabbit just like the services do, with nabd's protocol
([PROTOCOL.en.md](../../PROTOCOL.en.md)): one JSON packet per line on `127.0.0.1:10543`. The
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

**Infos stay**: nabd keeps an info (`info_id`) even after the connection that set it is closed,
like pynab's nabd (nabz relies on this: its weather or air quality infos stay on while it
restarts). An application therefore removes its own before stopping (an `info` packet without
`animation`); if it dies without doing so, systemd restarts it (`Restart=on-failure`) and it sets
or removes its info again when it reconnects.

## Security

- **Trust model**: an installed application is served from **the same origin** as the interface
  (`http://<rabbit>/`). On the web side it is therefore trusted like an administrator: its page
  could, like any page of the interface, send requests to nabweb-rs on behalf of the logged-in
  user. nginx limits what it can do on its own (no session cookie received, no `Set-Cookie`, no
  internal redirect, no framing), but only install applications you trust. Serving applications
  on a separate port (another origin) would isolate them; that is a possible future change, not
  done yet.
- **Privileges**: each application has its own user (`DynamicUser`), no write access outside its
  state folder, no capabilities, and can only reach the rabbit itself over IP. It cannot see the
  database, `/etc/pynab`, the other applications or their processes.
- **Access**: its socket only accepts nginx; nginx only passes on requests that carry a session of
  the interface. nabd's port (127.0.0.1:10543) stays open to every process of the rabbit, as
  before.
- **Requests from other sites**: the session cookie is `SameSite=Strict`, so another site cannot
  get the browser to send an authenticated request. The application must still refuse a change
  coming from elsewhere by itself (nginx only asks nabweb-rs about the session): `Origin`, when
  present, equal to `http://` or `https://` followed by the `Host` header; JSON bodies only (a form
  on another site cannot send one without a CORS preflight, which the application never allows).
  It does not know nabweb-rs's CSRF token.
- **Sudo**: a single rule, without arguments; the tool checks the name against the installed
  applications, and can only act on `nabz-appli-*` units.
- **Page**: no external resources; the Sudoku sends a `Content-Security-Policy` that only allows
  the rabbit (`default-src 'self'`, no inline script), `X-Frame-Options: DENY` and `nosniff`.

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

- [ ] The folder `/opt/nabz/applis/<name>` matches `[a-z][a-z0-9-]{0,30}`, is not a symbolic
      link, and holds `manifeste.json` (not a link) and `nabz-<name>`.
- [ ] The manifest only has `title`, `description` and `version`, all valid.
- [ ] `nabz-appli-<name>.socket`: `ListenStream=/run/nabz-appli-<name>.sock`, `www-data`, `0600`,
      `WantedBy=sockets.target`.
- [ ] `nabz-appli-<name>.service`: `Requires=` the socket, `DynamicUser=yes`,
      `StateDirectory=nabz-appli-<name>`, the template's hardening, `MemoryMax`, no `[Install]`.
- [ ] Everything is served under `/applis/<name>/`, with no external resources.
- [ ] The language comes from `X-Nabz-Locale`, French by default.
- [ ] Requests other than GET from another origin are refused; bodies are JSON.
- [ ] The page notices the end of the session (303 to `/login`).
- [ ] The program stops by itself when unused, streams closed.
- [ ] It works without nabd, and removes its info before stopping.

## Installing an application from elsewhere

There is no installer for downloaded applications yet. By hand, as root on the rabbit, for an
application `<name>` whose program (built for ARMv6), manifest and two units you have:

```sh
install -d -m 755 /opt/nabz/applis/<name>
install -m 644 manifeste.json /opt/nabz/applis/<name>/
install -m 755 nabz-<name> /opt/nabz/applis/<name>/
install -m 644 nabz-appli-<name>.socket nabz-appli-<name>.service /etc/systemd/system/
systemctl daemon-reload
```

Everything belongs to root and nobody else can change it. The card shows up on the Services page
right away, with the application stopped. To remove it: stop it from its card, then delete these
files and run `systemctl daemon-reload`; its state stays in `/var/lib/private/nabz-appli-<name>`.

Before installing, read the two units (they decide what the program may do), and only take a
program from a source you trust (see the [trust model](#security)).

## Upgrades and rollbacks

The applications shipped with nabz (the Sudoku) are part of the release archive: their folder and
units are installed by `installer-paquet.sh`, without enabling or starting anything. At the end of
an upgrade, the program of those that are running is restarted on its new version
(`systemctl try-restart`). Before a rollback, their program is stopped; their socket is left as
it is and, on the next request, starts the program that was put back. If the previous version did
not have the application, its files are removed; a socket that had been started then keeps
listening until the rabbit restarts (to no avail: 502).

Applications installed by hand are left alone by upgrades, except that their program is restarted
if it is running (and stopped before a rollback).
