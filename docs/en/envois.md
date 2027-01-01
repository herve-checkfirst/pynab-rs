**English** · [Français](../envois.md)

# What the rabbit sends

What the rabbit sends by itself on the Internet, outside the house: first the count of the
rabbits (new in 1.20), in detail; then, in short, the other contacts of the rabbit with the
outside.

[Back to contents](README.md)

## Count the rabbits (1.20)

To know how many rabbits use nabz, a rabbit can send a small public message **once a day**. **It
does so only with your consent**: nothing goes, no connection is opened for it, until you answer
yes.

### The question, once

At the first visit of the interface after the upgrade to 1.20 (and on a new rabbit), a box at
the top of the **Rabbit** page asks: "Count this rabbit?", with two buttons, **Yes, count this
rabbit** and **No thanks**. An answer makes it go for good. Without an answer, it stays there,
blocking nothing, and the rabbit is not counted.

You can change your mind at any time: **System** page, section **Count the rabbits**, switch
**Count this rabbit among the nabz rabbits**. As long as nothing is chosen, the section says
"Not answered yet: the rabbit is not counted." The rabbit reads the answer again just before
each send: a no counts at once. A yes given during the day counts from that very day: as long
as the answer is not yes, the rabbit reads it again at an instant drawn at random in the rest
of the day.

Handing the rabbit over to someone else (**System** page, "Power" part, **Hand this rabbit
over…**) erases the answer: the rabbit will ask its new owner.

The answer is in the database of the rabbit: it is in the [backups](nabzctl.md) and comes back
with a restore.

### What goes, and when

With a yes, once a day, at an instant drawn at random in the day (in universal time, between a
minute after the start and two minutes before midnight), the rabbit sends this Nostr event to
the **first two public relays** of the Warren row (by default `nos.lol` and
`relay.primal.net`), **even if the Warren is off**:

```json
{
  "kind": 10937,
  "pubkey": "<public key of the day>",
  "created_at": <instant of the send, in seconds>,
  "tags": [["t", "nabz-census"], ["expiration", "<created_at + 15 days>"]],
  "content": "{\"v\":1,\"version\":\"1.20.0\",\"board\":\"zero-w\"}",
  "id": "…", "sig": "…"
}
```

- `version`: the version of nabz installed; `dev` for a trial program (a version that is not
  the one of `/opt/nabz/VERSION`).
- `board`: `zero-w` (Raspberry Pi Zero W), `zero-2-w` (Zero 2 W), otherwise `other`.
- **Nothing else**: not the name of the rabbit, nor yours, nor its town, nor its settings, nor
  its key of the Warren.
- The **key of the day** signs the event: it is drawn from the key of the rabbit and the date
  (HMAC-SHA256, keyed with the key of the rabbit, of the message `nabz census v1 `, final space
  included, followed by the date in universal time as YYYY-MM-DD: for instance
  `nabz census v1 2027-01-04`). It changes every day, and without the key of the rabbit, nobody
  ties it to the rabbit nor to the one of the day before.
- Kind 10937 is **replaceable**: a relay keeps one event per key, so one per rabbit and per day,
  even if the rabbit restarted and sent it again.
- The relays that handle expiration (NIP-40) delete it after 15 days.
- No public relay in the Warren row (all removed, or only a relay of the house): nothing goes.
- A relay down: the other one is enough. Neither: the rabbit tries again 20 to 60 minutes later,
  three sends at most in the day; otherwise, the day is lost.
- The send goes on **a connection of its own**, opened for it alone then closed: never the one
  of the Warren. The rabbit does not prove its key there, even if a relay asks (NIP-42), and
  resumes no TLS session there (which would tie it to another connection of the rabbit, of the
  Warren or of the day before).
- Nothing is written on the SD card.

### Who sees what

- **The relay that receives the send** sees the IP address of your home box and the time of
  the connection, as for anything sent on the Internet. If the IP address of the box does not
  change, it can link the days of one rabbit. If it also serves the Warren of the rabbit, it can
  bring both together by the IP address. The key of the day protects from the **readers** of the
  relays, not from the **operator** of the relay.
