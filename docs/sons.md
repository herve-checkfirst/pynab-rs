[English](en/sons.md) · **Français**

# Les sons ajoutés

Les sons du lapin viennent de pynab. Quelques-uns manquaient (pynab #292) : ceux qui disent que
la météo ou la qualité de l'air n'a pas pu être obtenue, et, hors du français, celui qui dit que
le lieu de la météo n'est pas réglé. Le lapin restait alors muet. nabz les ajoute, produits par
synthèse vocale avec [Piper](https://github.com/OHF-Voice/piper1-gpl), à partir de voix de série
(aucune voix n'est imitée).

[Retour au sommaire](README.md)

## Les sons

| Son | Phrase (en français) |
|---|---|
| `nabweatherd/no-location-error.mp3` | « Je ne sais pas où j'habite. Choisis la ville dans les réglages de la météo. » (le son d'origine de pynab est gardé en français) |
| `nabweatherd/no-data-error.mp3` | « Je n'ai pas pu avoir la météo. Je réessaierai plus tard. » |
| `nabairqualityd/no-data-error.mp3` | « Je n'ai pas pu avoir la qualité de l'air. Je réessaierai plus tard. » |

La qualité de l'air n'a pas de lieu à elle : elle prend la station la plus proche de la ville
réglée pour la météo, ou, sans ville réglée, de l'adresse du lapin.

## Les langues et les voix

| Langue | Voix Piper | Licence des enregistrements de la voix |
|---|---|---|
| français (`fr_FR`) | siwis (medium) | CC BY 4.0 (corpus SIWIS, université d'Édimbourg) |
| anglais (sans langue) | cori (en_GB, medium) | domaine public (LibriVox) |
| allemand (`de_DE`) | thorsten (medium) | CC0 |
| espagnol (`es_ES`) | davefx (medium) | CC0 |
| italien (`it_IT`) | riccardo (x_low) | M-AILABS (libre, avec attribution) |
| portugais (`pt_BR`) | faber (medium) | CC0 |

Les sons anglais sont rangés dans les dossiers sans langue (`nabweatherd/sounds/nabweatherd/` et
`nabairqualityd/sounds/nabairqualityd/`, sous `donnees/` dans le dépôt) : le lapin y cherche un
son absent de sa langue. Les lapins réglés en anglais américain ou britannique les entendent
donc, et ceux réglés en japonais aussi, faute de voix japonaise dans Piper.

## Leur installation

Un lapin neuf les reçoit avec les autres sons (archive `nabz-donnees`). Un lapin déjà installé
les reçoit par la [mise à jour](mise-a-jour.md) : les sons ajoutés depuis l'archive des données
sont listés dans `nabz-rs/paquet/sons-paquet.txt` et livrés aussi dans l'archive des programmes,
qui les pose dans le dossier des données, `/opt/nabz/donnees`. Ils sont sauvegardés et retirés
comme le reste si la mise à jour revient en arrière.
