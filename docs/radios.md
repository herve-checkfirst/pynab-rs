[English](en/radios.md) · **Français**

# Les radios

Le lapin joue des radios sur Internet, comme France Inter ou FIP. Vous les ajoutez dans la page
**Services** de l'interface web, par leur adresse ou depuis l'annuaire des radios du monde
(page **Trouver une radio**) ; vous en lancez une depuis cette page, par Telegram, à la voix ou
par un tag NFC. Les radios favorites passent en tête de la liste.

[Retour au sommaire](README.md)

## Ajouter une radio

Dans l'interface web, page **Services**, rubrique **Infos**, ligne **Radio** :

1. donnez à la radio un **Nom de la radio** (de 1 à 60 caractères, sur une ligne), par exemple
   « France Inter » ;
2. collez l'**Adresse de la radio en direct**, qui commence par `https://` (ou `http://`), sans
   espace (voir [Trouver l'adresse d'une radio](#trouver-ladresse-dune-radio)) ;
3. cliquez sur **Ajouter**.

Le lapin garde 30 radios au plus ; deux radios ne peuvent avoir ni le même nom, ni la même adresse.

Avant d'ajouter la radio, le lapin essaie son adresse (10 secondes au plus) : il refuse une adresse
qui ne donne pas un son qu'il sait jouer (une page web, une liste de lecture, une image), en disant
de coller l'adresse du direct, et une adresse qu'il n'arrive pas à joindre (une faute de frappe, une
radio arrêtée), en disant de la vérifier ou de réessayer plus tard. Il ne lit que le début de la
réponse, sans écouter la radio. Une radio d'une autre machine de la maison est acceptée quand
son adresse le dit : une adresse IP de la maison (`http://192.0.2.20:8000/flux`) ou un nom de la
maison, sans point (`http://nas:8000/flux`) ou finissant par `.local`, `.lan`, `.home`,
`.home.arpa`, `.internal` ou `.localdomain`. Un nom de l'Internet (`radio.example.org`) mène à
l'Internet seulement, à l'essai comme chaque fois que le lapin joue la radio : s'il mène à la
maison, la radio ne répond pas (pour une radio de la maison derrière un nom de l'Internet, tapez
son adresse IP ou son nom local). Une adresse du lapin lui-même est toujours refusée. Une petite
radio SHOUTcast, dont le serveur répond « ICY 200 OK », est acceptée aussi. Un nom ou une adresse
déjà dans la liste est refusé tout de suite, sans essai. Après un refus, le nom et l'adresse tapés
restent dans le formulaire, pour les corriger.

**Renommer**, à côté d'une radio, met son nom dans le formulaire : changez-le, puis cliquez sur
**Enregistrer le nom** (ou **Ne pas modifier**). L'adresse ne change pas, et les tags NFC de la
radio continuent de la jouer. Pour changer d'adresse : renommez d'abord l'ancienne radio (par
exemple « FIP ancienne »), ajoutez la nouvelle sous le bon nom, puis retirez l'ancienne (liste
pleine : retirez-la d'abord). Ses tags NFC sont à refaire avec la nouvelle.

**Retirer**, à côté d'une radio, ouvre une fenêtre qui demande « Retirer cette radio ? » et
prévient que ses tags NFC joueront alors le son d'échec ; **Retirer**, dans la fenêtre, retire la
radio.

## Trouver une radio dans l'annuaire

**Trouver une radio**, sous la liste de la ligne **Radio**, ouvre la page du même nom : des
milliers de radios du monde entier, venues de l'annuaire
[IPRD](https://iprd-org.github.io/iprd/) (International Public Radio Directory, tenu par des
bénévoles, sous licence MIT).

