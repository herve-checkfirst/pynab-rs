**English** · [Français](../telegram.md)

# Telegram

The nabz Telegram service lets you drive the rabbit from the Telegram app, on a phone or a computer,
at home or elsewhere: check its health, have it say a message, now or at a chosen time, have it give
the weather, send it to sleep, wake it up, start the tai chi or a mood, play a choreography or the
latest episode of a podcast, restart it or shut it down, and, if you allow it, help it from afar
(its upgrade, restarting a service, its last errors).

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

![The conversation with @BotFather after /start: the list of its commands, among them /newbot to create a bot.](../images/telegram-1-botfather.png)

![Creating the bot: /newbot, the name "nabzleonie1", the username "nabzleonie1_bot", then the answer of BotFather with the link of the bot and the token (hidden here).](../images/telegram-2-newbot.png)

### 2. Give the token to the rabbit

In the web interface, **Services** page, **Messages** category, **Telegram** row:

1. paste the token into the "Token" field;
2. click **Save**.

![The Telegram row of the Services page (in French), "No bot yet": the two steps recalled, and the Token field, framed, where the token is pasted, above the Save button.](../images/telegram-3-jeton.png)

The rabbit checks the token with Telegram before saving it. If it is refused, the row says
so: "This does not look like a token given by @BotFather.", or "Telegram refused this
token: ..." with the reason given by Telegram.

Once the token is accepted, the row shows "Bot: @LapinDuSalonBot" and the list of "Paired
accounts", empty at first: as long as no account is paired, the summary of the row says "No
account paired", and the top of the row "Last step: pair your Telegram account", with the **Pair
an account** button. The bot's command menu is installed in Telegram automatically.

![The Telegram row once the token is accepted (in French): "No account paired", the last step with the Pair an account button, framed, and "Bot: @nabzleonie1_bot", framed.](../images/telegram-4-associer.png)

### 3. Pair an account

For each person who will drive the rabbit:

1. click **Pair an account**. The row shows a one-time code, for example
   `/start K7PM-Q3XD`, "Valid 15 minutes, for one account.";
2. on that person's phone, tap **Open the bot in Telegram** and press **Start**; or send the
   bot the text `/start K7PM-Q3XD`;
3. the bot answers "C'est noté, je t'obéis maintenant !" (Got it, I obey you now!), followed
   by the help and the buttons.

![In Telegram, the conversation with the bot after /start (in French): "Got it, I obey you now!", the list of commands, then the buttons Status, Message, Schedule, Sleep, Wake up, Tai chi, Mood, Dance, Weather, Podcast, Radio, Restart and Shut down.](../images/telegram-5-bot.png)

The code accepts lowercase letters, spaces and a missing dash. It contains no 0, O, 1, I or L,
to avoid confusion. A new code replaces the previous one.

### Removing an account, forgetting the bot

