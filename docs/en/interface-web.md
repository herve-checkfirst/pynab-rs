**English** · [Français](../interface-web.md)

# The web interface

The web interface lets you set up the rabbit from a browser: language, services, NFC tags,
microphone, choreographies, upgrade. It takes over pynab's pages and cards, rewritten in Rust
(`nabweb-rs`), with a few new things: a password, the Microphone page, the Choreographies page,
the redone Upgrade page, and the cards of the new services.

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

On the home page, **Language and password** card:

1. "Current password": the password in use;
2. "New password" and "Confirm the new password": the new one, twice;
3. **Save**.

Leave these fields empty to keep the password: the same card sets the language, and the
browser sometimes fills in the current password by itself, which is then ignored.

Refusals are shown in the card: "The current password is wrong.", "The new password and its
confirmation differ.", or a password that is too short or too long. The change closes all open
sessions, on all devices: the login page opens with the message "The password has been changed:
log in with the new one."

### Forgotten password

Run the first-password command again as root on the rabbit,
`/opt/nabz/bin/nabweb-rs password`: it replaces the old one.

## The pages

| Page (menu) | Contents |
|---|---|
| Home | The rabbit's general settings: "Language and password", Clock (time zone, bedtime, wake-up), and its links with the outside world: Messages (registration with the message server), Telegram, MQTT and Home Assistant. |
| Services | What the rabbit does, one card per service: weather, air quality, tai chi, moods, magic 8-ball, books, IFTTT, podcasts, birthdays, Mastodon (rabbit marriage), nabblockly, then one card per installed [third-party application](applications-tierces.md) (the Sudoku), and the **Install from an address** card (forbidden by default). The radio and the webhook are set tag by tag, on the NFC page. |
| NFC | Read and write NFC tags, or have the rabbit remember them (see [NFC tags](tags-nfc.md)). |
| Choreographies | Compose a dance of the LEDs and ears, see it in the page and play it on the rabbit. |
| System information | The rabbit, its system and its hardware; the **SSH** card (state of the SSH server, **Enable SSH**, **Disable SSH**); tests of the LEDs and ears; **Reboot** and **Shutdown** buttons; the link to the Microphone page. |
| Upgrade | The installed version, the latest published one, and the button to upgrade. |
| Help | The weather and air quality animations, the voice commands, shutting down and rebooting the rabbit, the colour of the bottom LED, and the links to the documentation and the repository. |

New or redone pages and cards, each described separately:

- **Choreographies**: see [Choreographies](choregraphies.md).
- **SSH** (System information page): the state of the rabbit's SSH server (**Started** or
  **Stopped**, starts with the rabbit or not), from the units systemd loads: `dropbear.service`
  (on the rabbit, a SysV script, whose start at boot `systemctl is-enabled` tells), or OpenSSH
  (`ssh.socket`, `ssh.service`); a masked unit is left aside. The **Enable SSH** (started, and at
  boot; the password of the interface is asked again) and **Disable SSH** (stopped, and no longer
  at boot) buttons go through the `nabweb-appli` tool (sudo); the card shows the end of its log.
  Without SSH, the interface is the only way into the rabbit. Disabling while an SSH connection
  is open (port 22) asks for confirmation: it may stay open, but nobody can connect again before
  SSH is enabled here.
- **Install from an address** (Services page): see [Third-party
  applications](applications-tierces.md#installing-from-an-address).
- **Microphone**: from "System information", "Hardware" card, **Check and set the microphone**
  button (shown only if the sound card has an input). See [Microphone](micro.md).
- **Upgrade**: see [Upgrades](mise-a-jour.md). A badge in the menu flags a new version.
- **Telegram card**: see [Telegram](telegram.md).
- **Messages card**: see [Messages](messages.md). Of the last ten messages received, the card
  shows the three most recent; the others are folded under "Older messages", which opens with a
  click.
- **Birthdays card**: see [Birthdays](anniversaires.md).
- **Podcasts card**: see [Podcasts](podcasts.md).
- **MQTT and Home Assistant card**: see [MQTT](mqtt.md).
- **nabblockly card**: see below.
- **Cards of the third-party applications**: see below.

## nabblockly

nabblockly is a block programming game, like Scratch: from a browser, you put blocks together
to move the rabbit's ears, make it speak and light up its LEDs. It is a separate application
(in `/opt/nabz/donnees/nabblockly`), which serves its own page on port 8080 of the rabbit. When it
runs, it takes about 30 MB of the rabbit's memory, which has only 477 MB: this is why **it is
stopped by default**, including at the rabbit's startup.

The **nabblockly** card, on the Services page, shows its state: **Running** (the program is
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

If the rabbit does not have nabblockly (a new installation may not have it), the card says
"nabblockly is not installed on this rabbit" and has no buttons.

When the rabbit opens its Wi-Fi access point (see [Wi-Fi](wifi.md)), nabz-wifi stops
nabblockly; it starts it again once the rabbit is reconnected, only if it had been started by
the card (enabled at startup).

## Third-party applications

Each installed [third-party application](applications-tierces.md) (the [Sudoku](sudoku.md),
delivered with nabz) has its own card on the Services page, built from its manifest: name,
description and version, state, **Start** and **Stop** buttons and, once started, an **Open
<name>** link (new tab). Its state reads **Started** or **Stopped**, rather than "Running" as for
nabblockly: *Started* means that its socket is listening, the program itself only running while
someone uses it. Start and Stop go through the `nabweb-appli` tool (sudo), which checks the name
against the installed applications.

## Other changes

pynab's cards are taken over as they are. A few behaviours change, all on the side of caution:

- an invalid value (a time not in `HH:MM`, a language not in the list, a missing field) is
  refused without saving anything, instead of an error or a wrong save;
- saving a card no longer rewrites the values kept by the services themselves (next run, last
  reading…);
- in the Weather card, place names with an apostrophe no longer break the search;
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
  nabblockly and the third-party applications) go through limited sudo rules.
