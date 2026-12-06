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

## Installing them

A new rabbit receives them with the other sounds (`nabz-donnees` archive). An already installed
rabbit receives them through the [upgrade](mise-a-jour.md): the sounds added since the data
archive are listed in `nabz-rs/paquet/sons-paquet.txt` and also shipped in the programs archive,
which puts them in the data directory, `/opt/nabz/donnees`. They are backed up and removed like
the rest if the upgrade rolls back.
