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
« dans 12 jours »). **Modifier** et **Supprimer** sont à côté de chacun ; la suppression demande
« Confirmer ? » au premier clic.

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

## Le vœu

Avant la chanson, le lapin dit un vœu, par défaut « Joyeux anniversaire {prénom} ! », où
`{prénom}` est remplacé par le prénom. Pour un vœu personnalisé, **Modifier** l'anniversaire,
choisir « Personnalisé » et écrire le texte (200 caractères au plus), puis **Enregistrer
l'anniversaire**.

Le vœu est dit par le [serveur de messages](messages.md), avec une voix de synthèse neutre :

- le lapin doit être enrôlé sur un serveur, dans la ligne Messages ; sinon, la ligne
  Anniversaires le rappelle et le lapin chante sans vœu ;
- le vœu est préparé à l'avance : la ligne indique « Vœu prêt », « voix en préparation… »,
  « le serveur de messages n'a pas pu dire ce texte », ou « serveur indisponible, nouvel essai
  plus tard » ;
- un nouveau texte donne une nouvelle préparation ; le son du vœu est gardé sur le lapin.

Le code du service est dans `nabz-rs/src/birthdays/`, celui de la ligne dans
`nabz-rs/nabweb-rs/src/pages/birthdays.rs`.
