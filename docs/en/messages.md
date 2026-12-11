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

## Enrolling the rabbit

Enrolment is done once, with a one-time code given by the server administrator.

1. Ask the administrator for the server address and a code. The code looks like
   `NABZ-XXXX-XXXX-XXXX`.
2. In the web interface, **Services** page, **Messages** category, **Messages** row, fill in:
   - "Server": the server address, for example `https://messages.monlapin.example`;
   - "Code": the code you received;
   - "Rabbit name": the name under which the others will see it (60 characters at most).
3. Click **Enrol**.

The row then shows "Enrolled as ... on ...". The code is only used once: in exchange, the
rabbit receives a key of its own, kept in its database.

The address must start with `https://`: the rabbit's key travels to it at every check. Plain
`http://` is only accepted for a server on the local network. If the server refuses, the row
says so: "Enrolment refused: ...".

## Receiving messages

Once enrolled, the rabbit checks its messages at regular intervals: every 5 minutes by
default, adjustable in the row ("Check every (minutes)", from 1 to 1440), then **Save**.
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

### The latest messages

The row keeps track of the last ten messages received: the text, the sender ("from ...") and
the date. The three most recent are shown; the others are folded under "Older messages",
which opens with a click.

## Writing to a rabbit

From the Messages row, "Write to a rabbit" section:

1. "To": choose **All rabbits**, or a rabbit from the list (yours is marked "this
   rabbit");
2. "Tone": **Normal** (checked by default), **Cheerful** or **Calm** (see below);
3. write the message, 300 characters at most;
4. click **Send**.

The row answers: "Message sent. It will be said in a few minutes, once its voice is ready and
the rabbit has checked its messages." The delay depends on the time it takes to prepare the
speech on the server, then on the check interval of the recipient rabbit.

You can also write from Telegram, with the `/message` command: see [Telegram](telegram.md).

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

## Leaving the server

**Forget this server**, in the row, erases the enrolment (the row asks for confirmation with
a second click). The rabbit no longer checks for messages. To come back, a new code is needed.

## Troubleshooting

| Symptom | Lead |
|---|---|
| "Enrolment refused: ..." | Code already used, mistyped, or expired: ask for another one. |
| "Invalid server address" | The address must be `https://server-name`, with no path after it. |
| "Rabbit list unavailable: ..." | The server does not answer: try again later. |
| A message sent is not said. | Is the speech ready on the server? Is the recipient rabbit asleep? Look at the last check and its error in its Messages row. |

The service's code is in `nabz-rs/src/messages/` and `nabz-rs/src/voice.rs`, the row's in
`nabz-rs/nabweb-rs/src/pages/messages.rs`.
