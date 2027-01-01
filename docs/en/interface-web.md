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

From a computer or a phone on the same network as the rabbit, open
**`http://nabaztag.local/`**, or its IP address, which your internet box shows in its list of
devices.

### The address of the rabbit

Each rabbit has its own name on the network, `nabaztag-<nnn>` (the three digits of its Wi-Fi
access point, `Nabaztag-<nnn>`): `http://nabaztag-123.local/`. Since 1.9.1, it also answers at
`http://nabaztag.local/`, easier to remember: with a single rabbit at home, it is always this
one. With several, the first one switched on keeps `nabaztag.local`; the others open at their
own name (the Wi-Fi portal gives it, and so does the Telegram bot, command `/etat`). If the
first one is switched off, another one takes `nabaztag.local` within a few minutes.

The interface opens at these addresses, and also at the name your box gives the rabbit (for
instance `nabaztag-123.home` or `nabaztag-123.lan`). At another one, it answers "Unknown address: open
the interface at the name of the rabbit (ending in .local) or at its IP address." This stops a
page of another site from passing itself off as the rabbit.

### Behind a proxy

To open the interface under another name, for instance `rabbit.home.example` served by your
own nginx, the proxy must present the rabbit under its IP address, and translate the origin of
the pages to that address. Without the first line, the rabbit answers "Unknown address";
without the second, the buttons that change something (Shut down, Save…) answer "Origin
checking failed." With a rabbit at `192.0.2.20`:

```nginx
# In the http block: the origin of rabbit.home.example, and it alone, translated.
map $http_origin $rabbit_origin {
  "http://rabbit.home.example" "http://192.0.2.20";
  default $http_origin;
}

server {
  listen 80;
  server_name rabbit.home.example;
  location / {
    proxy_pass http://192.0.2.20;
    proxy_http_version 1.1;
    proxy_set_header Host 192.0.2.20;
    proxy_set_header Origin $rabbit_origin;
    proxy_read_timeout 20m;  # a backup can take long to download
  }
}
```

Do not replace the origin with a fixed value: a page of another site would then pass the
check. Also reserve the rabbit's address in your box, so that it does not change.

nabblockly has its own port, 8080: the "Open nabblockly" link keeps the name of the page and
adds `:8080`. Behind a proxy, relay this port too (same name, port 8080, to port 8080 of the
rabbit), or open nabblockly at the rabbit's name (`http://nabaztag.local:8080/`).

The interface starts on the first request and stops by itself after 15 minutes without a
visit, to free memory: the first page may take a moment to appear.

## The password

Optional, as in pynab: without a password, the interface is open to any device of your
network, without a login page.

### Protecting the interface

