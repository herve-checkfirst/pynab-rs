[English](en/mqtt.md) · **Français**

# MQTT et Home Assistant

Le lapin peut rejoindre un broker MQTT, par exemple le Mosquitto de Home Assistant. Home
Assistant le découvre alors tout seul, comme un appareil « Nabaztag » : il montre son état, son
bouton et ses tags NFC, et peut le piloter depuis un tableau de bord ou une automatisation.

Sans broker MQTT, n8n, Node-RED ou un webhook de Home Assistant reçoivent les événements du lapin
et lui envoient les mêmes commandes par HTTP : voir [Automatisations](automatisations.md).

[Retour au sommaire](README.md)

## Régler la connexion

Dans l'interface web, page **Connexions**, ligne **MQTT et Home Assistant** :

| Réglage | Rôle |
|---|---|
| Se connecter au broker | L'interrupteur de la ligne, visible sans l'ouvrir : active ou coupe la connexion, enregistré aussitôt. |
| Broker, port | L'adresse du broker et son port : 8883 avec TLS, 1883 sans. |
| TLS | Chiffre la connexion (par défaut). Le certificat du broker est toujours vérifié. |
| Autorité du broker | Facultatif : le certificat (PEM) de l'autorité qui a signé celui du broker, pour un broker à certificat maison. Sinon, les autorités habituelles. |
| Utilisateur, mot de passe | Le compte du lapin sur le broker. Le mot de passe n'est jamais réaffiché ; un champ vide le garde, sauf si l'on change de broker, de port, de TLS, d'autorité ou d'utilisateur : il faut alors le ressaisir. La case « Oublier le mot de passe » l'efface. |
| Sujet | La racine des sujets du lapin ; par défaut `nabz/<nom d'hôte>-<6 caractères>` (par exemple `nabz/nabaztag-3f9a1c`), pour que deux lapins du même nom ne se mélangent pas. |
| Autoriser le redémarrage par MQTT | Le bouton « Redémarrer » de Home Assistant ; désactivé par défaut. |
| Découverte par Home Assistant | Publie la description de l'appareil, sous le préfixe `homeassistant` par défaut (64 caractères au plus). |

Après **Enregistrer**, le lapin applique ces réglages (il se reconnecte s'ils ont changé ;
enregistrer une autre ligne ne coupe pas la connexion). Sans TLS, vers un broker qui n'est pas sur le
réseau local, la ligne prévient que le mot de passe et les commandes passent en clair.

Côté broker, donnez au lapin son propre utilisateur, et, si le broker le permet, limitez ses
droits à ses sujets (`nabz/…`) et à ceux de la découverte (`homeassistant/…`). Limitez aussi
qui peut écrire sur `nabz/…/set` : Home Assistant seulement, de préférence.

## Dans Home Assistant

Avec l'intégration MQTT de Home Assistant, l'appareil apparaît de lui-même, avec :

| Entité | Type | Ce qu'elle fait |
|---|---|---|
| État | capteur | `idle`, `asleep`, `playing`… |
| Sommeil | interrupteur | Endort ou réveille le lapin, quel que soit l'horaire, jusqu'au prochain changement prévu ; l'endormir arrête aussi la musique d'un téléphone. |
| Oreille gauche, oreille droite | nombres 0 à 16 | Placent les oreilles, quand le lapin est au repos (pas endormi ni occupé). |
| Chorégraphie | liste | Joue une chorégraphie enregistrée (voir [Chorégraphies](choregraphies.md)). |
| Podcast | liste | Joue le dernier épisode d'un podcast (voir [Podcasts](podcasts.md)) ; seulement les podcasts qui ont un épisode, et pas de liste s'il n'y en a aucun. La liste est mise à jour dans les 5 minutes, ou à la reconnexion ; si la base ne peut pas être lue un moment, elle reste telle quelle. |
| Tai chi, Humeur, Météo | boutons | Comme les commandes de Telegram. Pendant le sommeil, ces boutons, Chorégraphie et Podcast ne font rien : réveillez d'abord le lapin. |
| Redémarrer | bouton | Redémarre le lapin ; seulement si la ligne MQTT l'autorise. |
| Dire | texte | Fait dire un texte au lapin, avec la voix du [serveur de messages](messages.md) (le lapin doit y être inscrit). Les textes sont dits l'un après l'autre, avec ceux des [personnes de la Garenne](garenne.md#les-personnes-autorisées-à-écrire-au-lapin) et la météo d'ailleurs : quatre au plus attendent leur tour (au-delà, le texte n'est pas dit), et un texte qui attend depuis plus de dix minutes n'est plus dit. |
| Bouton | événement | `click`, `double_click`, `click_and_hold`. |
| Tag NFC | événement | Un tag posé sur le nez : un identifiant propre à ce lapin, tiré de celui du tag (jamais l'identifiant du tag lui-même, ni sa donnée), et son application. Il sert de déclencheur aux automatisations. |

L'appareil passe « indisponible » quand le lapin se déconnecte (message de dernière volonté). Si
Home Assistant redémarre, le lapin lui renvoie sa description.

## Les sujets

Sous la racine `B` (par exemple `nabz/nabaztag-3f9a1c`) :

| Sujet | Contenu |
|---|---|
| `B/availability` | `online` ou `offline`, retenu |
| `B/state` | l'état du lapin, retenu |
| `B/sleep/state`, `B/ear_left/state`, `B/ear_right/state` | `ON`/`OFF`, positions, retenus |
| `B/button/event`, `B/tag/event` | événements en JSON, jamais retenus |
| `B/<commande>/set` | les commandes |

Les commandes : `sleep` (`ON`, `OFF`), `ear_left` et `ear_right` (0 à 16), `choreography` (le
nom d'une chorégraphie), `podcast` (le nom d'un podcast), `taichi`, `mood`, `weather` et
`reboot` (`PRESS` pour les quatre), `say` (le texte, 255 caractères au plus). Par exemple :

```sh
mosquitto_pub -h broker -u … -P … -t nabz/nabaztag-3f9a1c/ear_left/set -m 10
mosquitto_pub -h broker -u … -P … -t nabz/nabaztag-3f9a1c/say/set -m "Le dîner est prêt !"
```

## Sécurité

- Le lapin n'écoute que `B/<commande>/set`. Toute autre chose est ignorée : une commande inconnue,
  une valeur hors des bornes, un texte trop long. Aucun message n'est transmis tel quel au
  matériel.
- Un message « retenu » (*retained*) est gardé par le broker, qui le renvoie à chaque nouvel
  abonné. Une commande publiée ainsi s'exécute une fois, à sa publication ; le broker la rejoue
  à chaque reconnexion, et le lapin l'ignore alors. Mieux vaut ne pas retenir les commandes.
- Le redémarrage par MQTT est refusé sauf si la ligne MQTT l'autorise.
- La connexion repart de zéro à chaque fois : aucune commande n'attend le lapin sur le broker
  pendant qu'il est éteint.

Le détail technique est dans `nabz-rs/src/mqtt/` ; les commandes, partagées avec l'adresse des
[automatisations](automatisations.md), dans `nabz-rs/src/control.rs`.