1. Tapez un **Nom de la radio, ou un genre** (par exemple « FIP » ou « jazz »), et choisissez si
   vous voulez un **Thème** (Actualités et débats, Musique classique, Jazz et blues…) ou un
   **Pays** ; puis **Chercher**. La recherche porte sur le monde entier : sans pays choisi, les
   radios de votre pays (celui de la langue de l'interface) viennent d'abord.
2. **Écouter**, à côté d'une radio, la fait jouer au lapin, sans l'ajouter. **Arrêter**, en haut
   des résultats, l'arrête.
3. **Ajouter** la met dans votre liste : la mention **Dans vos radios** prend la place du bouton,
   un message dit sous quel nom elle est ajoutée, et elle apparaît dans la ligne **Radio**. Une
   radio déjà dans votre liste porte la même mention. Si une de vos radios porte déjà ce nom, la
   nouvelle est numérotée (« FIP 2 ») : **Renommer** la renomme.

Le lapin essaie chaque radio avant de la jouer ou de l'ajouter : l'annuaire est tenu à la main et
certaines radios se sont arrêtées depuis. Une radio qui ne répond pas, ou pas avec un son que le
lapin sait jouer, est refusée en le disant : essayez-en une autre. Une radio de l'annuaire n'est
jamais cherchée sur le réseau de la maison ni sur le lapin lui-même, ni à l'essai, ni plus tard
quand le lapin la joue (voir [Quand le lapin joue une radio](#quand-le-lapin-joue-une-radio)).
Quand vos 30 radios sont là, la page le dit et n'ajoute plus rien : retirez-en une d'abord.

**L'annuaire, sur le lapin.** Le lapin garde une copie de l'annuaire, qu'il cherche sans rien
demander à Internet. Il la fait la première fois que vous ouvrez la page **Trouver une radio**,
pays par pays (un quart d'heure environ ; les radios de votre pays arrivent en premier, en moins
d'une minute), puis la refait tout seul une fois par mois. La section **L'annuaire**, en bas de la
page, dit où il en est ; **Mettre à jour l'annuaire** la refait tout de suite (le bouton n'est pas
là pendant une copie). Pendant une copie, et si elle échoue (pas d'Internet, carte SD pleine),
l'annuaire d'avant reste entier ; le lapin réessaie dans 15 minutes, et la page dit quoi faire
en attendant. Un pays qu'IPRD ne donne pas (quatre échecs de suite, ou un pays absent) garde ses
radios d'avant jusqu'à la copie suivante. Une copie qui ne trouve
presque rien (l'annuaire déplacé ou fermé) garde l'ancien, et réessaie le lendemain. La copie
tient environ 5 Mo sur la carte SD. Pour la faire, le lapin télécharge les listes d'IPRD chez
GitHub, qui les héberge : GitHub voit alors l'adresse Internet de la maison, une fois par mois.

## Les radios favorites

**Favorite**, à côté d'une radio de la ligne **Radio**, en fait une favorite (une étoile ★ devant
son nom, et sur le bouton, qui montre ☆ sinon) ; un second appui la retire des favorites. Vous en
choisissez autant que vous voulez. Les favorites passent en tête de la liste, dans l'ordre où elles
ont été ajoutées : en tête de la ligne **Radio**, des boutons de `/radio` sur Telegram et Nostr et
de la liste des tags NFC. La voix et le geste « radio » jouent la première de la liste : la première
favorite s'il y en a une, sinon la plus anciennement ajoutée.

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
  réveiller d'abord. **Arrêter**, dans la même ligne, arrête la radio. Dès le clic, la page
  dit « Le lapin lance la radio… », puis attend quelques secondes : dès le jingle, le lapin
  cherche le serveur de la radio (sept secondes au plus depuis le clic), puis s'y connecte
  (trois secondes au plus). S'il ne trouve pas le serveur, ou si le serveur refuse la connexion,
  la coupe ou ne répond pas, la page le dit en clair, par exemple « Le serveur de cette radio a
  coupé la connexion. Réessayez plus tard, ou cherchez cette radio avec Trouver une radio. » (quand
  l'adresse semble fausse : « Vérifiez son adresse, ou cherchez cette radio avec Trouver une
  radio. ») ; sinon, « C'est parti : la radio joue. » Le journal du lapin garde le détail
  technique (le code de sortie de `curl`). Si le lapin joue déjà quelque chose, la radio attend
  son tour, et la page le dit tout de suite : « Le lapin finit ce qu'il joue, puis lance la
  radio. Si une radio joue déjà, appuyez sur sa tête pour l'arrêter. »
- **Par Telegram** : `/radio`, puis le bouton de la radio, ou directement `/radio fip` (voir
  [Telegram](telegram.md#la-radio)). Comme la page, le bot écrit ensuite que la radio joue,
  qu'elle attend son tour, ou pourquoi elle ne joue pas. Si le lapin dort, le bot le dit et ne
  lance rien.
- **À la voix** : gardez le doigt sur le bouton de la tête, dites « radio », puis lâchez : le lapin
  joue la **première radio de la liste** : la première [favorite](#les-radios-favorites), sinon
  la plus anciennement ajoutée. Sans radio, il joue le son d'échec. Voir [Commandes vocales](commandes-vocales.md).
- **Par un tag NFC** : page **Tags NFC**, application **Radio**, choisissez la radio dans la liste
  (voir [Tags NFC](tags-nfc.md)).

Un appui sur la tête du lapin, ou le bouton **Arrêter** de la page Lapin, arrête aussi la radio.

## Quand le lapin joue une radio

Une radio qui vient d'un appareil de chez vous (un NAS, un ordinateur) s'ajoute avec l'adresse de
cet appareil sur votre réseau, par exemple `http://192.0.2.20:8000/radio.mp3` : vous la trouvez
dans l'appli de votre box ou de l'appareil.

Chaque fois qu'il joue une radio (nouveau en 1.19), le lapin cherche de nouveau l'adresse IP de
son nom et la vérifie avant de s'y connecter, avec la même règle qu'à l'essai : un nom de
l'Internet ne mène qu'à l'Internet (toutes ses adresses, IPv4 et IPv6), et rien ne mène au lapin
lui-même. Il suit lui-même les redirections, cinq au plus, vérifiées de même. Un site qui ferait
pointer plus tard le nom de sa radio vers la maison (« rebinding DNS ») n'y mène donc pas le
lapin : la radio ne joue pas.

La même règle vaut pour tout son que le lapin lit à une adresse : les chapitres des
[livres audio](livres-audio.md), les sons envoyés par pynab_cli. Une adresse IP de la maison, ou
un nom de la maison, mène à la maison ; un nom de l'Internet, à l'Internet seulement. Un son
envoyé par une [application tierce](applications-tierces.md) ne mène jamais à la maison, même
avec une adresse de la maison : à l'Internet seulement.

Une radio de la maison ajoutée avant la 1.19 sous un nom de l'Internet (un nom à vous, que votre
box fait pointer vers la maison) ne joue plus : ajoutez-la de nouveau avec son adresse IP ou son
nom local.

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
