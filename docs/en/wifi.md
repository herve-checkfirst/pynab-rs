**English** · [Français](../wifi.md)

# Wi-Fi

`nabz-wifi` manages the rabbit's Wi-Fi, replacing comitup, which pynab used. The principle stays
the same: the rabbit connects to a network it knows; if it finds none, it opens its own Wi-Fi
access point, which you join with a phone to give it the right network. nabz-wifi is lighter
(comitup took up 18 MB of memory at all times) and more careful with networks already saved.

A rabbit installed from the SD card image has nabz-wifi from its first boot: it opens its
access point as long as it knows no network (see
[Installation](installation.md#step-by-step)). Do not use `dietpi-config` (Network Options): it
would hand the Wi-Fi back to DietPi, and nabz-wifi could do nothing.

[Back to contents](README.md)

## What the rabbit does

1. **Connected**: it watches the connection.
2. **Connection lost, or at startup**: it gives the system 30 seconds to reconnect on its own,
   then tries the networks it knows that are in sight, the most recently used first,
   45 seconds at most each.
3. **Nothing works**: it opens its access point, named `Nabaztag-<nnn>` (for example
   `Nabaztag-123`), and a **portal** to choose the network.
4. **In access point mode**, it retries its known networks from time to time (after
   5 minutes if nobody is using the portal, after 15 minutes at the latest): after a power
   cut, the router often comes back after the rabbit. During a retry, the access point
   disappears for about a minute.

### The colour of the nose

| Nose | Meaning |
|---|---|
| Red | Access point open: the rabbit is waiting to be given a network. |
| Orange | The rabbit is trying to connect. |
| Green | Connected. |

During the first installation (image), two more signs, with a short sound every 30 seconds:
**orange** nose, the network chosen has no Internet (the access point comes back, choose
another one); **red** nose, the installation could not be done (write the card again).

## Giving the rabbit a network

1. Wait for the nose to turn **red**.
2. On a phone, open the Wi-Fi settings and join the network `Nabaztag-<nnn>`.
3. The "Rabbit Wi-Fi" portal opens on its own. Otherwise, open any `http://` address in the
   browser: it leads to the portal.
4. In "Visible networks", tick your network (for example `Freebox-XXXX`), type its "Password",
   then **Connect**. For a hidden network, type its name in "Hidden network (type its name)".
   **Refresh the list** scans for networks again.
5. The page shows "The rabbit is trying to connect to ...". Reconnect the phone to your usual
   network.
6. **Green nose**: you're done. The rabbit's interface is at the address the portal gave,
   `http://nabaztag.local/`; with several rabbits at home, each also keeps its own name,
   `http://nabaztag-<nnn>.local/` (see [The address of the
   rabbit](interface-web.md#the-address-of-the-rabbit)).
7. **Failure** (password rejected, network not found, network without Internet during the
   first installation): the access point comes back after about a minute (three for a network
   without Internet). Reconnect the phone to `Nabaztag-<nnn>`: the portal tells you why.

A Wi-Fi network password is 8 to 63 printable ASCII characters (no accents), or 64 hexadecimal
digits.

## A known network, a new password

If you choose on the portal a network the rabbit already knows (for example after changing the
router's password), nabz-wifi **updates that network's entry** instead of creating a second
one: new password, the rest kept.

The change is saved only once the connection succeeds. On failure, the entry is put back as it
was, old password included: a password mistyped on the portal cannot damage a connection that
worked.

## Handing the rabbit over to someone else

You set the rabbit up at home to give or lend it: it knows your Wi-Fi networks and their
passwords. Before handing it over, make it forget them.

1. **System** page, "Power" part, **Hand this rabbit over…**. The page gives the name of the
   access point the rabbit will open at its new owner's home (for example `Nabaztag-664`): note
   it for them.
2. **Forget and shut down**. The rabbit forgets all its Wi-Fi networks and their passwords, then
   shuts down: its lights turn magenta, its ears go down, then everything goes off. Wait 10 more
   seconds, then unplug it. The page no longer answers: that is normal.
3. At its new owner's home, the rabbit knows no network any more: about a minute after it is
   plugged in, its nose turns **red** and its access point opens. Follow [Giving the rabbit a
   network](#giving-the-rabbit-a-network).

To put it back on your Wi-Fi, it has to be set up again, as on the first day.

Only the Wi-Fi and the answer to "Count this rabbit?" are forgotten: the rabbit will ask its
new owner whether it may be counted among the nabz rabbits ([What the rabbit
sends](envois.md)). An Ethernet cable still works, and the rest does not change (your
services, your town, your linked accounts such as Mastodon or Telegram, your scheduled messages,
the interface password). First remove what you do not want to leave in it. Give the new owner
the interface password if there is one, and the access point one if you set it (`ap_password`,
below).

The networks forgotten are those of NetworkManager and, if they exist, those of old files that
nabz does not read but that keep the passwords in clear on the card:

- `/etc/wpa_supplicant/wpa_supplicant.conf` and `wpa_supplicant-wlan0.conf` (a rabbit once
  installed with pynab on Raspberry Pi OS): their `network` blocks are removed, the rest is
  kept;
- the card's `dietpi-wifi.txt` (`/boot`, or `/var/lib/dietpi/dietpi-wifi.db` if DietPi has
  already moved it): the network names and passwords are emptied, the rest is kept.

The page refuses at once, and says so, during an upgrade, an update of the system, a restore or
a backup, and as long as the rabbit has not finished its installation: nothing is forgotten. If
an upgrade, a restore or a backup was started another way (over SSH, for instance), the page
does not see it: the rabbit then refuses, nothing is forgotten and it stays on.

The rabbit also stays on when something fails on the way. It first reads every file: an
unreadable file stops everything, nothing is forgotten. If a network of NetworkManager cannot be
forgotten, the files are not touched. If a file cannot be rewritten, the networks of
NetworkManager are already forgotten: the rabbit then opens its access point; give it your
network again, then start again. The details are in the log:

```sh
journalctl -u nabweb-hand-over
```

## Access point security

The access point has **no password**, as with comitup: this is what lets you set up a new
rabbit with any phone. Two consequences:

- the Wi-Fi password typed on the portal goes over the air in clear text: someone in range, at
  that moment, could read it;
- someone in range could, by cutting the rabbit off from its router, make it join their own
  network;
- someone connected to the access point can reach the rabbit. This is why SSH is **off** in the
  image: it only starts if you enable it (System page, "Advanced access (SSH)"), after choosing
  a password (else it is the one of DietPi's image, known to all).

The countermeasure: a password for the access point. As root on the rabbit, in
`/etc/nabz-wifi.conf`, uncomment the `ap_password` line and give it a password (8 to 63 ASCII
characters), then restart the service:

```text
ap_password: unMotDePasseSolide
```

```sh
systemctl restart nabz-wifi
```

Write this password under the rabbit: without it, no more portal.

The access point name is set the same way, with `ap_name` (by default `Nabaztag-<nnn>`, where
`<nnn>` takes the first digits of the rabbit's identifier). See the commented template
[nabz-wifi.conf](../../nabz-rs/nabz-wifi/nabz-wifi.conf).

## Installation and moving from comitup

- **New rabbit** installed by `install.sh`: nabz-wifi is in place from the start, without
  comitup.
- **Rabbit updated** through the Upgrade section of the System page: every release contains nabz-wifi, but the
  upgrade **never** switches from comitup to nabz-wifi on its own. It puts the files in place;
  if nabz-wifi is already enabled, it updates it and restarts it without cutting the Wi-Fi.
- **Moving from comitup to nabz-wifi**, with the rabbit **connected** to Wi-Fi (the command
  refuses otherwise), as root:

  ```sh
  /opt/nabz/share/nabz-wifi/bascule.sh activer
  ```

  comitup is disabled, not uninstalled. Going back to comitup takes one command:

  ```sh
  /opt/nabz/share/nabz-wifi/bascule.sh retour
  ```

Before switching, read [Troubleshooting](#troubleshooting) and keep at hand a Linux computer
that can read SD cards: if the Wi-Fi goes wrong, the rabbit becomes unreachable.

## Troubleshooting

**The rabbit is unreachable.** Look at the colour of the nose, **at least 3 minutes after
power-on** (startup, 30 seconds of waiting, scan, 45 seconds per known network tried).

- **Red**: the access point is open. Give it a network, as above. If the access point
  disappears, it is a retry: wait a minute for it to come back.
- **Orange**: it is trying its known networks. Wait 2 minutes: green, or red.
- **Green, but unreachable**: it is connected. Look for its IP address in the router's device
  list, try `http://nabaztag.local/`, or unplug it and plug it back in.
- **Nothing works**: through the SD card, from a Linux computer, you can go back to comitup or
  write a Wi-Fi connection by hand. The steps are in
  [nabz-rs/nabz-wifi/README.en.md](../../nabz-rs/nabz-wifi/README.en.md), "Troubleshooting".

With a keyboard and a screen plugged into the rabbit:

```sh
nmcli device wifi connect Freebox-XXXX password MotDePasse
```

The log: `journalctl -u nabz-wifi -b`. The command `/opt/nabz/bin/nabz-wifi check` shows the
configuration, the Wi-Fi state, the known connections and the visible networks, without
changing anything.

## Differences from comitup

- Only known networks **in sight** are tried: without the router, the access point opens
  sooner.
- A known network given on the portal updates its entry instead of creating a second one.
- The access point is never saved on the SD card.
- The rabbit is reachable under its host name, `nabaztag-<nnn>.local` (`nabaztag.local` for a
  rabbit installed without the image), and since 1.9.1 also under `nabaztag.local`, as long as
  no other rabbit of the network has taken it.

The rest (configuration, service hardening, tests) is in
[nabz-rs/nabz-wifi/README.en.md](../../nabz-rs/nabz-wifi/README.en.md).
