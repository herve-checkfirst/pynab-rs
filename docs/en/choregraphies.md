**English** · [Français](../choregraphies.md)

# Choreographies

The "Choreographies" page of the web interface is for composing a dance of the rabbit's lights
and ears: you first watch it in the page, on a drawn rabbit, then you have the real rabbit
play it.

[Back to contents](README.md)

## The page

It is in the interface menu, between "NFC tags" and "Connections". It shows:

- a colour **palette**, with "Other colour" to choose any colour, "off" and
  "Unchanged";
- the **length of a tick**, in milliseconds (from 10 to 2550, in steps of 10; 100 by default);
- the **timeline**: one column per step, one row per LED (nose, left, centre, right, bottom),
  one per ear, and the length of the step in ticks;
- on the right, the **drawn rabbit** and the buttons "Preview here", "Play on the rabbit" and
  "Stop".

The total length is shown next to the length of a tick; it turns red beyond
5 minutes.

![The Composition part of the page: the colour palette, the length of a tick and the total length, the timeline of the steps with the coloured LEDs, the ears and the ticks of each step; on the right the drawn rabbit and the buttons Preview here, Play on the rabbit and Stop.](../images/choregraphie-editeur-en-1.11.png)

## Composing

1. Choose a colour in the palette, then click the cells of the LEDs to light. The colour "off"
   turns the LED off; "Unchanged" clears the cell: the LED then keeps its state from the
   previous step.
2. For an ear, choose a position from 0 to 16 (0: ear raised, pointing up; a full turn has
   17 positions), and the direction of movement: "forward" or "backward".
   The dash leaves the ear where it is.
3. Set the length of each step, in ticks (from 1 to 255).
4. Above each column, four buttons: move the step left or right, duplicate it ("+"), delete it
   ("×"). "Add a step" adds an empty one at the end.
   "Start again", then "Erase everything?", goes back to a single empty step.
   "At random" makes up a choreography: 8 to 16 steps, 5 to 15 seconds, in 2 or 3 colours that
   go together; click again for another one. If the current choreography was edited,
   "Replace?" asks first. The title and the name are emptied, so that a saved choreography is
   never overwritten by mistake.

Whatever a step does not set stays as it was in the previous step: an empty step is a pause.

