**English** · [Français](../interface-web.md)

# The web interface

The web interface lets you set up the rabbit from a browser: its state, its hours and its
voice, its services, its NFC tags, its choreographies, its connections, its system. It takes
over pynab's settings, rewritten in Rust (`nabweb-rs`), with a few new things: a password, the
Microphone page, the Choreographies page, and the settings of the new services.

Since nabz 1.4, the interface has its own stylesheet, without any library (no more Bootstrap
nor jQuery): a device panel, settings in thin rows, a
single orange accent for the actions. It works as well on a phone as on a computer, and loads
nothing from the Internet (its fonts, Overpass and Overpass Mono, are served by the rabbit).

[Back to contents](README.md)

## Getting there

From a computer or a phone on the same network as the rabbit, open `http://nabaztag.local/`
(the rabbit's host name followed by `.local`), or its IP address, which your internet box shows
in its list of devices.

The interface starts on the first request and stops by itself after 15 minutes without a
visit, to free memory: the first page may take a moment to appear.

## The password

This is the big change compared with pynab, whose interface was open to the whole network.

### The first password

With no password saved, no page is accessible: the login page says so and gives the command to
run. This is intentional, so that nobody can choose the first password from the network. Over
SSH on the rabbit, as root:

```sh
/opt/nabz/bin/nabweb-rs password
```

The command asks for the password twice, without displaying it. It must be 8 to 1024
characters long.

### Logging in

The "Log in" page asks for the password. Once logged in, the browser stays logged in for
30 days. After a wrong password, the answer waits one second, which slows down random guessing.
The "Log out" button is at the top right.

### Changing the password

**System** page, **Access** section, **Password of the interface** row:

1. "Current password": the password in use;
2. "New password" and "Confirm the new password": the new one, twice;
3. **Change the password**.

Refusals are shown under the form: "The current password is wrong.", "The new password and its
confirmation differ.", or a password that is too short or too long. The change closes all open
sessions, on all devices: the login page opens with the message "The password has been changed:
log in with the new one."

### Forgotten password

Run the first-password command again as root on the rabbit,
`/opt/nabz/bin/nabweb-rs password`: it replaces the old one.

## The frame

At the top, the name of the rabbit on the network, the choice of the **theme** and **Log out**.
The theme: **Like the device** (light or dark as the computer or phone is set, by default),
**Light**, **Dark**, or **Psyché** (nabz's seventies look, with its decor). The choice is kept by
the browser; `#nabz=psyche` at the end of the address forces it for a visit.

On the left (at the top on a phone), the menu. Badges show what is waiting: next to **System**,
a new published version (its number), or "!" when the published versions cannot be read; next
to **Services**, the number of services that need attention (the welcome by phone turned on
with a Bluetooth problem, the enrolled messages whose last check failed).

## The pages

| Page (menu) | Address | Contents |
|---|---|---|
| Rabbit | `/` | The rabbit as it is: its drawing (ears at their position, LEDs lit while it is awake), its state, today's wake-up and bedtime, the volume, who is at home; the quick actions **Put to sleep** or **Wake up**, **Tai chi**, **Surprise**, **Tell the weather**. Then the **Clock** (hours, one set per day if needed, chime, sounds, time zone) and the **Voice** (language, speaker volume, listening to the rabbit's sounds). |
| Services | `/services/` | What the rabbit does by itself, by category: **House** (welcome by phone, birthdays), **News** (weather, air quality, podcasts, books), **Games and surprises** (tai chi, Surprise (moods), Magic 8 Ball, and the [applications](applications-tierces.md) delivered with nabz: the Sudoku), **Messages** (voice messages, Telegram, Mastodon, [Warren](garenne.md)). One row per service: its name, a summary, its state (on, off, needs attention) and, when the service has a switch (Magic 8 Ball, welcome by phone, Warren), the switch itself; a click opens the row on its settings. |
| NFC tags | `/rfid/` | Read and write NFC tags, or have the rabbit remember them (see [NFC tags](tags-nfc.md)). At the bottom, how to shut the rabbit down with a tag. |
| Choreographies | `/choreographies/` | Compose a dance of the LEDs and ears, see it on the drawing of the rabbit and play it on the rabbit. |
| Connections | `/connections/` | The rabbit's links with other systems: **MQTT and Home Assistant**, **IFTTT**, **nabblockly**, the applications installed from an address, and **Install from an address** (forbidden by default). The radio and the webhook are set tag by tag, on the NFC tags page. |
| System | `/system-info/` | The **upgrade** (installed version, latest published, **Upgrade now**, log of the last upgrade), the **state** (name, address, Wi-Fi, system, nabd), the **hardware** (tests of the ears and LEDs, link to the Microphone page), the **access** (SSH, password of the interface), the **backup** (download it, the command to restore it), the **power** (**Reboot**, **Shut down**, each with a confirmation). |
| Help | `/help/` | The weather and air quality animations, the voice commands, shutting down and rebooting the rabbit, the colour of the bottom LED, and the links to the documentation and the repository. |

The old addresses still work: `/upgrade/` leads to the Upgrade section of the System page
(`/system-info/#upgrade`). A service row opens directly from its address, for example
`/services/#nabpresenced` for the welcome by phone.

New or redone pages and settings, each described separately:

- **Choreographies**: see [Choreographies](choregraphies.md).
- **SSH** (System page, Access section): the state of the rabbit's SSH server (**Started** or
  **Stopped**, starts with the rabbit or not), from the units systemd loads: `dropbear.service`
  (on the rabbit, a SysV script, whose start at boot `systemctl is-enabled` tells), or OpenSSH
  (`ssh.socket`, `ssh.service`); a masked unit is left aside. The **Enable SSH** (started, and at
  boot; the password of the interface is asked again) and **Disable SSH** (stopped, and no longer
  at boot) buttons go through the `nabweb-appli` tool (sudo); the row shows the end of its log.
  Without SSH, the interface is the only way into the rabbit. Disabling while an SSH connection
  is open (port 22) asks for confirmation: it may stay open, but nobody can connect again before
  SSH is enabled here.
