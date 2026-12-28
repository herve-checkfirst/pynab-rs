**English** · [Français](../podcasts.md)

# Podcasts

The rabbit can follow podcasts: it downloads the latest episode of each one, shows a new
episode on its LEDs, and plays it on request, from an NFC tag, Telegram or Home Assistant.

[Back to contents](README.md)

## Subscribing to a podcast

In the web interface, **Services** page, **News** category, **Podcasts** row:

1. give the podcast a **Podcast name** (1 to 60 characters, on one line) and the address of its
   **RSS feed**, which starts with `https://` (or `http://`), without spaces;
2. click **Add**.

The rabbit follows 10 podcasts at most. No two podcasts can share a name or an address.
**Remove**, next to a podcast, opens a window that asks "Remove this podcast?"; **Remove**, in
the window, removes the podcast and its episode.

## Downloading the episodes

The rabbit checks the feeds every hour, and whenever a row of the interface is saved; the
first time, one minute after the rabbit starts. For each podcast, it downloads the latest
episode, which replaces the previous one: the rabbit keeps a single episode per podcast.

- Episodes in mp3, AAC (`.m4a` files, for example those from Radio France or Apple), Ogg Vorbis
  or FLAC are downloaded. Opus is not supported.
- An episode is 200 MB at most. The rabbit keeps 500 MB free on its SD card once the old
  episode is replaced, and never less than 100 MB while both are on it.
- Only the start of a feed is read (2 MB): very long feeds work too. Feeds in ISO-8859-1 are
  read.
- An episode is never fetched from a local network: neither the episode nor a redirection may
  lead the rabbit there. The feed's own address may be on the local network, never the rabbit
  itself; that of a podcast received from the family ([Warren](garenne.md#sharing-a-tag-116),
  1.16) is read by the Internet only, as an episode.
- An episode whose download failed is tried again after 1 hour, then 2, then 4... (24 hours at
  most), not at every check.

For each podcast, the row shows its address, the title of the latest downloaded episode (or
"No episode yet."), the **New episode** badge until it has been listened to, and, in red, the
problem met at the last check:

- "The feed could not be downloaded."
- "This address is not an RSS feed."
- "The feed leads to the rabbit itself or, for a podcast received from the family, to the home
  network."
- "The feed has no episode with an audio file."
- "The latest episode is in a format the rabbit cannot play."
- "The latest episode could not be downloaded."
- "The latest episode is on a local network, where a podcast may not lead the rabbit."
- "The latest episode is too large, or the SD card too full."
- "The latest episode is not an audio file (a web page?)." (for example the page of a captive
  portal)
- "The latest episode is in Opus, which the rabbit cannot play."
- "The episode could not be saved on the SD card."

## A new episode on the LEDs

With the **Show a new episode on the LEDs** box (ticked by default), the middle LED blinks
slowly in violet while an episode has not been listened to, from the moment the rabbit starts.
An episode is listened to when it is the one played to the end: a new episode downloaded while
the old one is playing stays new.

## Listening to an episode

- **An NFC tag**: on the **NFC tags** page, choose the "Podcast" application, then the
  podcast, and write the tag (it holds the podcast's number, its number in the Podcasts row;
  see
  [NFC tags](tags-nfc.md)). The rabbit plays the latest episode every time it sees this tag; if
  the podcast has been removed or has no episode yet, it plays the failure sound.
  Such a tag can be shared with a rabbit of the family (1.16: see
  [Sharing a tag](garenne.md#sharing-a-tag-116)).
- **Telegram**: `/podcast`, or the 🎧 Podcast button, offers one button per podcast that has an
  episode (see [Telegram](telegram.md)).
- **Home Assistant**: the "Podcast" list of the Nabaztag device (see [MQTT](mqtt.md)).

Like the other commands, the episode is played when the rabbit is available (not asleep, not
busy). A click on the head button stops it; it is then not counted as listened to, nor is an
episode that could not be played. The episode always starts from the beginning: the rabbit does
not remember where you stopped within an episode.

The technical details are in `nabz-rs/src/podcasts/` and in
[nabz-rs/nabweb-rs/README.en.md](../../nabz-rs/nabweb-rs/README.en.md) ("Podcasts").
