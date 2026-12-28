[English](en/podcasts.md) · **Français**

# Les podcasts

Le lapin peut suivre des podcasts : il télécharge le dernier épisode de chacun, signale un
nouvel épisode par ses LED, et le joue à la demande, par un tag NFC, par Telegram ou par Home
Assistant.

[Retour au sommaire](README.md)

## S'abonner à un podcast

Dans l'interface web, page **Services**, rubrique **Infos**, ligne **Podcasts** :

1. donnez au podcast un **Nom du podcast** (de 1 à 60 caractères, sur une ligne) et l'adresse
   de son **Flux RSS**, qui commence par `https://` (ou `http://`), sans espace ;
2. cliquez sur **Ajouter**.

Le lapin suit 10 podcasts au plus. Deux podcasts ne peuvent avoir ni le même nom, ni la même
adresse. **Retirer**, à côté d'un podcast, ouvre une fenêtre qui demande « Retirer ce podcast ? » ;
**Retirer**, dans la fenêtre, retire le podcast et son épisode.

## Le téléchargement des épisodes

Le lapin consulte les flux toutes les heures, et chaque fois qu'une ligne de l'interface est
enregistrée ; la première fois, une minute après le démarrage du lapin. Pour chaque podcast, il
télécharge le dernier épisode, qui remplace le précédent : le lapin garde un seul épisode par
podcast.

- Les épisodes en mp3, en AAC (les fichiers `.m4a`, par exemple ceux de Radio France ou
  d'Apple), en Ogg Vorbis ou en FLAC sont téléchargés. L'Opus n'est pas pris en charge.
- Un épisode fait 200 Mo au plus. Le lapin garde 500 Mo libres sur sa carte SD une fois
  l'ancien épisode remplacé, et jamais moins de 100 Mo pendant que les deux y sont.
- Seul le début d'un flux est lu (2 Mo) : les flux très longs marchent aussi. Les flux en
  ISO-8859-1 sont lus.
- Un épisode n'est jamais pris sur un réseau local : ni l'épisode, ni une redirection ne
  peuvent y mener le lapin. L'adresse du flux, elle, peut être sur le réseau local, jamais le
  lapin lui-même ; celle d'un podcast reçu de la famille ([Garenne](garenne.md#partager-un-tag-116),
  1.16) est lue par Internet seulement, comme un épisode.
- Un épisode dont le téléchargement a échoué est retenté après 1 heure, puis 2, puis 4… (24
  heures au plus), et non à chaque consultation.

Pour chaque podcast, la ligne montre son adresse, le titre du dernier épisode téléchargé (ou
« Pas encore d'épisode. »), le badge **Nouvel épisode** tant qu'il n'a pas été écouté, et, en
rouge, le problème rencontré à la dernière consultation :

- « Le flux n'a pas pu être téléchargé. »
- « Cette adresse n'est pas un flux RSS. »
- « Le flux mène au lapin lui-même ou, pour un podcast reçu de la famille, au réseau de la
  maison. »
- « Le flux n'a aucun épisode avec un fichier audio. »
- « Le dernier épisode est dans un format que le lapin ne sait pas jouer. »
- « Le dernier épisode n'a pas pu être téléchargé. »
- « Le dernier épisode est sur un réseau local, où un podcast ne peut pas mener le lapin. »
- « Le dernier épisode est trop gros, ou la carte SD trop pleine. »
- « Le dernier épisode n'est pas un fichier audio (une page web ?). » (par exemple la page d'un
  portail captif)
- « Le dernier épisode est en Opus, que le lapin ne sait pas jouer. »
- « L'épisode n'a pas pu être enregistré sur la carte SD. »

## Un nouvel épisode sur les LED

Avec la case **Signaler un nouvel épisode par les LED** (cochée par défaut), la LED du milieu
clignote lentement en violet tant qu'un épisode n'a pas été écouté, dès le démarrage du lapin.
Un épisode est écouté quand c'est lui qui a été joué jusqu'au bout : un nouvel épisode
téléchargé pendant que l'ancien est joué reste nouveau.

## Écouter un épisode

- **Un tag NFC** : dans la page **Tags NFC**, choisissez l'application « Podcast », puis le
  podcast, et écrivez le tag (il garde le numéro du podcast, son numéro dans la ligne
  Podcasts ; voir
  [Tags NFC](tags-nfc.md)). Le lapin joue le dernier épisode chaque fois qu'il voit ce tag ; si
  le podcast a été retiré ou n'a pas encore d'épisode, il joue le son d'échec.
  Un tel tag se partage avec un lapin de la famille (1.16 : voir
  [Partager un tag](garenne.md#partager-un-tag-116)).
- **Telegram** : `/podcast`, ou le bouton 🎧 Podcast, propose un bouton par podcast qui a un
  épisode (voir [Telegram](telegram.md)).
- **Home Assistant** : la liste « Podcast » de l'appareil Nabaztag (voir [MQTT](mqtt.md)).

Comme les autres commandes, l'épisode est joué quand le lapin est disponible (pas endormi, pas
occupé). Un clic sur le bouton de la tête l'arrête ; il n'est alors pas compté comme écouté, pas
plus qu'un épisode qui n'a pas pu être joué. L'épisode repart toujours du début : le lapin ne
retient pas où l'on s'est arrêté dans un épisode.

Le détail technique est dans `nabz-rs/src/podcasts/` et dans
[nabz-rs/nabweb-rs/README.md](../nabz-rs/nabweb-rs/README.md) (« Podcasts »).