- **Remove**, next to an account: the rabbit no longer obeys it, and its
  [scheduled messages](#having-a-message-said-later-18) not said yet are deleted. The row asks
  for confirmation: "Remove this account? Its scheduled messages not said yet are deleted with
  it."
- **Forget this bot**, next to the bot's name: the token and all paired accounts are erased,
  with their scheduled messages not said yet (same confirmation). To change bots, forget the old
  one, then give the new one's token.

## The commands

You can type a command, pick it from Telegram's menu (button next to the input field), or
press the buttons the bot shows below the help.

| Command | Button | What the rabbit does |
|---|---|---|
| `/etat` | État (Status) | Replies with its health status (see below). |
| `/message texte` | Message | Has a rabbit say a message (see below). |
| `/programmer demain 9h texte` | Programmer (Schedule) | Has this rabbit say a message later (1.8, see below). |
| `/programmes` | Programmés (Scheduled) | Lists the messages scheduled by this account, to cancel one (1.8). |
| `/dormir` | Dormir (Sleep) | Goes to sleep. |
| `/reveiller` | Réveiller (Wake up) | Wakes up. |
| `/taichi` | Tai chi | Does its tai chi (or the choreography chosen for the tai chi, see [Choreographies](choregraphies.md)). |
| `/humeur` | Humeur (Mood) | Plays a random mood (with the choreography chosen for moods, if there is one). |
| `/recaler` | | Puts the ears back upright: each ear makes a full turn, then goes back to its place at rest, as the gesture [Recalibrate the ears](interface-web.md#the-gestures) (1.20). |
| `/meteo` | Météo (Weather) | Says today's weather, then tomorrow's; followed by a city or a day, writes it for that day (1.7). |
| `/pluie` | Pluie (Rain) | Writes the rain within the coming hour, with a button to be warned when it is going to rain (1.24, see below). |
| `/cadavre` | Cadavre exquis (Exquisite corpse) | Writes a funny sentence drawn at random, an [exquisite corpse](cadavres.md), in the language of the rabbit (1.25, see below). |
| `/danse` | Danse (Dance) | Offers the saved choreographies, one per button; the rabbit plays the chosen one. |
| `/podcast` | Podcast | Offers the podcasts that have an episode, one per button; the rabbit plays the latest episode of the chosen one. |
| `/radio` | Radio | Offers the radios of the list (Radio row), one per button; the rabbit plays the chosen one. |
| `/morceau` | Quel est ce morceau ? | Listens for 10 seconds, then writes the song playing (1.10.0, experimental, see below). |
| `/redemarrer` | Redémarrer (Restart) | Restarts, after confirmation; it comes back in 2 to 3 minutes. |
| `/eteindre` | Éteindre (Shut down) | Shuts down, after confirmation. |
| `/mettreajour` | | Upgrades itself, after confirmation, if the [remote help](#the-remote-help-120) is allowed (1.20). |
| `/relancer` | | Restarts one of its services, as chosen, after confirmation, if the remote help is allowed (1.20). |
| `/journal` | | Sends its last errors, if the remote help is allowed (1.20). |
| `/aide` | | Shows the help and the buttons. |

A text that is not a command, sent outside of writing a message, shows the help.

### Sleep and wake up

`/dormir` and `/reveiller` override the bedtime and wake-up schedule of the Clock (Rabbit page),
like the "dodo" (sleep) NFC tag: the rabbit stays asleep (or awake) until the schedule catches up
with its state. Otherwise, the clock would immediately undo an order given outside the
schedule. `/dormir` also stops the music of a phone ([Bluetooth speaker](enceinte-bluetooth.md)).

While the rabbit sleeps, what plays (`/taichi`, `/humeur`, `/recaler`, `/meteo` alone, `/danse`,
`/podcast`, `/radio`, `/morceau`, and their buttons) answers "Le lapin dort : réveille-le d'abord
(/reveiller)." (The rabbit is asleep: wake it up first) and starts nothing (1.15); `/meteo`
followed by a city or a day still answers in writing.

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

#### The weather of elsewhere, on a given day (1.7)

`/meteo` followed by a city, a day, or both, answers **in writing, at once**, with Météo-France's
forecast for that day: `/meteo Moscou dimanche` answers "Moscou (Russie), dimanche 13 décembre :
neige faible, de −8 à −3 °C." (Moscow (Russia), Sunday 13 December: light snow, from −8 to
−3 °C.) If the rabbit is enrolled on a message server, it also says the forecast aloud, a little
later, in its turn in the queue of the
[texts said on demand](messages.md#the-texts-said-on-demand) (without a server, the written
answer only). `/meteo` alone does not change. The same command works over Nostr, for the
[people allowed in the Warren](garenne.md#the-people-allowed-to-write-to-the-rabbit).

The request is written as one speaks: "quelle est la météo à Moscou dimanche", "la rochelle
samedi", "New York le 14". The words that are neither a city nor a day ("quel temps
fera-t-il", "à", "météo"…) are left out; the article of a city name stays when a word of the
city follows it ("La Rochelle", "Le Mans"). Simple questions in English work too ("weather in
New York tomorrow").

| Written | The day |
|---|---|
| nothing, "aujourd'hui", "today" | today |
| "demain", "après-demain", "tomorrow" | tomorrow, the day after tomorrow |
| "lundi" … "dimanche", "monday" … "sunday" | the next one, today included ("samedi" written on a Saturday is today) |
| "samedi prochain", "next saturday" | the one after today |
| "le 14", "le 1er", "the 14th" | the next 14th of the month, today included (the 14th of next month once the 14th is past) |
| "14/12", "14 décembre", "december 14", "14/12/2027" | that date; without a year, the closest, past or to come ("2 janvier" written at the end of December is next year's, "30 décembre" written on 2 January the one just past) |

A number alone is not a day: "Paris 14" is the arrondissement. Without a city, it is the one of
the Weather row of the Services page.

**Several places of the same name.** Météo-France often gives several places for a name, without
saying which is the largest. The place chosen is, in this order:

1. the one of the country written after the city, if any (see below);
2. for a large foreign city written in French ("Londres", "Pékin", "Moscou", "Varsovie", "Le
   Cap"… about fifty), Météo-France's city (London, Beijing…), not the first found
   (Météo-France puts first a Londres of Argentina, and Pekin in Illinois);
3. among the places whose name is the one written (accents and capitals aside), the one of the
   rabbit's country (the one of the city of the Weather row, France otherwise): "Paris" is
   Paris, not the one in Texas, even for a rabbit set to English;
4. else Météo-France's first, and the answer adds a line when a place of the same name exists in
   another country, for instance for "Rome":

```text
Rome (Italie), lundi 14 décembre : …
Ce n'est pas le bon ? /meteo Rome, États-Unis lundi
```

(Not the right one?) The large cities whose French name is also the one of a place of France
("Vienne", "Venise", "Le Caire", "Cologne", "La Haye", "Berne") stay those of France; the answer
offers the other one ("Ce n'est pas le bon ? /meteo Vienne, Autriche").

The country is written after the city, with or without a comma ("Londres, Royaume-Uni",
"Londres Canada", "Londres au Royaume-Uni"), in French or in English ("Angleterre", "UK", "USA"
work too); "Congo" means either Congo, "RDC" the one of Kinshasa. A country where Météo-France
finds no place of that name is left aside: "Atlanta Georgia" is the city of the United States,
and the country shown says where the place chosen is.

Out of France, Météo-France often names places in English; the answer keeps the name written,
followed by Météo-France's when it differs ("Aix-la-Chapelle (Aachen, Allemagne)"); a large city
written in French keeps its name ("Londres (Royaume-Uni)").

**The language.** The weather of elsewhere answers in the rabbit's language (the one of the
Voice section of the Rabbit page: in English for a rabbit set to English, in French otherwise):
the days, the months, the country, the sky and the messages below. The other commands answer in
French.

The answers when the forecast cannot be given (in French, then in English):

- **more than 9 days ahead** (or beyond what Météo-France forecasts): "Trop loin : la météo
  n'est prévue que jusqu'au lundi 21 décembre." (Too far: the weather is only forecast until
  Monday 21 December.);
- **a past day**: "C'est passé : je ne connais que les prévisions." (That day is past: I only
  know forecasts.);
- **a date that does not exist** ("31/04", "29 février" of a year without one): "Cette date
  n'existe pas." (There is no such date.);
- **no city, and none chosen in the Weather row**: "La météo n'est pas réglée : choisis une
  ville dans la ligne Météo de la page Services du lapin, ou écris la ville après /meteo." (The
  weather is not set: choose a city in the Weather row of the rabbit's Services page, or write
  the city after /meteo.);
- **a name of more than 80 characters**: "Ce nom de ville est trop long." (This city name is too
  long.);
- **a city not found**: up to three close names given by Météo-France, then an example with the
  first: "Je ne trouve pas « Mosco ». Peut-être : Moscow (Russie), Moscow (États-Unis), Moscow
  Mills (États-Unis). Écris par exemple /meteo Moscow dimanche." (I cannot find "Mosco".
  Perhaps: Moscow (Russia), Moscow (United States), Moscow Mills (United States). Write for
  instance /meteo Moscow Sunday.); with no close name: "Je ne trouve pas « Xyzzy » chez
  Météo-France." (I cannot find "Xyzzy" at Météo-France.);
- **Météo-France unreachable, or busy**: "Météo-France ne répond pas : réessaie dans un
  moment." (Météo-France does not answer: try again in a moment.);
- **an unexpected answer of Météo-France**: "Météo-France a donné une réponse que je ne
  comprends pas : réessaie plus tard." (Météo-France gave an answer I do not understand: try
  again later.);
- **more than 10 requests in the hour**: "Trop de demandes de météo : réessaie dans 12
  minutes." (Too many weather questions: try again in 12 minutes.)

The places found (or not found) are kept a day; at most 10 requests an hour go to Météo-France,
for the whole rabbit. A request without a city when none is chosen in the Weather row, or for a
name already known not to be found, counts none.

### The rain within the hour (1.24)

`/pluie` (or the Pluie button) writes the rain Météo-France expects within the coming hour, at the
town of the Weather row: a title, « Pluie dans l'heure à Brest » (Rain within the hour at Brest),
then below it « Sec jusqu'à 18:10, puis pluie faible jusqu'à 19:00. » (Dry until 18:10, then light
rain until 19:00), or « Pas de pluie prévue. » (No rain expected). Below, a button: **Me prévenir
quand il va pleuvoir** (Warn me when it is going to rain). Once pressed, the bot writes to this
account, and to it alone, when the rain comes near (« 🌧️ Pluie faible dans 15 minutes à Brest,
jusqu'à 19:00. », or « 🌧️ Il commence à pleuvoir à Brest (pluie forte), jusqu'à 19:00. »: it is
starting to rain, heavy rain, until 19:00), with the time ahead chosen in the Weather row (15, 30
or 45 minutes). The button then becomes **Ne plus me prévenir** (Stop warning me). Each account
chooses for itself; the choice is kept in the database (hence in the backup).

One alert per shower, at its start: rain that started more than 5 minutes ago is not announced,
and a new shower is after 30 minutes of dry forecast in a row (or of rain further away than the
time chosen). Nothing while the rabbit sleeps. The written alert goes even if the rabbit does not
announce the rain aloud (a setting of its own, in the Weather row). The rain read is kept 10
minutes: several `/pluie` in a row do not ask Météo-France again.

When there is no rain to give, the bot answers without a button. Without a town: « La météo n'est
pas réglée : choisis une ville dans la ligne Météo de la page Services du lapin. » (The weather is
not set: choose a town in the Weather row of the rabbit's Services page.) Out of metropolitan
France, where Météo-France gives no rain within the hour: « La pluie dans l'heure n'est donnée
qu'en France métropolitaine : pas pour la ville du lapin. » (The rain within the hour is given in
metropolitan France only: not for the rabbit's town.) When Météo-France is down: « Météo-France ne
répond pas : réessaie dans un moment. » (Météo-France does not answer: try again in a moment.)
`/pluie` answers while the rabbit sleeps too (it is written). The command exists on Telegram only,
not over Nostr.

### The exquisite corpses (1.25)

`/cadavre` (or the button Cadavre exquis) writes a new sentence at once, drawn at random as those
the rabbit says: « Le saviez-vous ? Les pingouins ronflent dans le frigo. » (Did you know?
Penguins snore in the fridge.) It follows the settings of the [Exquisite corpses](cadavres.md)
row (the kinds of sentences checked, the family and pet names) and the language of the rabbit,
even when the row is off. Nothing is said aloud, and the command answers while the rabbit sleeps
too. It works through the Warren as well.

### Podcasts

`/podcast` (or the Podcast button) answers "Quel podcast ?" (Which podcast?) with one button per
podcast that has a downloaded episode, by name (the first 40 characters). The rabbit plays the
latest episode of the chosen one, and the bot answers "C'est parti ! 🎧" (Here we go!). With no
episode, the bot says to subscribe to a podcast in the Podcasts row of the Services page (see
[Podcasts](podcasts.md)). A podcast removed since the buttons were shown gives "Ce podcast
n'est plus suivi par le lapin." (The rabbit no longer follows this podcast.), a podcast without
an episode "Ce podcast n'a plus d'épisode." (This podcast has no episode any more.)

### The radio

`/radio` (or the Radio button) answers "Quelle radio ?" (Which radio?) with one button per radio
of the list, by its name (see [Radios](radios.md)). The rabbit plays it as a tag does, and the bot
answers at once "Le lapin lance la radio… 📻" (The rabbit starts the radio…). A few seconds later,
it writes how it went, as the **Listen** button of the Radios page does: from the jingle on, the
rabbit looks for the server of the radio (seven seconds at most), then connects to it (three
seconds at most). The bot then writes "C'est parti : la radio joue. 📻 Si le lapin reste muet,
essaie-en une autre." (Here we go: the radio plays. If the rabbit stays silent, try another one.),
or why it does not play, for example "Le serveur de cette radio a coupé la connexion. Réessaie plus
tard, ou demande à qui règle le lapin de chercher cette radio avec Trouver une radio (ligne Radio de
la page Services)." (The server of this radio cut the connection. Try again later, or ask whoever
sets up the rabbit to look for this radio with Find a radio, in the Radio row of the Services
page.) When the address of the radio looks wrong (server not found, radio no longer broadcast at
this address), it says instead "Vérifie son adresse, ou demande à qui règle le lapin de chercher
cette radio avec Trouver une radio." (Check its address, or ask whoever sets up the rabbit to look
for this radio with Find a radio.) If the rabbit is already playing something, the radio waits for
its turn, and the bot says so at once: "Le lapin finit ce qu'il joue, puis lance la radio. 📻 Si
une radio joue déjà, appuie sur sa tête pour l'arrêter." (The rabbit finishes what it is playing,
then starts the radio. If a radio is already playing, press its head to stop it.) A radio stopped
during the wait (another radio, a press on the head) is not an error: the bot says nothing more.
The bot answers the other commands
while it waits. With no radio, the bot says to add one in the Radio row of the
Services page; a radio removed since the buttons were shown gives "Cette radio n'existe plus."
(This radio no longer exists.) If the rabbit sleeps, the bot answers "Le lapin dort : réveille-le
d'abord (/reveiller)." (The rabbit is asleep: wake it up first), as for `/morceau` and the Listen
button of the page, and starts nothing (before 1.15, it answered "En direct !" though the radio
did not play).

