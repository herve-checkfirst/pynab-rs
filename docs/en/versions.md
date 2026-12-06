**English** · [Français](../versions.md)

# The versions

What each published version of nabz changes, from the most recent to the oldest. Versions are
installed from the [Upgrade](mise-a-jour.md) page.

[Back to contents](README.md)

## 1.0.0

- **Third-party applications**: a common contract for programs that add their own web page to
  the rabbit (manifest, unprivileged systemd units, page under `/applis/<name>/` protected by
  the interface password, generic card on the Services page). See
  [Third-party applications](applications-tierces.md).
- **Sudoku**: the first one, shipped with nabz and stopped by default. Grids with a single
  solution on three levels, notes, hints; the rabbit follows the progress on its LEDs, lowers its
  ears at a mistake, celebrates the victory, and a press on its head (while a page of the game
  is open) reveals a cell. The clock only counts playing time. See [Sudoku](sudoku.md).
- **Security of the third-party applications**: nginx does not pass them the session cookie,
  drops their cookies and internal redirects, and forbids framing them; their systemd unit only
  sees its own processes and can only reach the rabbit over IP; a folder or manifest that is a
  symbolic link is refused.
- **Shared nabd client** (`nabclient`, also used by nabz): a line from nabd longer than 64 KiB
  closes the connection; the rabbit's state is followed from one connection to the next.
- **The data moves to `/opt/nabz/donnees`**: the sounds, the choreographies (the services' and
  the saved ones), the remembered tags, the podcast episodes and NabBlockly leave `/opt/pynab`,
  where they sat among pynab's Python code. The upgrade moves them itself, once, without copying
  them (owners and permissions are kept); nothing changes in use. Make sure there is enough free
  space for one copy of this data (often 300 MB or more): the backup made by 0.1.3 includes one,
  in case of a rollback. See [Moving the data](mise-a-jour.md#moving-the-data).
  `/etc/pynab` and the `pynab` nginx site keep their names: `/etc/pynab` holds the interface's
  secret key and password, which `nabweb-rs` reads from that path; the nabz nginx site took
  over the name of pynab's site in order to replace it, as nginx accepts only one default site
  (`default_server`).
- **Removing Python** (`retrait-python.sh`): `/opt/pynab` now only holds Python, and is removed
  entirely (except `comitup-callback.sh`, kept as long as comitup is installed or
  `/etc/nabz-wifi.conf` calls it); the script refuses to run while any data is left there.
  See [Installation](installation.md#removing-python).
- **Django leaves the repository**: the old interface and pynab's Python code were only kept
  there for reference; the tests now load a frozen snapshot of the database of a rabbit
  installed with pynab. The repository's sounds and choreographies are gathered in `donnees/`.
  Nothing changes on the rabbit.

## 0.1.3

- **Bookmarks for interactive books**: a book left before its end resumes at the start of
  the chapter it was left in, announced by the "bookmark" introduction; pressing the button
  during the announcement starts again from the first chapter (pynab #121). See
  [NFC tags](tags-nfc.md#interactive-books).
- **Podcasts**: the rabbit follows up to 10 podcasts (Podcasts card of the Services page),
  downloads the latest episode of each one, shows a new episode on its LEDs, and plays it when
  asked by an NFC tag, Telegram (`/podcast`) or Home Assistant (pynab #22). See
  [Podcasts](podcasts.md).
- **Audio formats**: the rabbit played mp3 and wav; it now also plays AAC (`.m4a`, `.aac`), Ogg
  Vorbis and FLAC, for podcasts as for radios. Opus is still not supported. For security, sound
  is decoded in a separate process, without privileges: a booby-trapped file ends that sound
  only.
- **Tags without a target**: a tag whose target is missing (radio without a stream, webhook
  without a URL, choreography not saved, podcast removed or without an episode) plays the
  failure sound, whatever its application.

## 0.1.2

- **"Shut down the rabbit" tag**: a new NFC tag application that shuts down or restarts the
  rabbit (pynab #418).
- **Tags remembered by the rabbit**: a tag that cannot be written (locked, read-only, a chip
  the rabbit cannot write) can be remembered by the rabbit, by its identifier (pynab #419). See
  [NFC tags](tags-nfc.md).
- **MQTT and Home Assistant**: the rabbit joins an MQTT broker, and Home Assistant discovers it
  as a device (state, sleep, ears, choreographies, tai chi, weather, text to say, button, NFC
  tags; restart if the card allows it); pynab #423 and #453. See
  [MQTT](mqtt.md).
- **"Choreography" tags**: in 0.1.1, they did not play their choreography (the services
  program did not receive these tags). Fixed.
- **Interface**: Home gathers the rabbit's general settings (language and password, clock,
  messages, Telegram, MQTT), Services what it does (Mastodon and nabblockly included); the Help
  page is in the same frame as the other pages, updated for nabz; the autocompletion script of
  the Weather card is served by the rabbit, no longer by an external site; the two empty slots
  of the Services page (radio and webhook, which have no card) are gone.
- **Upgrade log**: it is now in `/var/lib/nabz/nabz-upgrade.log`. In `/var/log`, DietPi's
  RAMlog emptied it every hour, sometimes in the middle of an upgrade, and at every shutdown.

## 0.1.1

Fixes, including defects inherited from pynab (pynab issue numbers):

- **Upgrade**: when a password protects the interface, a healthy upgrade was rolled back, its
  check mistaking the login page for a failure. The check now queries that page. A rabbit on
  0.1.0 with a password must install 0.1.1 from the command line:
  `URL_WEB=http://127.0.0.1/login /opt/nabz/bin/nabz-upgrade installer` (as root).
  The following ones go through the page.
- **Weather**:
  - an unknown sky description no longer makes the rabbit silent: it falls back on the
    Météo-France pictogram, and otherwise announces the day and the temperature without the sky
    (#371);
  - outside mainland France, no more request for rain in the next hour, which Météo-France does
    not provide there (#442);
  - the rabbit says when the weather could not be downloaded.
- **Error sounds** of the weather and air quality in every language (#292), see
  [The added sounds](sons.md).
- **NFC tags**: a tag that has just been written is no longer seen as a new tag; the "sleep"
  tag no longer puts the rabbit to sleep while you are setting it up (#389).
- **LEDs**: the breathing is smooth, 40 cosine steps in 4 seconds (#458).
- **Message server**: its code is published in the
  [nabz-voix](../../nabz-voix/README.en.md) folder, with the Piper speech synthesis.

## 0.1.0

First published and signed version: the Rust programs (`nabd-rs`, `nabz`, `nabz-kws`,
`nabweb-rs`, `nabz-wifi`), the upgrade script `nabz-upgrade` and the
[choreography](choregraphies.md) generator.
