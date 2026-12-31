**English** · [Français](../automatisations.md)

# Automations (n8n, Node-RED, Home Assistant, Make…)

The rabbit works with an automation tool, both ways:

- **from the rabbit to the automation**: it sends what happens (a press on the head, an NFC tag,
  a gesture, a return home, an alert of the room, falling asleep and waking up);
- **from the automation to the rabbit**: the automation drives it, with the same commands as
  [MQTT](mqtt.md) (sleep, ears, choreography, podcast, tai chi, mood, weather, say a text, reboot
  if you allow it).

No MQTT broker needed: one web address on each side is enough. The examples are for
[n8n](https://n8n.io), but any tool that can receive and send an HTTP request will do (Node-RED,
the webhooks of Home Assistant, Make, Zapier, a small script…).

[Back to contents](README.md)

## Step by step with n8n

1. In n8n, import [n8n/appui-sur-la-tete.json](../n8n/appui-sur-la-tete.json) (**Workflows**,
   **Import from File**), or make a **Webhook** node and set its method (**HTTP Method**) to
   **POST**.
2. Open the **Webhook** node (in the example: **Événement du lapin**) and copy its
   **Production URL** address.
3. In the interface of the rabbit, **Connections** page, **Automations** row: turn on the switch
   of the row, paste the address in **Address where the rabbit sends its events (webhook)**, then
   click **Save**.
4. The rabbit shows the **secret** once: click **Copy** and paste it in n8n, in place of
   `COLLEZ_ICI_LE_SECRET_DU_LAPIN` (**Crypto** node, in the example: **Signature attendue**).
5. In n8n, **activate** the workflow (**Active** switch): without it, the production address does
   not answer.
6. Try it: press the head of the rabbit; an execution appears in **Executions** in n8n.

For n8n to drive the rabbit: turn on **Let the automation drive the rabbit**, **Save**, copy the
**token** shown once, and paste it in place of `COLLEZ_ICI_LE_JETON_DU_LAPIN` in
[n8n/annoncer-un-e-mail.json](../n8n/annoncer-un-e-mail.json).

## Setting the row

In the web interface, **Connections** page, **Automations** row:

| Setting | Role |
|---|---|
| Link the rabbit to an automation | The switch of the row, visible without opening it: without it, the rabbit sends nothing and refuses every command. Saving a new address, or turning on **Let the automation drive the rabbit**, turns it on too. |
| Address where the rabbit sends its events (webhook) | The address the automation gives (in n8n: the **Webhook** node, method POST, its "Production URL"). Empty: the rabbit sends nothing. |
| Secret (proves that the sends come from the rabbit) | Made by the rabbit when you save an address, **shown once**: copy it into the automation. **New secret** replaces it at once. |
| Last send | When the rabbit last sent an event, and what became of it: received by the automation, refused (it answered with an error), address unreachable, or no answer in time; a failed send is shown as a warning. Shown once there is an address. |
| Send a test | Saves the row, then sends a `test` event at once and says what became of it: received, or why not (the address unreachable, the error returned, with its code, no answer within 5 seconds). Refused while the row is off or without an address. |
| Let the automation drive the rabbit | Off at first: the address of the rabbit then refuses every command. |
| Address to call | The address of the rabbit for the commands, for example `http://nabaztag.local/api/command`. |
| Token | Made by the rabbit when you turn on **Let the automation drive the rabbit**, **shown once**: copy it into the automation. **New token** replaces it at once: the old one no longer works. |
| Allow the reboot by the automation | The `reboot` command; refused at first. |

The rabbit does not keep the token itself, only its fingerprint (SHA-256): a lost token cannot
be found again, you make a new one. The secret is kept (the rabbit needs it to sign), but never
shown again. An `http://` address to a server that is not on the local network shows a warning:
the events go there in clear text.

## From the rabbit to the automation

At each event, the rabbit sends a `POST` of JSON to the address of the webhook:

```json
{"event":"button","id":"3f9c0a7d12e45b68","rabbit":"nabaztag","time":1798380000,"value":"click"}
```

The body is written as it is: the keys in alphabetical order, without spaces.

