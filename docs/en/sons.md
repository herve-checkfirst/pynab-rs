**English** · [Français](../sons.md)

# Added sounds

The rabbit's sounds come from pynab. A few were missing (pynab #292): those saying that the
weather or the air quality could not be obtained, and, outside French, the one saying that the
weather location is not set. The rabbit then stayed silent. nabz adds them, produced by
speech synthesis with [Piper](https://github.com/OHF-Voice/piper1-gpl), from stock voices
(no voice is imitated).

[Back to contents](README.md)

## The sounds

| Sound | Sentence (in French) |
|---|---|
| `nabweatherd/no-location-error.mp3` | "Je ne sais pas où j'habite. Choisis la ville dans les réglages de la météo." (I don't know where I live. Choose the city in the weather settings.) (pynab's original sound is kept in French) |
| `nabweatherd/no-data-error.mp3` | "Je n'ai pas pu avoir la météo. Je réessaierai plus tard." (I couldn't get the weather. I'll try again later.) |
| `nabairqualityd/no-data-error.mp3` | "Je n'ai pas pu avoir la qualité de l'air. Je réessaierai plus tard." (I couldn't get the air quality. I'll try again later.) |

The air quality has no location of its own: it uses the station closest to the city set for
the weather, or, with no city set, to the rabbit's address.

## Languages and voices

| Language | Piper voice | Licence of the voice recordings |
|---|---|---|
| French (`fr_FR`) | siwis (medium) | CC BY 4.0 (SIWIS corpus, University of Edinburgh) |
| English (no language) | cori (en_GB, medium) | public domain (LibriVox) |
| German (`de_DE`) | thorsten (medium) | CC0 |
| Spanish (`es_ES`) | davefx (medium) | CC0 |
| Italian (`it_IT`) | riccardo (x_low) | M-AILABS (free, with attribution) |
| Portuguese (`pt_BR`) | faber (medium) | CC0 |

The English sounds are stored in the folders with no language
(`nabweatherd/sounds/nabweatherd/` and `nabairqualityd/sounds/nabairqualityd/`, under `donnees/`
in the repository): the rabbit
looks there for a sound missing from its language. Rabbits set to American or British English
therefore hear them, and so do those set to Japanese, for lack of a Japanese voice in Piper.

## The rabbit's own voice, without a server

Since 1.23, a rabbit without a [message server](messages.md) (or whose server has not answered
for 6 hours) says the voices prepared in advance itself: birthday wishes, scheduled messages,
resumptions of audio books, phrases of the welcome and of the room. It computes them with Piper
and the voice of its language (the table above), downloaded only once from Hugging Face and
checked at each start of nabz (the French voice is already in the image). It is slow: a few
minutes a sentence on a Pi Zero W, one sentence at a time, without disturbing the radio (a
sentence longer than about 130 characters is cut in two, at a comma if it can: it would hardly
fit in memory). Urgent voices (a message written to be said as soon as ready, a voice due
within 48 hours) are computed at once; the others at night, while the rabbit sleeps (or from
1 am to 6 am if it never sleeps). Texts said at once (Telegram, Nostr, MQTT) stay with the
server. A text the rabbit could not say is tried again the next day, without holding up the
others.

A computed voice costs minutes: the rabbit keeps it. A voice no longer used stays 400 days after
it was last used (wishes come back every year), within 150 MB, the oldest removed first. If the
rabbit changes language, the voices computed in the old one are removed.

The espeak-ng program is installed with nabz; on an upgraded rabbit, it is added after the
upgrade, and, without Internet at that moment, the rabbit tries again on its own every day.

Credits: the siwis voice is under the CC BY 4.0 licence (SIWIS corpus, University of
Edinburgh); the computation is done by [rten](https://github.com/robertknight/rten) (MIT or
Apache 2.0); the [espeak-ng](https://github.com/espeak-ng/espeak-ng) program (GPLv3), run
apart, only gives how words are pronounced.

## Installing them

A new rabbit receives them with the other sounds (`nabz-donnees` archive). An already installed
rabbit receives them through the [upgrade](mise-a-jour.md): the sounds added since the data
archive are listed in `nabz-rs/paquet/sons-paquet.txt` and also shipped in the programs archive,
which puts them in the data directory, `/opt/nabz/donnees`. They are backed up and removed like
the rest if the upgrade rolls back.
