[English](en/README.md) · **Français**

# Documentation de nabz

Cette documentation s'adresse aux propriétaires de lapins Nabaztag et Nabaztag:tag équipés d'une
carte TagTagTag et d'un Raspberry Pi Zero W. Elle décrit ce que nabz ajoute ou change par rapport
à pynab, et comment s'en servir. Les détails techniques sont dans les README des composants,
indiqués au fil des pages.

## Qu'est-ce que nabz ?

nabz est une réécriture en Rust de [pynab](https://github.com/nabaztag2018/pynab), le logiciel
qui fait vivre le lapin sur son Raspberry Pi. Le lapin fait les mêmes choses qu'avec pynab
(horloge, météo, qualité de l'air, tai chi, humeurs, radio, tags NFC, Gourou, livres,
mariage par Mastodon…), avec quelques fonctions en plus, pour une fraction de la mémoire : le
Pi Zero W n'a que 477 Mo, et pynab en occupait environ 350 Mo, swap plein ; sous nabz, le lapin
en utilise environ 100 Mo (la valeur qu'affiche la commande `/etat` de [Telegram](telegram.md) :
mémoire totale moins mémoire disponible).

## Ce qui change par rapport à pynab

- **Plus de Python sur le lapin.** Les vingt-quatre services (onze de pynab, treize ajoutés)
  tournent dans un seul programme (`nabz`), le matériel est piloté par `nabd-rs`, l'interface web
  est `nabweb-rs`.
- **Une interface web ouverte, comme avec pynab**, que l'on peut protéger par un mot de passe
  facultatif depuis la page **Système**.
- **Des commandes vocales légères** : une liste fermée de mots-clés reconnus sur le lapin
  lui-même, au lieu de la reconnaissance de phrases de pynab, trop lourde pour le Pi Zero.
- **Un générateur de chorégraphies** : une frise des LED et des oreilles, un aperçu animé, et
  le lapin qui la joue.
- **Une page pour régler le micro**, qui mesure, compare plusieurs réglages et choisit le
  meilleur.
- **De nouveaux services** : un bot Telegram, des messages lus par le lapin, les
  anniversaires, les podcasts, l'accueil au retour à la maison, la Garenne (des familles de lapins
  qui bougent les oreilles ensemble).
- **Un Wi-Fi plus robuste** : `nabz-wifi` remplace comitup.
- **Des applications tierces**, avec leur propre page derrière la même connexion que l'interface :
  la première est un [Sudoku](sudoku.md) auquel le lapin joue avec vous.
- **Des mises à jour signées**, avec retour automatique à la version précédente en cas de
  problème, et reprise après une coupure de courant.
- **Des corrections** de défauts de pynab, listées en bas de cette page.

## Les fonctionnalités