### What's this song?

`/morceau` (or the "Quel est ce morceau ?" button) has the rabbit listen for 10 seconds; the bot
answers "J'écoute pendant 10 secondes… 🎵 Je t'écris le morceau dans un moment." ("I'm listening
for 10 seconds… I'll write you the song in a moment."), then writes "🎵 C'est « title », de
artist." with the link to its page at Shazam, or why it found nothing. The service must be on in
its row of the Services page; otherwise, or if the rabbit is asleep, the bot says so. See
[What's this song?](morceau.md).

### Picking at once

`/danse`, `/podcast` and `/radio` also take a number or a name: `/danse 2` plays the second
choreography of the list, `/radio fip` the radio named "fip" (in any case), or, failing that, the
only one whose name holds "fip" ("fip-midfi"). A name it does not find gives "Je ne trouve pas
« … »." (I cannot find "…".), followed by the buttons.

### Restart and shut down

These two commands ask for confirmation: "Vraiment redémarrer le lapin ?" (Really restart the
rabbit?), with the buttons **Oui, redémarrer** (Yes, restart) and **Non** (No) (for the
shutdown: "Vraiment éteindre le lapin ?" (Really shut the rabbit down?) and **Oui, éteindre**
(Yes, shut down)). The question is valid for 2 minutes: after
that, or for an old question, the bot answers "Demande expirée, recommence la commande."
(Request expired, run the command again.)

Beware: once shut down, the rabbit only starts again when you unplug it and plug it back in.
The bot reminds you of this before asking for confirmation.

### The remote help (1.20)

For someone close who helps from afar, for example with the rabbit of a parent, the same three
commands as by Nostr private message, with the same rules (see [The remote
help](garenne.md#the-remote-help)):

- `/mettreajour`: starts the upgrade of the rabbit, the same as the button of the System page,
  after confirmation: "Vraiment mettre à jour le lapin ?" (Really upgrade the rabbit?), buttons
  **Oui, mettre à jour** (Yes, upgrade) and **Non** (No);
- `/relancer`: offers its services, one per button (nabz, nabd-rs, nabweb, nabz-bt), then asks
  for confirmation ("Vraiment relancer nabd-rs (lumières, oreilles, sons) ?", really restart…?,
  button **Oui, relancer**, yes, restart); `/relancer 2` or `/relancer nabd-rs` picks at once;
- `/journal`: answers "Je lis le journal du lapin…" (I am reading the journal of the rabbit), then
  sends its last errors in a second message, addresses, Wi-Fi networks and tokens masked. Without
  confirmation (it changes nothing); one request at a time, one a minute at most, Telegram and Nostr
  together.

**Off by default.** On the rabbit, someone on the spot turns on the **Warren** row (Services page),
then, in its settings, **Allow the remote help**. It is the same switch as for Nostr: it stands for
both. Turning on the Warren row is enough, without marrying the rabbit nor adding anybody. While the
switch is off, or the Warren row off, the three commands answer "L'aide à distance n'est pas activée
sur ce lapin…" (the remote help is not on for this rabbit), and say what to do. A "oui" typed
instead of the button answers "Appuie sur le bouton « Oui » sous ma question (ou « Non »)." (press
the button Oui under my question, or Non), and the question still waits for its button. The command
menu of the bot (the **Menu** button of Telegram) shows these three commands only while the remote
help is on: the rabbit updates it as soon as the switch, or the Warren row, changes.

As `/redemarrer`, they are allowed to **every paired account**. The question is valid for 2 minutes:
after that, the bot answers "Demande expirée, recommence la commande." (Request expired, run the
command again.). Each action is noted in the Warren row, before it is asked, with the name of the
Telegram account followed by "(Telegram)", so that it does not pass for a person of the Warren
("Upgrade started, by Léa (Telegram)"); a name too long is cut there. The last errors go through the
servers of Telegram, as every message of the bot (a conversation with a bot is not end-to-end
encrypted): this is why everything that could name the house is masked in them.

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
minute by default, or at once if the server has a [doorbell](messages.md#the-doorbell)). If
the rabbit is not enrolled on a server, the bot answers: "Ce lapin n'est pas inscrit sur un
serveur de messages (ligne Messages de la page Services du lapin)." (This rabbit is not enrolled
on a message server (Messages row of its Services page).) See [Messages](messages.md).

### Having a message said later (1.8)

`/programmer` (schedule) followed by the day, the time and the text has **this rabbit** say a
message at that time: `/programmer demain 9h Bonjour mamie !` (tomorrow at 9).

- **The day** is written as for the weather: « aujourd'hui » (today), « demain » (tomorrow),
  « après-demain », « samedi » (Saturday), « samedi prochain », « le 14 », « 14/12 »,
  « 14 décembre », « 14 décembre 2027 ».
- **The time**: « 9h », « 9 h », « 9h30 », « 9h 30 », « 9 h 30 », « 9:30 », « 21h », « midi »
  (noon); « à » (at) is accepted before it (« demain à 9h »). The day and the time come before
  the text, in either order.
- **Without a day**, it is the next time that hour comes: today, or tomorrow once it has
  passed. Likewise, **a day of the week alone** already passed today is next week's: « lundi
  9h » written on a Monday at 10:00 is next Monday. A written date (« le 14 », « 14/12 »,
  « aujourd'hui ») that has passed is refused. **Without a time** (or without a text), the bot
  recalls how to do it: "Écris /programmer, le jour, l'heure, puis le message : par exemple
  /programmer demain 9h Bonjour mamie !" (Write /programmer, the day, the time, then the
  message…)

The bot then asks for the tone ("Sur quel ton ?", as for `/message`), then answers "C'est
noté : je le dirai samedi 19 décembre, 09:00." (Noted: I will say it on Saturday 19 December,
09:00.), or "C'est noté (ton enjoué) : …" for a cheerful tone. Nothing is scheduled before the
tone is chosen, which is valid for 10 minutes; beyond: "Message expiré, renvoie-le avec
/programmer." (Message expired, send it again with /programmer.)

The refusals: "C'est déjà passé." (That has already passed.), "Pas plus d'un an à l'avance."
(No more than a year ahead.), "Cette date n'existe pas." (That date does not exist: an April
31st), "Écris un message de 1 à 300 caractères." (Write a message of 1 to 300 characters),
"Tu as déjà 10 messages programmés qui attendent d'être dits : annules-en un avec /programmes,
ou réessaie quand l'un d'eux sera passé." (You already have 10 scheduled messages waiting: ten
at most per account), "20 messages programmés attendent déjà d'être dits par ce
lapin : réessaie quand l'un d'eux sera passé." (20 scheduled messages already wait, wherever
they come from: try again once one has been said). Before the tone is even asked: without a
message server, "Ce lapin n'est pas inscrit sur un serveur de messages (ligne Messages de la
page Services du lapin)."; just after a restart, while the rabbit does not have the time of the
network yet (it has no battery, its clock would be wrong), "Le lapin n'a pas encore l'heure du
réseau : réessaie dans une minute." (The rabbit does not have the network time yet: try again
in a minute.)

