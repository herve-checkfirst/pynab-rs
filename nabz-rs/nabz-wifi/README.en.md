**English** · [Français](README.md)

# nabz-wifi: the rabbit's Wi-Fi, replacing comitup

> **Warning.** If this program gets it wrong, the rabbit becomes unreachable. The switch is made
> with the rabbit **connected** to Wi-Fi, and nothing must break that connection: `bascule.sh`
> refuses to switch a rabbit that is not a Wi-Fi client. Before the first try, read
> [Troubleshooting](#troubleshooting) and keep at hand a Linux computer (or a live USB stick)
> that can read SD cards.

## What it does

`nabz-wifi` replaces [comitup](https://github.com/davesteele/comitup) (1.47, Python, 18 MB of
memory at all times) for what the rabbit needs, with a single Wi-Fi device (`wlan0`) that acts
alternately as client and access point. It goes through NetworkManager, over D-Bus (zbus,
without libdbus), with the NetworkManager 1.30 API (Raspbian 11). Every D-Bus call is bounded
to 25 s: a frozen NetworkManager yields an error, not a hang. With no Wi-Fi device in
NetworkManager (a rabbit emulated by qemu, a late `wlan0`), it says so in the log, again every
10 min, and looks again every 5 s, without exiting: systemd does not restart it in a loop, and an
update is not rolled back for that. The service is then active without managing anything:
`nabz-wifi check` says why at once. An error of NetworkManager still stops it.

1. **Connected** as a Wi-Fi client: it monitors (device state every 15 s).
2. **Not connected** (at startup, or connection lost): it gives NetworkManager 30 s to
   reconnect on its own, then scans for visible networks and tries the Wi-Fi connections known
   to NetworkManager whose network is in sight (and hidden networks), most recently used
   first, 45 s at most each. If the driver refuses the scan, all known connections are
   tried.
3. **Access point** `Nabaztag-<nnn>` if nothing works: without a password like comitup (see
   [Security](#security)), at the fixed address 10.41.0.1/24 (`ipv4.method manual`). Like
   comitup, nabz-wifi runs **its own dnsmasq** (`/usr/sbin/dnsmasq --keep-in-foreground`,
   configuration, leases and pid in `/run/nabz-wifi/`): DHCP from 10.41.0.100 to 10.41.0.150,
   and every DNS query returns the rabbit's address. dnsmasq is a child process, restarted if
   it dies, stopped when leaving the access point and with the service. No NetworkManager
   shared mode: version 1.30 needs `iptables` for it, and the rabbit only has `nft`. nginx is
   stopped and the **portal** takes port 80 on 10.41.0.1.
4. **Portal** (French or English depending on the browser; English for any other language): the networks seen before the
   access point opened, with their strength, a password, "Connect", and an entry for a hidden
   network. Phone detection URLs (Android `generate_204`, Apple `hotspot-detect.html`, Windows
   `connecttest.txt`...) and any other URL are redirected to the portal: the phone opens it on
   its own. "Refresh the list" starts a new scan (at most one every 30 s); if the driver
   refuses it in access point mode, the previous list stays and the page says so.
5. After "Connect": the page "The rabbit is trying to connect to...", then the access point is
   replaced by the connection of the chosen network, **in memory**: the known connection of
   that network (the most recent one), with the new password, or failing that a new one:
   - success: it is saved (automatic connection), nginx is restarted, green nose;
   - failure (password rejected, network not found, no address, NetworkManager error...): the
     known connection is put back as it was (the new one is deleted), the access point comes
     back, and the portal shows the reason when the phone reconnects to it.
6. In access point mode, nabz-wifi checks the device every 10 s: if NetworkManager has
   reconnected on its own, it leaves the access point; if the access point has gone down, it
   restarts it (or retries the known networks). Known networks are retried after 5 minutes if
   nobody has used the portal for 2 minutes, and after 15 minutes in any case: the access
   point then disappears for about a minute (the router comes back after a power cut).

At each stage, what `comitup-callback.sh` used to do, without a script or `nc`:

| Stage | Effect |
|---|---|
| `HOTSPOT` (access point) | nabblockly stopped if enabled; red nose (`nabd/rouge.chor`) |
| `CONNECTING` (attempts) | orange nose (`nabd/orange.chor`) |
| `CONNECTED` | SIGUSR1 to nabz if it is running (it rereads its settings), nabblockly started if enabled; green nose (`nabd/vert.chor`) |

The nose goes through the nabd protocol (`command` packet on `127.0.0.1:10543`); the connection
stays open until nabd answers, since nabd ignores commands from closed connections. An external
callback script is still possible (`external_callback`), called with the same arguments
`HOTSPOT`, `CONNECTING`, `CONNECTED`, as the owner of the file, as comitup did; it is refused if
it or its directory is writable by anyone other than its owner.

## Security

The access point has **no password**, as with comitup: this is what lets a new rabbit be set
up with any phone. This has two consequences.

- **The Wi-Fi key typed on the portal goes over the air in clear text.** Someone in range,
  while you type it, can read it.
- **Someone in range can hijack the rabbit.** All it takes is to cut it off from the router (by
  jamming the Wi-Fi, or during a power cut), wait for the access point, then make it join their
  own network on the portal. The rabbit then keeps that network (saved connection) and
  reconnects to it at startup.

The countermeasure: a password on the access point, `ap_password` in `/etc/nabz-wifi.conf`
(WPA2, 8 to 63 ASCII characters), then `systemctl restart nabz-wifi`. Write it under the rabbit:
without it, no more portal. The rest is bounded: the portal only listens on 10.41.0.1, 16
connections at most, 10 s for the headers, 4 KiB of form data; network names, which come from
outside, are escaped in the pages; the password is never logged; an existing connection is
modified by the portal only after a successful attempt with the new password.

## Why a resident service

`nabz-wifi.service` runs all the time. The alternative (exit once connected, and monitor through
NetworkManager signals) needs a second mechanism to restart the program when the connection
drops (NetworkManager-dispatcher script, triggered unit): two pieces instead of one, and one
more case where the rabbit would be left without an access point. The resident service is
lightweight: a single thread, one D-Bus connection, two state calls every 15 s (settings are
reread only if the active connection changes), no signal subscription outside activations; the
portal only runs in access point mode. Stripped static ARMv6 binary: about 2.4 MB.

## Differences from comitup

- The access point is an **in-memory** connection (`nabz-wifi-ap`, never written to disk)
  instead of a saved connection; dnsmasq is a child tracked by nabz-wifi instead of a detached
  daemon found again through its pid file. The only connection nabz-wifi deletes is its own,
  along with the portal one that has just failed (or that a stop of nabz-wifi interrupted). It
  never deletes an existing connection.
- An already known network, given on the portal, updates its connection (the most recent one
  if there are several) instead of creating a second one: new password, the rest kept (name,
  addresses, automatic connection; "hidden" too, since a network typed by hand may only have
  been out of range during the scan). The change stays in memory until success, then it is
  saved; on failure, or if nabz-wifi is stopped midway, the connection is put back as it was,
  password included. A wrong password typed on the portal therefore cannot damage the
  connection that worked. If its password cannot be read back (held by an agent), it is not
  touched: a new connection is created separately, named `<réseau> (nabz-wifi)`.
- Only known networks **in sight** are tried (and hidden ones): without the router, the access
  point opens sooner.
- An attempt that takes too long is not cancelled (`DeactivateConnection`): for NetworkManager
  1.30, that is a user request, which then blocks the automatic connection of that network
  ("blocking autoconnect ... by user request"). The next attempt, or the access point, replaces
  it.
- The retry from the access point waits until nobody is using the portal (15 minutes at most);
  comitup counted stations with `iw`, which nabz-wifi does not use.
- A single extra mDNS name, `nabaztag.local` (since 1.9.1, `src/alias.rs`): comitup published
  `Nabaztag-664.local` and a `_Nabaztag._tcp` service through avahi. The host name
  (`nabaztag-664.local`) is still published by avahi-daemon itself. nabz-wifi asks Avahi, over
  D-Bus, for the IPv4 address of the Wi-Fi under `nabaztag.local`, without reverse record, and
  follows it when it changes (every 30 s); if another machine already has the name (a second
  rabbit), it keeps it, and nabz-wifi asks again 5 minutes later. Nothing is published if the
  host name is already `nabaztag`.
- The web service is always `nginx.service` (the `web_service` key is ignored). No "Locate"
  button, no two-device mode (`router`), no "nuke", no copy of `/boot/comitup.conf`.
- The external callback script is not configured by default: nabz-wifi already does what
  `comitup-callback.sh` did.

## Configuration

`/etc/nabz-wifi.conf` (or the file given by `NABZ_WIFI_CONF`), same syntax as
`/etc/comitup.conf` (`key: value`); see [nabz-wifi.conf](nabz-wifi.conf). Defaults:
`ap_name: Nabaztag-<nnn>`, no password and no script. In `ap_name`, `<n>`, `<nn>`, `<nnn>` and
`<nnnn>` take the first 1 to 4 digits of the rabbit's identifier, `<hostname>` the host name.
The identifier is in `/var/lib/nabz/wifi.json`; on first start, nabz-wifi takes it from
`/var/lib/comitup/comitup.json` if it exists (same access point name), otherwise it draws one
at random.

`nabz-wifi check` shows the configuration, the identifier and its origin, the access point,
dnsmasq, the Wi-Fi state, the known connections and the visible networks, without changing
anything; it exits with 0 only if the rabbit is a Wi-Fi client.

`nabz-wifi hostname` prints the rabbit's name, `nabaztag-<nnn>` (the first three digits of the
identifier, drawn and recorded if there is none yet): the image's first boot gives it to the
system, so that the portal, the interface and the voice say the same name.

`nabz-wifi hand-over` (as root, started by the one-shot unit `nabweb-hand-over.service`, button
"Hand this rabbit over…" of the System page) is for handing the rabbit over to someone else. In
this order:

1. the lock of the upgrades (`/run/nabz-upgrade.lock`); held by an upgrade, a restore or a
   backup: exit status 75, nothing forgotten;
2. a 3 s pause, so that the answer of the interface reaches the browser before the Wi-Fi goes
   down;
3. the old Wi-Fi files read, which nabz does not read but which keep the passwords in clear:
   `/etc/wpa_supplicant/wpa_supplicant.conf` and `wpa_supplicant-wlan0.conf` (left by an
   installation of pynab on Raspberry Pi OS; their `network={…}` and `cred={…}` blocks will be
   removed), `/boot/dietpi-wifi.txt` and `/var/lib/dietpi/dietpi-wifi.db` (DietPi; their values
   `aWIFI_SSID[N]`, `aWIFI_KEY[N]`, `aWIFI_IDENTITY[N]` and `aWIFI_PASSWORD[N]` will be emptied,
   `''`, the line kept); an unreadable file (a symbolic link…) stops everything;
4. every Wi-Fi profile of NetworkManager deleted (client, ad hoc, mesh, with or without an SSID),
   except our access point; never Ethernet;
5. the files replaced: new content written beside, synced, then renamed; the rest of each file
   is kept, its owner and mode too when the file system allows it (on the FAT partition of
   `/boot`, the new file stays root's with `0600`, with a warning in the log);
6. the power-off by nabd (magenta lights, ears down, then everything goes off), or by
   `systemctl poweroff` if nabd does not answer.

Any failure leaves the rabbit on (exit status 1, the reason in the log). If a profile of
NetworkManager is left, the files are not touched; if a file cannot be rewritten, those before
it already are, and the networks of NetworkManager are forgotten. Without a Wi-Fi device
(Ethernet, qemu), it works the same. At the next start, with no known network, the access point
opens after about 30 s.

`nabz-wifi access-point` prints in JSON the name of the access point and whether it has a
password (`{"name": "Nabaztag-664", "password": false}`), changing nothing: the System page says
it before the hand-over, through sudo (the configuration is root's).

## Installation, switch and rollback

Build (`./build.sh` in `nabz-rs/`), then copy from the server into `/root/nabz-wifi/` on the
rabbit (root only: not `/tmp`, where another account could change the files), with their
checksums: see [Deploying by hand](../../docs/en/dev/deployer-a-la-main.md#nabz-wifi), `F_WIFI`.
Then, as root in `/root/nabz-wifi/`, with the rabbit **connected** to Wi-Fi:

```sh
./bascule.sh etat        # which program manages the Wi-Fi
./bascule.sh verifier    # nabz-wifi check: changes nothing
./bascule.sh installer   # comitup disabled (not uninstalled), nabz-wifi enabled
```

`installer` checks the checksums (`SHA256SUMS`) before anything else, installs
`/opt/nabz/bin/nabz-wifi`, the configuration if it does not exist (mode 600: it may contain
`ap_password`), checks (refuses if the rabbit is not a Wi-Fi client, unless `FORCER=1`),
installs the unit in `/etc/systemd/system` and the script itself in
`/opt/nabz/share/nabz-wifi/bascule.sh`, stops and disables comitup (which leaves the network as
it is), then enables and (re)starts nabz-wifi, which finds the active connection and only
monitors it. A new version is installed the same way.

### With the nabz package

A nabz release (`nabz-upgrade`, Upgrade page, or `install.sh`) contains nabz-wifi: binary,
unit, `/opt/nabz/share/nabz-wifi/bascule.sh`, and `/etc/nabz-wifi.conf` written with mode 600
only if it does not exist (never overwritten). The upgrade **never switches** on its own: under
comitup, it only puts the files in place; if nabz-wifi is already enabled, it restarts it last
and includes it in its check (see
[Publishing a release](../../docs/en/dev/publier.md#nabz-wifi-and-the-update)). An up-to-date rabbit
is then switched without copying any files, with the rabbit **connected** to Wi-Fi:

```sh
/opt/nabz/share/nabz-wifi/bascule.sh activer   # same check as installer, then the switch
```

A new rabbit (`install.sh`) has nabz-wifi enabled from the start, without comitup.

### Back to comitup

Back to comitup, in one command, without the switch files:

```sh
/opt/nabz/share/nabz-wifi/bascule.sh retour
```

It stops nabz-wifi (portal and dnsmasq stopped, nginx restarted, its access point closed if it
was open) and re-enables comitup, which takes over the active connection without breaking it.

### Unit hardening, to be validated on the rabbit

`nabz-wifi.service` runs as root with `ProtectSystem=strict` (writes to `/var/lib/nabz` and
`/run/nabz-wifi` only; NetworkManager writes its connections itself), `NoNewPrivileges`,
`PrivateTmp`, `ProtectHome`, `ProtectKernelTunables`, `ProtectKernelModules`,
`ProtectControlGroups`, `LockPersonality`, `SystemCallArchitectures=native`,
`RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6 AF_NETLINK AF_PACKET`, `LimitNOFILE=256`,
`MemoryMax=32M`. dnsmasq inherits all of this. It starts as root and then switches to its own
user, as with comitup, which kept its leases in a root directory (`/var/lib/comitup`): dnsmasq
opens its lease file before changing user. To check on the rabbit:

- `systemd-analyze security nabz-wifi`;
- in access point mode, `pgrep -a dnsmasq` (only one, child of nabz-wifi), and
  `/run/nabz-wifi/dnsmasq.leases` filling up when a phone connects;
- `journalctl -u nabz-wifi -b` without permission errors;
- `journalctl -u NetworkManager -b | grep -i "blocking autoconnect"`: nothing for the known
  connections.

## Tests

- `./build.sh test -p nabz-wifi --target x86_64-unknown-linux-gnu`, without hardware:
  - state machine, with fake NetworkManager and rabbit, in virtual time: connection lost,
    attempts, access point, credentials received, success, failure, NetworkManager frozen or
    failing, stop during a transition, access point lost, dnsmasq dead, retries;
  - portal: fr/en pages, detection URLs, form, name escaping, server limits;
  - access point name, comitup identifier, nabd packets, dnsmasq configuration, NetworkManager
    connection settings.
- `nabz-wifi/test-bascule.sh`: the switch and the rollback, as a dry run, in Docker (fake
  systemctl).
- The ARMv6 test binary also passes under `qemu-arm -cpu arm1176`.

## Troubleshooting

**The rabbit is unreachable.** Start from the colour of its nose, **at least 3 minutes after
power-on** (system startup, 30 s for NetworkManager, scan, 45 s per known network tried).

- **Red**: the access point is open. From a phone, join the network `Nabaztag-<nnn>`: the
  portal opens (otherwise, go to `http://10.41.0.1/`); choose the network and type its
  password. During retries (every 5 to 15 minutes), the access point disappears for about a
  minute: wait for it to come back.
- **Orange**: the rabbit is trying the known networks. Wait 2 minutes: green, or red.
- **Green, but unreachable**: the rabbit is connected. Look for its IP address on the router
  (device list), try `http://nabaztag.local/`, or restart it (unplug it, plug it back in).
- **Nothing works**: the SD card, below.

**Through the SD card**, from a Linux computer (or a live USB stick): it appears as
`/media/<utilisateur>/rootfs` (adapt as needed, with `lsblk` if necessary); the files belong to
root, hence `sudo`.

```sh
R=/media/<utilisateur>/rootfs
```

- Go back to comitup:

  ```sh
  ls $R/lib/systemd/system/comitup.service       # comitup is indeed installed
  sudo rm $R/etc/systemd/system/multi-user.target.wants/nabz-wifi.service
  sudo ln -s /lib/systemd/system/comitup.service \
    $R/etc/systemd/system/multi-user.target.wants/comitup.service
  ```

  The link target is written without `/media/...`: the link is read by the rabbit at startup,
  when its card is mounted as `/`.
- Or write a NetworkManager connection by hand (adapt `NomDuReseau`, `MotDePasse`):

  ```sh
  F=$R/etc/NetworkManager/system-connections/Maison.nmconnection
  sudo tee $F >/dev/null <<'FIN'
  [connection]
  id=Maison
  type=wifi
  autoconnect=true

  [wifi]
  mode=infrastructure
  ssid=NomDuReseau

  [wifi-security]
  key-mgmt=wpa-psk
  psk=MotDePasse

  [ipv4]
  method=auto

  [ipv6]
  method=auto
  FIN
  sudo chown root:root $F
  sudo chmod 600 $F                                 # otherwise NetworkManager ignores it
  ```

**With a keyboard and a screen** on the rabbit: `nmcli device wifi connect NomDuReseau password
MotDePasse`, or `/opt/nabz/share/nabz-wifi/bascule.sh retour`.

**Log**: `journalctl -u nabz-wifi -b`. For more detail (device states during attempts):

```sh
sudo systemctl edit nabz-wifi          # add the following two lines
# [Service]
# Environment=RUST_LOG=nabz_wifi=debug
sudo systemctl restart nabz-wifi
```
