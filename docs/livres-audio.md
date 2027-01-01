[English](en/livres-audio.md) · **Français**

# Les livres audio

Le lapin lit des livres audio de [LibriVox](https://librivox.org/) : des livres du domaine
public, enregistrés par des bénévoles et offerts à tous. Un proche choisit les livres sur la page
**Livres audio** ; ensuite, un tag NFC posé sur le nez lance un livre là où il a été laissé, sans
écran.

[Retour au sommaire](README.md)

## Activer le service

Dans l'interface web, page **Services**, rubrique **Infos**, ligne **Livres audio** : activez
l'interrupteur de la ligne. Le service est désactivé au départ, car le lapin contacte alors
deux sites :

- **librivox.org**, pour copier la liste des livres, puis la mettre à jour une fois par semaine,
  et pour la liste des chapitres d'un livre ajouté à la bibliothèque ;
- **archive.org**, où sont les enregistrements, pour jouer les chapitres.

Aucun compte n'est nécessaire. Rien sur vous ni sur ce que vous écoutez n'est envoyé : le lapin
se présente comme « nabz », avec l'adresse du projet, pour que LibriVox puisse le joindre.

## La liste des livres

Une fois le service activé, le lapin copie la liste des livres de LibriVox, en arrière-plan :
une dizaine de minutes, une demande toutes les cinq secondes au moins, comme le demande
LibriVox. La ligne montre où en est la copie ; vous pouvez fermer la page. Coupée (le lapin
débranché, le Wi-Fi perdu), la copie reprend là où elle s'était arrêtée.

- **Les langues des livres** : par défaut, la langue de l'interface du lapin. Cochez d'autres
  langues dans la ligne (français, anglais, allemand, espagnol, italien, portugais, japonais) :
  le lapin recopie alors la liste.
- **Ensuite**, une fois par semaine, à une heure tirée au hasard (jamais à minuit UTC), le lapin
  demande seulement les livres ajoutés depuis la dernière copie.
- Si LibriVox ne répond pas, la ligne le dit et le lapin réessaie 15 minutes plus tard. Le lapin
  garde 100 Mo libres sur sa carte SD.
- **Les chapitres** sont téléchargés pendant qu'ils jouent, et le suivant à la fin de celui en
  cours : une courte coupure du Wi-Fi ne s'entend pas. Le lapin garde au plus deux chapitres
  (50 Mo), jamais au-delà des 100 Mo libres.

La recherche se fait dans cette copie, sur le lapin : chercher un livre n'envoie rien à
LibriVox.

## Choisir un livre

Le bouton **Choisir des livres** de la ligne ouvre la page **Livres audio**.

- **Trouver un livre** : tapez des mots du titre ou de l'auteur (sans vous soucier des accents
  ni des majuscules), choisissez au besoin une langue, un genre (les noms de LibriVox, en
  anglais) ou une durée (court, moins de 3 heures ; quelques heures, de 3 à 10 heures ; long,
  plus de 10 heures), puis **Chercher**. Les livres qui ont le plus de vos mots dans leur titre
  viennent d'abord, 20 par page.
- Un même livre lu par plusieurs lecteurs apparaît plusieurs fois, chaque version avec sa durée.
- Un titre ouvre le livre : auteur, langue, durée, nombre de chapitres, genres, et un lien vers
  sa page chez LibriVox.
- **Ajouter** (ou **Ajouter à la bibliothèque**) met le livre dans la bibliothèque : le lapin
  récupère aussitôt la liste de ses chapitres chez LibriVox, et le nom de ses lecteurs.

## La bibliothèque

La rubrique **Bibliothèque** de la page montre les livres ajoutés (100 au plus), chacun avec
l'endroit où il a été laissé (« Arrêté au chapitre 3 sur 12, après 12 minutes. »), ses lecteurs,
et :

- **Écouter** : le lapin lit le livre tout de suite, là où il a été laissé. Refusé quand le
  lapin dort ou est occupé ; la page le dit.
- **Faire un tag** : ouvre la page des tags NFC, le livre déjà choisi (voir plus bas).
- **Tout recommencer** : la prochaine lecture repart du premier chapitre.
- **Retirer** : après confirmation, retire le livre et l'endroit où il a été laissé.

Un livre retiré de LibriVox reste dans la bibliothèque tant que ses fichiers sont accessibles.
Si un chapitre n'a pas pu être joué (son fichier injoignable, ou le Wi-Fi perdu trop
longtemps), la ligne du livre le dit ; la lecture suivante reprend là où il s'est arrêté.

## Écouter sans écran

- **Un tag par livre** : page **Tags NFC**, application « Livre audio », puis le livre (le bouton
  **Faire un tag** de la bibliothèque le choisit pour vous). Posé sur le nez, le tag fait
  reprendre le livre là où il a été laissé, cinq secondes avant pour réentendre les derniers mots.
  Le lapin l'annonce : « Le Comte de Monte-Cristo, chapitre 12, je reprends ». Cette phrase est
  dite par sa voix, préparée à l'avance par le [serveur de messages](messages.md), ou sans lui par
  le lapin lui-même, la nuit ; tant qu'elle n'est pas prête, le lapin joue le son des
  [livres interactifs](tags-nfc.md#les-livres-interactifs).
  Un tel tag se partage aussi avec un lapin de la famille : l'autre lapin prend le livre dans son
  propre catalogue (1.16 : voir [Partager un tag](garenne.md#partager-un-tag-116)).
- **Le bouton de la tête** : un appui referme le livre ; l'endroit est gardé. Un appui pendant
  l'annonce d'un livre repris le recommence depuis le début.
- **Les oreilles** : tourner l'oreille gauche revient au chapitre précédent, l'oreille droite
  passe au suivant.
- **Les gestes**, si la carte a un accéléromètre (voir [les gestes](interface-web.md#les-gestes)) :
  penchez le lapin vers votre droite, face à lui, pour passer au chapitre suivant ; vers votre
  gauche pour revenir au début du chapitre, ou au chapitre précédent si le chapitre vient de
  commencer (ses dix premières secondes). Les cartes récentes n'en ont pas : les oreilles
  suffisent.
- **Le sommeil** : un livre ne démarre pas pendant que le lapin dort. Un livre en cours quand
  vient l'heure du coucher est refermé à son endroit (vérifié chaque minute), puis le lapin
  s'endort.
- **La minuterie** : cochez **S'arrêter à la fin de chaque chapitre** dans la ligne Livres audio.
  Le lapin s'arrête alors à la fin du chapitre ; la fois suivante, il commence au chapitre
  suivant.
- Un tag d'un livre qui n'est plus dans la bibliothèque, ou dont les chapitres ne sont pas encore
  là, joue le son d'échec, de même quand le service est désactivé.

## Remerciements

Merci aux bénévoles de LibriVox, qui lisent et offrent ces livres. Le nom des lecteurs de chaque
livre est sur sa page chez LibriVox, et dans la bibliothèque.