`/programmes` (or the Programmés button) lists the messages **this account** scheduled and the
rabbit has not said yet, the soonest first, with a button **Annuler 1** (Cancel 1),
**Annuler 2**… per message:

```text
Tes messages programmés :
1. samedi 19 décembre, 09:00 : « Bonjour mamie ! »
2. jeudi 24 décembre, 23:59 : « Joyeux Noël ! » (ton enjoué)
```

An **Annuler** button answers "Message annulé : je ne le dirai pas." (Message cancelled: I will
not say it.); for a message already said or cancelled, "Ce message n'est plus programmé (déjà
dit ou annulé)." (This message is no longer scheduled.) Each account sees and cancels its own
only. The Messages row of the web interface sees them all, with their origin ("Telegram: Léa"),
and can delete them.

**The day before**, if the voice of the message is still not ready (the message server has not
answered since the scheduling), the bot warns, once, and no sooner than an hour after the
scheduling: "Je dois dire « Bonjour mamie ! » samedi 19 décembre, 09:00, mais sa voix n'est pas
encore prête (le serveur de messages ne l'a pas encore faite). Si elle manque encore à l'heure,
je ferai seulement sonner un carillon." (I must say … but its voice is not ready yet; if it is
still missing at the time, I will only ring a chime.) If Telegram does not answer at that
moment, the bot tries again the next minute.