| Fonctionnalité | En une phrase | Page |
|---|---|---|
| Interface web | Les pages de réglage du lapin, ouvertes comme avec pynab, avec un mot de passe facultatif. | [Interface web](interface-web.md) |
| Réglage du micro | Un assistant pas à pas qui vérifie le micro et cherche le meilleur réglage pour les commandes vocales. | [Micro](micro.md) |
| Tags NFC | Les applications des tags, dont « Éteindre le lapin », et les tags non inscriptibles que le lapin retient par leur identifiant. | [Tags NFC](tags-nfc.md) |
| Livres interactifs | Un livre laissé en cours reprend au début du chapitre où on l'a laissé. | [Tags NFC](tags-nfc.md#les-livres-interactifs) |
| MQTT et Home Assistant | Le lapin sur un broker MQTT : Home Assistant le découvre, montre son état, son bouton et ses tags, et le pilote. | [MQTT](mqtt.md) |
| Automatisations | n8n, Node-RED, Home Assistant sans MQTT, Make… : le lapin envoie ses événements, signés, à un webhook, et obéit aux mêmes commandes que MQTT par une adresse protégée par un jeton. | [Automatisations](automatisations.md) |
| Chorégraphies | Composer dans l'interface web une danse des LED et des oreilles, l'enregistrer, et la faire jouer aux services, à un tag NFC, par Telegram ou par Home Assistant (MQTT). | [Chorégraphies](choregraphies.md) |
| Telegram | Piloter le lapin depuis Telegram : état de santé, messages, coucher, réveil, tai chi, redémarrage… | [Telegram](telegram.md) |
| Commandes vocales | On maintient le bouton, on dit un mot-clé, le lapin agit. | [Commandes vocales](commandes-vocales.md) |
| Messages | Le lapin lit à voix haute les messages écrits pour lui sur un serveur de messages. | [Messages](messages.md) |
| Anniversaires | Le jour venu, le lapin dit un vœu et chante « Joyeux anniversaire » ; il fête aussi la Journée internationale du lapin. | [Anniversaires](anniversaires.md) |
| Radios | Des radios sur Internet, en liste, jouées depuis la page Services, Telegram, la voix ou un tag NFC. | [Radios](radios.md) |
| Livres audio | Des livres du domaine public lus par les bénévoles de LibriVox, choisis sur une page, lancés par un tag NFC, repris là où ils ont été laissés. | [Livres audio](livres-audio.md) |
| Podcasts | Le lapin télécharge le dernier épisode des podcasts suivis, le signale par ses LED et le joue à la demande : tag NFC, Telegram, Home Assistant. | [Podcasts](podcasts.md) |
| Quel est ce morceau ? | Expérimental : à la demande, le lapin écoute 10 secondes et dit le titre et l'artiste du morceau qui passe (reconnu par Shazam, qui ne reçoit qu'une empreinte du son) ; un historique dans l'interface. | [Quel est ce morceau ?](morceau.md) |
| Cadavres exquis | Le lapin invente des phrases drôles avec des mots tirés au hasard, et les dit une à trois fois par jour ; /cadavre en écrit une sur Telegram ou par la Garenne (1.25). | [Cadavres exquis](cadavres.md) |
| Garenne | Des lapins mariés en famille par Nostr : une oreille bougée sur l'un bouge sur les autres, un appui sur la tête fait un clin d'œil rose ; des personnes choisies écrivent au lapin. | [Garenne](garenne.md) |
| Accueil au retour à la maison | Le lapin reconnaît le retour des personnes de la maison à leur téléphone (Bluetooth, sans appairage) et les accueille ; il peut dormir quand tout le monde est parti. | [Accueil au retour à la maison](accueil.md) |
| Enceinte Bluetooth | Un téléphone appairé joue sa musique par le lapin ; les alertes et le réveil attendent la fin, l'heure du coucher l'arrête. Éteinte par défaut. | [Enceinte Bluetooth](enceinte-bluetooth.md) |
| Wi-Fi | Le lapin retrouve ses réseaux connus, sinon ouvre un point d'accès pour qu'on lui en donne un. | [Wi-Fi](wifi.md) |
| Ce que le lapin envoie | Ce que le lapin envoie de lui-même sur Internet : le compte des lapins, demandé une fois, rien sans votre oui, et ses autres contacts. | [Ce que le lapin envoie](envois.md) |
| Mises à jour | Une section de la page Système pour installer la dernière version publiée, vérifiée et réversible. | [Mises à jour](mise-a-jour.md) |
| Installation | Flasher l'image de nabz sur une carte SD, installer nabz sur un lapin neuf, ou passer un lapin de pynab à nabz. | [Installation](installation.md) |
| Démarrage | Les LED au démarrage et à l'arrêt, la détection du lecteur NFC ou RFID. | [Démarrage](demarrage.md) |
| Sudoku | Un sudoku dans le navigateur, auquel le lapin joue avec vous : LED de progression, oreilles baissées à une erreur, danse à la victoire, indice par un appui sur sa tête. | [Sudoku](sudoku.md) |
| Applications tierces | Le contrat des programmes qui s'ajoutent au lapin avec leur propre page (manifeste, unités sans droits, même connexion que l'interface), et comment en installer une. | [Applications tierces](applications-tierces.md) |
| nabzctl | Le lapin en ligne de commande, à la place de pynab_cli : état, oreilles, paquets du protocole, services, journaux, volume, sauvegarde et restauration. | [nabzctl](nabzctl.md) |
| Compilation | Compiler soi-même les programmes, pour le Pi Zero W (ARMv6) et au-delà. | [Compilation](compilation.md) |

## Les programmes du lapin

