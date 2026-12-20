[English](en/radios.md) · **Français**

# Les radios

Le lapin joue des radios sur Internet, comme France Inter ou FIP. Vous les ajoutez dans la page
**Services** de l'interface web ; vous en lancez une depuis cette page, par Telegram, à la voix ou
par un tag NFC.

[Retour au sommaire](README.md)

## Ajouter une radio

Dans l'interface web, page **Services**, rubrique **Infos**, ligne **Radio** :

1. donnez à la radio un **Nom de la radio** (de 1 à 60 caractères, sur une ligne), par exemple
   « France Inter » ;
2. collez l'**Adresse de la radio en direct**, qui commence par `https://` (ou `http://`), sans
   espace (voir [Trouver l'adresse d'une radio](#trouver-ladresse-dune-radio)) ;
3. cliquez sur **Ajouter**.

Le lapin garde 30 radios au plus ; deux radios ne peuvent avoir ni le même nom, ni la même adresse.

**Retirer**, à côté d'une radio, ouvre une fenêtre qui demande « Retirer cette radio ? » et
prévient que ses tags NFC joueront alors le son d'échec ; **Retirer**, dans la fenêtre, retire la
radio.

## Trouver l'adresse d'une radio

L'adresse à coller n'est pas celle du site de la radio, mais celle de son direct : elle finit
souvent par `.mp3` ou `.aac`. Le lapin joue le MP3, l'AAC, l'Ogg Vorbis et le FLAC ; il ne joue pas
une page web, ni une liste de lecture (une adresse qui finit par `.m3u` ou `.pls`).

Les radios de Radio France :

| Radio | Adresse |
|---|---|
| France Inter | `https://icecast.radiofrance.fr/franceinter-midfi.mp3` |
| franceinfo | `https://icecast.radiofrance.fr/franceinfo-midfi.mp3` |
| France Culture | `https://icecast.radiofrance.fr/franceculture-midfi.mp3` |
| France Musique | `https://icecast.radiofrance.fr/francemusique-midfi.mp3` |
| FIP | `https://icecast.radiofrance.fr/fip-midfi.mp3` |

Pour une autre radio : sur son site, cherchez un lien « Écouter avec un autre lecteur » ou
« Flux » ; sinon, cherchez-la sur [radio-browser.info](https://www.radio-browser.info) et copiez
son adresse de flux (« Stream URL »).

Si le lapin reste muet après **Écouter**, l'adresse n'est sans doute pas celle du direct.

## Écouter une radio

- **Depuis la page** : **Écouter**, à côté de la radio. Le lapin la joue après son jingle ; elle
  peut mettre quelques secondes à démarrer. Rien ne se passe si le lapin dort : la page dit de le
  réveiller d'abord. **Arrêter**, dans la même ligne, arrête la radio.
- **Par Telegram** : `/radio`, puis le bouton de la radio, ou directement `/radio fip` (voir
  [Telegram](telegram.md#la-radio)).
- **À la voix** : gardez le doigt sur le bouton de la tête, dites « radio », puis lâchez : le lapin
  joue la **première radio de la liste** (la plus anciennement ajoutée). Sans radio, il joue le
  son d'échec. Voir [Commandes vocales](commandes-vocales.md).
- **Par un tag NFC** : page **Tags NFC**, application **Radio**, choisissez la radio dans la liste
  (voir [Tags NFC](tags-nfc.md)).

Un appui sur la tête du lapin, ou le bouton **Arrêter** de la page Lapin, arrête aussi la radio.

## Après la mise à jour

Avec nabz 1.10.0 et avant, une radio n'existait que sur un tag NFC : sans lecteur NFC, pas de
radio. La mise à jour vers la 1.10.1 range dans la liste les radios des tags existants, une par
adresse, dans l'ordre des tags. Chacune prend le nom que lui donnait `/radio` sur Telegram : le
nom du fichier de son adresse (`fip-midfi`), ou à défaut celui du site ; précédé du site pour un
nom qui ne dit rien (`live`, `stream`…) ou que deux radios partagent (« radio.example / live ») ;
numéroté s'il reste partagé (« … 2 »). Les tags continuent de jouer leur radio, sans rien refaire.

Une adresse que la liste refuse (pas en `http(s)`, avec un espace, ou de plus de 500 caractères) reste sur son
tag, qui continue de la jouer ; le formulaire du tag la montre comme « Adresse actuelle ».

Un retour à la 1.10.0 garde les tags et leurs radios ; la liste, elle, n'est lue qu'à partir de la
1.10.1.