The current choreography is kept by the browser: you find it again when you come back to the
page, in the same browser. To keep it on the rabbit, save it (see "My
choreographies").

## Watch, then play

- **Preview here** plays the choreography on the drawn rabbit; the current column is
  highlighted. Each ear takes about four seconds to make a full turn. From upright, the tip
  moves towards you when you select **forward**. An ear keeps moving across steps until it
  reaches its target or gets a new command. A new move starts from the current position.
  At the end, the ears turn back to upright. With reduced motion enabled, the ears go straight
  to each position. The preview starts with the LEDs off and the ears raised. The real rabbit
  starts from its current state.
  To preview a full turn from upright, set the ear to **10**, then **0** in the same
  direction. At 100 ms per tick, give each step 20 ticks (two seconds).
- **Play on the rabbit** sends it to the rabbit, which plays it at once; the drawing follows
  it at the same time. The rabbit must be idle: if it is asleep, or busy (an announcement, the
  radio...), the page says so, and you just need to try again later.
- **Stop** interrupts both.

<img src="../images/choregraphie-apercu-en-1.11.png" width="180" alt="The drawn rabbit during the preview, its LEDs lit in the colours of the choreography.">

At the end, the rabbit returns to its usual state by itself: the ears go back to their
position and the LEDs to their animation (weather, air quality...).

## My choreographies

The second section of the page keeps choreographies on the rabbit.

- **Save**: give a title (from 1 to 60 characters); the name for the services fills itself in
  from the title ("Fête de Noël" gives `fete-de-noel`), and can be
  changed: from 1 to 40 unaccented lowercase letters, digits, `-` or `_`, starting with a
  letter or a digit. If the name already exists, the button becomes "Replace". The title
  cannot contain invisible characters (writing direction marks, zero-width spaces).
- **The list**, sorted by title, shows for each choreography its title, its name for the
  services (`nabchor/<name>.chor`) and its length, with four actions:
  - "Open" puts it back in the timeline, in place of the current choreography, to watch it,
    play it or modify it;
  - "Rename" asks for the new name; a name already taken is refused; the moments and NFC tags
    that used it follow;
  - "Download" gives the `.chor` file, in the pynab choreography format;
  - "Delete", then "Delete?" to confirm; the moments that used it go back to their usual
    choreography, and the NFC tags that played it no longer play anything (to be rewritten
    with another one).

The rabbit keeps at most 100 choreographies. They are in
`/opt/nabz/donnees/nabchor/choreographies/nabchor/`: for each one, the `.chor` file that the
rabbit plays, its looping version in `boucle/`, and a `.json` file (the title and the timeline)
to reopen it in the page. The choices of the next section and of the NFC tags (200 at most) are in
`/opt/nabz/donnees/nabchor/etat/usages.json`. nabz upgrades do not touch them. Each file is
written alongside, forced to the SD card, then renamed: a power cut leaves the old one or the
new one, never a half-written file. If `usages.json` becomes unreadable, the page says so and no
longer writes anything over it, so as not to lose the choices.

## When the rabbit dances

The third section chooses, for each moment, a saved choreography, or keeps the service's usual
choreography:

| Moment | With a sound | Usually |
|---|---|---|
| Messages read aloud | yes | random lights |
| Birthdays | yes | random lights |
| Chime of the hour | yes | random lights |
| Waking up, going to sleep | yes | random lights |
| Moods (surprises) | yes | random lights |
| Tai chi | no | pynab's tai chi |

With a sound, the choreography loops until the end of the sound: a two-second choreography
thus accompanies a whole message. It only covers the main sound: for a message or a mood, the
breaths before and after keep their usual lights. The tai chi, without sound, plays it once.
The choice applies from the next moment on, without restarting, in the page as in Telegram
(`/taichi`, `/humeur`); a deleted choreography gives the usual one back, and a renamed
choreography keeps its moments.

Three other ways to have it played:

- **an NFC tag**: in the **NFC tags** page, put a tag down, choose the application "Choreography",
  then the choreography, and write the tag. The rabbit plays it every time it sees that tag.
  Such a tag can be shared with a rabbit of the family (1.16: see
  [Sharing a tag](garenne.md#sharing-a-tag-116));
- **Telegram**: `/danse` offers the saved choreographies, one button each (see
  [Telegram](telegram.md));
- **Home Assistant**: the "Chorégraphie" list of the Nabaztag device (see [MQTT](mqtt.md)).

## Limits

| What | Limit |
|---|---|
| Steps | from 1 to 500 |
| Length of a step | from 1 to 255 ticks |
| Length of a tick | from 10 to 2550 ms, in steps of 10 ms |
| Total length | 5 minutes at most |
| Position of an ear | from 0 to 16 |
| Saved choreographies | 100 at most |
| Title | from 1 to 60 characters |
| "Choreography" NFC tags | 200 at most |

## Technical side

The page sends the model (the length of a tick and the steps, in JSON) to `nabweb-rs`, which
checks it and translates it into pynab's binary choreography format ("MTL" format: tempo, LEDs,
ears), then passes it to `nabd-rs` in a command. The looping version ends with an unconditional
jump to the first step (code 18 of the format). The model, its encoding and everything that
`nabweb-rs` (which writes) and `nabz` (which reads) must understand the same way (names,
moments, paths, `usages.json`) are in a small shared library, `nabz-rs/nabchor`. The services
read `usages.json` at play time (`nabz-rs/src/choreographies.rs`); "Choreography" NFC tags carry
application number 14, specific to nabz. Only the `choreographies/nabchor` and `etat` folders
belong to the web service: `nabd-rs`, which runs as root, looks for each sound and each
choreography in all the folders of `/opt/nabz/donnees`, and does not follow a link that leads
out of it there. The details are in
[nabz-rs/nabweb-rs/README.en.md](../../nabz-rs/nabweb-rs/README.en.md) ("Choreographies").
