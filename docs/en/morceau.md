**English** · [Français](../morceau.md)

# What's this song?

The "What's this song?" service, not in pynab, recognises the music playing near the rabbit: on
request, it listens for 10 seconds, then says the title and the artist of the song. It is
**experimental** and **off by default**.

[Back to contents](README.md)

## What goes on the Internet

The rabbit never sends the sound. It computes a **fingerprint** of it (frequency peaks, a few
kilobytes), and that is what goes to **Shazam**, with its length and the time: no position, no
time zone, no identifier of the rabbit. Shazam's service is not an official one (it is the one of
its Android application, as [SongRec](https://github.com/marin-m/SongRec) uses it): it may stop
working, or refuse requests, at any time.

When the rabbit has a voice (Messages row), the title and artist found also go through your
message server, which says them.

The web interface loads no picture from a third party: no cover, nor anything else from Shazam or
Apple (see [The history](#the-history)).

## Switching it on

In the web interface, **Services** page, **Games and surprises** category, **What's this song?**
row: the switch of the row. The row recalls what is sent to Shazam.

## Asking

Three ways, once the service is on:

- the **What's this song?** button of the row: the answer shows there, in about 20 seconds;
- a **double press** on the rabbit's head;
- **`/morceau`** to the [Telegram bot](telegram.md) (or the "Quel est ce morceau ?" button): the
  bot answers "J'écoute pendant 10 secondes…" ("I'm listening for 10 seconds…"), then writes the
  song, with the link to its page at Shazam. The bot speaks French.

The rabbit never listens all the time: only for a request. While it listens, as for a
[voice command](commandes-vocales.md), its nose is purple, it plays the start-of-listening sound,
then the end one; the NFC reader pauses during the recording.

The rabbit only listens when idle: asleep, or playing something (the radio of a tag, a podcast…),
it refuses. To recognise a piece of music, it must come from another device.

## The answer

With a voice (rabbit enrolled in the [Messages](messages.md) row), it says, in its language:

- "It's *title* by *artist*.";
- "I don't know this song." when Shazam does not recognise it (or the rabbit only heard
  silence);
- "I can't reach the song recognition service." when the Internet or Shazam do not answer, or
  Shazam refuses too many requests;
- "My microphone recorded nothing." when the recording fails.

Without a voice, it plays the sound of a voice command not understood when it finds nothing, and
the answer shows in the row (and in Telegram).

## The history

The row lists the **songs recognised**, the latest first: the title, the artist, the date, and
the **On Shazam** link. **Delete** removes a song, after confirmation. The rabbit keeps the last
100.

The row loads **no picture from a third party**: no cover, as your browser would fetch it from
Apple (which owns Shazam), and give it your IP address. Only the **On Shazam** link, if you
follow it, opens the page of the song at Shazam.

The history is part of the rabbit's [backup](nabzctl.md).

## What it costs the rabbit

Computing the fingerprint takes the Pi Zero W a few seconds, right after listening, and about
3 MB of memory during the computation; nothing outside requests.

The service's code is in `nabz-rs/src/song/`, the row's in
`nabz-rs/nabweb-rs/src/pages/songs.rs`, the computation of the fingerprint in
`nabz-rs/nabd-rs/src/signature.rs` (after SongRec, GPL-3.0), and nabd's `song_signature` packet
in [PROTOCOL.en.md](../../PROTOCOL.en.md).
