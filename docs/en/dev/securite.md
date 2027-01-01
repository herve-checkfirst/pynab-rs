**English** · [Français](../../dev/securite.md)

# Security model

What nabz protects, how, and what it leaves open on purpose. The rule: the basic functions work
without setting anything up ("my mother can do it"), extra security is chosen afterwards, but
**nothing is open by default that would hand the rabbit to a stranger**. To report a
vulnerability, see [Contributing](../../../CONTRIBUTING.en.md#reporting-a-vulnerability).

[Back to contents](README.md)

## The web interface

### Open by default, optional password

The interface answers without a password on the home network, as with pynab: a new rabbit is
set up from a browser, with no account to create nor password to remember. A password is chosen
afterwards on the System page ([docs/en/interface-web.md](../interface-web.md#the-password)):

- it is kept as an Argon2id hash (`/etc/pynab/nabweb-password`), never in clear, never on a
  command line nor in a log; the root tool `nabweb-password` writes it, the hash coming on its
  standard input;
- the actions that give rights over the rabbit (SSH access, installation from an address) ask
  for it again;
- the session cookie is signed with the key of `/etc/pynab/secret_key`, generated on each
  rabbit (`nabz-cle-secrete`), and marked `SameSite=Strict`.

Why open: the home network is the boundary, as for the box or the printer. What could take the
rabbit beyond that boundary is refused by default, even without a password: the next two
checks, SSH, installation from an address.

### The Host check (DNS rebinding)

A site of the Internet can make one of its names point at the rabbit's address, then read the
interface from the browser of someone in the house. nabweb-rs therefore refuses any request
whose `Host` header is not the rabbit: an IP address, `localhost`, its name alone or followed by
a suffix that only the local network resolves (`.local`, `.lan`, `.home`, `.home.arpa`,
`.internal`, `.localdomain`), with or without a port (`host_allowed`,
`nabz-rs/nabweb-rs/src/app.rs`). Otherwise: "Unknown address" (400).

### The Origin check

A request that changes something (anything but GET, HEAD, OPTIONS, TRACE) must come from a page
of the rabbit: if the browser sends `Origin`, it must be `http://` or `https://` followed by the
`Host` (`same_origin`). It also carries the session's CSRF token (`csrfmiddlewaretoken`, as
under Django). Otherwise: 403.

### Behind a proxy

To serve the interface under another name (`lapin.maison`), the proxy presents the rabbit under
its IP address and translates the origin of the pages to that address, and only that one: see
[docs/en/interface-web.md, "Behind a proxy"](../interface-web.md#behind-a-proxy). Never replace
the origin with a fixed value: a page of another site would pass the check.

### Headers

Each answer carries `X-Frame-Options: DENY`, `X-Content-Type-Options: nosniff`,
`Referrer-Policy: same-origin` and `Cross-Origin-Opener-Policy: same-origin` (`guard`, same
file).

## The addresses the rabbit fetches

An address given by a third party (the directory of radios, a rabbit of the Warren, a podcast,
an application) must lead neither to the rabbit itself nor to the home network: otherwise, a site
of the Internet would have the rabbit send requests to the box or the printer. There is only one
rule, in `nabz-rs/nabweb-settings/src/address.rs`: `allowed` (never the rabbit, the local network only if
permitted), `is_house_host` (does the address say the house?). It applies to each name resolved
and each redirection, not only to the address written: nabz and nabweb-rs through
`GuardedResolver` (`nabhttp`), nabd-rs (1.19) by resolving the name itself and starting `curl` on
the checked addresses only (`--resolve`), without letting it follow the redirections
(`nabz-rs/nabd-rs/src/hw/fetch.rs`). curl runs there as nobody, without a configuration file
(`-q`), with an emptied environment (but `PATH` and the location of the certificates); it gets
the address on its standard input (`--config -`), never on its command line, which any process
reads in `/proc`: the user and password an address may hold stay secret.

For a radio, the address is checked twice: when it is added (nabweb-rs tries it) and each time
the rabbit plays it (nabd-rs). A name of the Internet that would later point to the house (DNS
rebinding) does not lead there. A radio typed by its owner may be on the home network if its
address says so (a local IP address, a `.local`, `.lan`… name); a name of the Internet leads to
the Internet only, even typed by them. The same rule holds for every sound nabd-rs reads at an
address (the audio books, the sounds of pynab_cli): a sound of the house is still read by its IP
address or its local name; the sounds of files (`file:`, the episodes of the podcasts already
downloaded) do not go through the network. A sound asked by a third-party application (on its
Unix socket) never leads to the house, even with an address of the house (`Reach::Internet`):
otherwise the application, whose local network systemd closes, would have the rabbit send its
requests to the house. Since 1.21, the socket says so (`resources::Provenance`): every program on
the socket of the third-party services counts as a third-party application, whether it is
recognised as a third-party service or not; only nabd's TCP port, which the unit of an
application closes, counts as nabz.

## Without root, as far as possible

| Program | User | Bounds |
|---|---|---|
| nabz | `nabz` | Read-only system except its folders (`ProtectSystem=strict`, `ReadWritePaths`), no new privileges, no devices, 64 MiB at most (`nabz.service`). |
| nabweb-rs | `nabweb` | Its socket only accepts nginx and the nabweb group; its privileged actions go through sudo (below). |
| nabz-bt | dynamic | The single capability `CAP_NET_RAW`, no IP, no PostgreSQL, no D-Bus, 16 MiB (`nabz-bt.service`). |
| NabBlockly | `nabz` | Its Erlang distribution only listens on 127.0.0.1 (under pynab: open to the network, public cookie). |
| third-party applications | dynamic | No capability, no database, no local network, no loopback ([third-party applications](../applications-tierces.md#security)). |
| children of nabd-rs | `nobody` | Sound decoding and `curl`: a forged file does not reach root. |

As root: nabd-rs (the hardware), nabz-wifi (the network), nabz-upgrade and nabzctl (system
files), and the sudo tools. See [Architecture](architecture.md#who-runs-as-root).

## Sudo, the privileged actions

nabweb-rs never becomes root. Each privileged action is a rule of
`nabz-rs/nabweb-rs/*.sudoers`, checked by `visudo -c` before being installed:

- **exact commands**, without wildcards: `systemctl kill --signal=SIGUSR1 --kill-who=main
  nabz.service`, `systemctl start --no-block nabweb-upgrade.service`, `nabzctl backup -`…;
- the tools that take a value (time zone, password, applications, SSH) read it on their
  **standard input** and check it themselves; the rule accepts no argument (`""`) or a closed
  list (`nabz-volume 0` to `100`);
- `env_reset` and a fixed `secure_path`: neither nabweb's environment nor its `PATH` get
  through;
- the volume rule is only installed if `/usr/local/sbin/nabz-volume` belongs to root and can
  only be changed by root, folder included.

## SSH off by default

On the image, the SSH server (Dropbear) is disabled (`nabz-rs/image/finir-image.sh`). It is
enabled on the System page, section "Advanced access (SSH)", after choosing a password for root
and dietpi (the one of the DietPi image is known to everyone) or adding a public key
([docs/en/interface-web.md](../interface-web.md#advanced-access-ssh)). nabd's port is never
open to the network: `nabzctl --host` goes through `ssh -W`.

## The database

A new rabbit (`install.sh`, the image) sets PostgreSQL to "peer": only the system users `nabz`,
`nabweb` and root get into the `pynab` role, through the local socket. A rabbit moved from pynab
stays in "trust" (any local connection) until it is changed by hand
([Deploying by hand](deployer-a-la-main.md#postgresql-from-trust-to-peer-on-an-existing-rabbit));
installing an application from an address is then refused.

## Signed releases

Each published release carries `SHA256SUMS.sig`, the **Ed25519** signature of its `SHA256SUMS`,
made outside the CI on the publisher's PC (the private key never leaves it). `nabz-upgrade`
checks it with the **already installed** `nabweb-rs` and public key, before any extraction, then
the checksums of the archive and of its contents; it refuses an archive that contains a link, an
absolute path or `..`. An upgrade that does not hold rolls back by itself to the previous
version. The details: [Publishing a release](publier.md#release-signing).

## Signed third-party applications

An application installed from an address is a publication signed (Ed25519) by its author: the
first installation remembers its key (trust on first use), the next ones must be signed by the
same key. Installation from an address is **forbidden by default**; allowing it asks for the
password and shows a warning. Such an application is only a service, without a page: served on
the same origin as the interface, a page could read the interface. The details: [the trust
model](../applications-tierces.md#the-trust-model).

## The count of the rabbits (1.20)

Only after a yes of the owner (table `nabz_census`, `NULL` until answered: nothing goes), once a
day, nabz sends a public event (kind 10937) to the first two public relays of `nabwarrend_relay`
(`src/census.rs`, see [What the rabbit sends](../envois.md)):

- **a connection of its own** (`Hub::publish_once`), opened for this event then closed: never
  the one of the Warren, no subscription, and never an answer to `AUTH` (NIP-42): the key of the
  rabbit does not show there, even if the relay asks for it;
- **no TLS session resumed**: its TLS configuration is a copy of the one of the links, with
  `Resumption::disabled()` (no ticket nor session id given back), else the relay would tie the
  send to the connections of the Warren or to the send of the day before;
- **a key of the day**, HMAC-SHA256 (key: the secret of `nostr.key`; message: `nabz census v1 `
  followed by the UTC date, YYYY-MM-DD), its seed written straight into a buffer wiped after use
  (`Zeroizing`); the inner copies of `hmac` and of the secp256k1 key are not, as for the key of
  the rabbit itself. Without `nostr.key`, it is tied neither to the rabbit nor to the day
  before;
- **what the relay sees**: the IP address of the box and the time, enough to link the days of a
  box with a stable address, and to bring the count close to the Warren if it serves it too;
- **handing the rabbit over** (`/system-info/hand-over`) erases the answer: the new owner does not
  inherit the yes of the former one;
- **fake counts** are possible, for free (the code is public): the figure is an order of
  magnitude;
- a hostile relay can only refuse, lie about its `OK` or send bounded messages (`MAX_MESSAGE`);
  nothing it says is logged, but the reason of a refusal, bounded.

## What stays open, on purpose

- **nabd's port 10543** and `/run/nabd-applis.sock` are open to every program of the rabbit
  (not to the network): it is pynab's protocol, which the services and NabBlockly use. A program
  of the rabbit can therefore drive the rabbit, and shut it down.
- **The interface without a password** is open to the whole home network: a guest on the Wi-Fi
  can set up the rabbit. Setting a password prevents this, if you want.
- **HTTP without TLS** on the home network: no certificate to manage on a Pi Zero. A proxy in
  HTTPS in front of the rabbit is possible (see above).
- **The Nostr relays are not guarded against DNS rebinding** (`relay::connect`): a public relay
  whose name later pointed at the house would get the connection. The relays come from the
  Warren row, filled in by the owner; for the count of the rabbits, it would only get a public
  event of a few bytes.
