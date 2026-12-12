**English** · [Français](../telegram.md)

# Telegram

The nabz Telegram service lets you drive the rabbit from the Telegram app, on a phone or a
computer, at home or elsewhere: check its health, have it say a message, have it give the
weather, put it to sleep, wake it up, start the tai chi or a mood, play a choreography or the
latest episode of a podcast, restart it or shut it down.

The rabbit has its own Telegram bot, which you create in a few minutes. It only obeys the
Telegram accounts you have paired, one by one, from the web interface.

[Back to contents](README.md)

## What you need

- A Telegram account, on the phone of each person who will drive the rabbit.
- The rabbit connected to the Internet. Nothing to open on your router: the rabbit itself
  fetches the messages from Telegram, regularly.
- To have messages said: the rabbit enrolled on a message server (see
  [Messages](messages.md)). The other commands work without one.

## Setting up

### 1. Create the bot

In Telegram, open a conversation with **@BotFather**, Telegram's official bot that creates
bots:

1. send `/newbot`;
2. choose a display name, for example "Living room rabbit";
3. choose a username, which must end in "bot", for example `LapinDuSalonBot`;
4. BotFather answers with a **token**, of the form `123456789:AA...`. Keep it to yourself:
   anyone who knows it can pretend to be your bot.

### 2. Give the token to the rabbit

In the web interface, **Services** page, **Messages** category, **Telegram** row:

1. paste the token into the "Token" field;
2. click **Save**.

The rabbit checks the token with Telegram before saving it. If it is refused, the row says
so: "This does not look like a token given by @BotFather.", or "Telegram refused this
token: ..." with the reason given by Telegram.

Once the token is accepted, the row shows "Bot: @LapinDuSalonBot" and the list of "Paired
accounts", empty at first: as long as no account is paired, the summary of the row says "No
account paired", and the top of the row "Last step: pair your Telegram account", with the **Pair
an account** button. The bot's command menu is installed in Telegram automatically.

### 3. Pair an account

For each person who will drive the rabbit:

1. click **Pair an account**. The row shows a one-time code, for example
   `/start K7PM-Q3XD`, "Valid 15 minutes, for one account.";
2. on that person's phone, tap **Open the bot in Telegram** and press **Start**; or send the
   bot the text `/start K7PM-Q3XD`;
3. the bot answers "C'est noté, je t'obéis maintenant !" (Got it, I obey you now!), followed
   by the help and the buttons.

The code accepts lowercase letters, spaces and a missing dash. It contains no 0, O, 1, I or L,
to avoid confusion. A new code replaces the previous one.

### Removing an account, forgetting the bot

- **Remove**, next to an account: the rabbit no longer obeys it. The button asks "Confirm?"
  on the first click; a second click removes the account.
- **Forget this bot**, next to the bot's name: the token and all paired accounts are erased
  (same confirmation). To change bots, forget the old one, then give the new one's token.

## The commands

You can type a command, pick it from Telegram's menu (button next to the input field), or
press the buttons the bot shows below the help.

| Command | Button | What the rabbit does |
|---|---|---|
| `/etat` | État (Status) | Replies with its health status (see below). |
| `/message texte` | Message | Has a rabbit say a message (see below). |
| `/dormir` | Dormir (Sleep) | Goes to sleep. |
| `/reveiller` | Réveiller (Wake up) | Wakes up. |
| `/taichi` | Tai chi | Does its tai chi (or the choreography chosen for the tai chi, see [Choreographies](choregraphies.md)). |
| `/humeur` | Humeur (Mood) | Plays a random mood (with the choreography chosen for moods, if there is one). |
| `/meteo` | Météo (Weather) | Says today's weather, then tomorrow's. |
| `/danse` | Danse (Dance) | Offers the saved choreographies, one per button; the rabbit plays the chosen one. |
| `/podcast` | Podcast | Offers the podcasts that have an episode, one per button; the rabbit plays the latest episode of the chosen one. |
| `/redemarrer` | Redémarrer (Restart) | Restarts, after confirmation; it comes back in 2 to 3 minutes. |
| `/eteindre` | Éteindre (Shut down) | Shuts down, after confirmation. |
| `/aide` | | Shows the help and the buttons. |

