**English** · [Français](../radios.md)

# Radios

The rabbit plays internet radios, such as France Inter or FIP. You add them in the **Services**
page of the web interface; you start one from that page, by Telegram, by voice or by an NFC tag.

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
radio. A radio on another machine of the house is accepted; an address of the rabbit itself is not.
A small SHOUTcast radio, whose server answers "ICY 200 OK", is accepted too. A name or an address
already in the list is refused at once, without a try. After a refusal, the name and the address
typed stay in the form, to correct them.

**Rename**, next to a radio, puts its name in the form: change it, then click **Save the name** (or
**Do not change**). The address does not change, and the NFC tags of the radio keep playing it. To
change the address: first rename the old radio (for instance "FIP old"), add the new one under the
right name, then remove the old one (list full: remove it first). Its NFC tags are to be made again
with the new one.

**Remove**, next to a radio, opens a window that asks "Remove this radio?" and warns that its NFC
tags will then play the failure sound; **Remove**, in the window, removes the radio.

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
  take a few seconds to start. Nothing happens while the rabbit sleeps: the page says to wake it
  up first. **Stop**, in the same row, stops the radio.
- **By Telegram**: `/radio`, then the radio's button, or straight away `/radio fip` (see
  [Telegram](telegram.md#the-radio)). If the rabbit sleeps, the bot says so and starts nothing.
- **By voice**: hold the button on the head, say "radio", then let go: the rabbit plays the
  **first radio of the list** (the one added first). Without a radio, it plays the failure
  sound. See [Voice commands](commandes-vocales.md).
- **By an NFC tag**: **NFC tags** page, **Radio** application, choose the radio in the list (see
  [NFC tags](tags-nfc.md)).

A press on the rabbit's head, or the **Stop** button of the Rabbit page, also stops the radio.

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
