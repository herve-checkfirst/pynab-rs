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