- **Whoever reads the relays** (the nabz project included) sees how many nabz rabbits are on
  each day, their versions and their boards. They link no rabbit from one day to the next, and
  see neither the IP address, nor the town, nor the wake-up time (the time of the send is drawn
  at random).
- **Your Internet provider** sees one encrypted connection a day, of a few hundred bytes, to a
  known Nostr relay.

The events are public, and their format is here: anyone can count too. Anyone can also make
fake counts: the figure is an order of magnitude, not an audit.

Two rabbits restored from the same backup have the same key: they count as one (the Warren
already works badly in that case).

**The figure on the website** (1.21): the home page of the [nabz
website](https://herve-checkfirst.github.io/pynab-rs/) says "At least N rabbits use nabz every day".
This figure is computed every day by the public repository (the website's workflow, with
`nabz-rs/paquet/compte-lapins.py`): the average of the rabbits counted over the last 7 complete days
(UTC), and nothing else. Each day counts the median of the relays that answer: a relay that made up
rabbits changes nothing as long as the others are more numerous. The website shows no event, no key,
neither version nor board, and the visitor of the website contacts no relay. As long as the average
is below 10 rabbits, the sentence does not appear.

## The other contacts of the rabbit

With nothing set, a new rabbit contacts:

| What | Where | When | What goes |
|---|---|---|---|
| Published versions of nabz | `api.github.com` | When the interface opens, once a day at most, and on **Check now** | Only the request |
| Internet address (System page, State section; `/etat` by Telegram or Nostr) | `stun.cloudflare.com` (STUN, UDP 3478) | When the System page opens, and when `/etat` is sent, once every 10 minutes at most for each (30 seconds after a failure); nothing in the background | Only the request; the service sees the address of the home box and sends it back. `/etat` gives the Internet address of the home box to every person allowed on the bot; the message goes through the servers of Telegram |
| Network time | The time servers of DietPi | Continuously | Only the request |
| Updates of the system | The repositories of Debian and DietPi | Once a day | Only the request |

Only if you set them up or use them:

| What | Where | When |
|---|---|---|
| Weather | `webservice.meteofrance.com` (the coordinates of the town) | Once the town is chosen in the Weather row (a new rabbit has none): every 5 minutes if the animation shows the weather or the rain, and for each forecast said |
| Air quality | `api.waqi.info` (the coordinates of the town of the weather) | Once the town of the weather is chosen: every hour except with "No visual animation", and on each request |
| [Warren](garenne.md) | Its Nostr relays (by default `nos.lol`, `relay.primal.net`, `nostr.mom`) | Continuously, Warren row on |
| [Telegram](telegram.md) | `api.telegram.org` | Continuously, with a bot registered |
| Mastodon | The instance chosen | Continuously, once the account is linked |
| [Messages](messages.md) | The message server chosen | Every minute, the rabbit enrolled |
| [Podcasts](podcasts.md) | The feeds followed | Every hour |
| [Radios](radios.md) | The stream of the radio | While listening |
| Find a radio | `iprd-org.github.io` (the IPRD directory) | After the first visit of the page, then once a month |
| [Audio books](livres-audio.md) | `librivox.org` (the catalogue), `archive.org` (the chapters) | Row on: the catalogue once a week; a chapter while listening |
| [What's this song?](morceau.md) | `amp.shazam.com` | On request; Shazam receives a fingerprint of the sound, not the sound |
| [MQTT](mqtt.md), [automations](automatisations.md), webhook and IFTTT tags | The address chosen (`maker.ifttt.com` for IFTTT) | At each event, or when the tag is laid |
| Upgrade of nabz | GitHub | On **Upgrade now**, or by the remote help |
| [Third-party applications](applications-tierces.md) | The address given, then what the application contacts | At the installation, then depending on the application |

The details of the protections (addresses refused, encrypted connections, tokens) are in the
[security model](dev/securite.md).
