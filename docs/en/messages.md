**English** · [Français](../messages.md)

# Messages

The Messages service has the rabbit read aloud the messages written for it: by you from the web
interface or Telegram, by other rabbits, or by the server administrator. Messages go through a
**message server**, which turns them into speech with a neutral synthetic voice; the rabbit
fetches them from it regularly.

[Back to contents](README.md)

## The message server

The message server is a separate service, run by an administrator; its code is in the
[nabz-voix](../../nabz-voix/README.en.md) folder of this repository (Docker, Piper speech
synthesis). It knows the enrolled rabbits, receives the texts, prepares the speech, and keeps
it until the recipient rabbit comes to fetch it. Several rabbits enrolled on the same server
can write to each other.

The server is also used for [Birthdays](anniversaires.md): it prepares the wish the rabbit
says before singing.

**Without a server** (since 1.23), the rabbit speaks all the same: it prepares its voices
itself, with its own voice, the same as the server's, downloaded once. It does the same when its
server has not answered for 6 hours. It is slow, a few minutes a sentence: so it prepares its
voices in advance, most of them at night, and at once the urgent voices (a message written to
this rabbit, a voice due within 48 hours). They are the same voices as with a server: birthday
wishes, scheduled messages, resumptions of the audio books, phrases of the welcome and of the
room (see [The rabbit's own voice, without a server](sons.md#the-rabbits-own-voice-without-a-server)).
What must be said at once stays with the server only: the messages to other rabbits, those sent
by Telegram, Nostr or MQTT, the answer of the recognition of songs. The System page says who
prepares the voices, line "Rabbit's voice": "prepared by the message server", "prepared by the
rabbit", "downloading (40%)", "not downloaded yet: the rabbit will download it as soon as it is
online" or "one part is still missing: the rabbit will install it by itself as soon as it is
online". With a server enrolled that answers, nothing changes: it prepares the voices.

## Enrolling the rabbit

Enrolment is done once, with a one-time code given by the server administrator.

1. Ask the administrator for the server address and a code. The code looks like
   `NABZ-XXXX-XXXX-XXXX`.
2. In the web interface, **Services** page, **Messages** category, **Messages** row, fill in:
   - "Server": the server address, for example `https://messages.monlapin.example`;
   - "Code": the code you received;
   - "Rabbit name": the name under which the others will see it (60 characters at most).
3. Click **Enrol**.

The row then shows "Enrolled as ... on ..." (its summary, row closed, becomes "Write, schedule,
messages received"). The code is only used once: in exchange, the rabbit receives a key of its
own, kept in its database.

The address must start with `https://`: the rabbit's key travels to it at every check. Plain
`http://` is only accepted for a server on the local network. If the server refuses, the row
says so just above the **Enrol** button: "Enrolment refused by the message server. Check the code
(it is used only once), or ask the administrator for a new one."; if it does not answer:
"Enrolment failed: the message server does not answer. ...". The technical detail (HTTP code,
message of the server) goes to the log of nabweb-rs, not to the page.

## Receiving messages

Once enrolled, the rabbit checks its messages at regular intervals: every minute by
default, adjustable in the row ("Check every (minutes)", from 1 to 1440), then **Save**;
less often when the server has a [doorbell](#the-doorbell).
**Check now** checks right away. The row shows the last check ("Last check: ...") and, if
there was one, the error encountered.

At each check, the rabbit downloads the ready messages and says them, each framed by a
"breath" picked at random among twelve, the same before and after the message. Then it
confirms to the server that the message has been delivered.

- **The rabbit is asleep?** The message waits for it to wake up, one day at most.
- **A message is never said twice**, even if the server could not be reached when delivery
  was confirmed.
- **Twenty messages at most per check**; the next ones come at the following check.
- **The sound files are deleted** from the rabbit after two days.

### The texts said on demand

The rabbit also has the server voice texts that are not messages: those received by [MQTT](mqtt.md),
those a [person of the Warren](garenne.md#the-people-allowed-to-write-to-the-rabbit) writes to the
rabbit, and the weather elsewhere (on [Telegram](telegram.md) or by Nostr). They all go through the
same queue and are said one after the other:

- **four texts at most wait for their turn**; beyond, the text is not said, and the answer says
  so: "Le lapin en dit déjà d'autres : réessaie dans un moment." (MQTT has no answer);
- **a text that has waited for more than ten minutes is no longer said**: so late, it would come
  out of the blue;
- **the voice of a text is waited for five minutes at most** (a long text on a slow server needs
  two);
- a person of the Warren has **five texts an hour** said at most (texts, weather said and voice
  messages together); beyond, the answer is "Trop de messages vocaux pour l'instant, réessaie plus
  tard."

### The doorbell

If the message server has a **doorbell**, it tells the rabbit as soon as a message for it is
ready, and the rabbit checks at once, without waiting for the next check: the message is said a
few seconds after its voice is prepared. Nothing to set: the rabbit uses it by itself when its
server offers it. The regular check goes on, as a fallback (a lost ring only costs the wait for
the next check).

- The rabbit asks at start-up, then once a day; it then gives the server its Nostr public key
  (the one of the [Warren](garenne.md)) and receives the server's key and one or two
  [Nostr](nostr.md) relays, on which it listens.
- A ring says nothing but "go and look": it is empty, and the rabbit checks that it does come
  from the server's key and that it is for the rabbit. The rabbit then checks its messages as
  usual, with the token received at enrolment: a fake ring would only cause one more check. The
  rabbit checks at most once every 5 seconds.
- The doorbell also serves the texts the server voices for the rabbit (MQTT, a text written to
  the rabbit by a person on Nostr, weather elsewhere): the rabbit looks every 5 seconds whether
  the voice of a text is ready, and at once on a ring.
- **While the doorbell works, the regular check is only a fallback**: at most once every 15
  minutes (or at the interval of the row, if longer), as the row recalls under "Check every
  (minutes)". The rabbit goes back to the interval of the row when no relay of the doorbell is
  reached, after a check in error (the voice of a message not there yet, the server
  unreachable), or when a regular check finds a message the doorbell did not announce (a relay
  the server no longer reaches); it spaces out again at the next ring.
- At each connection to a relay of the doorbell (at start-up, or when the relay comes back),
  the rabbit checks once, at most once a minute: the rings lost while it was away are caught
  up.
- A ring that is old, replayed (the same one through two relays), badly signed, from another
  author, for another rabbit, or not empty, is set aside without a check. Two rings for the
  same message do not have it said twice. The log never gives a key nor a text.
- A server without a doorbell (older, or that did not enable it): the rabbit only checks, with
  no error shown.

**What the server sees**: the rabbit's Nostr public key, the same as the one of its Warren; the
server can therefore recognise the rabbit on the Warren's relays. **What the doorbell's relays
see**: the server's key, the rabbit's, and the time of each ring (so the time a message is
prepared for it), never the text nor the sender.

### The latest messages

The row keeps track of the last ten messages received: the text, the sender ("from ...") and
the date. The three most recent are shown; the others are folded under "Older messages",
which opens with a click.

Each message has its **Remove** button, and **Remove all**, under the list, removes all those
that were shown (the older ones, beyond the ten, included); a message arrived meanwhile stays. A
question asks to confirm first. The message leaves the list for good, but the rabbit keeps track
of its number, so as never to say it again if the server offers it once more. Its sound stays in
the rabbit up to two days after it was received, then nabz deletes it by itself, as before.

## Writing to a rabbit

From the Messages row, "Write to a rabbit" section:

1. "Message": write the message, 300 characters at most (the counter says "0 / 300
   characters"; a line break counts as one character);
2. "To": choose a rabbit from the list (yours is marked "this rabbit"), or **All rabbits**,
   last. No rabbit is chosen in advance: the list says "Choose a rabbit" until you choose;
3. "Tone": **Normal** (checked by default), **Cheerful** or **Calm** (see below);
4. click **Send now**.

The answer shows just above the button, and the page scrolls to it: "Message sent to Pom. It
will be said in a few minutes." The delay depends on the time it takes to prepare the speech on
the server, then on the check interval of the recipient rabbit.

- **All rabbits**: a message to all cannot be taken back. The row first asks "Send this message
  to all the rabbits of the server?", then recalls "For a single rabbit, choose it in the “To”
  list.". The message only goes with the **Send to all the rabbits** button; **Do not send**
  gives up (the row is loaded again, the text is not kept). For a single rabbit, choose it in
  the list and click **Send now** again.
- **A refusal keeps what is written**: the text, the recipient and the tone stay in the form.
  The refusals: "Write the message the rabbit must say.", "The message is too long: 300
  characters at most.", "Choose a rabbit in the “To” list." (no
  rabbit chosen, or a rabbit no longer on the server), "The message server does not answer.
  Check the rabbit's Internet connection, then try again in a few minutes.", "The message server
  refused the message. Try again later.".
- **The list of rabbits does not come** (server unreachable): instead of the form, the row says
  "Rabbit list unavailable: the message server does not answer. Try again later.", with a **Try
  again** button. If it happened while sending, the answer to the sending stays above, and the
  text that did not go is shown after "Not sent:", to copy it.

You can also write from Telegram, with the `/message` command: see [Telegram](telegram.md).

### Without a server: writing to my rabbit

Without a message server, the row (summary "Write, schedule, with the rabbit's own voice")
offers "Write to my rabbit", first: the same form, without the "To" list, as the message is for
this rabbit only. The same when the server has not answered for 6 hours: the rabbit then
prepares the voices itself. Write the message, choose the tone, then **Send to the rabbit**. The
answer says when it will speak: "The rabbit got the message. It will say it in about 10
minutes." The time counts the preparing of the voice of the message (about six minutes for 100
characters, more in the calm tone: the answer then says 10 minutes) and that of the urgent
voices still waiting (the messages written before, those scheduled within 48 hours), each text
once, rounded up to 5 minutes. It is an estimate: a voice being prepared already is not counted.
If the voice of this text is ready already (the same text, in the same tone, said before), the
answer says "It will say it in a moment.". If the rabbit sleeps at that time, the answer adds the
time of its wake-up, when it will say it. A text without a letter or a digit ("...", an emoji
alone) is refused: "Write words or numbers: the rabbit cannot say signs alone."

The message shows in the list of the scheduled messages, with "As soon as its voice is ready" in
place of the time, and "The rabbit prepares the voice itself…" while it is not ready. It is
deleted as the others. If the wait goes beyond twice the expected time, the line says "Longer
than expected: the rabbit has not finished preparing its voice yet.". A voice not ready after
24 hours (no Internet to download the rabbit's voice, for example): the message is not said, and
the line says so, "Not said: the rabbit could not prepare its voice.", for one more day, then it
goes. Then look at the line "Rabbit's voice" of the System page, or write a shorter text.

While the rabbit's voice is not there, the form is replaced by the reason, for example
"Rabbit's voice: downloading (40 %). Once it is ready, you can write to your rabbit here." The
server stays possible, further down in the row ("Message server"): with it, the rabbit speaks at
once, and you can write to other rabbits.

### The tone of the message

Each message is written in one of these three tones:

| Tone | How the message is said |
|---|---|
| Normal | As usual. This is the default tone. |
| Cheerful | In a more cheerful tone, if the message server allows it. |
| Calm | In a calmer tone, if the message server allows it. |

A message server that cannot vary the tone says the message normally. The rabbit only tells
the server the tone when it is not normal: a normal message therefore also goes through an
older server, which does not know about tones. An unknown tone (form modified by hand) is
refused by the row: "Unknown tone.", and nothing is sent. The tone can also be chosen from
Telegram.

## Having a message said later

The rabbit can say a message at a date and time chosen in advance: a reminder, a "good night",
a "merry Christmas" at midnight. In the Messages row, section "Have this rabbit say it later":

1. "Message": write the message, 300 characters at most;
2. "Date and time": the day and the time, in the rabbit's time (the one of the Clock row);
3. "Tone": **Normal**, **Cheerful** or **Calm**, as for a message written to a rabbit;
4. click **Schedule**.

The answer shows just above the button: "Scheduled: the rabbit will say it on Saturday
19 December, 09:00." The message joins the list above the form, with its origin ("From this
page"), its tone and the state of its voice. A refusal keeps the text, date, time and tone
typed. A message cannot be changed: delete it (**Delete**; a window asks "Delete this scheduled
message?" and adds "The rabbit will not say it.") and schedule another one.

The voice of the message is **prepared in advance** by the message server (or by the rabbit
itself, see below), in the minutes that follow (longer if the rabbit prepares many others: birthday wishes, phrases of the welcome). At
the chosen time, the rabbit no longer needs the server: it says the message even without a
network, as long as it knows the time (see below the rabbit restarted without the Internet). The
list shows "Voice ready", "Voice in preparation…", "The rabbit prepares the voice itself…"
(when the rabbit prepares the voices) or "Voice not ready yet" (the rabbit's voice is not there
yet).

- **The rabbit is asleep?** It says the message when it wakes up, if it wakes up the same day.
  The answer warns about it, from the times of the Clock row: "Careful: at that time the rabbit
  sleeps; it will say it when it wakes up, at 07:00.". If it only wakes up the next day, the
  message would never be said: it is refused, what was typed stays in the form, and the answer
  gives the waking hours of that day: "At that time the rabbit sleeps until the next day: it
  could not say this message. Choose a time between 07:00 and 22:00.". A forced sleep or wake-up
  (NFC tag, `/dormir`) does not count: it only lasts until the next time of the clock. On the
  night of the change to summer time, a wake-up set at 02:30 (a time that does not exist) comes
  at 03:00.
- **The voice is not ready at the chosen time** (server unreachable since the message was
  scheduled): the rabbit rings a chime and moves its ears and lights, to show it had something
  to say. The day before (and at the earliest one hour after scheduling), the list warns: "Not
  ready yet: if it is still missing at that time, the rabbit only rings a chime. Check that the
  rabbit is connected to the Internet."
- **A message is never said twice**, even if the rabbit's clock goes back or if it restarts
  while saying it (it is marked said just before).
- **The rabbit is off at the chosen time**: switched on again the same day, it says the message
  at once; switched on another day, it forgets it without a word. Messages said leave the list
  at once, and the database the next day.
- **The rabbit restarted without the Internet** does not know the time (it has no battery): it
  says nothing until it has the time again, then says those of the day it missed.
- **Change of time**: a time that does not exist (02:30 on the night clocks go forward) becomes
  the time after it (03:30); a time that comes twice (the night clocks go back) is the first.
- **Twenty messages wait at most** ("20 messages wait already: delete one to schedule
  another."), wherever they come from, ten at most for each Telegram account or person of the
  Warren; no more than a year ahead; never in the past ("This time has already passed: choose a
  later time, or another day.").
- **Without a message server**, the rabbit prepares the voice itself, once its own is
  downloaded: within minutes for a message of the next two days, at night for a later one. While
  the rabbit's voice is not there, the form is greyed out and the row says why, for example
  "Rabbit's voice: downloading (40%). The rabbit will speak once it is ready.". The messages
  already scheduled stay in the list. From Telegram or Nostr, a server is still needed.

You can also schedule one from [Telegram](telegram.md#having-a-message-said-later-18) or by
Nostr ([Warren](garenne.md#the-people-allowed-to-write-to-the-rabbit)), with
`/programmer demain 9h texte`; the person is warned there the day before if the voice is not
ready.

This message is for **this rabbit only**, as the note under the title recalls (with a server):
for another
rabbit, use "Write to a rabbit" at the right time; having another rabbit of the Warren say one
will come in a later version. **What the server sees**: the text and the tone of the message,
when it prepares its voice (its administrator can see them for seven days), never the time the
rabbit will say it.

## Leaving the server

**Forget this server**, in the row, erases the enrolment (a window asks for confirmation). The
rabbit no longer checks for messages. To come back, a new code is needed.

## Troubleshooting

| Symptom | Lead |
|---|---|
| "Enrolment refused by the message server..." | Code already used, mistyped, or expired: ask for another one. The detail is in the log of nabweb-rs. |
| "Invalid server address" | The address must be `https://server-name`, with no path after it. |
| "Rabbit list unavailable: ..." | The server does not answer, or refuses: try again later (**Try again** button); if it happens again, ask its administrator. The detail is in the log of nabweb-rs. |
| A message sent is not said. | Is the speech ready on the server? Is the recipient rabbit asleep? Look at the last check and its error in its Messages row. |
| A scheduled message is only a chime. | Its voice was not ready: did the message server answer since it was scheduled? Look at the last check and its error. |
| Without a server, the rabbit takes long to speak. | That is normal: it prepares its voice itself, slowly (a few minutes a sentence on a Pi Zero W), one message after the other. The answer of "Write to my rabbit" gives the time. With a message server, it speaks at once. |
| "Rabbit's voice: not downloaded yet…" or "downloading…" | The rabbit downloads its voice once, from the Internet, and tries again by itself every hour: wait. If nothing moves, check that it is connected to the Internet. The System page, line "Rabbit's voice", follows the download (reload the page to see the percentage move). |
| "one part is still missing: the rabbit will install it by itself as soon as it is online" | The espeak-ng program is missing: it gives the rabbit the pronunciation of the words. The rabbit installs it and tries again by itself, with the Internet: nothing to do, but check that it is connected to the Internet. |
| "Not said: the rabbit could not prepare its voice." | The voice of this message was not ready after 24 hours. Look at the line "Rabbit's voice" of the System page; try again with a shorter text. The line goes the next day (or **Delete**). |
| A message is said only at the next check. | The server has no doorbell, or its relays cannot be reached: the nabz log says "messages: doorbell on" when the rabbit listens to it, and "messages: a message came without a ring" when a check found a message the doorbell did not announce. **Check now** brings it at once. |

The service's code is in `nabz-rs/src/messages/` (the doorbell: `doorbell.rs`) and
`nabz-rs/src/voice.rs`, the scheduled messages' in `nabz-rs/src/scheduled/`, the row's in
`nabz-rs/nabweb-rs/src/pages/messages.rs` and `scheduled.rs`.