**Removing an account** (or forgetting the bot) also deletes its scheduled messages not said
yet: an access removed has the rabbit say nothing more. The rest (rabbit asleep, off or without
Internet at the time, change of summer time) goes as for a message scheduled in the interface:
see [Messages](messages.md#having-a-message-said-later).

### Health status: /etat

The bot replies with a summary, for example:

```text
Lapin du salon
État : réveillé
Allumé depuis : 3 j 4 h
Adresse : 192.0.2.20 (nabaztag-123.local)
Adresse sur Internet (celle de la box) : 192.0.2.77
Charge : 0.41 / 0.52 / 0.60
Mémoire : 70 / 477 Mo utilisés
Carte SD : 3.9 / 14.5 Go utilisés (27 %)
Température : 48 °C
Alimentation : OK
Wi-Fi : 90 %
Heure : synchronisée
Services : tous actifs
Système : Debian GNU/Linux 13 (trixie)
Carte : Raspberry Pi Zero W Rev 1.1
DietPi 9.20.2
nabz : 1.8.1 (1.9.0 disponible)
```

| Line | Meaning |
|---|---|
| Name | The rabbit's name on the message server, otherwise its host name. |
| État (State) | réveillé (awake), endormi (asleep), en train de jouer (playing), à l'écoute (listening, voice command) or occupé (busy). |
| Allumé depuis (Up for) | The time since the last start. |
| Adresse (Address) | The rabbit's address on the local network, and its `.local` name: enough to open its interface. |
| Adresse sur Internet (Internet address) | The address of the home box on the Internet, as the System page shows it: asked of a STUN service of Cloudflare (see [What the rabbit sends](envois.md)), then kept 10 minutes (30 seconds when it was not found). With no answer within 2 seconds, the line says "introuvable pour l'instant (renvoie /etat plus tard)" (not found for now, send /etat again later). `/etat` gives the Internet address of the home box to every person allowed on the bot; the message goes through the servers of Telegram. |
| Charge (Load) | The average processor load over 1, 5 and 15 minutes. |
| Mémoire (Memory) | The memory used (total memory minus available memory) out of the total memory. |
| Carte SD (SD card) | The space used on the SD card out of its size, in GiB as DietPi shows it, and the share used. |
| Température (Temperature) | The processor temperature. |
| Alimentation (Power) | "OK", or "tension trop basse" (voltage too low) when the Pi reports it: power supply too weak, cable too long or bad contact. The first cause of unexplained crashes. A single reading of the sensor would miss a short drop, so the rabbit watches the voltage all the time, and the line says how many drops it has seen, over how long, and how long ago the last one was ("OK maintenant, mais 3 baisses de tension en 5 h 00 (la dernière il y a 2 h 05). Cause probable : bloc secteur trop faible, câble trop long ou mauvais contact": OK now, but 3 voltage drops in 5 h 00, the last one 2 h 05 ago; likely cause…). The count starts again at each reboot of the rabbit or upgrade: `journalctl -k` keeps the earlier drops (the journal is kept from one boot to the next on the nabz image). If the rabbit does not give its count in time, the line says so ("OK pour l'instant (baisses passées inconnues)": OK for now, earlier drops unknown). |
| Wi-Fi | The quality of the Wi-Fi link. |
| Heure (Time) | "synchronisée" (synchronized) once the rabbit got the time from the network since it started. Until then, scheduled messages, birthdays and bedtime wait. |
| Services | "tous actifs" (all running), or the list of the system services that failed. |
| Système (System) | The operating system (name and version of Debian or Raspbian). |
| Carte (Board) | The Raspberry Pi model. |
| DietPi | The DietPi version, and "mise à jour disponible" (update available) when DietPi reports one. |
| Paquets à mettre à jour (Packages to update) | The number of pending system packages, if there are any. |
| nabz | The installed nabz version, and the latest published one if it is newer (checked at most once a day). |

A line whose value cannot be read is left out (for example DietPi on another system).

## Security and permissions

- **Only paired accounts are obeyed.** An unknown account gets no reply, except to a `/start`
  followed by a code while a code is pending; a wrong code gets "Code inconnu ou expiré."
  (Unknown or expired code.).
- **One code, one account, 15 minutes.** The code is used up by the first account that uses
  it. After five wrong codes, a conversation gets no more replies for that code.
- **Private conversations only.** The bot ignores everything that comes from a group or a
  channel: in a group, any member could drive the rabbit.
- **All paired accounts have the same rights**, restart and shutdown included, and the [remote
  help](#the-remote-help-120) when it is allowed. Only pair people you trust, and remove an
  account as soon as it no longer needs access (lost phone, someone moving out).
- **Heavy actions are confirmed**: restart, shutdown, upgrade and restarting a service require
  pressing the button **Oui** (yes) within 2 minutes. A command is never run twice, even after an
  outage.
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
