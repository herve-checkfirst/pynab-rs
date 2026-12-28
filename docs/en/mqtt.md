**English** · [Français](../mqtt.md)

# MQTT and Home Assistant

The rabbit can join an MQTT broker, for example Home Assistant's Mosquitto. Home Assistant
then discovers it by itself, as a "Nabaztag" device: it shows its state, its button and its
NFC tags, and can drive it from a dashboard or an automation.

Without an MQTT broker, n8n, Node-RED or a webhook of Home Assistant receive the events of the
rabbit and send it the same commands by HTTP: see [Automations](automatisations.md).

[Back to contents](README.md)

## Setting up the connection

In the web interface, **Connections** page, **MQTT and Home Assistant** row:

| Setting | Purpose |
|---|---|
| Connect to the broker | The switch of the row, visible without opening it: turns the connection on or off, saved at once. |
| Broker, port | The broker's address and its port: 8883 with TLS, 1883 without. |
| TLS | Encrypts the connection (default). The broker's certificate is always checked. |
| CA of the broker | Optional: the certificate (PEM) of the authority that signed the broker's, for a broker with a home-made certificate. Otherwise, the usual authorities. |
| User, password | The rabbit's account on the broker. The password is never shown again; an empty field keeps it, unless you change the broker, port, TLS, authority or user: you then have to type it again. The "Forget the password" box erases it. |
| Topic | The root of the rabbit's topics; by default `nabz/<hostname>-<6 characters>` (for example `nabz/nabaztag-3f9a1c`), so that two rabbits with the same name do not get mixed up. |
| Allow the reboot by MQTT | Home Assistant's "Redémarrer" (Restart) button; off by default. |
| Discovery by Home Assistant | Publishes the device description, under the `homeassistant` prefix by default (64 characters at most). |

After **Save**, the rabbit applies these settings (it reconnects if they have changed;
saving another row does not cut the connection). Without TLS, towards a broker that is not on
the local network, the row warns that the password and the commands go in clear text.

On the broker side, give the rabbit its own user, and, if the broker allows it, limit its
rights to its topics (`nabz/...`) and to those of discovery (`homeassistant/...`). Also limit
who can write to `nabz/.../set`: Home Assistant only, preferably.

## In Home Assistant

With Home Assistant's MQTT integration, the device appears by itself, with:

| Entity | Type | What it does |
|---|---|---|
| État (State) | sensor | `idle`, `asleep`, `playing`... |
| Sommeil (Sleep) | switch | Puts the rabbit to sleep or wakes it up, whatever the schedule, until the next planned change; putting it to sleep also stops the music of a phone. |
| Oreille gauche, Oreille droite (Left ear, Right ear) | numbers 0 to 16 | Position the ears, when the rabbit is idle (neither asleep nor busy). |
| Chorégraphie (Choreography) | select | Plays a saved choreography (see [Choreographies](choregraphies.md)). |
| Podcast | select | Plays the latest episode of a podcast (see [Podcasts](podcasts.md)); only the podcasts that have an episode, and no select if none has one. The list is updated within 5 minutes, or at reconnection; if the database cannot be read for a while, the list stays as it was. |
| Tai chi, Humeur, Météo (Tai chi, Mood, Weather) | buttons | Like the Telegram commands. While the rabbit sleeps, these buttons, Choreography and Podcast do nothing: wake the rabbit first. |
| Redémarrer (Restart) | button | Restarts the rabbit; only if the MQTT row allows it. |
| Dire (Say) | text | Has the rabbit say a text, with the voice of the [message server](messages.md) (the rabbit must be enrolled on it). The texts are said one after the other, with those of the [people of the Warren](garenne.md#the-people-allowed-to-write-to-the-rabbit) and the weather of elsewhere: four at most wait for their turn (beyond, the text is not said), and a text that has waited for more than ten minutes is no longer said. |
| Bouton (Button) | event | `click`, `double_click`, `click_and_hold`. |
| Tag NFC (NFC tag) | event | A tag put on the nose: an identifier specific to this rabbit, derived from the tag's (never the tag's own identifier, nor its data), and its application. It serves as a trigger for automations. |

The device becomes "unavailable" when the rabbit disconnects (last will message). If Home
Assistant restarts, the rabbit sends it its description again.

## The topics

Under the root `B` (for example `nabz/nabaztag-3f9a1c`):

| Topic | Content |
|---|---|
| `B/availability` | `online` or `offline`, retained |
| `B/state` | the rabbit's state, retained |
| `B/sleep/state`, `B/ear_left/state`, `B/ear_right/state` | `ON`/`OFF`, positions, retained |
| `B/button/event`, `B/tag/event` | events in JSON, never retained |
| `B/<command>/set` | the commands |

The commands: `sleep` (`ON`, `OFF`), `ear_left` and `ear_right` (0 to 16), `choreography` (the
name of a choreography), `podcast` (the name of a podcast), `taichi`, `mood`, `weather` and
`reboot` (`PRESS` for all four), `say` (the text, 255 characters at most). For example:

```sh
mosquitto_pub -h broker -u … -P … -t nabz/nabaztag-3f9a1c/ear_left/set -m 10
mosquitto_pub -h broker -u … -P … -t nabz/nabaztag-3f9a1c/say/set -m "Le dîner est prêt !"
```

## Security

- The rabbit only listens to `B/<command>/set`. Anything else is ignored: an unknown command,
  an out-of-range value, a text that is too long. No message is passed as is to the
  hardware.
- A "retained" message is kept by the broker, which sends it again to every new subscriber. A
  command published that way runs once, when it is published; the broker replays it at every
  reconnection, and the rabbit then ignores it. Better not to retain commands.
- Reboot by MQTT is refused unless the MQTT row allows it.
- The connection starts from scratch every time: no command waits for the rabbit on the broker
  while it is off.

The technical details are in `nabz-rs/src/mqtt/`; the commands, shared with the address of the
[automations](automatisations.md), in `nabz-rs/src/control.rs`.
