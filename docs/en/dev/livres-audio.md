**English** · [Français](../../dev/livres-audio.md)

# Audiobooks from LibriVox (design note)

**Status: the three steps are done (nabz 1.13, see [step 1](#step-1-as-it-is-done),
[step 2](#step-2-as-it-is-done) and [step 3](#step-3-as-it-is-done)); the timer awaits approval,
and nothing has been tried on a real rabbit yet.** This note describes an audiobook service for the rabbit,
built on [LibriVox](https://librivox.org/): public domain books read by volunteers. The rabbit
reads a book chosen in the interface, remembers where it was closed and resumes there. It is
meant first for people who cannot read a printed book or hold one (visually impaired, elderly,
bedridden): once a relative has prepared the books, everything is done with the rabbit alone,
with a tag and the head button. Comments are welcome in an issue. The page for the users:
[Audio books](../livres-audio.md).

[Back to contents](README.md)

- [Why LibriVox, and what it allows](#why-librivox-and-what-it-allows)
- [What was measured](#what-was-measured)
- [What nabz already has](#what-nabz-already-has)
- [A service of nabz, not a third-party application](#a-service-of-nabz-not-a-third-party-application)
- [The catalogue on the rabbit](#the-catalogue-on-the-rabbit)
- [The page: choosing a book](#the-page-choosing-a-book)
- [Listening without a screen](#listening-without-a-screen)
- [Resuming where the book was closed](#resuming-where-the-book-was-closed)
- [The cache in nabd-rs](#the-cache-in-nabd-rs)
- [The voice of the rabbit](#the-voice-of-the-rabbit)
- [Privacy and network](#privacy-and-network)
- [Changes to the code](#changes-to-the-code)
- [Phases](#phases)
- [Step 1, as it is done](#step-1-as-it-is-done)
- [Step 2, as it is done](#step-2-as-it-is-done)
- [Step 3, as it is done](#step-3-as-it-is-done)
- [Open questions](#open-questions)

## Why LibriVox, and what it allows

LibriVox offers about 22,600 books, each split into chapters ("sections"), as MP3 files hosted by
the Internet Archive (archive.org). Its API (`https://librivox.org/api/info`) needs no account.

What LibriVox says, as read on 2026-12-21:

- **The recordings are in the public domain** in the United States; anyone may reuse them
  without asking, apps included. Credit is not required but welcome, with a link to the site
  ([public domain page](https://librivox.org/pages/public-domain/)). LibriVox advises checking the
  status of the work in one's own country; for the French classics of the catalogue (La Fontaine,
  Hugo, Verne, Balzac…) there is no doubt.
- **Third-party apps are welcome**, under rules set by the
  [LibriVox API Update of 2026-09-16](https://librivox.org/category/news/feed/): 500 records per
  request at most; several seconds between requests; `since` to fetch only new projects when a
  full copy of the catalogue is kept; not at midnight UTC sharp; a per-client limit (HTTP 429)
  may come later. The forum has a "LibriVox API Discussion" thread for questions.

**To do before publishing**: announce the service on that thread (how often a rabbit calls the
API, the user agent it sends), and ask whether LibriVox would rather the rabbits fetch a copy of
the catalogue prepared once by nabz instead of each rabbit going through the API (see [open
questions](#open-questions)). The interface credits LibriVox and the readers, with a link.

## What was measured

On 2026-12-21, from a PC, with five seconds between requests:

- **The whole catalogue** (id, title, authors, language, total duration, number of chapters,
  genres): 46 requests of 500 books, 6.4 MB of JSON, about 10 minutes with the pauses (the
  requests with genres, which need `extended=1`, are slow to produce). 22,589 books.
- **Languages**: English 19,734, German 878, Spanish 597, **French 324** (about 2,450 hours),
  Dutch 214. The API has no language filter: the language is a field of the result.
- **French**: La Fontaine (24 books), Balzac (15), Jules Verne (13), Victor Hugo (11),
  Chateaubriand (11), Maurice Leblanc (8), Maupassant, Féval, George Sand, Verlaine, Dumas;
  30 collections ("Various"). Genres: myths, legends and fairy tales (74), poetry (47), fiction.
- **The chapters** (`audiotracks?project_id=…`): title, `listen_url` (an MP3 on archive.org,
  reached through one or two redirections), `playtime` in seconds.
- **The MP3 files**: 12 chapters of 6 books (projects 47 to 20,000, English, Dutch, Spanish) are
  all at a **constant 64 kbit/s**, 22,050 Hz, with LAME's `Info` header (constant bitrate), and
  their size matches their duration (ratio 1.000 to 1.001). These are copies made by archive.org
  with fixed settings, but 12 files prove nothing for 22,000 books: **the design does not rely
  on a constant bitrate** (see [resuming](#resuming-where-the-book-was-closed)).

## What nabz already has

- **Streams**: a sound of a `command` can be an `http://` or `https://` address; nabd-rs reads it
  through curl (`--proto =http,https`, three redirections at most) into its sandboxed decoder
  (`nabd-rs/src/hw/sound.rs`). A chapter can be played today, without any change to nabd-rs.
- **The end of a command**: nabd answers `ok` at the end, `canceled` when the button cut it.
- **Bookmarks**: the "Interactive books" (ztamp books, `src/services/interactive.rs`, table
  `nabbookd_bookmark`) already resume at the start of the chapter where the book was left, with
  pynab's "bookmark" introduction; a press during the announcement starts again from chapter 1.
  The same behaviour is the natural one here.
- **NFC tags**: applications with a setting ("Podcast": the podcast), written tags or tags the
  rabbit remembers by their identifier ([NFC tags](../tags-nfc.md)): any tag will do.
- **Downloads by nabz**: the podcasts (`src/podcasts/`) download episodes with bounded sizes
  and a free-space rule; a check writes the code of a problem on the card.
- **Prepared voices** (`nabvoices`): short sentences synthesized once by the message server, kept
  as MP3 files.

## A service of nabz, not a third-party application

An application installed from an address is a service **without a page** and without access to
the database (see [Third-party applications](../applications-tierces.md#security)): nowhere to
search for a book, nowhere to keep a catalogue. The service is therefore a **service of nabz**,
delivered with it, like the podcasts: a card and a page in nabweb-rs, tables in PostgreSQL, a task
in nabz. Its size is that of the podcasts (about 1,900 lines with the feed parser and the page),
plus the work on nabd-rs.

## The catalogue on the rabbit

A table (`nablibrivox_book`: id, title, authors, language, duration, number of chapters, genres,
date added) holds the copy of the catalogue. Searching it is an SQL query with an index, fast even
on a Pi Zero; **no search goes to LibriVox**.

- **First copy**: when the service is turned on, in the background, one request every five
  seconds or more, about 10 minutes; the card shows the progress. Interrupted (power cut), it
  resumes at the last page received.
- **Then**: once a week, at a random time (never at midnight UTC), with `since` set to midnight
  UTC of the day of the last copy, as LibriVox advises: a few requests.
- **Languages kept**: a setting, by default the language of the interface. All books are read
  during the copy (no filter in the API), but only those of the chosen languages are kept.
- **The chapters** of a book are fetched when the book is added to the shelf (one request), and
  kept with it.
- **Withdrawn books**: a book that disappears from LibriVox stays on the shelf as long as its
  files can be reached; the card says when a chapter can no longer be fetched.

## The page: choosing a book

The page is for the relative who prepares the books, on a phone or a computer:

- **Search**: words of the title, author, language (a list), genre (a list, the names of LibriVox
  translated), duration (short, a few hours, long). Results by relevance then title, 20 per page,
  with title, author, duration, number of chapters, language, a link to the LibriVox page.
- **A book**: its chapters with their durations, **Listen now** (on the rabbit), **Add to the
  shelf**.
- **The shelf**: the books added, each with where it was left (chapter, time), **Start again**,
  **Remove**, and **Associate a tag** (the NFC tags page, with the book already chosen).
- **Credits**: LibriVox and the readers named on the book's page, with a link.

## Listening without a screen

- **A tag per book**: put on the nose, the rabbit announces the book and resumes where it was
  left. This is the main way in, made for those who cannot use a screen.
- **The head button**: a click closes the book; the place is kept. A press during the
  announcement starts the book again from the beginning, as for the interactive books.
- **The ears**: the left one goes back to the previous chapter, the right one to the next, as for
  the interactive books.
- **Gestures** (accelerometer, 1.12), besides the ears: tilting the rabbit to your right (facing
  it) goes to the next chapter, to your left back to the start of the chapter (or to the previous
  one in its first seconds). During a book, the service receives the gestures itself and decides
  what they do. The recent boards have no accelerometer: the ears stay for them.
- **Sleep**: a book is not started while the rabbit sleeps; one being read when the rabbit goes to
  sleep is closed at its place.
- **A sleep timer** for the evening (stop at the end of the chapter, or after 30 minutes) is an
  open question.
- The press combinations already taken (long press, triple click, the double click of [What's
  this song?](../morceau.md)) are left alone.

## Resuming where the book was closed

**Step 1, without changing nabd-rs**: resume at the **start of the chapter**, as the interactive
books do. LibriVox chapters often last 10 to 30 minutes: useful at once, and the same behaviour
users of the interactive books know.

**Step 2, to the second**: two changes to nabd-rs, specific to it like its `SoundError` (see
[PROTOCOL.en.md](../../../PROTOCOL.en.md#response-packets)):

1. **A start position**: an item of `sequence` may carry `"start": <seconds>` for its first
   sound. The decoder seeks there before playing.
2. **The position reached**: the `canceled` response gives the index of the sound being played
   and the seconds played in it. The service no longer has to guess from the clock.

The seek is done by symphonia in its **accurate mode** (`SeekMode::Accurate`, read in
symphonia-bundle-mp3 0.5.5, `demuxer.rs`): it reads the frames from the start of the file up to
the time asked, without decoding them. It is exact whatever the bitrate, constant or variable, but
needs a **file that can be read again**, not a stream: hence the cache below. The cost, rereading
up to 15 MB of headers on the SD card for a 30-minute chapter, is estimated at a second or two on
a Pi Zero; measured with step 2 (see [below](#step-2-as-it-is-done)). Its coarse mode, which jumps in proportion to the duration and assumes
a roughly constant bitrate, is not used.

A byte jump on the network (`curl -r`, N seconds x 8,000 bytes at 64 kbit/s) would avoid the
cache, but depends on a constant bitrate: at best an optimization, only for a file whose `Info`
header and size agree with its duration; not in the first version.

## The cache in nabd-rs

For a sound marked as cacheable (a new field of the item, or an address of the service):

1. curl writes the chapter to a file of `/var/cache/nabz/livres/` while the decoder reads it as
   it grows: playing starts at once, as for a stream.
2. On a Wi-Fi cut, curl resumes the download (`-C -`) where it stopped; playing goes on as long
   as the file is ahead.
3. The next chapter is downloaded during the end of the current one.
4. The cache is bounded (the current chapter and the next one, 50 MB at most) and respects the
   free space rule of the podcasts. A chapter is about 0.5 MB per minute (15 MB for 30 minutes):
   the wear of the SD card is negligible.

The memory of nabd-rs does not grow: the chapter goes to a file, not into memory (the service's
`MemoryMax` of 64 MB already covers nabd-rs, nabz-kws, aplay, curl and the decoder). No new
program: neither ffmpeg nor VLC, which would add a large package, a larger attack surface for
files from the Internet, and probably go beyond that `MemoryMax`.

## The voice of the rabbit

The books are read by the volunteers of LibriVox, not by the rabbit: synthesizing hours of text on
a Pi Zero would be heavy and of poor quality. The rabbit's voice (prepared voices) is used for the
frame: "The Count of Monte Cristo, chapter 12, I resume", then the reader's recording, in the same
command. Prepared once per book and chapter number, kept with the other prepared voices; without
the message server, pynab's sounds or a short tone.

## Privacy and network

- The rabbit contacts **librivox.org** for the catalogue (weekly) and the chapters of a book
  added, and **archive.org** for the audio. No account, no identifier, no listening sent anywhere.
- Its user agent names nabz and the address of the project (not the rabbit nor its owner), so
  LibriVox can see the traffic and reach the project. None does yet (nabweb-rs only sends
  `nabweb-rs/<version>`): a nabz user agent, with the address, is to be added.
- The page says it, in a sentence under the setting that turns the service on (off by default).

## Changes to the code

| Where | What |
|---|---|
| `nabweb-rs/migrations/` | Tables: the catalogue, the shelf (books, chapters, position, tag), the state of the copy. |
| `src/librivox/` (nabz, new) | The copy of the catalogue (pages, pauses, `since`, resumption), the chapters of a book, playing (announcement, chapters, position), the tag application. |
| `nabweb-rs/src/pages/` | The card (on, languages, progress), the search page, the book, the shelf; French texts in the `.po`. |
| `nabtags` | The "Audiobook" application, with the book as setting. |
| `nabd-rs/src/hw/sound.rs`, `nabd.rs` | Step 2: the cache, `start`, the position in `canceled`; [PROTOCOL.en.md](../../../PROTOCOL.en.md). |
| docs | A user page (French and English), [NFC tags](../tags-nfc.md), the credits in the README. |

## Phases

1. **Catalogue, page, shelf, tags**, resume at the start of the chapter, announcement by pynab's
   sounds. Announce the service on the LibriVox forum.
2. **nabd-rs**: cache, start position, position reached; resume to the second.
3. **The rabbit's voice** for the announcements; gestures for the chapters; the sleep timer.

## Step 1, as it is done

The choices made where the note left the question open, each time the simplest:

- **The code**: `src/librivox/` (nabz) does all that asks LibriVox, one request at a time, at
  least five seconds between two, never within two minutes of midnight UTC (`api.rs`); nabweb-rs
  never contacts LibriVox. The reading is that of the interactive books
  (`src/services/interactive.rs`), shared: a `Library` (the ztamps or LibriVox) and the same
  bookmarks, announcement, button and ears.
- **The copy**: whole the first time and when the languages change; then an update once a week,
  `since` at midnight UTC of the day of the last copy, at a time drawn between 00:10 and 23:50
  UTC. The end of a whole copy removes from the catalogue the books it did not see. The chapters
  of a book added come before the copy (someone waits for them).
- **The languages**: LibriVox's names of the seven languages of the interface, the interface's
  by default.
- **The name**: "Audio books"; the application of the tags: "Audio book".
- **The genres**: kept in English, as LibriVox names them (the page says so).
- **The descriptions**: neither copied nor searched. The search is on the words of the title, the
  authors and the genres, without accents or capitals, at the start of the words.
- **Several versions** of a book: listed separately, each with its length; the readers are only
  known once the book is added (the catalogue does not give them).
- **Before it is added**, the page of a book shows what the catalogue says; its chapters are
  listed once the book is in the library, and **Listen** is offered only then.
- **The library** keeps its own copy of the title, the authors and the length: a book leaving the
  catalogue stays there. 100 books at most.
- **The ears** change chapters, as for the interactive books (the gestures are added with
  step 3).
- **Sleep**: nabd keeps bedtime waiting during the interactive mode; the reading therefore asks
  every minute whether the rabbit should sleep (`clock::bedtime`) and closes the book, after which
  nabd puts it to sleep.
- **A chapter out of reach**: the book is closed with the failure sound, its place kept; the
  library names the chapter.
- **The Listen button** writes its request on the row of the service (as the song recognition
  does), then SIGUSR1; nabz takes it within the minute, as a tag. Refused while the rabbit sleeps
  or is busy.
- **Left to do outside the code**: announce the service on the LibriVox forum.

## Step 2, as it is done

- **The protocol** ([PROTOCOL.en.md](../../../PROTOCOL.en.md)): three slots of an item of
  `sequence`, `"start"` (seconds), `"cache"` (`true`) and `"preload"` (the address of the next
  chapter); the `"canceled"` and `SoundError` responses carry `"position"`, the rank of the sound
  and the seconds reached. `SoundError` too: a chapter cut by the Wi-Fi resumes where it stopped.
  nabclient reads `"position"` (`Position`, in `Event::Response`). A nabd that does not say it
  (pynab's): the book resumes at the start of the chapter, as in step 1.
- **The start**: the decoder gets `--start` and does symphonia's accurate seek
  (`SeekMode::Accurate`) before playing. This seek only goes forward: it therefore also works on
  a pipe (a stream, a chapter being downloaded), without the cache. Past the end, nothing is
  played and the sound counts as played: the book goes to the next chapter.
- **The time played**: counted on what aplay took, that is what nabd-rs wrote to it less what
  still waits in the pipe (`FIONREAD`, after each chunk). The pipe keeps its default size, 64 KB
  (1.5 s of 22 kHz mono): on a single-core Pi Zero, a smaller reserve would cut the sound, for
  every sound. The time said is only ahead by aplay's buffer, half a second at most. The rabbit
  resumes five seconds before the place said (the last words heard again).
- **The cache** (`nabd-rs/src/hw/cache.rs`): curl (nobody) writes on its output, nabd-rs writes
  the file; neither curl nor the decoder can write in the cache. A thread reads the growing file
  and gives it to the decoder through a pipe. Cut, the download resumes with `curl -C` (a number
  of bytes: curl writes on its output, `-C -` needs a file), at once if it had received
  something, else every 10 seconds, six times; curl gives up on a transfer stalled for 30 s. A
  server that refuses to resume (the file changed): once from the start. The bytes of a `.part`
  left by a stopped nabd-rs are only read once the server accepted to resume.
- **The next chapter** is downloaded as soon as the chapter playing is complete, not only at its
  end: simpler, and more of a lead for a cut.
- **The bounds**: the chapter playing and the next one, nothing else (any other file goes when a
  chapter starts); 50 MB for both, 100 MB always free. Without room, or a download refused before
  its first byte (a chapter of more than 50 MB, more than 100 minutes at 64 kbit/s), the chapter
  is read as a stream, as in step 1.
- **The database**: `chapter_seconds` beside `chapter` in `nablibrivox_library` (migration 0015,
  not released yet, changed in place); a book can now be left at chapter 1. The library says
  "Stopped at chapter 3 of 12, after 12 minutes.". The interactive books keep their bookmarks at
  the start of the chapter.
- **Measured on the PC** (nabd-rs in release, x86-64), a 30-minute chapter at 64 kbit/s,
  22,050 Hz mono (13.7 MB): going to 29 min 50 s takes 0.02 s, from a file as from a pipe;
  decoding the whole chapter, 2.7 s. The decoder stays at 5.7 MB of memory (RSS), with or without
  a seek. On a Pi Zero, twenty to forty times slower, the seek should stay under a second, plus
  reading 14 MB from the SD card: to check on a real rabbit. The cache adds two threads to nabd-rs
  (the download, the reading of the file) and two buffers of 64 KB; the chapter goes to the card,
  not to memory.

## Step 3, as it is done

- **The voice of the rabbit**: "<titre>, chapitre N, je reprends." on a French rabbit,
  "<title>, chapter N, resuming." otherwise, the title cut at 200 characters. One voice per book
  left on the way, prepared by the service of the prepared voices (`src/messages/prepare.rs`, as
  the wishes and the scheduled messages), woken up when a bookmark changes. The announcement gives
  the voice then pynab's sounds, separated by ";": nabd plays the first one found, and the voice
  is only there once prepared. The announcement stays a command of its own, before the chapter:
  the click during the announcement still starts the book again.
- **The gestures**: during a book of LibriVox, the interactive mode asks for `"gesture"` besides
  `"ears"` (nabd-rs sends the gestures to the interactive service that asks for them, and does not
  do the actions of the Gestures section meanwhile, nor count the 5-second pause there).
  `tilt_left` (tilted to your right, facing it): the next chapter; `tilt_right` (to your left):
  the start of the chapter, or the previous one in its first ten seconds (the position said by
  nabd-rs). The other gestures do nothing. The ears keep their role: the recent boards have no
  accelerometer. The interactive books have only the ears, as in pynab.
- **The timer, to approve**: the "Stop at the end of each chapter" box of the Audio books row
  (`stop_after_chapter`). The rabbit stops at the end of the chapter with the sound of a book
  closed; the next time, it starts at the next chapter. The simplest: no more gesture or button,
  set once by the relative. No stop after 30 minutes.

## Open questions

- **One copy per rabbit, or one for all?** Each rabbit copying the catalogue means 46 requests at
  its first start and a few a week. A copy prepared once (by a GitHub Action of the project,
  weekly, kept in a release) would cost LibriVox one copy for all the rabbits; to ask LibriVox.
- **Descriptions**: searching in the descriptions as well would make the copy several times
  larger; titles, authors and genres may be enough.
- **Several versions** of the same book (several readers, solo or collaborative): show them
  together, with the reader and the duration?
- **The genres**: translate the names of LibriVox into French in the `.po`, or keep them as they
  are?
- **Gestures**: tilting changes chapters; tap to pause, or to close?
- **The timer**: is the "Stop at the end of each chapter" box enough, or is a stop after 30
  minutes needed, or only in the evening?
- **A power cut**: the book resumes at the start of the chapter (or at the last place said by
  nabd-rs), for want of a position. Keep the position every minute, guessed from the clock?
- **The name** of the service in the interface: "Audiobooks", "LibriVox", "Library"?