- **Install from an address** (Connections page): see [Third-party
  applications](applications-tierces.md#installing-from-an-address).
- **Backup** (System page, Backup section): **Download a backup…** opens a window that asks for
  the password of the interface again; **Download** and the browser receives
  `nabz-sauvegarde-YYYYMMDD-HHMM.tar.gz` (date and time of the rabbit), the archive of
  [`nabzctl backup`](nabzctl.md#backing-up): settings, choreographies, remembered tags, messages,
  podcast episodes. The download starts once the database is copied (a minute or more on a Pi
  Zero); the archive is sent as it is written, never written to the SD card: only the copy of the
  database goes there (in `/var/backups`), removed at the end, also when the download is abandoned
  (it stays only after nabzctl is killed outright; the next backup removes it). One backup at a
  time; an upgrade
  is refused while a backup is being downloaded. A refusal (wrong password, another backup, an
  upgrade or a restoration running, nabzctl failing) goes back to the System page with the
  message; the details of a failure are in the log of the interface (`journalctl -u nabweb`). A
  failure while sending makes the download fail: never a truncated archive that looks fine.
  **The archive holds your tokens and passwords, and what it takes to open a session on the
  interface (the session key and the hash of the password): keep it in a safe place.** If it is
  lost or shared, change the interface password: that ends every session. To restore it, copy
  it onto the rabbit (it has neither scp nor sftp: for example
  `ssh nabaztag.local 'cat > FILE' < FILE`), then, over SSH:
  `sudo install -m 600 FILE /root/` and `sudo nabzctl restore /root/FILE` (see
  [Restoring](nabzctl.md#restoring)).
- **Microphone**: from the System page, Hardware section, **Microphone…** button (shown only if
  the sound card has an input). See [Microphone](micro.md).
- **Upgrade**: see [Upgrades](mise-a-jour.md). A badge in the menu flags a new version.
- **Telegram**: see [Telegram](telegram.md).
- **Messages**: see [Messages](messages.md). Of the last ten messages received, the row
  shows the three most recent; the others are folded under "Older messages", which opens with a
  click.
- **Birthdays**: see [Birthdays](anniversaires.md).
- **Podcasts**: see [Podcasts](podcasts.md).
- **Welcome by phone**: see [Welcome by phone](accueil.md).
- **MQTT and Home Assistant**: see [MQTT](mqtt.md).
- **nabblockly**: see below.
- **Third-party applications**: see below.

## nabblockly

nabblockly is a block programming game, like Scratch: from a browser, you put blocks together
to move the rabbit's ears, make it speak and light up its LEDs. It is a separate application
(in `/opt/nabz/donnees/nabblockly`), which serves its own page on port 8080 of the rabbit. When it
runs, it takes about 30 MB of the rabbit's memory, which has only 477 MB: this is why **it is
stopped by default**, including at the rabbit's startup.

The **nabblockly** row, on the Connections page, shows its state: **Running** (the program is
running) or **Stopped**, and
whether or not it starts with the rabbit. Stopped and not starting with the rabbit is the
normal state.

| Button | Effect |
|---|---|
| **Start** | Starts nabblockly, which will also start at every startup of the rabbit. It may take a minute to answer. |
| **Stop** | Stops it and no longer starts it at the rabbit's startup: its memory is freed. |
| **Restart** | Only when it is running: restarts it, for example if it no longer answers. |

When it is running, the **Open nabblockly** link opens its page in a new tab, at the same
address as the interface, port 8080 (for example `http://nabaztag.local:8080/`).

If the rabbit does not have nabblockly (a new installation may not have it), the row says
"nabblockly is not installed on this rabbit" and has no buttons.

When the rabbit opens its Wi-Fi access point (see [Wi-Fi](wifi.md)), nabz-wifi stops
nabblockly; it starts it again once the rabbit is reconnected, only if it had been started by
the row (enabled at startup).

## Third-party applications

Each installed [third-party application](applications-tierces.md) has its own row, built from
its manifest: on the Services page (Games and surprises) for those delivered with nabz (the
[Sudoku](sudoku.md)), on the Connections page for those installed from an address: name,
description and version, state, **Start** and **Stop** buttons and, once started, an **`Open <display
name>`** link (new tab). Its state reads **Started** or **Stopped**, rather than "Running" as for
nabblockly: *Started* means that its socket is listening, the program itself only running while
someone uses it. Start and Stop go through the `nabweb-appli` tool (sudo), which checks the name
against the installed applications.

## Other changes

pynab's settings are taken over, in the new style. A few behaviours change, all on the side of caution:

- an invalid value (a time not in `HH:MM`, a language not in the list, a missing field) is
  refused without saving anything, instead of an error or a wrong save;
- saving settings no longer rewrites the values kept by the services themselves (next run, last
  reading…);
- in the weather settings, place names with an apostrophe no longer break the search;
- the list of books is sorted.

The details are in [nabz-rs/nabweb-rs/README.en.md](../../nabz-rs/nabweb-rs/README.en.md),
"Intentional differences from Django".

## Security, in short

- The password is stored as a hash (Argon2id), never in clear text, and never goes through a
  command line or a log.
- Any change coming from an origin other than the rabbit's address is refused (protection
  against cross-site requests).
- The interface runs under a user of its own, without administrative rights; its few privileged
  actions (volume, time zone, reloading services, upgrade, password, starting and stopping
  nabblockly and the third-party applications, backup) go through limited sudo rules with fixed
  words: the one of the backup only allows `/opt/nabz/bin/nabzctl backup -`.
