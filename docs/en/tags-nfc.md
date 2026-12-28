**English** · [Français](../tags-nfc.md)

# NFC tags

An NFC tag put on the rabbit's nose triggers an action: say the weather, start a radio, play a
choreography, send the rabbit to sleep... The tag carries the number of its application, an
image and sometimes a piece of data (for example the shutdown mode). You configure it in the
**NFC tags** page of the web interface.

[Back to contents](README.md)

## Configuring a tag

1. In the **NFC tags** page, click **Configure tag**, then put the tag under the rabbit's nose when
   it turns red.
2. The page shows the tag's technology, its identifier (UID) and its state.
3. Choose the image and the application, then the application's settings if there are any.
4. Click **Write tag** and put the tag back under the red nose, until the confirmation
   message.

A tag that has just been written is not seen as a new tag: its action is not triggered while
you are configuring it. Take it away, then put it back to try it.

A **Radio** tag plays a radio of the list of the Services page, chosen in its settings (see
[Radios](radios.md)).

A tag whose target is missing (radio removed from the list, webhook without a URL, choreography
not saved, podcast removed or without an episode, audio book removed from the library) plays the failure sound, whatever its
application.

## Sharing a tag with the family (1.16)

A rabbit married in the [Warren](garenne.md) can send to a rabbit of its family what one of its
tags plays: a radio, a podcast, an audio book or a choreography. Read the tag: under its
settings, **Share with the family** asks **To which rabbit?**, then **Send** sends it to the
rabbit chosen (or to the whole family). Without a family, a note says to marry the rabbit first
in the Warren row (Services page).

The rabbit that receives it shows it at the top of its NFC tags page, in **Received from the
family**: **Put on a tag**, put a tag on its nose, and the rabbit remembers it (as
[a tag that cannot be written](#tags-that-cannot-be-written)); if that tag already starts
something else, the page asks first. The details are in [Sharing a tag](garenne.md#sharing-a-tag-116).

## The applications added by nabz

In addition to pynab's:

| Application | What the tag does | Setting |
|---|---|---|
| Choreography | Plays a saved choreography (see [Choreographies](choregraphies.md)). | The choreography |
| Shut down the rabbit | Shuts down or restarts the rabbit, cleanly. | "Shut down" or "Restart" |
| Audio book | Reads an audio book of LibriVox, where it was left (see [Audio books](livres-audio.md)). | The book, in the library |
| Podcast | Plays the latest episode of a podcast (see [Podcasts](podcasts.md)). | The podcast |

The "Shut down the rabbit" tag does the same as the buttons of the System page or
a triple click on the head button. It is not acted on during the minute following the start of
the services program (when the rabbit starts, or after an upgrade): a tag left on the nose
does not shut it down, nor make it restart in a loop. Wait at least ten seconds after shutdown
before unplugging the rabbit.

To find the right tag in the drawer, the **Shut the rabbit down with a tag** section, at the
bottom of the page, shows the "Shut down the rabbit" tags the rabbit remembers (see
[below](#tags-that-cannot-be-written)), for each one: its name if it has one, its picture and the
picture's name, the action (Shut down or Reboot) and its identifier. A written tag is not listed:
the rabbit keeps no copy of what it writes to a tag.

## Interactive books

A tag of the "Interactive books" application, put on the nose, makes the rabbit read the chosen
book, chapter after chapter. The rabbit remembers where it is (bookmark): a book left before its
end resumes, the next time, at the start of the chapter it was left in. It announces this with
pynab's "bookmark" introduction, a sound that exists only in French (otherwise, the usual
introduction). To start again from the first chapter, press the head button during this
announcement. A book read to the end starts again from the beginning the next time, and so does
a book left in its first chapter (no bookmark is kept at chapter 1) or a book that has changed
since (a bookmark beyond its last chapter is forgotten). The bookmark is kept per book and per
voice.

## Tags that cannot be written

Some tags cannot be written: locked, read-only, or of a model the rabbit can recognise but not
write. The page says so in their state: "Cannot be written". The rabbit can then **remember
them itself**, by their identifier:

1. Read the tag as usual: the page explains that it cannot be written, and still shows the
   image and the application.
2. Choose the application and its settings. Give it a **name** if you like (optional, 60
   characters at most), for example "blue key ring, hall drawer": the page shows it when the tag is
   read again, and in the "Shut the rabbit down with a tag" section. The name is only kept with the
   next step.
3. Click **Remember on the rabbit**. There is no need to put the tag back.

Every time the rabbit sees that tag, it acts as if the tag carried that application. The
**Remember on the rabbit** button is also for a writable tag that you prefer not to
write; what the rabbit remembers then takes precedence over what the tag contains. The page
shows "Remembered by the rabbit" in the state of such a tag, and the **Forget** button erases
it. The rabbit sees the remembered tag the same way when it is put down and when it is taken
away.

The rabbit remembers 200 tags at most. They are kept in
`/opt/nabz/donnees/nabtags/etat/tags.json`, with the rabbit's other data, which upgrades do not
touch (except, once, [moving the data](mise-a-jour.md#moving-the-data) after 0.1.3); a
remembered tag only works on that rabbit. The name of a tag stays on the rabbit, in a file of its
own (`tag-names.json`, beside `tags.json`): it is neither written to the log nor given to the
services, and it is deleted when the rabbit forgets the tag; the backup (`nabzctl backup`) keeps it
with the tag. If the rabbit goes back to 1.5, it keeps its remembered tags and ignores their names.
A written tag has no name: the rabbit keeps no copy of what it writes to a tag.

The technical details are in the `nabz-rs/nabtags` crate and in
[PROTOCOL.en.md](../../PROTOCOL.en.md) (`rfid_event` packets, `remembered` field).