| Programme | Rôle |
|---|---|
| `nabd-rs` | Pilote le matériel (LED, oreilles, bouton, son, lecteur NFC, micro) et parle aux services. |
| `nabz` | Les vingt-quatre services, dont le lien MQTT avec Home Assistant, dans un seul processus. |
| `nabz-kws` | La reconnaissance des mots-clés, lancée seulement le temps d'une écoute. |
| `nabweb-rs` | L'interface web. |
| `nabz-wifi` | Le Wi-Fi : réseaux connus, point d'accès et portail. |
| `nabz-bt` | La présence des téléphones par Bluetooth ([Accueil au retour à la maison](accueil.md)), démarré à la demande, seul à parler à la puce par HCI ; il cache aussi le lapin après l'appairage d'un téléphone ([Enceinte Bluetooth](enceinte-bluetooth.md)). |
| `nabz-upgrade` | La mise à jour depuis les versions publiées. |
| `nabzctl` | L'[administration en ligne de commande](nabzctl.md), sauvegarde et restauration comprises. |
| `nabz-sudoku` | Le [Sudoku](sudoku.md), première [application tierce](applications-tierces.md), arrêté par défaut. |

## Corrections par rapport à pynab

Défauts de pynab corrigés au passage :

- la météo de demain annonce la température maximale de demain (pynab donnait celle du jour) ;
- le tai chi et les humeurs sont planifiés dès le démarrage, même sans date enregistrée ;
- la qualité de l'air (aqicn.org) est interrogée en HTTPS ;
- le Gourou rend la main après 10 secondes si le bouton n'est pas relâché ;
- la palette 7 des chorégraphies, qui faisait planter pynab, est tirée au hasard ;
- une demande de sommeil en attente derrière d'autres ne boucle plus ;
- un triple clic éteint le lapin même pendant la radio ;
- le volume réglé dans l'interface tient : il passe par le démon du mixer de la carte son, qui
  annulait aussitôt un réglage direct ;
- la radio répond à une nouvelle commande vocale, « radio » ;
- la météo n'est plus muette devant une description du ciel inconnue : elle se rabat sur le
  pictogramme de Météo-France, et sinon annonce le jour et la température sans le ciel
  (pynab #371) ;
- hors de la métropole (La Réunion…), la météo ne demande plus la pluie dans l'heure, que
  Météo-France n'y donne pas (pynab #442) ;
- les sons d'erreur de la météo et de la qualité de l'air existent dans toutes les langues, et
  le lapin dit quand la météo n'a pas pu être téléchargée (pynab #292, voir
  [Les sons ajoutés](sons.md)) ;
- un tag NFC qui vient d'être écrit n'est plus vu comme un nouveau tag : le tag « dormir »
  n'endort plus le lapin pendant qu'on le configure (pynab #389) ;
- la respiration des LED est fluide : 40 paliers en cosinus au lieu de 10 paliers linéaires
  (pynab #458).

Les changements de chaque version sont dans [Les versions](versions.md).

La liste complète, avec les différences voulues de chaque programme, est dans
[nabz-rs/README.md](../nabz-rs/README.md) et
[nabz-rs/nabweb-rs/README.md](../nabz-rs/nabweb-rs/README.md) (« Différences voulues avec
Django »).

## Pour aller plus loin

- [Les versions](versions.md) : ce que change chaque version publiée.
- [Les sons ajoutés](sons.md) : les sons générés par synthèse vocale, et leurs licences.
- [README du dépôt](../README.md) : présentation, matériel, branches.
- [nabz-rs/README.md](../nabz-rs/README.md) : les programmes Rust.
- [La documentation des contributeurs](dev/README.md) : architecture, écrire un service,
  sécurité, batterie des essais, environnement sans lapin, image, publication des versions ;
  et [Contribuer](../CONTRIBUTING.md).
- [PROTOCOL.md](../PROTOCOL.md) : le protocole entre `nabd-rs` et les services.
- [Le protocole du mariage par Mastodon](protocole-mastodon.md) : les messages qu'échangent deux
  lapins pour se marier et bouger leurs oreilles ensemble, communs avec pynab.
- [Le protocole de la Garenne](protocole-garenne.md) : les messages Nostr qu'échangent les lapins
  d'une famille, propres à nabz.
- [Nostr dans nabz](nostr.md) : le socle Nostr partagé par les services (relais, clé, contrôle des
  messages), pour qui écrit un service.