A text that is not a command, sent outside of writing a message, shows the help.

### Sleep and wake up

`/dormir` and `/reveiller` override the bedtime and wake-up schedule of the Clock (Rabbit page),
like the "dodo" (sleep) NFC tag: the rabbit stays asleep (or awake) until the schedule catches up
with its state. Otherwise, the clock would immediately undo an order given outside the
schedule.

### The dance

`/danse` (or the Danse button) answers "Quelle chorégraphie ?" (Which choreography?) with one
button per choreography saved in the Choreographies page of the interface, by title (the first
40 characters of the title). The rabbit plays the chosen one, and
the bot answers "En piste !" (Let's dance!). With no saved choreography, the bot says where to
compose one; a choreography deleted since the buttons were shown gives "Cette chorégraphie
n'existe plus." (This choreography no longer exists.)

### The weather

`/meteo` (or the Météo button) has the rabbit say today's weather, then tomorrow's, exactly like
the voice commands "la météo" and "la météo de demain". The bot answers "Le lapin dit la météo
d'aujourd'hui, puis celle de demain." (The rabbit says today's weather, then tomorrow's.)

A city must be chosen in the Weather row of the Services page; otherwise the bot answers
"La météo n'est pas réglée : choisis une ville dans la ligne Météo de la page Services du
lapin." (The weather is not set: choose a city in the Weather row of the rabbit's Services
page.)

### Podcasts

`/podcast` (or the Podcast button) answers "Quel podcast ?" (Which podcast?) with one button per
podcast that has a downloaded episode, by name (the first 40 characters). The rabbit plays the
latest episode of the chosen one, and the bot answers "C'est parti ! 🎧" (Here we go!). With no
episode, the bot says to subscribe to a podcast in the Podcasts row of the Services page (see
[Podcasts](podcasts.md)). A podcast removed since the buttons were shown gives "Ce podcast
n'est plus suivi par le lapin." (The rabbit no longer follows this podcast.), a podcast without
an episode "Ce podcast n'a plus d'épisode." (This podcast has no episode any more.)

### Restart and shut down

These two commands ask for confirmation: "Vraiment redémarrer le lapin ?" (Really restart the
rabbit?), with the buttons **Oui, redémarrer** (Yes, restart) and **Non** (No) (for the
shutdown: "Vraiment éteindre le lapin ?" (Really shut the rabbit down?) and **Oui, éteindre**
(Yes, shut down)). The question is valid for 2 minutes: after
that, or for an old question, the bot answers "Demande expirée, recommence la commande."
(Request expired, run the command again.)

Beware: once shut down, the rabbit only starts again when you unplug it and plug it back in.
The bot reminds you of this before asking for confirmation.

### Having a message said

1. Send `/message` followed by the text, for example `/message À table !`. Or send `/message`
   alone (or the Message button): the bot answers "Écris ton message :" (Write your
   message:), and the next text is the message.
2. The bot asks "Qui doit dire « À table ! » ?" (Who should say "À table !"?), with one button
   per rabbit enrolled on the message server, plus **Tous les lapins** (All rabbits) and
   **Annuler** (Cancel).