| `event` | `value` | When |
|---|---|---|
| `button` | `click`, `double_click`, `click_and_hold` | A press on the head. |
| `tag` | the identifier of the tag | An NFC tag put on the nose; `app` says its application (`nabradio`…). The identifier belongs to this rabbit, the same as on MQTT: never the one of the tag itself, nor its data. |
| `gesture` | `tilt_left`, `tilt_right`, `tilt_forward`, `tilt_back`, `tap`, `double_tap` | A gesture (see [Web interface](interface-web.md#the-gestures)). The rabbit also does the action chosen for that gesture. |
| `welcome_home` | — | Somebody comes home after the absence set in the [Welcome home](accueil.md) row, quiet hours included (the automation chooses what to do then). Neither the phone nor the person is told. |
| `room_alert` | `too_dry`, `too_humid` | The room says an alert (if the alerts are on, see [Web interface](interface-web.md#the-room)). |
| `asleep`, `awake` | — | The rabbit falls asleep, or wakes up. |
| `test` | — | The button **Send a test** of the row. |

`id` is drawn at random for each event (16 hexadecimal digits), `rabbit` is the name of the
rabbit on the network, `time` the time of the sending (seconds since 1970, UTC).

The rabbit sends each event **once**, within 5 seconds, never again; at most 8 wait for their
turn, the next ones are lost. A slow or stopped automation therefore holds nothing up on the
rabbit. The address cannot be the rabbit itself (`localhost`, `127.0.0.1`, its address on the
home network, a link-local address such as `169.254.…`), and the rabbit does not follow
redirections. The log of the rabbit says only the name of the server and its answer,
never the event.

### Checking the signature

Each sending carries two headers:

- `X-Nabz-Timestamp`: the time of the sending, in seconds (the same as `time`);
- `X-Nabz-Signature`: `sha256=` followed by the HMAC-SHA256, in hexadecimal, of
  `<X-Nabz-Timestamp>.<body>` (the time, a dot, the body as it arrived), keyed with the secret of
  the row.

The automation computes the same HMAC and refuses the sending if it differs (it does not come from
the rabbit, or was changed), or if the time is more than 5 minutes away from its own: it thus
refuses a sending replayed more than 5 minutes later. To drop a quicker duplicate too, it keeps
the `id`s of the last 5 minutes. The rabbit has no battery clock: just after it starts, before it
finds the time on the Internet, its time can be wrong, and the automation then refuses its
sendings. For example, in Python:

```python
import hashlib, hmac, time

def from_the_rabbit(secret: str, timestamp: str, signature: str, body: bytes) -> bool:
    expected = "sha256=" + hmac.new(secret.encode(), timestamp.encode() + b"." + body,
                                    hashlib.sha256).hexdigest()
    return hmac.compare_digest(expected, signature) and abs(time.time() - int(timestamp)) <= 300
```

The signature covers the body as it arrived. In n8n, the **Crypto** node (action *Hmac*, type
*SHA256*, encoding *hex*) computes the HMAC of
`{{ $json.headers['x-nabz-timestamp'] + '.' + JSON.stringify($json.body) }}`: n8n has already read
the JSON, and `JSON.stringify` writes it again. The body of the rabbit (sorted keys, no spaces,
texts and whole numbers only) comes out identical today, which a test of nabz checks. Not to
depend on it, the **Raw Body** option of the **Webhook** node gives the body as it is. The example
below compares the signatures in an **If** node: not in constant time, a low risk on the home
network.

## From the automation to the rabbit

Once **Let the automation drive the rabbit** is on, the automation sends a `POST` to the address
to call, with the token:

```sh
curl -X POST http://nabaztag.local/api/command \
  -H 'Authorization: Bearer PASTE_THE_TOKEN_HERE' \
  -H 'Content-Type: application/json' \
  -d '{"command": "say", "value": "Dinner is ready!"}'
```

The body: `command`, the name of the command, and `value`, its value (a text or a number);
`taichi`, `mood`, `weather` and `reboot` need none (MQTT sends `PRESS` there). These are exactly
the commands of MQTT, read by the same code:

| `command` | `value` | What it does |
|---|---|---|
| `sleep` | `ON` or `OFF` | Puts the rabbit to sleep or wakes it up, until the next planned change. |
| `ear_left`, `ear_right` | 0 to 16 | Places an ear, when the rabbit is idle. |
| `choreography` | the name of a saved choreography | Plays it (see [Choreographies](choregraphies.md)). |
| `podcast` | the name of a podcast | Plays its latest episode (see [Podcasts](podcasts.md)). |
| `taichi`, `mood`, `weather` | — | Tai chi, a mood, the weather. |
| `reboot` | — | Reboots the rabbit, only if the row allows it. |
| `say` | the text, 255 characters at most | Says it with the voice of the [message server](messages.md) (the rabbit must be enrolled), after those waiting (four at most). |

The answer is always JSON: `{"ok": true, "command": "say"}`, or `{"ok": false, "error": …}`:

| HTTP status | `error` | Why |
|---|---|---|
| 200 | — | Done (or queued, for `say`). |
| 400 | `invalid_json`, `unknown_command`, `invalid_value` | The body is not understood: not JSON, an unknown command, a value out of bounds. |
| 401 | `unauthorized` | No token, or not the right one (checked before the switch: without the token, nobody learns whether the commands are on). |
| 403 | `disabled` | The row is off, or does not allow the commands. |
| 408 | `timeout` | The body did not arrive within 5 seconds. |
| 409 | `not_idle`, `asleep`, `unknown_choreography`, `unknown_podcast`, `podcast_not_downloaded`, `no_weather_place`, `reboot_not_allowed`, `busy` | The rabbit cannot now: busy or asleep (ears), asleep (choreography, tai chi, mood, weather, podcast), nothing of that name, no episode yet, no city for the weather, reboot not allowed, too many texts waiting. |
| 413 | `too_large` | A body of more than 2 KiB. |
| 429 | `too_many_requests` | More than 30 requests in the minute with the right token, or more than 30 without it (counted apart: wrong tokens do not hold up the right one), or more than 300 in all; the `Retry-After` header says in how many seconds to try again. |
| 503 | `rabbit_unavailable`, `settings_unreadable` | The rabbit does not answer, or its settings cannot be read: try again later. |

The address is served by nginx, as the interface, on port 80: in clear text, on the local
network. It does not need the password of the interface; the token is enough, and only for these
commands.

## Two examples for n8n

In n8n: **Workflows**, **Import from File**, then replace the `COLLEZ_ICI_…` values with yours
(the names of the nodes are in French).

- [n8n/annoncer-un-e-mail.json](../n8n/annoncer-un-e-mail.json): **announce an important e-mail**.
  The **Email Trigger (IMAP)** node reads your mailbox (its credentials are to be made in n8n); an
  e-mail whose subject contains "important" makes the rabbit say "Un e-mail important de … : …".
- [n8n/appui-sur-la-tete.json](../n8n/appui-sur-la-tete.json): **a double click on the head turns
  a lamp of Home Assistant on or off**. The **Webhook** node receives the events (its address goes
  in the row of the rabbit); **Crypto** and **If** check the signature and the time; a double click
  calls `light.toggle` of Home Assistant (its address, its long-lived access token and the name of
  the lamp are to be put in the last node).

## Security

- Everything is off at first; the address of the commands answers only with the row on **and**
  **Let the automation drive the rabbit** on.
- The token is compared by its fingerprint, in constant time. The requests without the right
  token have their own limit of 30 per minute: they do not hold up the automation that has the
  right one. The token (256 bits) cannot be guessed.
- Only nginx reaches the address (its socket refuses the other users of the rabbit, and the
  third-party applications do not see it); 16 connections at most at a time, each one closed
  after 15 seconds.
- No command is passed as it is to the hardware: the list is closed, each value checked.
- The sendings of the rabbit are signed, dated and identified: the automation knows they come from
  it, refuses a sending replayed more than 5 minutes later, and drops a duplicate by its `id`.
- The log of the rabbit holds neither the text said, nor the event sent, nor the token.

The technical details are in `nabz-rs/src/automations/` (the webhook, the address) and
`nabz-rs/src/control.rs` (the commands, shared with MQTT).
