[English](en/tags-nfc.md) · **Français**

# Les tags NFC

Un tag NFC posé sur le nez du lapin déclenche une action : dire la météo, lancer une radio, jouer
une chorégraphie, endormir le lapin… Le tag porte le numéro de son application, une image et
parfois une donnée (par exemple le mode d'extinction). On le configure dans la page **Tags NFC** de
l'interface web.

[Retour au sommaire](README.md)

## Configurer un tag

1. Page **Tags NFC**, cliquez sur **Configurer un tag**, puis posez le tag sous le nez du lapin
   quand il devient rouge.
2. La page affiche la technologie du tag, son identifiant (UID) et son état.
3. Choisissez l'image et l'application, puis les réglages de l'application s'il y en a.
4. Cliquez sur **Écrire le tag** et reposez le tag sous le nez rouge, jusqu'au message de
   confirmation.

Un tag qui vient d'être écrit n'est pas vu comme un nouveau tag : son action ne se déclenche pas
pendant qu'on le configure. Retirez-le, puis reposez-le pour l'essayer.

Un tag **Radio** joue une radio de la liste de la page Services, choisie dans ses réglages (voir
[Radios](radios.md)).

Un tag dont la cible manque (radio retirée de la liste, webhook sans URL, chorégraphie non
enregistrée, podcast retiré ou sans épisode, livre audio retiré de la bibliothèque) joue le son d'échec, quelle que soit son application.

## Partager un tag avec la famille (1.16)

Un lapin marié dans la [Garenne](garenne.md) peut envoyer à un lapin de sa famille ce que joue un
de ses tags : une radio, un podcast, un livre audio ou une chorégraphie. Lisez le tag : sous ses
réglages, **Partager avec la famille** demande **À quel lapin ?**, puis **Envoyer** l'envoie au
lapin choisi (ou à toute la famille). Sans famille, une note dit de marier d'abord le lapin dans
la ligne Garenne (page Services).

Le lapin qui le reçoit le montre en tête de sa page Tags NFC, dans **Reçu de la famille** :
**Mettre sur un tag**, posez un tag sur son nez, et le lapin le retient (comme
[un tag que l'on ne peut pas écrire](#les-tags-que-lon-ne-peut-pas-écrire)) ; si ce tag lance déjà
autre chose, la page demande d'abord. Le détail est dans
[Partager un tag](garenne.md#partager-un-tag-116).

## Les applications ajoutées par nabz

En plus de celles de pynab :

| Application | Ce que fait le tag | Réglage |
|---|---|---|
| Chorégraphie | Joue une chorégraphie enregistrée (voir [Chorégraphies](choregraphies.md)). | La chorégraphie |
| Éteindre le lapin | Éteint ou redémarre le lapin, proprement. | « Éteindre » ou « Redémarrer » |
| Livre audio | Lit un livre audio de LibriVox, là où il a été laissé (voir [Livres audio](livres-audio.md)). | Le livre, dans la bibliothèque |
| Podcast | Joue le dernier épisode d'un podcast (voir [Podcasts](podcasts.md)). | Le podcast |

Le tag « Éteindre le lapin » fait la même chose que les boutons de la page Système
ou qu'un triple clic sur le bouton de la tête. Il n'est pas suivi dans la minute qui suit le
démarrage du programme des services (au démarrage du lapin, ou après une mise à jour) : un tag
oublié sur le nez ne l'éteint pas, ni ne le fait redémarrer en boucle. Attendez au moins dix
secondes après l'extinction avant de débrancher le lapin.

Pour retrouver le bon tag dans le tiroir, la rubrique **Éteindre le lapin avec un tag**, en bas
de la page, montre les tags « Éteindre le lapin » que le lapin a retenus (voir
[plus bas](#les-tags-que-lon-ne-peut-pas-écrire)), pour chacun : son nom s'il en a un, son image et
le nom de l'image, l'action (Éteindre ou Redémarrer) et son identifiant. Un tag écrit n'y figure
pas : le lapin ne garde pas de copie de ce qu'il écrit sur un tag.

## Les livres interactifs

Un tag de l'application « Livres interactifs », posé sur le nez, fait lire au lapin le livre
choisi, chapitre après chapitre. Le lapin retient où il en est (signet) : un livre laissé avant
la fin reprend, la fois suivante, au début du chapitre où on l'a laissé. Il l'annonce par
l'introduction « signet » de pynab, un son qui n'existe qu'en français (à défaut, l'introduction
habituelle). Pour repartir du premier chapitre, appuyez sur le bouton de la tête pendant cette
annonce. Un livre lu jusqu'au bout reprend du début la fois suivante, de même qu'un livre laissé
dans son premier chapitre (aucun signet n'est gardé au chapitre 1) ou un livre qui a changé
depuis (un signet au-delà de son dernier chapitre est oublié). Le signet est gardé par livre et
par voix.

## Les tags que l'on ne peut pas écrire

Certains tags ne s'écrivent pas : verrouillés, en lecture seule, ou d'un modèle que le lapin sait
reconnaître mais pas écrire. La page l'indique dans leur état : « Ne peut pas être écrit ». Le
lapin peut alors **les retenir lui-même**, par leur identifiant :

1. Lisez le tag comme d'habitude : la page explique qu'il ne peut pas être écrit, et montre tout
   de même l'image et l'application.
2. Choisissez l'application et ses réglages. Donnez-lui un **nom** si vous voulez (facultatif,
   60 caractères au plus), par exemple « porte-clés bleu, tiroir de l'entrée » : la page le montre
   quand on relit ce tag, et dans la rubrique « Éteindre le lapin avec un tag ». Le nom n'est gardé
   qu'avec l'étape suivante.
3. Cliquez sur **Retenir sur le lapin**. Il n'est pas besoin de reposer le tag.

À chaque fois que le lapin voit ce tag, il agit comme si le tag portait cette application. Le
bouton **Retenir sur le lapin** sert aussi pour un tag inscriptible que l'on préfère ne pas
écrire ; ce que le lapin retient passe alors avant ce que le tag contient. La page affiche
« Retenu par le lapin » dans l'état d'un tel tag, et le bouton **Oublier** l'efface. Le lapin
voit le tag retenu de la même façon quand on le pose et quand on le retire.

Le lapin retient 200 tags au plus. Ils sont gardés dans
`/opt/nabz/donnees/nabtags/etat/tags.json`, avec les autres données du lapin, que les mises à
jour ne touchent pas (sauf, une fois, le
[déménagement des données](mise-a-jour.md#le-déménagement-des-données) qui suit la 0.1.3) ; un
tag retenu ne marche que sur ce lapin-là. Le nom d'un tag reste sur le lapin, dans un fichier à part
(`tag-names.json`, à côté de `tags.json`) : il n'est ni écrit dans le journal, ni donné aux
services, et il est effacé quand le lapin oublie le tag ; la sauvegarde (`nabzctl backup`) le garde
avec le tag. Si le lapin revient à la 1.5, il garde ses tags retenus et ignore leurs noms. Un tag
écrit n'a pas de nom : le lapin ne garde pas de copie de ce qu'il écrit sur un tag.

Le détail technique est dans la crate `nabz-rs/nabtags` et dans [PROTOCOL.md](../PROTOCOL.md)
(paquets `rfid_event`, champ `remembered`).