**System** page, **Access** section, row **Interface password**: type the
password twice (8 to 1024 characters), then **Set the password**. The login page opens next.
Write it down: without it, getting access back takes a technical operation (see "Forgotten
password"). Over SSH, `/opt/nabz/bin/nabweb-rs password` does the same. A rabbit that already had a
password keeps it.

### Logging in

The "Log in" page asks for the password. Once logged in, the browser stays logged in for
30 days. After a wrong password, the answer waits one second, which slows down random guessing.
The "Log out" button is at the top right.

### Changing the password

**System** page, **Access** section, **Interface password** row:

1. "Current password": the password in use;
2. "New password" and "Confirm the new password": the new one, twice;
3. **Change the password**.

Refusals are shown under the form: "The current password is wrong.", "The new password and its
confirmation differ.", or a password that is too short or too long. The change closes all open
sessions, on all devices: the login page opens with the message "The password has been changed:
log in with the new one."

### Removing the password

Same row: the current password, then **Remove the password**. The interface is open again.

### Forgotten password

You need SSH access to the rabbit, enabled before the password was forgotten (see
[Advanced access (SSH)](#advanced-access-ssh)). Log in over SSH, then run the first-password
command as root, `/opt/nabz/bin/nabweb-rs password`: it replaces the old one. Without SSH
access, the only way left is to reinstall the rabbit from the image.

## The frame

At the top, the name of the rabbit on the network, the choice of the **theme** and **Log out**. The
theme: **Like the device** (light or dark as the computer or phone is set, by default), **Light**,
**Dark**, **Psyché** (nabz's seventies look, with its decor), **Aqua** (see
[below](#the-aqua-theme)) or **VT323** (named after its pixel font: an amber phosphor screen of the
eighties with the layout of a Minitel; amber text on black, bulged glass and scan lines,
double-height titles with a cursor, buttons as keys of a keyboard). The choice is kept by the
browser; `#nabz=psyche`, `#nabz=aqua` or `#nabz=vt323` at the end of the address forces it for a
visit.

The fonts are served by the rabbit, under the SIL Open Font License 1.1 (the text of each
licence is beside them, in `nabweb-rs/static/nabweb/nabz/polices/`): Overpass and Overpass Mono
(The Overpass Project Authors, Red Hat), for every theme; DynaPuff (Toshi Omagari and Jennifer
Daniel) and DM Sans (Colophon Foundry), for Psyché; VT323 (Peter Hull), for VT323, cut to the
Latin letters (20 KB).

The colours of the VT323 theme and their contrast (WCAG 2.2 AA: 4.5 for a text, 3 for a border
or the focus ring). The last column gives the worst case under the glass: a scan line (12%
darker), the top or bottom edge of the screen (7% darker at most) and the reflection at the
top (4.5% lighter), together. The corners and the sides, much darker, stay in the margin of
the page, where there is no text; no rim is drawn at the edge of the glass, under which the
text scrolls.

| Colour | Role | On the black `#000000` | On the boxes `#140b04` | At worst under the glass |
|---|---|---|---|---|
| `#ff8c33` | the text, the frames, the background of the main buttons | 9.05 | 8.39 | 5.57 |
| `#ffb877` | the titles | 12.37 | — | 8.02 |
| `#e8883d` | the secondary texts | 8.02 | 7.43 | 5.02 |
| `#ffd08a` | what is fine | 14.64 | 13.56 | 8.59 |
| `#ffa64d` | what is to check | 10.81 | 10.02 | 6.54 |
| `#ff6a45` | what failed | 7.40 | 6.86 | 4.65 |
| `#b8621f` | the border of the fields and of the switches | 4.80 | 4.45 | 3.24 |
| `#ffd9b3` | the focus ring | 15.83 | — | 10.01 |
| `#000000` | the text of the main buttons and of the badges, on `#ff8c33` | 9.05 | — | 7.60 |

A hovered or chosen row has the background `#261404`: the text `#ff8c33` keeps 7.64 on it
(5.04 at worst), the secondary text 6.77 (4.54 at worst).

A state is not told by a shade of amber alone: by its word, as in every theme, and by a shape
(the light of the state: a full disc when awake, a ring when asleep, a diamond when unknown) or
a line (the messages: solid, dashed, dotted, double for a failure). The drawing of the rabbit is
amber like the rest of the screen, but its LEDs and the colours chosen keep their real colours.
With "reduce motion", nothing moves: neither the screen lighting up nor the cursor (which blinks
for four seconds only anyway). With "increase contrast", the glow and the scan lines go away. In
forced colours, the glass and the scan lines go away too. The sign of the Enter key, `[<-']`,
after the name of the main button, is shown only with a mouse.

### The Aqua theme

Inspired by the Pantone Color of the Year 2027, PANTONE 14-4812 Aqua Splash, in a Mediterranean
mood: whitewash, turquoise, terracotta, sand. It only changes colours: the fonts, the words that
tell the states, the colours of the LEDs and the drawing of the rabbit stay those of the other
themes, as does the respect of forced colours and of "reduce motion". It has a day version and a
night version, which follow the light or dark setting of the device. By day: a whitewashed
background, a deep sea ink almost black, the aqua in flat areas (the current page of the menu, the
state panel of the rabbit, the band under the titles, the switches turned on, the chosen rows),
terracotta filled buttons, sand for the badges, the hovered buttons and the week-end. By night: a
deep night blue, a light text with a hint of aqua, aqua for the buttons, the switches turned on and
the band under the titles, terracotta for the badges, the hovered buttons and the chosen rows.

Each pair is computed as WCAG 2.2 does: 4.5:1 at least for a text, 3:1 for the border of a
field, a strong rule and the focus ring. The aqua band under the titles is decorative: the title
says it all.

| Pair | Day | Night |
|---|---|---|
| Text (`--ink`) on the background, the surface, a chosen row, the state panel, the sand or the terracotta | #0a2530: 14.4, 15.7, 8.9, 8.9, 10.1 | #e4f3f3: 15.7, 13.8, 11.6, 13.8 (badges: dark text, below) |
| Secondary text (`--ink-2`), same backgrounds (badges aside) | #304a54: 8.5, 9.3, 5.3, 5.3 | #aaabc4: 7.9, 7.0, 5.9, 7.0 |
| Good (`--ok`), same backgrounds | #1d5a40: 7.3, 8.0, 4.5, 4.5 | #6fcfa6: 9.5, 8.3, 7.0, 8.3 |
| Warning (`--warn`), same backgrounds; `--action-ink` on it | #604600: 8.0, 8.7, 5.0, 5.0; 8.9 | #e0b84a: 9.5, 8.3, 7.0, 8.3; 9.5 |
| Problem (`--bad`), same backgrounds; `--action-ink` on it | #99113a: 7.6, 8.3, 4.7, 4.7; 8.4 | #f2779a: 6.7, 5.9, 5.0, 5.9; 6.7 |
| Action and focus ring (`--action`) on the background, the surface; the ring on the aqua | #a84d27: 5.1, 5.5; 3.1 | #86ced1: 10.0, 8.8; 7.4 on a chosen row |
| Text of a filled button (`--action-ink` on `--action`) | #ffffff: 5.6 | #0b1828: 10.0 |
| Badges, hovered buttons: text on their background | #0a2530 on #dfcbb2: 10.1 | #0b1828 on #e08a5f: 6.8 |
| Current page of the menu: text on its background; its ink edge against the background of the page | #0a2530 on #86ced1: 8.9; 14.4 | #0b1828 on #e4f3f3: 15.7 (as in the other themes) |
| Switch on: its border against the background; its knob on the aqua; off, border (`--control-line`) | #0a2530: 14.4; #0a2530: 8.9; 3.8 | aqua against the background: 10.0; #0b1828: 10.0; 4.7 |
| Border of fields (`--control-line`) on the background, the surface | #857a6b: 3.8, 4.1 | #76849b: 4.7, 4.1 |
| Strong rule (`--line-strong`) on the background | #0a2530: 14.4 | #e4f3f3: 15.7 |

Backgrounds: day #f7f3ec (whitewash), surface #fffdf9, aqua #86ced1 (chosen rows, state panel,
current page, band, switches), sand #dfcbb2; night #0b1828, surface #12243a, chosen rows #45291f
(terracotta, darkened), terracotta #e08a5f.

## The pages

| Page (menu) | Address | Contents |
|---|---|---|
| Rabbit | `/` | While the question has no answer, a box at the top asks whether this rabbit may be counted among the nabz rabbits (**Yes, count this rabbit** or **No thanks**, link **Learn more**); an answer makes it go, see [What the rabbit sends](envois.md). The rabbit as it is: its drawing, which follows the rabbit live while the page is visible: the colour of its LEDs, pulsing as on the rabbit, and the movement of its ears (an ear whose position is not known stays still; with "reduce motion", the ears go straight to their place and the colours change at most once a second; if the connection to the rabbit is cut, the last drawing stays, with a message, until it comes back). With a rabbit still on pynab, or when four pages already follow the rabbit, the drawing is not followed: it shows the position of the ears and the chosen heartbeat, and it is refreshed when the page opens or becomes visible again, and after **Stop**, **Go to sleep** or **Wake up**. The page also shows its state, today's wake-up and bedtime, the volume, who is at home, the temperature and the humidity of the **room** (if the board has a sensor); the quick actions **Tai chi**, **Surprise**, **Tell the weather** (while no town is chosen, a link **Choose the town** to the Weather row of the Services page takes its place), **Tell the temperature** (if the board has a sensor), then **Go to sleep** or **Wake up** last (asleep, the rabbit switches its lights off). While the rabbit plays something (a radio, a podcast…), **Stop** shows first: it does what a press on its head does. After an action, a message says what to look at ("Here it goes: watch the rabbit dance."); if the rabbit is asleep, it says to wake it up first, as the rabbit does nothing while it sleeps. While Welcome home is off, a link leads to its settings. Then the **Clock** (hours, one set per day if needed; the announcement of the hours: just the time, as the original Nabaztag, or the time with a short remark picked at random, as pynab, with **Listen** to hear it at once; sounds, time zone), the **Room** (see [below](#the-room)), the **Voice** (language, speaker volume, **bass and treble**, listening to the rabbit's sounds) and the **Lights**: the colour of the **heartbeat**, the bottom LED that pulses while the rabbit is at rest (violet by default, as the first Nabaztag and pynab; cyan, as the f-laurens fork that nabz comes from, blue, green, pink, white, or another colour), last the **Gestures** (see [below](#the-gestures)). |
| Services | `/services/` | What the rabbit does by itself, by category: **House** (Welcome home, Bluetooth speaker, birthdays), **News** (weather, air quality, podcasts, radios, books), **Games and surprises** (tai chi, Surprise (moods), Magic 8 Ball, What's this song?, [Exquisite corpses](cadavres.md), and the [applications](applications-tierces.md) delivered with nabz: the Sudoku), **Messages** (voice messages, Telegram, Mastodon, [Warren](garenne.md)). One row per service: its name, a summary, its state (on, off, needs attention) and, when the service has an on/off switch (Magic 8 Ball, Welcome home, Warren, What's this song?, Exquisite corpses), the switch itself, visible without opening the row; a click elsewhere opens the row on its settings. |
| NFC tags | `/rfid/` | Read and write NFC tags, or have the rabbit remember them (see [NFC tags](tags-nfc.md)). At the bottom, how to shut the rabbit down with a tag. |
| Choreographies | `/choreographies/` | Compose a dance of the LEDs and ears, see it on the drawing of the rabbit and play it on the rabbit. |
| Connections | `/connections/` | The rabbit's links with other systems: **MQTT and Home Assistant**, **Automations**, **IFTTT**, **nabblockly**, the applications installed from an address, and **Install from an address** (forbidden by default). The webhook is set tag by tag, on the NFC tags page; the radios have their row in the Services page. |
| System | `/system-info/` | The **upgrade** (installed version, latest published, **Upgrade now**, log of the last upgrade), **Count the rabbits** (a switch: the rabbit sends its count once a day, or not; "Not answered yet" while nothing is chosen), the **state** (name, address on the home network, Internet address, Wi-Fi, system, nabd, **Rabbit's voice**: who prepares its voices, or why not yet, see [Messages](messages.md#the-message-server); the Internet address is that of the home box, asked of a STUN service of Cloudflare when the page opens and kept 10 minutes (30 seconds when it was not found), shown without making the page wait, see [What the rabbit sends](envois.md)), the **hardware** (temperature sensor: Yes or No; the supply voltage: OK, too low, or the number of voltage drops, over how long, and how long ago the last one was; the count starts again at each reboot of the rabbit or upgrade; tests of the ears and LEDs, link to the Microphone page), the **access** (SSH, password of the interface), the **backup** (download it, the command to restore it), the **power** (**Reboot**, **Shut down**, each with a confirmation; **Hand this rabbit over…**, which forgets the Wi-Fi networks then shuts it down, see [Handing the rabbit over to someone else](wifi.md#handing-the-rabbit-over-to-someone-else)). |
| Help | `/help/` | The weather and air quality animations, the voice commands, shutting down and rebooting the rabbit, the colour of the bottom LED at rest (the heartbeat, violet or the colour chosen on the Rabbit page; orange or red: a problem with the connection), the one of the nose while the Wi-Fi is set up (red, orange, green, see [Wi-Fi](wifi.md)), and the links to the documentation and the repository. |
| History | `/history/` | The Nabaztag from 2003 to today, with its sources (at the bottom of the menu). |

The old addresses still work: `/upgrade/` leads to the Upgrade section of the System page
(`/system-info/#upgrade`). A service row opens directly from its address, for example
`/services/#nabpresenced` for Welcome home.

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
  lost or shared, change the interface password: that ends every session.
- **Restore a backup** (since 1.9.3): System page, Backup section, **Restore a backup…** button.
  Choose the file (`nabz-sauvegarde-….tar.gz`, from this rabbit or from another card), tick the
  box that says everything is replaced, then **Restore**. Replaced: the settings of the rabbit
  and of its services, the interface password (you then log in with the one of the backup), the
  choreographies, tags, messages and podcast episodes. The archive (200 MB at most) is sent to
  the rabbit, checked whole, then restored by `nabzctl restore`; if anything goes wrong, nothing
  changes and the page says why. The services stop for a few minutes; at the end the page says
  "Restored: the rabbit restarts.", and goes back to the login page by itself. During an
  upgrade: "An upgrade is in progress: try again in a few minutes." Log:
  `/var/lib/nabz/nabz-restore.log`. Over SSH it is still possible: [Restoring](nabzctl.md#restoring).
- **Microphone**: from the System page, Hardware section, **Microphone…** button (shown only if
  the sound card has an input). See [Microphone](micro.md).
- **Upgrade**: see [Upgrades](mise-a-jour.md). A badge in the menu flags a new version.
- **Telegram**: see [Telegram](telegram.md).
- **Messages**: see [Messages](messages.md). Without a message server, the row starts with the
  section "Write to my rabbit": a message for this rabbit only, said once it has prepared its
  voice itself, a few minutes later (see
  [Without a server: writing to my rabbit](messages.md#without-a-server-writing-to-my-rabbit));
  the server, optional, comes last. Once the rabbit is enrolled, the row has the
  sections "Write to a rabbit" and "Last messages": of the last ten messages received, it shows
  the three most recent; the others are folded under "Older messages", which opens with a click.
  Each is removed from the list by its **Remove** button, or all of them by **Remove all**, once
  confirmed; their sound stays in the rabbit up to two days. Below, enrolled or not, the section
  "Have this rabbit say it later": the list of the scheduled messages, with their origin and the
  state of their voice, then the form, greyed out while nobody can prepare the voice (see
  [Having a message said later](messages.md#having-a-message-said-later)).
- **Birthdays**: see [Birthdays](anniversaires.md). Each birthday shows the state of its wish:
  "Wish ready", "voice in preparation…", "the rabbit prepares the voice itself…" or "voice not
  ready yet". Since 1.20, the row also shows
  International Rabbit Day ("Phrase ready"…), and the **International Rabbit Day** part turns it
  off or changes its phrase (see [International Rabbit
  Day](anniversaires.md#international-rabbit-day-120)).
- **Podcasts**: see [Podcasts](podcasts.md).
- **Audio books**: see [Audio books](livres-audio.md). The **Choose books** button of the row
  opens the **Audio books** page (search, library, credits); the menu keeps **Services**
  highlighted there.
- **Radio**: see [Radios](radios.md). The **Find a radio** link of the row opens the **Find a
  radio** page (worldwide search, credits); the menu keeps **Services** highlighted there.
- **Welcome home**: see [Welcome home](accueil.md). The section "Phrases of the
  welcome" gives, per person, the box "Say a phrase when greeting" and their phrases, then the
  "Phrases for everyone"; greyed out while nobody can prepare their voices (see
  [Saying a phrase](accueil.md#saying-a-phrase)).
- **Bluetooth speaker**: see [Bluetooth speaker](enceinte-bluetooth.md). The row, under Welcome
  home, turns the speaker on and off, opens the pairing window (2 minutes) and lists the paired
  phones, each with **Forget**; it reloads by itself while turning on and during the window.
- **MQTT and Home Assistant**: see [MQTT](mqtt.md).
- **Automations** (n8n, Node-RED, Home Assistant without MQTT…): see
  [Automations](automatisations.md).
- **Bass and treble**: see below.
- **Room**: see below.
- **Gestures**: see below.
- **nabblockly**: see below.
- **Third-party applications**: see below.

### Bass and treble

**Rabbit** page, **Voice** section, under the volume: two sliders, **Bass** and **Treble**, from
−6 to +6 dB. At 0 (the starting setting), the sound stays as it is. The setting holds for every
sound of the rabbit (its sounds, the radio, the podcasts, the choreographies), applies at once,
even to the sound playing, and stays after a restart. The rabbit's sound card has no tone
control: nabd-rs filters the sound, at a very low cost on the Pi Zero. Raising the bass or the
treble first lowers the whole sound by the same amount (up to 6 dB), so that it does not clip:
turn the volume up if needed.

### The room

**Rabbit** page, **Room** section (since 1.12): the temperature and the humidity of the room,
measured every minute by the sensor of the rabbit's board (a Si7020 or a Si7021, on the boards
that have one). A rabbit whose board has none says so in one line ("The board of this rabbit has
no temperature sensor."), and nothing else; the top of the page then has neither the measure nor
the **Tell the temperature** button.

- **Now**: the temperature (one decimal) and the humidity (in %), then the word of the air:
  **Dry air**, **Pleasant air** or **Humid air**, by the two thresholds of the alerts (whether
  they are on or not). Just after the rabbit starts, the board still warms up: the page says in
  how many minutes the measure will be right (45 minutes after the Pi starts). If the sensor has
  not answered for 3 minutes: "The sensor does not answer. The rabbit tries again every minute."
- **The history**, **24 hours** or **7 days**: the temperature at the top, the humidity below, with
  the "too dry" and "too humid" bands in grey; hours of the time zone of the Clock. A gap (rabbit
  switched off) cuts the line. The heat of the rabbit itself is set aside: when it plays a sound,
  its amplifier warms the sensor; during the sound and the 10 minutes after it, the temperature
  keeps its last safe value (the humidity, worked out again at that temperature, stays right), and
  it never rises by more than 0.5 °C a quarter of an hour (a room does not warm up faster); a fall
  always goes through. The same holds for "Now", the alerts and what the rabbit says. Under the
  chart, a summary: "Over 24 hours: from 18.9 to 21.2 °C, humidity from 52 to 66 %." (that is what a
  screen reader reads). The period chosen stays after the card is saved. On a phone, the chart is
  taller, with fewer hours (every 6 hours) and the days short. An old browser (iPhone before iOS
  15.4) shows both charts one under the other, each under its title. A measure a minute is kept for
  8 days; the week shows the mean of each quarter of an hour. Nothing is kept while the board warms
  up, nor until the clock of the rabbit has been set by the network. The history is not in the
  backup.
- **Correct the temperature**: the rabbit warms the air around it a little, so the measure of the
  board is corrected from the start (−7.7 °C, to about 1 °C). To be more accurate, type the
  temperature that a thermometer of the room shows ("19.5" or "19,5"), the rabbit switched on for
  45 minutes at least, and, if it shows it, the humidity, then **Apply the correction**. Earlier,
  the page refuses and says in how many minutes to try again. The correction holds for the
  history too. "Correction: −7.7 °C (default setting)" or "(set on 12 January)" says where it
  stands; **Back to the default setting** clears it, after a confirmation. A figure too far from
  the rabbit's measure (a typo, most often) is refused, with the temperature the rabbit measures.
  Each error shows under its field.
- **Warn if the air is too dry or too humid** (off at first): the rabbit says it aloud ("The air
  is too dry."), once a day at most, when it is awake, if the air has been beyond the threshold
  for half an hour (a shower is not enough). The day is that of the calendar: an alert in the
  evening and another just after midnight are possible. Nothing until the clock of the rabbit has
  been set by the network. Thresholds: **Too dry below** 30 % and **Too humid
  above** 70 % at first, 10 points apart at least. The sentence is a voice prepared in advance by
  the message server, or without one by the rabbit itself, at night: while it is not ready, the
  page says that the rabbit is preparing it (or why nobody can yet), and it says nothing.

**Tell the temperature** (at the top of the page, or a gesture): the rabbit says the temperature
to the degree, with the sounds of the weather, then the word of the air ("The air is
pleasant.") if its voice is ready. The unit is that of the weather: °F everywhere if you chose
it for the weather. `/etat` on Telegram adds a line « Pièce : 20 °C, humidité 61 % ».

Third-party services read the measure in nabd's `gestalt` packet (see
[PROTOCOL.en.md](../../PROTOCOL.en.md#the-sensor-of-the-room)). The settings are in the database
(table `nabd_climate`), hence in the backup; a simulated rabbit always measures 30.0 °C and 35 %
on its board.

### The rain within the hour

**Services** page, **Weather** row (since 1.24): under **Within the hour**, a sentence sums up the
rain Météo-France expects at the chosen town, asked as the row opens ("Dry until 18:10, then light
rain until 19:00."; if Météo-France does not answer within 5 seconds, the row says so). Below:

- **Announce the rain aloud** (off by default): the rabbit says "It will rain in 15 minutes."
  (from 5 to 45 minutes), or "It is starting to rain.", once a shower, when it is awake. It first
  prepares these ten phrases (by the message server, or itself at night): until they are ready,
  the row says so, and it says nothing;
- **Warn of rain**: 15 (by default), 30 or 45 minutes before, aloud and on Telegram, where each
  person asks for the alert with [/pluie](telegram.md#the-rain-within-the-hour-124).

Only the start of a shower is announced: rain that started more than 5 minutes ago (the rabbit
starts, wakes up…) is not. A new shower is announced after 30 minutes of dry forecast in a row, or
of rain further away than the time chosen. Without a town, these settings are greyed out and the
row says "Choose a town first."; out of metropolitan France (Météo-France gives no rain within the
hour there), they are greyed out too: "Not available outside metropolitan France". The blue glow
"rain within the hour" stays that of the chosen animation; it pulses twice as fast when the rain
is 15 minutes away or less (counted as the rabbit says them, by fives), or has started. The
settings are in the database (table `nabweatherd_config`), hence in the backup.

### The gestures

**Rabbit** page, **Gestures** section (since 1.12): tilt or tap the rabbit to ask it something,
without the button or your voice. Six gestures, named for the person facing the rabbit: **Tilt it
to your left**, **Tilt it to your right**, **Tilt it towards you**, **Tilt it away from you**
(tilted a little, for a second, then stood up again), **Tap once** and **Tap twice** (a small tap
on its head or its back, the rabbit standing still).

For each one, a list: **Nothing** (at first, for all), **Tell the time**, **Tell today's weather**,
**Tell tomorrow's weather**, **Tell the air quality**, **Play the radio (the first favourite,
otherwise the first of the list)**, **Play a mood**, **Do the tai chi**, **Go to sleep**, **Answer
like the Magic 8 Ball**, **Tell the temperature of the room** or **Recalibrate the ears (a full turn
each)**: the actions of the [voice commands](commandes-vocales.md), which work the same way (a place
for the weather, a radio in the list…), that of the Tell the temperature button (see [The
room](#the-room)), and the recalibration of the ears. The choice is saved at once. Two gestures may
do the same thing. Put to sleep by a gesture, the rabbit wakes up when you press its head.

**Recalibrate the ears** (since 1.14): when an ear no longer comes back upright at rest, the rabbit
has lost count of its notches. Make the chosen gesture: the LEDs turn cyan, each ear makes a full
turn, as when the rabbit starts, then both go back to their place at rest (upright, unless a
service chose another one). An ear held, or stuck, during this turn is declared broken, as at
start: restart the rabbit. It needs the ears driver of nabz 1.14; with an older driver, the
gesture does nothing. Since 1.20, the command `/recaler` of the [Telegram](telegram.md) and
[Warren](garenne.md) bots does the same, without a gesture.

The rabbit obeys a gesture when it is awake and doing nothing else, as for the voice: a gesture made
while it plays a radio, speaks or listens does nothing, and is not kept for later. After an action,
it waits 5 seconds before it obeys the next gesture: a double tap does the action once. During an
[audio book](livres-audio.md#listening-without-a-screen), tilting the rabbit changes chapters,
whatever the lists say.

**Try it**: while the page follows the rabbit live, the Try it box says the gesture recognised and
what the rabbit did ("Recognised: Tap twice. Action: Play a mood."), or that no action is chosen, or
that the rabbit was busy, with the time of the gesture in brackets. While the rabbit sleeps, a box
says so instead; when the page cannot follow the rabbit (four pages already follow it), it says so
too: the gestures work all the same. A rabbit whose board has no accelerometer says so, without
lists. While no gesture does anything, the top of the page says that the rabbit can obey gestures,
with a link to the section.

**If the rabbit misunderstands you** (since 1.14), below the lists: **Sensitivity to tilts** and
**Sensitivity to taps**, each **Low** (tilt it further, or tap a little harder), **Normal** (the
default setting, recommended) or **High** (a small tilt, a light tap is enough). If it misses your
gestures, choose High; if it sees gestures you did not make, Low; check with Try it. **Swap left and
right**, for a board mounted the other way: turn it on if, when you tilt the rabbit to your left,
Try it says "Tilt it to your right". Each choice is saved at once and works at once, without
restarting the rabbit. **Back to the default setting** puts both sensitivities back to Normal and
swaps nothing any more, once confirmed; the button is greyed out while nothing changed.

The settings are in the database (tables `nabd_gesture` and `nabd_gesture_tuning`), hence in the
backup. nabd-rs does the
action (see [PROTOCOL.en.md](../../PROTOCOL.en.md#gesture_event-packets)); a simulated rabbit
makes the gestures with `nabzctl sim gesture tap` (see [nabzctl](nabzctl.md)).

## Advanced access (SSH)

Only for those who log in to the rabbit over SSH: nothing here is needed to use the rabbit. On
the image, SSH starts off stopped.

**System** page, folded section **Advanced access (SSH)**:

- **Password of root and dietpi**: type it twice (8 to 128 characters), then **Change the
  password**. Until you choose one, it is the one of DietPi's image, known to everyone: choose
  one before enabling SSH.
- **Public SSH key**: paste the content of a `.pub` file (one line), then **Add the key**; it is
  allowed for root and dietpi. The keys already allowed are listed, each with **Remove** (a
  window asks for confirmation).
- Then **Enable SSH**, **Access** section (see the SSH row above).

If the interface has a password, it is asked again for these actions, which give rights on the
rabbit. Nothing typed here is written to a log.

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

The nabz image installs nabblockly, stopped; a rabbit coming from pynab keeps its own. It runs
without root rights, and its Erlang distribution listens on the rabbit itself only (under
pynab, it was open to the local network, with a public cookie). If the rabbit does not have
nabblockly (installed with `install.sh`, for instance), the row says "nabblockly is not
installed on this rabbit" and has no buttons.

While the nabblockly page is open, nabblockly may take control of the rabbit (interactive
mode): the LEDs go off, the ears stop moving and the usual animations stop, while the blocks
drive the rabbit. This is not a fault: close the page, or stop nabblockly, and the rabbit goes
back to its normal life.

When the rabbit opens its Wi-Fi access point (see [Wi-Fi](wifi.md)), nabz-wifi stops
nabblockly; it starts it again once the rabbit is reconnected, only if it had been started by
the row (enabled at startup).

## Third-party applications

Each installed [third-party application](applications-tierces.md) has its own row, built from its
manifest: on the Services page (Games and surprises) for those delivered with nabz (the
[Sudoku](sudoku.md)), on the Connections page for those installed from an address: name, description
and version, state, **Start** and **Stop** buttons and, once started, an **`Open <display name>`**
link (new tab). Its state reads **Started** or **Stopped**, rather than "Running" as for nabblockly:
*Started* means that its socket is listening, the program itself only running while someone uses it.
Start and Stop go through the `nabweb-appli` tool (sudo), which checks the name against the
installed applications.

## Other changes

pynab's settings are taken over, in the new style. A few behaviours change, all on the side of
caution:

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
