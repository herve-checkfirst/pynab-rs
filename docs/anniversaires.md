[English](en/anniversaires.md) · **Français**

# Les anniversaires

Le service Anniversaires, absent de pynab, fait chanter le lapin le jour de l'anniversaire de
chacun : il dit un vœu, puis chante « Joyeux anniversaire » avec ses lumières.

[Retour au sommaire](README.md)

## Ajouter un anniversaire

Dans l'interface web, page **Services**, rubrique **Maison**, ligne **Anniversaires** :

1. « Prénom » : le prénom à fêter (60 caractères au plus) ;
2. « Date de naissance » : la date ; cochez « Année inconnue (âge non affiché) » si vous ne
   connaissez que le jour et le mois ;
3. **Ajouter**.

La ligne liste les anniversaires, avec l'âge atteint et le délai (« aujourd'hui », « demain »,
« dans 12 jours »). **Modifier** et **Supprimer** sont à côté de chacun ; avant de supprimer,
une fenêtre demande « Supprimer cet anniversaire ? ».

Une personne née un 29 février est fêtée le 28 février les années non bissextiles.

## Les noces (1.17)

Le lapin marié, dans la [Garenne](garenne.md) ou sur [Mastodon](protocole-mastodon.md), fête aussi
ses noces chaque année, le jour de son mariage, aux mêmes heures de chant : la musique du mariage,
et le vœu « Noces de luzerne ! Pompon et Caramel sont mariés depuis 2 ans. » s'il est inscrit
sur un serveur de messages. Un lapin sans nom s'y dit « un lapin » ; sur Mastodon, le conjoint
est nommé par son compte, sans l'instance (« ami » pour `ami@mastodon.example`). Un lapin n'a
qu'un conjoint, donc qu'une noce : la Garenne d'abord.

La ligne montre les noces avec les anniversaires (« Mariage avec Caramel », la date, le nom des
noces, le délai, le vœu), sans **Modifier** ni **Supprimer**, avec une note qui dit où les
changer : « Date à changer dans la ligne Garenne. » (**Changer le nom ou la date**), ou « Mariage
fait sur Mastodon. ». Pas de noces le jour même du mariage ; un mariage un 29 février est fêté le
28 les années non bissextiles. Un mariage Mastodon n'a de noces que s'il est fait depuis la 1.17
(pynab n'en gardait pas la date).

Le jour des noces se lit dans le fuseau horaire de chaque lapin : deux conjoints très loin l'un de
l'autre (Paris et Montréal) peuvent les fêter à un jour d'écart, pour un mariage fait tard le soir.

Les noces ont un nom les années 1 (trèfle), 2 (luzerne), 3 (carotte), 4 (pissenlit), 5 (radis),
6 (laitue), 7 (fraise des bois), 8 (noisette), 9 (chou), 10 (lune), 12 (coquelicot), 15 (rosée),
20 (vieux chêne), 25 (carotte d'argent), 30 (pré fleuri), 40 (clair de lune) et 50 (carotte d'or) ;
les autres années, le nombre d'années (« 11 ans de mariage »), et le vœu commence par « Joyeux
anniversaire de mariage ! ».

## Les heures de chant

« Heures de chant » : les heures auxquelles le lapin chante le jour venu, séparées par des
virgules, huit par jour au plus. On peut écrire `9:00`, `9h` ou `9h30`. Trois choix tout faits :

- 1 fois (9 h) ;
- 3 fois (9 h, 13 h, 19 h) ;
- Matin et soir (8 h, 19 h 30).

La ligne indique la prochaine chanson : « Prochaine chanson : … (prénoms) ».
**Chanter maintenant !** fait chanter le lapin tout de suite, pour essayer.

Si le lapin dort à l'heure prévue, il chante à son réveil, jusqu'à la fin de la journée.

Après un démarrage, le lapin attend d'être à l'heure (il la prend sur Internet) avant de chanter :
jusque-là, son horloge peut indiquer n'importe quelle heure. Il ne chante donc jamais à une
mauvaise heure, et chaque chanson prévue n'est chantée qu'une fois. Si l'heure prévue est passée
depuis moins d'une heure quand il est mis à l'heure, il chante aussitôt.

## Le vœu

Avant la chanson, le lapin dit un vœu, par défaut « Joyeux anniversaire {prénom} ! », où
`{prénom}` est remplacé par le prénom. Pour un vœu personnalisé, **Modifier** l'anniversaire,
choisir « Personnalisé » et écrire le texte (200 caractères au plus), puis **Enregistrer
l'anniversaire**.

Le vœu est dit par le [serveur de messages](messages.md), avec une voix de synthèse neutre :

- le lapin doit être inscrit sur un serveur, dans la ligne Messages ; sinon, la ligne
  Anniversaires le rappelle et le lapin chante sans vœu ;
- le vœu est préparé à l'avance, avec les autres voix du lapin : la ligne indique « Vœu prêt »,
  « voix en préparation… » ou « sans serveur de messages ». Le lapin demande au serveur une voix
  à la fois, au plus 10 par heure et 30 par jour (la moitié de ce que le serveur lui accorde :
  l'autre moitié reste pour les textes dits tout de suite) ; si le serveur est indisponible ou
  refuse, il réessaie plus tard (10 minutes, puis plus si le serveur dit « trop de demandes ») ;
  un texte que le serveur n'a pas pu dire est redemandé le lendemain. Le serveur prépare la voix
  en quelques dizaines de secondes ;
- un nouveau texte donne une nouvelle voix ; l'ancienne est effacée. Le son du vœu est gardé sur
  le lapin, sans être sauvegardé par `nabzctl backup` : après une restauration, le lapin le
  refait.

Le code du service est dans `nabz-rs/src/birthdays/`, celui de la ligne dans
`nabz-rs/nabweb-rs/src/pages/birthdays.rs`.
