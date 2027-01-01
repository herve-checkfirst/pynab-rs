**English** · [Français](../livres-audio.md)

# Audio books

The rabbit reads audio books of [LibriVox](https://librivox.org/): books of the public domain,
recorded by volunteers and given to everyone. Someone close chooses the books on the **Audio
books** page; then an NFC tag put on the nose starts a book where it was left, without a screen.

[Back to contents](README.md)

## Switching the service on

In the web interface, **Services** page, **News** category, **Audio books** row: switch on the
switch of the row. The service is off at first, because the rabbit then contacts two sites:

- **librivox.org**, to copy the list of the books, then update it once a week, and for the
  chapters of a book added to the library;
- **archive.org**, where the recordings are, to play the chapters.

No account is needed. Nothing about you or what you listen to is sent: the rabbit introduces
itself as "nabz", with the address of the project, so that LibriVox can reach it.

## The list of the books

Once the service is on, the rabbit copies the list of the books of LibriVox, in the background:
about ten minutes, one request every five seconds or more, as LibriVox asks. The row shows where
the copy is; you can close the page. Cut (the rabbit unplugged, the Wi-Fi lost), the copy
resumes where it stopped.

- **Languages of the books**: by default, the language of the rabbit's interface. Tick other
  languages in the row (French, English, German, Spanish, Italian, Portuguese, Japanese): the
  rabbit then copies the list again.
- **Then**, once a week, at a time drawn at random (never at midnight UTC), the rabbit only asks
  for the books added since the last copy.
- If LibriVox does not answer, the row says so and the rabbit tries again 15 minutes later. The
  rabbit keeps 100 MB free on its SD card.
- **The chapters** download while they play, and the next one at the end of the one playing: a
  short cut of the Wi-Fi goes unheard. The rabbit keeps at most two chapters (50 MB), never beyond
  the 100 MB free.

The search is done in this copy, on the rabbit: looking for a book sends nothing to LibriVox.

## Choosing a book

The **Choose books** button of the row opens the **Audio books** page.

- **Find a book**: type words of the title or of the author (accents and capitals do not
  matter), choose a language, a genre (LibriVox's names, in English) or a length if you want
  (short, less than 3 hours; a few hours, 3 to 10 hours; long, more than 10 hours), then
  **Search**. The books with the most of your words in their title come first, 20 a page.
- A book read by several readers shows several times, each version with its length.
- A title opens the book: author, language, length, number of chapters, genres, and a link to its
  page on LibriVox.
- **Add** (or **Add to the library**) puts the book in the library: the rabbit at once fetches
  the list of its chapters from LibriVox, and the names of its readers.

## The library

The **Library** section of the page shows the books added (100 at most), each with where it was
left ("Stopped at chapter 3 of 12, after 12 minutes."), its readers, and:

- **Listen**: the rabbit reads the book now, where it was left. Refused when the rabbit sleeps or
  is busy; the page says so.
- **Make a tag**: opens the NFC tags page, the book already chosen (see below).
- **Start again**: the next reading starts from the first chapter.
- **Remove**: after a confirmation, removes the book and where it was left.

A book removed from LibriVox stays in the library as long as its files can be reached. If a
chapter could not be played (its file out of reach, or the Wi-Fi lost for too long), the row of
the book says so; the next reading resumes where it stopped.

## Listening without a screen

- **One tag per book**: **NFC tags** page, application "Audio book", then the book (the **Make a
  tag** button of the library chooses it for you). Put on the nose, the tag has the book resume
  where it was left, five seconds before to hear the last words again. The rabbit announces it:
  "The Count of Monte Cristo, chapter 12, resuming". This sentence is said in its voice, prepared
  in advance by the [message server](messages.md), or without one by the rabbit itself, at
  night; while it is not ready, the rabbit plays the sound of the
  [interactive books](tags-nfc.md#interactive-books).
  Such a tag can be shared with a rabbit of the family: the other rabbit takes the book from its
  own catalogue (1.16: see [Sharing a tag](garenne.md#sharing-a-tag-116)).
- **The button of the head**: a press closes the book; its place is kept. A press while a resumed
  book is announced starts it again from the beginning.
- **The ears**: turning the left ear goes back to the previous chapter, the right ear goes to the
  next one.
- **The gestures**, if the board has an accelerometer (see [the
  gestures](interface-web.md#the-gestures)): tilt the rabbit to your right, facing it, to go to the
  next chapter; to your left to go back to the start of the chapter, or to the previous chapter if
  the chapter has just started (its first ten seconds). The recent boards have none: the ears are
  enough.
- **Sleep**: a book does not start while the rabbit sleeps. A book being read at bedtime is
  closed at its place (checked every minute), then the rabbit goes to sleep.
- **The timer**: tick **Stop at the end of each chapter** in the Audio books row. The rabbit then
  stops at the end of the chapter; the next time, it starts at the next chapter.
- A tag of a book no longer in the library, or whose chapters are not there yet, plays the
  failure sound, as when the service is off.

## Thanks

Thanks to the volunteers of LibriVox, who read these books and give them away. The names of the
readers of each book are on its page on LibriVox, and in the library.
