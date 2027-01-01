**English** · [Français](../radios.md)

# Radios

The rabbit plays internet radios, such as France Inter or FIP. You add them in the **Services**
page of the web interface, by their address or from the directory of the world's radios
(**Find a radio** page); you start one from that page, by Telegram, by voice or by an NFC tag.
The favourite radios come first in the list.

[Back to contents](README.md)

## Adding a radio

In the web interface, **Services** page, **News** category, **Radio** row:

1. give the radio a **Radio name** (1 to 60 characters, on one line), for example "France Inter";
2. paste the **Address of the live radio**, which starts with `https://` (or `http://`), without
   spaces (see [Finding the address of a radio](#finding-the-address-of-a-radio));
3. click **Add**.

The rabbit keeps 30 radios at most; two radios can have neither the same name nor the same
address.

Before adding the radio, the rabbit tries its address (10 seconds at most): it refuses an address
that does not give a sound it can play (a web page, a playlist, an image), saying to paste the
address of the live stream, and an address it cannot reach (a typo, a radio off the air), saying to
check it or to try again later. It reads only the start of the answer, without listening to the
radio. A radio on another machine of the house is accepted when its address says so: an IP
address of the house (`http://192.0.2.20:8000/stream`) or a name of the house, without a dot
(`http://nas:8000/stream`) or ending with `.local`, `.lan`, `.home`, `.home.arpa`, `.internal` or
`.localdomain`. A name of the Internet (`radio.example.org`) leads to the Internet only, for the
try as each time the rabbit plays the radio: if it leads to the house, the radio does not answer
(for a radio of the house behind a name of the Internet, type its IP address or its local name).
An address of the rabbit itself is always refused. A small SHOUTcast radio, whose server answers
"ICY 200 OK", is accepted too. A name or an address already in the list is refused at once,
without a try. After a refusal, the name and the address typed stay in the form, to correct them.

**Rename**, next to a radio, puts its name in the form: change it, then click **Save the name** (or
**Do not change**). The address does not change, and the NFC tags of the radio keep playing it. To
change the address: first rename the old radio (for instance "FIP old"), add the new one under the
right name, then remove the old one (list full: remove it first). Its NFC tags are to be made again
with the new one.

**Remove**, next to a radio, opens a window that asks "Remove this radio?" and warns that its NFC
tags will then play the failure sound; **Remove**, in the window, removes the radio.

## Finding a radio in the directory

**Find a radio**, under the list of the **Radio** row, opens the page of that name: thousands of
radios from all over the world, from the [IPRD](https://iprd-org.github.io/iprd/) directory
(International Public Radio Directory, kept by volunteers, under the MIT licence).

1. Type a **Name of the radio, or a genre** (for example "FIP" or "jazz"), and choose, if you
   want, a **Theme** (News and talk, Classical music, Jazz and blues…) or a **Country**; then
   **Search**. The search covers the whole world: without a country chosen, the radios of your
   country (that of the language of the interface) come first.
2. **Listen**, next to a radio, has the rabbit play it, without adding it. **Stop**, above the
   results, stops it.
3. **Add** puts it in your list: **In your radios** takes the place of the button, a message
   says under which name it was added, and it appears in the **Radio** row. A radio already in
   your list says the same. If one of your radios already has that name, the new one is numbered
   ("FIP 2"): **Rename** renames it.

The rabbit tries each radio before playing or adding it: the directory is kept by hand and some
radios have stopped since. A radio that does not answer, or not with a sound the rabbit can
play, is refused with a word: try another one. A radio of the directory is never looked for on
the home network nor on the rabbit itself, neither when it is tried nor later when the rabbit
plays it (see [When the rabbit plays a radio](#when-the-rabbit-plays-a-radio)). When your 30
radios are there, the page says so and adds nothing more: remove one first.

**The directory, on the rabbit.** The rabbit keeps a copy of the directory, which it searches
without asking the Internet anything. It makes it the first time you open the **Find a radio**
page, country by country (about a quarter of an hour; the radios of your country come first,
within a minute), then makes it again by itself once a month. The section **The directory**, at
the bottom of the page, says where it is; **Update the directory** makes it again at once (the
button is not there during a copy). During a copy, and if it fails (no Internet, SD card full),
the previous directory stays whole; the rabbit tries again in 15 minutes, and the page says what
to do meanwhile. A country IPRD does not give (four failures in a row, or a country missing)
keeps its radios of before until the next copy. A copy that finds
almost nothing (the directory moved or closed) keeps the old one, and tries again the next day.
The copy takes about 5 MB on the SD card. To make it, the rabbit downloads the lists of IPRD
from GitHub, which hosts them: GitHub then sees the Internet address of the home, once a month.

## Favourite radios

**Favourite**, next to a radio of the **Radio** row, makes it a favourite (a star ★ before its name,
and on the button, which shows ☆ otherwise); a second press takes it out of the favourites. Choose
as many as you want. The favourites come first in the list, in the order they were added: at the top
of the **Radio** row, of the buttons of `/radio` on Telegram and Nostr, and of the list of the NFC
tags. The voice and the gesture "radio" play the first of the list: the first favourite if there is
one, otherwise the one added first.

## Finding the address of a radio

The address to paste is not that of the radio's website, but that of its live stream: it often
ends with `.mp3` or `.aac`. The rabbit plays MP3, AAC, Ogg Vorbis and FLAC; it does not play a web
page, nor a playlist (an address ending with `.m3u` or `.pls`).

The radios of Radio France:

| Radio | Address |
|---|---|
| France Inter | `https://icecast.radiofrance.fr/franceinter-midfi.mp3` |
| franceinfo | `https://icecast.radiofrance.fr/franceinfo-midfi.mp3` |
| France Culture | `https://icecast.radiofrance.fr/franceculture-midfi.mp3` |
| France Musique | `https://icecast.radiofrance.fr/francemusique-midfi.mp3` |
| FIP | `https://icecast.radiofrance.fr/fip-midfi.mp3` |

For another radio: on its website, look for a link such as "Listen with another player" or
"Stream"; otherwise, look it up on [radio-browser.info](https://www.radio-browser.info) and copy
its stream address ("Stream URL").

If the rabbit stays silent after **Listen**, the address is probably not that of the live stream.

## Listening to a radio

- **From the page**: **Listen**, next to the radio. The rabbit plays it after its jingle; it may
  take a few seconds to start. Nothing happens while the rabbit sleeps: the page says to wake it up
  first. **Stop**, in the same row, stops the radio. At the click, the page says "The rabbit is
  starting the radio…", then waits a few seconds: from the jingle on, the rabbit looks for the
  server of the radio (seven seconds at most from the click), then connects to it (three seconds at
  most). If it does not find the server, or if the server refuses the connection, cuts it or does
  not answer, the page says so in plain words, for example "The server of this radio cut the
  connection. Try again later, or look for this radio with Find a radio." (when the address
  looks wrong: "Check its address, or look for this radio with Find a radio."); otherwise, "Here
  we go: the radio is playing." The journal of the rabbit keeps the technical detail (the exit
  code of `curl`). If the rabbit is already playing something, the radio waits for its turn, and
  the page says so at once: "The rabbit finishes what it is playing, then starts the radio. If a
  radio is already playing, press its head to stop it."
- **By Telegram**: `/radio`, then the radio's button, or straight away `/radio fip` (see
  [Telegram](telegram.md#the-radio)). As the page does, the bot then writes that the radio plays,
  waits for its turn, or why it does not. If the rabbit sleeps, the bot says so and starts
  nothing.
- **By voice**: hold the button on the head, say "radio", then let go: the rabbit plays the
  **first radio of the list**: the first [favourite](#favourite-radios), otherwise the one added
  first. Without a radio, it plays the failure sound. See [Voice commands](commandes-vocales.md).
- **By an NFC tag**: **NFC tags** page, **Radio** application, choose the radio in the list (see
  [NFC tags](tags-nfc.md)).

A press on the rabbit's head, or the **Stop** button of the Rabbit page, also stops the radio.

## When the rabbit plays a radio

A radio that comes from a device in your home (a NAS, a computer) is added with the address of
that device on your network, for instance `http://192.0.2.20:8000/radio.mp3`: you find it in the
app of your box or of the device.

Each time it plays a radio (new in 1.19), the rabbit looks up the IP address of its name again
and checks it before connecting, with the same rule as for the try: a name of the Internet leads
to the Internet only (all its addresses, IPv4 and IPv6), and nothing leads to the rabbit itself.
It follows the redirections itself, five at most, checked the same way. A site that would later
point the name of its radio at the house ("DNS rebinding") does not lead the rabbit there: the
radio does not play.

The same rule holds for every sound the rabbit reads at an address: the chapters of the
[audio books](livres-audio.md), the sounds sent by pynab_cli. An IP address of the house, or a
name of the house, leads to the house; a name of the Internet, to the Internet only. A sound sent
by a [third-party application](applications-tierces.md) never leads to the house, even with an
address of the house: to the Internet only.

A radio of the house added before 1.19 under a name of the Internet (a name of yours, which your
box points at the house) no longer plays: add it again with its IP address or its local name.

## After the upgrade

With nabz 1.10.0 and earlier, a radio only existed on an NFC tag: no NFC reader, no radio. The
upgrade to 1.10.1 puts the radios of the existing tags in the list, one per address, in the order
of the tags. Each gets the name `/radio` gave it on Telegram: the name of the file of its address
(`fip-midfi`), or else the site's; preceded by the site for a name that says nothing (`live`,
`stream`…) or that two radios share ("radio.example / live"); numbered if still shared ("… 2").
The tags keep playing their radio, with nothing to redo.

An address the list refuses (not `http(s)`, with a space, or longer than 500 characters) stays on its tag, which
keeps playing it; the tag's form shows it as "Current address".

Going back to 1.10.0 keeps the tags and their radios; the list itself is only read from 1.10.1.