3. Then it asks for the tone: "Sur quel ton ?" (In what tone?), with the buttons **Normal**,
   **Enjoué** (Cheerful), **Calme** (Calm) and **Annuler** (Cancel). The message is said in a
   more cheerful or calmer tone if the message server allows it; otherwise it is said
   normally (see [Messages](messages.md#the-tone-of-the-message)).
4. Choosing the tone sends the message: "C'est envoyé ! Le serveur prépare la voix ; le lapin
   le dira à sa prochaine relève des messages." (Sent! The server is preparing the voice; the
   rabbit will say it the next time it checks its messages.) For a cheerful or calm tone, the
   reply recalls it: "C'est envoyé (ton enjoué) ! ...".

The message is 300 characters at most. The choice of recipient is valid for 10 minutes, then
the choice of tone for another 10 minutes; beyond that, or for an old button, the bot answers
"Message expiré, renvoie-le avec /message." (Message expired, send it again with /message.)
Nothing is sent before the tone is chosen.

The message goes through the message server, which turns it into speech with a neutral
synthetic voice; the recipient rabbit says it the next time it checks its messages (every
5 minutes by default). If the rabbit is not enrolled on a server, the bot answers: "Ce lapin
n'est pas enrôlé sur un serveur de messages (ligne Messages de la page Services du lapin)." (This
rabbit is not enrolled on a message server (Messages row of its Services page).) See
[Messages](messages.md).

### Health status: /etat

The bot replies with a summary, for example:

```text
Lapin du salon
État : réveillé
Allumé depuis : 3 j 4 h
Charge : 0.41 / 0.52 / 0.60
Mémoire : 70 / 477 Mo utilisés
Carte SD : 9.8 Go libres sur 14.6
Température : 48 °C
Wi-Fi : 90 %
DietPi 8.25.1
nabz : 0.2.0
```

| Line | Meaning |
|---|---|
| Name | The rabbit's name on the message server, otherwise its host name. |
| État (State) | réveillé (awake), endormi (asleep), en train de jouer (playing), à l'écoute (listening, voice command) or occupé (busy). |
| Allumé depuis (Up for) | The time since the last start. |
| Charge (Load) | The average processor load over 1, 5 and 15 minutes. |
| Mémoire (Memory) | The memory used (total memory minus available memory) out of the total memory. |
| Carte SD (SD card) | The free space on the SD card. |
| Température (Temperature) | The processor temperature. |
| Wi-Fi | The quality of the Wi-Fi link. |
| DietPi | The system version, and "mise à jour disponible" (update available) when DietPi reports one. |
| Paquets à mettre à jour (Packages to update) | The number of pending system packages, if there are any. |
| nabz | The installed nabz version. |

A line whose value cannot be read is left out (for example DietPi on another system).

## Security and permissions

- **Only paired accounts are obeyed.** An unknown account gets no reply, except to a `/start`
  followed by a code while a code is pending; a wrong code gets "Code inconnu ou expiré."
  (Unknown or expired code.).
- **One code, one account, 15 minutes.** The code is used up by the first account that uses
  it. After five wrong codes, a conversation gets no more replies for that code.
- **Private conversations only.** The bot ignores everything that comes from a group or a
  channel: in a group, any member could drive the rabbit.
- **All paired accounts have the same rights**, restart and shutdown included. Only pair
  people you trust, and remove an account as soon as it no longer needs access (lost phone,
  someone moving out).
- **Heavy actions are confirmed**: restart and shutdown require a "yes" within 2 minutes. A
  command is never run twice, even after an outage.
- **The token is a secret.** The row does not show it again once saved. If it has leaked,
  revoke it with @BotFather, click **Forget this bot**, then give the new token and pair the
  accounts again.
- **Nothing to open on your router.** The rabbit polls Telegram by itself; no port is opened
  towards the rabbit.

## Troubleshooting

| Symptom | Lead |
|---|---|
| The bot does not answer at all. | Is the account in "Paired accounts"? Is the rabbit on and connected to the Internet? Is the service running: `systemctl status nabz`, `journalctl -u nabz`? |
| "Code inconnu ou expiré." (Unknown or expired code.) | The code is more than 15 minutes old, or has already been used: click **Pair an account** again. |
| The bot no longer answers codes. | Five wrong codes in this conversation: create a new code. |
| "Serveur de messages indisponible : ..." (Message server unavailable: ...) | The message server does not answer; the other commands work. |

The service's code is in `nabz-rs/src/telegram/`, the row's in
`nabz-rs/nabweb-rs/src/pages/telegram.rs`.
