**English** · [Français](../commandes-vocales.md)

# Voice commands

You hold down the rabbit's button, say a keyword, and the rabbit acts: it tells the time, the
weather, starts the radio... Recognition happens on the rabbit itself, without the Internet,
and nothing that is said is kept.

[Back to contents](README.md)

## What changes compared with pynab

pynab recognised free sentences (Kaldi and Snips), at the cost of about 150 MB of memory,
which ended up in the Pi Zero's swap. nabz recognises a **closed list of keywords** with a
small neural network: the recognition program (`nabz-kws`) is only loaded for the duration
of a listening, and takes 10 MB at most for a few seconds.

In exchange, you have to say one of the words in the list below, not just any sentence.

## How to do it

1. The rabbit must be **idle**: awake, and not playing anything.
2. **Hold down the button** on its head. After 2 seconds, the rabbit plays a beep and its nose
   turns purple: it is listening.
3. **Say the keyword**, in a normal voice, from about thirty centimetres away.
4. **Release the button.** Listening lasts at least 3 seconds, even if the button is released
   right away, and at most 5 seconds, even if it stays pressed.
5. The rabbit plays a second sound while it recognises the word (a few seconds at most), then
   acts.

## The recognised words

| You say | The rabbit |
|---|---|
| "dis-moi", "dis-moi lapin" (tell me, tell me rabbit) | answers like the Magic 8 Ball. |
| "dodo", "au dodo !" (sleep, off to bed!) | goes to sleep. |
| "quelle heure", "quelle heure est-il ?" (what time, what time is it?) | tells the time, as every hour: just the time, or with a short remark (Clock card of the Rabbit page). |
| "météo", "la météo" (weather, the weather) | gives today's weather. |
| "météo demain", "la météo de demain" (weather tomorrow, tomorrow's weather) | gives tomorrow's weather. |
| "pollution", "la pollution" (pollution) | gives the air quality. |
| "radio", "la radio" (radio) | starts the radio (new, not in pynab). |
| "surprise", "surprise !" (surprise) | plays a surprise. |
| "taï-chi", "le taï-chi" (tai chi) | does its tai chi. |

The services concerned must be set up in the web interface: a location for the weather (air
quality uses the station closest to it)... The "radio" command plays the first radio
of the list, the first favourite if there is one (see [Radios](radios.md)); with no radio, the
rabbit plays the failure sound.

## When the rabbit does not understand

If the rabbit has not recognised a keyword, it plays a failure sound then goes back to idle,
without doing anything else. This is the case with:

- a word outside the list, or just any sentence;
- silence, or background noise alone;
- a word recognised with too little certainty (below the threshold, see below).

The model has learned words close to the keywords so as to reject them better ("métro",
"rodéo", "radis", "dodu", "surpris", "taxi", "c'est l'heure"...).

If words are often misunderstood, adjust the microphone: see [Microphone](micro.md). Speaking
closer to the rabbit also helps: it is noisy.

## The threshold

For each listening, recognition gives the most probable word and its probability, between 0
and 1. Below the **threshold**, 0.6 by default, the rabbit considers that it has not
understood.

An administrator can change it with the `NABD_KWS_THRESHOLD` variable of the `nabd-rs`
service, as root on the rabbit:

```sh
systemctl edit nabd-rs
# add these two lines:
# [Service]
# Environment=NABD_KWS_THRESHOLD=0.7
systemctl restart nabd-rs
```

A higher threshold makes fewer mistakes but understands less often; a lower threshold the
opposite. The journal gives, for each listening, the word heard and its probability:
`journalctl -u nabd-rs | grep "voice command"`.

## The model

The model is in the repository (`nabz-rs/kws/modele/`) and in every version since 1.11: the
upgrade installs it in `/opt/nabz/share/kws/` (`kws.onnx` and `kws.json`). It was trained only
on synthetic voices (58 voices), played back then recorded again through a Nabaztag's
microphone, with rabbit sounds as background noise. Because of these voices, it is under the
CC BY-NC 4.0 licence, which forbids commercial use: see
[its licence](../../nabz-rs/kws/modele/LICENCE-MODELE.md#english). The rest of the repository
stays under the GPL 3.

Without a model, voice commands are simply disabled: the long press goes back to the services
(see below), and everything else works. An upgrade that does not ship a model keeps the one
that is installed.

You can train your own model, for example with the voices of the household, which help much
more than extra synthetic voices: see
[nabz-rs/kws/README.en.md](../../nabz-rs/kws/README.en.md), "Training a model" and "Adding
voices".

## Without voice commands

Voice commands are optional. If the `nabz-kws` program or the model is missing, the rabbit
works normally, and the long press on the button is still passed to the services as with
pynab.

## Privacy

- Recognition happens entirely on the rabbit: nothing goes out to the Internet.
- Nothing of the recording is kept, neither on disk nor in memory after listening.
- The rabbit only listens while the button is pressed (and the short minimum of 3 seconds).
