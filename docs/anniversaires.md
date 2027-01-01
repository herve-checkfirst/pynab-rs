[English](en/anniversaires.md) · **Français**

# Les anniversaires

Le service Anniversaires, absent de pynab, fait chanter le lapin le jour de l'anniversaire de
chacun : il dit un vœu, puis chante « Joyeux anniversaire » avec ses lumières. Il fête aussi les
noces du lapin et la Journée internationale du lapin.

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
et le vœu « Noces de luzerne ! Pompon et Caramel sont mariés depuis 2 ans. » dès que sa voix
est prête (voir plus bas). Un lapin sans nom s'y dit « un lapin » ; sur Mastodon, le conjoint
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

## La Journée internationale du lapin (1.20)

Chaque année, le quatrième samedi de septembre (le 25 septembre 2027, le 23 septembre 2028, le
22 septembre 2029), le lapin fête la Journée internationale du lapin, aux mêmes heures de chant
que les anniversaires :

- il danse aux couleurs de la carotte (le nez et le centre en orange, les côtés en vert), les
  oreilles en avant puis en arrière ;
- il dit une phrase, une nouvelle chaque année, par exemple « Journée internationale du lapin :
  oreilles au vent, je te souhaite une belle journée ! », dès que sa voix est prête (comme le
  vœu, plus bas) ; sinon, il danse sans rien dire ;
- toute la journée, de minuit à minuit, ses trois lumières du haut brillent doucement en orange
  et vert, à tour de rôle avec la météo ou un épisode de podcast. La lumière du bas garde sa
  couleur (orange y veut dire un problème de connexion) ;
- s'il a une famille dans la [Garenne](garenne.md), il la salue : chaque lapin de la famille
  danse un instant aux couleurs de la carotte (voir [Dans la famille](garenne.md#dans-la-famille)).

La fête est allumée par défaut sur chaque lapin. La ligne Anniversaires la montre dans la liste,
à sa date (« Journée internationale du lapin », « 25 septembre », le délai, la phrase), avec la
note « À régler plus bas, dans « Journée internationale du lapin ». ». Plus bas, la partie
**Journée internationale du lapin**, avec la date de la prochaine (« À venir : samedi 25
septembre 2027. ») :

- **Fêter la Journée internationale du lapin** : l'interrupteur s'enregistre tout seul ; éteint,
  le lapin ne la fête pas, ne garde pas la lueur, et ne danse pas quand sa famille le salue ;
- « Phrase » : « Par défaut » (la phrase de l'année), ou « Personnalisée » : un message à dire à
  la place, 200 caractères au plus, gardé par **Enregistrer la phrase**. Le lapin le dit tel
  quel : `{prénom}` n'y est pas remplacé. Il est dit par le lapin seulement, jamais envoyé à la
  famille ;
- **Essayer maintenant** fait danser le lapin tout de suite, avec sa phrase si elle est prête ; un
  autre jour que la Journée, il ne salue personne.

Le jour se lit dans le fuseau horaire du lapin. Si le lapin dort à l'heure de chant, il fête la
Journée à son réveil, jusqu'à la fin de la journée. La famille, elle, est saluée la première fois
qu'il la fête ce jour-là, une seule fois même avec plusieurs heures, et même s'il redémarre
(1.22) ; un lapin de la famille qui
dort à ce moment danse à son réveil, jusqu'à la fin de sa journée. Comme pour un anniversaire, la
phrase est préparée à l'avance (« Phrase prête »).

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

Le vœu est dit avec une voix de synthèse neutre, préparée à l'avance par le
[serveur de messages](messages.md), ou sans lui par le lapin lui-même, surtout la nuit (voir
[La voix du lapin, sans serveur](sons.md#la-voix-du-lapin-sans-serveur)) :

- tant que personne ne peut préparer la voix (la voix du lapin pas encore téléchargée, par
  exemple), la ligne Anniversaires le dit, « Voix du lapin : en téléchargement (40 %). Le lapin
  parlera dès qu'elle sera prête. », et le lapin chante sans vœu ;
- le vœu est préparé à l'avance, avec les autres voix du lapin : la ligne indique « Vœu prêt »,
  « voix en préparation… » (par le serveur), « le lapin prépare la voix lui-même… » ou « voix pas
  encore prête ». Avec un serveur, le lapin demande au serveur une voix
  à la fois, au plus 10 par heure et 30 par jour (la moitié de ce que le serveur lui accorde :
  l'autre moitié reste pour les textes dits tout de suite) ; si le serveur est indisponible ou
  refuse, il réessaie plus tard (10 minutes, puis plus si le serveur dit « trop de demandes ») ;
  un texte que le serveur n'a pas pu dire est redemandé le lendemain. Le serveur prépare la voix
  en quelques dizaines de secondes, le lapin en quelques minutes ;
- un nouveau texte donne une nouvelle voix ; l'ancienne est effacée (celle préparée par le lapin
  est gardée plus longtemps, les vœux revenant chaque année). Le son du vœu est gardé sur le
  lapin, sans être sauvegardé par `nabzctl backup` : après une restauration, le lapin le refait.

Le code du service est dans `nabz-rs/src/birthdays/`, celui de la ligne dans
`nabz-rs/nabweb-rs/src/pages/birthdays.rs`.
