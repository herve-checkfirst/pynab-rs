[English](PROTOCOL.en.md) · **Français**

# Protocole nabd
- [Introduction](#introduction)
- [Exemples](#exemples)
  - [Console interactive](#console-interactive)
  - [Envoyer un ensemble de commandes](#envoyer-un-ensemble-de-commandes)
- [Paquets `state`](#paquets-state)
- [Paquets `info`](#paquets-info)
- [Paquets `ears`](#paquets-ears)
- [Paquets `command`](#paquets-command)
  - [Les sons d'un service tiers](#les-sons-dun-service-tiers)
- [Paquets `message`](#paquets-message)
- [Paquets `cancel`](#paquets-cancel)
- [Paquets `stop`](#paquets-stop)
- [Paquets `wakeup`](#paquets-wakeup)
- [Paquets `sleep`](#paquets-sleep)
- [Paquets `mode`](#paquets-mode)
- [Paquets `asr_event`](#paquets-asr_event)
- [Paquets `ears_event`](#paquets-ears_event)
- [Paquets `ear_event`](#paquets-ear_event)
- [Paquets `button_event`](#paquets-button_event)
- [Paquets `gesture_event`](#paquets-gesture_event)
- [Champ `time` des événements](#champ-time-des-événements)
- [Paquets `rfid_event`](#paquets-rfid_event)
- [Paquets `response`](#paquets-response)
- [Paquets `rfid_write`](#paquets-rfid_write)
- [Paquets `gestalt`, `test`, `config-update` et `shutdown`](#paquets-gestalt-test-config-update-et-shutdown)
- [Paquets `mic_test`, `mic_apply` et `mic_restore`](#paquets-mic_test-mic_apply-et-mic_restore)
- [Paquets `song_signature`](#paquets-song_signature)
- [Paquets `ears_home`](#paquets-ears_home)
- [Paquets `tone`](#paquets-tone)
- [Paquets `sim`](#paquets-sim)
- [Paquets `watch` et `visual`](#paquets-watch-et-visual)

## Introduction

nabd est un serveur TCP/IP et s'interface ainsi avec les démons des services. Il écoute sur le port 10543, sur 127.0.0.1 seulement.

nabd-rs écoute aussi, avec le même protocole, sur la socket Unix `/run/nabd-applis.sock` (ouverte à tout programme du lapin, comme le port) : c'est par elle que les services tiers installés depuis une adresse le joignent, leur unité leur fermant la boucle locale ([applications tierces](docs/applications-tierces.md#sécurité)). `nc -U /run/nabd-applis.sock` y parle comme `nc` au port.
Chaque paquet est sur une ligne (CRLF), encodée en JSON. Chaque paquet comprend un slot "type".

## Exemples

Pour pouvoir vous-même interagir avec le lapin en lui envoyant de tels paquets, il faut avoir activé SSH pour pouvoir vous connecter en ligne de commande (pour des raisons de sécurité, le trafic sur le port du protocole est limité à 127.0.0.1/localhost: accès local depuis le lapin).

### Console interactive

Une fois connecté au lapin, il suffit de lancer la commande suivante pour voir le statut du lapin et lui envoyer une commande en la tapant (validée par un retour à la ligne):
```
 nc -4 -v localhost 10543
```

Un simple Ctrl+C permet de fermer l'utilitaire 'nc'.

### Envoyer un ensemble de commandes

Si vous voulez préparer un ensemble d'actions au préalable (afin de faire une notification, une chorégraphie, juste pour rire...), il suffit de créer un fichier texte contenant une commande par ligne:
```
 {"type":"ears", "left": 10, "right": 15}
 {"type":"ears", "left": 5, "right": 0}
```

Ensuite, ce fichier de paquets peut-être envoyé au processus nabd pour être appliqué:
```
cat mes_commandes.json | nc -4 -w 5 -v localhost 10543
```

Avec nabz, `nabzctl send mes_commandes.json` fait de même, vérifie le fichier avant d'envoyer
quoi que ce soit, et affiche les réponses (voir [nabzctl](docs/nabzctl.md)).

## Paquets `state`

Indication de l'état du lapin. Ce paquet est envoyé lors de la connexion et lors de tout changement d'état.

Émetteur: nabd

- `{"type":"state","state":state}`

Le slot `"state"` peut être :
- `"asleep"` : le lapin dort ;
- `"idle"` : le lapin est éveillé et affiche les infos ;
- `"interactive"` : le lapin est en mode interactif ;
- `"playing"` : le lapin joue une commande ;
- `"recording"` : le lapin écoute une commande vocale (bouton maintenu, voir `asr_event`), ou
  enregistre une prise de la vérification du micro (`mic_test`) ou le son d'un morceau
  (`song_signature`).

## Paquets `info`

Modification de l'animation visuelle du lapin, c'est-à-dire ce qu'il affiche au repos (mode `"idle"`).

Émetteurs: services

- `{"type":"info","request_id":request_id,"info_id":info_id,"animation":animation}`

Le slot `"request_id"` est optionnel et est retourné dans la réponse.

Le slot `"info_id"`, requis, indique l'identification de l'info. C'est cette séquence qui est modifiée. `info_id` est une chaîne.

Une connexion pose au plus **64 infos** (nabd-rs) : une info de plus est refusée (`MalformedPacket`) ; en remplacer ou en retirer une reste possible.

Le slot `"animation"`, optionnel, indique l'animation visuelle. S'il est absent, l'info est supprimée. S'il est présent, c'est un objet:

`{"tempo":tempo, "colors":colors}`

`tempo` est la durée de chaque pas de l'animation, en **dizaines de millisecondes** (un nombre :
`25` = 250 ms), comme le lit pynab et comme le lit nabd-rs.
`colors` est une __[__ liste __]__ de pas, un objet par pas pour les couleurs des leds :

`{"left":color,"center":color,"right":color}`

Pour nabd-rs, les trois slots sont optionnels : une led absente, `null` ou `""` est éteinte
(`{}` = toutes les leds sont éteintes). `color` est un texte : `rrggbb`, de 1 à 6 chiffres
hexadécimaux (`"ff8000"` : orange ; `"00000"` : éteinte), ou exactement 6 chiffres après `#` ou
`0x` (`"#ff8000"`, `"0xff8000"` ; `"#fff"` n'est pas du blanc : il est refusé). Les nombres
(l'ancienne palette 0 à 15) et les noms de couleur ne sont pas pris en charge. nabd-rs refuse le
paquet (réponse d'erreur `MalformedPacket`) si `colors` n'est pas une liste d'objets ou si une
couleur n'est dans aucun de ces formats.

pynab lit chaque couleur avec `int(couleur, 16)` de Python : `null` et `""` y sont éteintes aussi,
mais une led absente de l'objet (clé manquante), `#rrggbb` ou un texte qu'il ne sait pas lire y
provoquent une erreur ; il accepte en revanche des formes que nabd-rs refuse (espaces autour, `_`
entre les chiffres, signe, plus de 6 chiffres). **Pour un service qui marche avec pynab et avec
nabz : les trois leds dans chaque pas, chacune `rrggbb` sans `#`, ou `""` pour éteinte.**

## Paquets `ears`

Modification de la position des oreilles au repos (mode `"idle"`). La position des oreilles en mode interactif peut être modifiée avec un paquet `"command"` via une chorégraphie. Le paquet de type `"ears"` est conçu pour le service mariage d'oreilles.

Émetteurs: services

- `{"type":"ears","request_id":request_id,"left":left_ear,"right":right_ear,"event":boolean}`

Le slot `"request_id"` est optionnel et est retourné dans la réponse.

Les slots `"left"` et `"right"` sont optionnels (un seul est requis), et `left_ear` comme `right_ear` sont des entiers représentant la position.

Le slot `"event"` est optionnel. Il permet de stimuler le service mariage d'oreilles en envoyant un tel paquet au lapin local, sans avoir à bouger ses oreilles à la main
(si `"event"` est `true`, nabd simule un paquet `ears_event` avec la nouvelle position des oreilles).

## Paquets `command`

Commande à exécuter par le lapin.

Émetteurs: services

- `{"type":"command","request_id":request_id,"sequence":sequence,"expiration":expiration_date,"cancelable":cancelable}`

Le slot `"request_id"` est optionnel et est retourné dans la réponse.

Le slot `"expiration"` est optionnel et indique la date d'expiration de la commande. La commande est jouée quand le lapin est disponible (pas endormi, pas en train de faire autre chose) et si la date d'expiration n'est pas atteinte.

Le slot `"sequence"` est requis et `sequence` est une __[__ liste __]__ d'éléments du type :

`{"audio":audio_list,"choreography":choreography}`

Les slots `"audio"` et `"choreography"` sont optionnels.

`audio_list` est une __[__ liste __]__ de sons à jouer. Chaque son est une ressource, ou plusieurs séparées par des ";" (la première trouvée est jouée).

Chaque ressource est un chemin vers un son tel que `"nabmastodon/communion.wav"`. L'algorithme essaie d'abord dans le sous-répertoire de chaque application correspondant à la langue actuelle du lapin (`"sounds/fr_FR"`) puis dans le répertoire `"sounds"`, les applications dans l'ordre alphabétique de leurs dossiers. Le premier son trouvé est celui qui sera joué.

Si la ressource se termine par `"*"` ou `"*.suffixe"`, le son est choisi au hasard parmi la liste des sons correspondants trouvés dans ces répertoires.

Un service tiers peut aussi jouer **ses propres sons** (nabd-rs seulement) : la ressource `"file:<chemin>"` désigne un fichier de son dossier `$STATE_DIRECTORY/sons/`, `<chemin>` étant relatif à ce dossier (`"file:message-12.mp3"`, `"file:2026/a.mp3"`). Voir [Les sons d'un service tiers](#les-sons-dun-service-tiers).

Propre à nabd-rs (nabz 1.15), la musique d'un téléphone, pour l'[enceinte Bluetooth](docs/enceinte-bluetooth.md) : la ressource `"bluetooth:<TAUX>:<CANAUX>:<PCM>"`, par exemple `"bluetooth:44100:2:/org/bluealsa/hci0/dev_00_00_5E_00_53_01/a2dpsnk/source"`, désigne le PCM d'un téléphone chez BlueALSA, déjà décodé (S16_LE). `<TAUX>` est un taux du codec SBC (16000, 32000, 44100 ou 48000), `<CANAUX>` 1 ou 2, `<PCM>` un chemin D-Bus de BlueALSA (`/org/bluealsa/…`, lettres, chiffres, `_` et `/`, 128 caractères au plus). nabd-rs le lit par `bluealsa-cli open <PCM>`, sous l'utilisateur `nobody`, et le joue comme une radio (graves et aigus, **Arrêter**, clic sur la tête) ; le son finit après 10 secondes sans données (un téléphone en pause ou parti). Refusée comme un son introuvable sur la socket des services tiers. C'est nabz qui l'envoie, dans un paquet `message` sans expiration, qu'il annule quand le téléphone s'arrête.

Propre à nabd-rs (nabz 1.19), un son lu à une adresse (`http://` ou `https://` : une radio, un chapitre, le son d'un service) ne mène que là où son adresse le dit. nabd-rs résout lui-même le nom, vérifie chacune de ses adresses (IPv4 et IPv6), puis lance `curl` sur ces adresses seulement (`--resolve`) ; il suit lui-même les redirections, cinq au plus, vérifiées de même. Jamais le lapin lui-même (boucle locale, adresses de lien local, adresses de ses interfaces) ; le réseau de la maison seulement si l'adresse de départ le dit : une adresse IP qui n'est pas publique, ou un nom de la maison, sans point ou finissant par `.local`, `.lan`, `.home`, `.home.arpa`, `.internal` ou `.localdomain`. Un nom de l'Internet ne mène qu'à l'Internet, même résolu de nouveau plus tard (« rebinding DNS »). Un son demandé sur la socket Unix des services tiers ne mène jamais à la maison, même avec une adresse de la maison : nabd-rs juge d'après la socket par laquelle la connexion est arrivée, et tout programme sur cette socket, service tiers reconnu ou non, compte comme une application tierce (nabz 1.21). Une adresse refusée fait échouer le son (`SoundError`, comme un son introuvable).

`choreography` peut être :
- une liste de ressources vers les chorégraphies sur le même mécanisme que les sons, dans les répertoires `choreographies` des différentes applications.
- `"urn:x-chor:streaming"` pour la chorégraphie de streaming avec palette aléatoire.
- `"urn:x-chor:streaming:N"` pour la chorégraphie de streaming avec palette N.
- `"data:application/x-nabaztag-mtl-choreography;base64,<BASE64>"` pour une chorégraphie fournie en Base64

La chorégraphie est jouée pendant la lecture des différents fichiers audios de la liste et est interrompue à la fin de l'audio.
Si aucun son n'est joué, la chorégraphie est jouée jusqu'au bout.
Si la même chorégraphie est indiquée pour les différentes séquences, elle n'est pas interrompue.

Propre à nabd-rs (nabz 1.13), trois slots optionnels d'un élément, pour les longs sons lus à une
adresse (les chapitres des [livres audio](docs/livres-audio.md)) :

- `"start"` : un nombre de secondes ; le premier son de l'élément commence là. Le décodeur y va
  en lisant les trames depuis le début sans les décoder (le saut précis de symphonia) : exact
  quel que soit le débit, d'un fichier comme d'un flux. Au-delà de la fin, le son ne joue rien et
  compte comme joué. Moins de 0, ou autre chose qu'un nombre : 0.
- `"cache"` : `true` garde les sons de l'élément lus à une adresse dans le cache de nabd-rs
  (`/var/cache/nabz/livres/`). curl écrit le son dans un fichier pendant que le décodeur le lit :
  il joue aussitôt, comme un flux, mais le téléchargement prend de l'avance. Coupé (le Wi-Fi), il
  reprend là où il s'était arrêté (`curl -C`), six essais de suite sans rien recevoir, à
  10 secondes d'intervalle ; au-delà, le son s'arrête avec l'erreur `SoundError`. Un son déjà
  complet dans le cache est lu comme un fichier.
- `"preload"` : une adresse (`http://` ou `https://`), téléchargée dans le cache une fois le son
  de l'élément complet : le chapitre suivant.

Le cache garde le son en cours et celui à précharger, rien d'autre : 50 Mo au plus à eux deux,
et toujours 100 Mo libres sur la carte SD (la règle des podcasts). Sans place, ou si le
téléchargement échoue avant son premier octet (un chapitre trop long pour le cache), le son est
lu comme un flux, comme sans cache.

Le slot `"cancelable"` est optionnel. Par défaut, la commande sera annulée par un clic sur le bouton. Si `cancelable` est `false`, la commande n'est pas annulée par le bouton (le service doit gérer le bouton).

### Les sons d'un service tiers

Les sons d'un service tiers restent sur le lapin : il les dépose dans `$STATE_DIRECTORY/sons/` (son dossier d'état, à lui seul), puis les donne à nabd par `"file:<chemin>"` dans `audio_list`, dans un paquet `command` ou `message`.

- **Seulement sur la socket Unix** `/run/nabd-applis.sock`. À la connexion, nabd-rs reconnaît le service à l'autre bout : le processus (identifiants de la socket) tourne dans l'unité `nabz-appli-<nom>.service`, et le dossier d'état de cette unité appartient à son utilisateur. Il ne joue alors que les fichiers de **ce** dossier : `/var/lib/private/nabz-appli-<nom>/sons/`.
- **Partout ailleurs** (port TCP 10543, programme qui n'est pas un service tiers), `file:` est refusé comme un son introuvable.
- `<chemin>` est relatif, fait de noms (ni `..`, ni `.`, ni nom vide). Aucun lien symbolique, à aucun niveau (le dossier `sons` compris) ; un fichier ordinaire seulement (ni tube, ni périphérique, ni dossier) ; 16 Mio au plus (quelques minutes de message). Formats : ceux des autres sons.
- Pas d'alternative : une ressource `file:` est seule (pas de `;`).
- nabd **ouvre le fichier quand il le joue**, pas à la réception du paquet. Le service l'efface quand il veut, de préférence après la réponse au paquet (`ok`, `canceled` ou `SoundError`). Un fichier absent quand vient son tour n'est pas joué : les autres sons de la commande le sont, et la réponse est l'erreur `SoundError`. Effacé pendant la lecture, il est lu jusqu'au bout (nabd l'a ouvert).

## Paquets `message`

Messages à faire diffuser par le lapin.

Émetteurs: services

- `{"type":"message","request_id":request_id,"signature":signature,"body":body,"expiration":expiration_date,"cancelable":cancelable}`

Le slot `"request_id"` est optionnel et est retourné dans la réponse.

Le slot `"expiration"` est optionnel et indique la date d'expiration de la commande. La commande est jouée quand le lapin est disponible (pas endormi, pas en train de faire autre chose) et si la date d'expiration n'est pas atteinte.

Le slot `"signature"` est optionnel et est du type :

`{"audio":audio_list,"choreography":choreography}`

Le slot `"body"` est requis et est une __[__ liste __]__ d'éléments du type :

`{"audio":audio_list,"choreography":choreography}`

Les slots `"audio"` et `"choreography"` sont optionnels.

`audio_list` est une __[__ liste __]__ de sons à jouer, comme pour les paquets `"command"`.
`choreography` est une chorégraphie, comme pour les paquets `"command"`. Cependant, si la chorégraphie n'est pas précisée, alors c'est la chorégraphie de streaming qui est utilisée.

La signature est jouée en premier, suivi du corps du message, puis la signature est rejouée.

Le slot `"cancelable"` est optionnel. Par défaut, la commande sera annulée par un clic sur le bouton. Si `cancelable` est `false`, la commande n'est pas annulée par le bouton (le service doit gérer le bouton).

## Paquets `cancel`

Annule une commande en cours d'exécution (ou programmée).

Émetteurs: services

- `{"type":"cancel","request_id":request_id}`

Le slot `"request_id"` est requis et correspond au slot `"request_id"` de la commande passée. Ne fonctionne que pour les commandes et les messages, pas pour les autres paquets.

## Paquets `stop`

nabz : arrête ce que joue le lapin, comme un clic sur sa tête (le bouton Arrêter de la page Lapin
de l'interface web).

Émetteurs: services

- `{"type":"stop","request_id":request_id}`

La commande ou le message en cours est annulé, avec le son d'abandon, s'il est annulable et
qu'aucun service en mode interactif ne prend le bouton (voir [Paquets `button_event`](#paquets-button_event)) ;
son émetteur reçoit alors le statut `"canceled"`. Contrairement au clic, rien n'est diffusé aux
services : `stop` ne réveille jamais le lapin et n'atteint aucun service.

Réponses :

- `{"type":"response","request_id":request_id,"status":"ok"}` : arrêté ;
- `{"type":"response","request_id":request_id,"status":"error","class":"NotPlaying","message":message}` :
  rien ne joue ;
- `{"type":"response","request_id":request_id,"status":"error","class":"NotCancelable","message":message}` :
  un clic ne l'arrêterait pas non plus (non annulable, ou le bouton va à un service interactif) ;
  la lecture continue.

## Paquets `wakeup`

Réveille le lapin.

Émetteurs: services

- `{"type":"wakeup","request_id":request_id}`

Le slot `"request_id"` est optionnel et est retourné dans la réponse.

## Paquets `sleep`

Endort le lapin. Le lapin s'endort dès que toutes les commandes sont exécutées et qu'il est en mode `"idle"`.

Émetteurs: services

- `{"type":"sleep","request_id":request_id}`

Le slot `"request_id"` est optionnel et est retourné dans la réponse.

## Paquets `mode`

Émetteurs: services

Change le mode pour un service donné.

- `{"type":"mode","request_id":request_id,"mode":mode,"events":events}`

Le slot `"mode"` peut être:
- `"idle"`
- `"interactive"`

Le slot `"events"`, optionnel, est une liste avec:
- `"asr/*"`
- `"button"`
- `"ears"`
- `"gesture"` (propre à nabd-rs, voir [Paquets `gesture_event`](#paquets-gesture_event))
- `"rfid/*"`

Pour le mode `"idle"`, si `"events"` n'est pas précisé, cela est équivalent à la liste vide: le service ne reçoit aucun événement. Si `"asr/*"`, `"button"`, `"ears"`, `"gesture"` ou `"rfid/*"` sont précisés, le service reçoit les événements correspondants lorsque le lapin est éveillé et n'est pas en mode `"interactive"` avec un autre service. Par défaut, le mode est `"idle"`, sans événements.

Dans le mode `"interactive"`, le service prend la main sur le lapin et reçoit les événements précisés. Le lapin cesse d'afficher les infos. Un seul service peut être en mode interactif. Si `"events"` n'est pas précisé : `"ears"` et `"button"`. Les autres services ne reçoivent pas les événements, le lapin ne joue pas les commandes et ne s'endort pas. Le mode interactif s'achève lorsque le service envoie un paquet `"mode"` avec le mode `"idle"` (ou lorsque la connexion est rompue).

## Paquets `asr_event`

Émetteur: nabd

Signifie aux services qu'une commande vocale a été comprise.

Le slot "nlu" contient le détail de la commande comprise, à partir du moteur de NLU.
En particulier, le slot "intent" contient l'intention détectée.

`{"type": "asr_event", "nlu": {"intent": intent}, "time": time}`

L'événement va aux services abonnés à `"asr/<app>"`, où `<app>` est le préfixe de l'intention
(`"asr/nabweatherd"` pour `"nabweatherd/forecast"`), et à `"asr/*"`.

Avec nabd-rs, la reconnaissance est celle de mots-clés de `nabz-kws` (voir
`nabz-rs/kws/README.md`), quand il est installé : bouton maintenu 2 s (`hold`) quand le lapin est
en état `"idle"`, état `"recording"`, nez violet, son `asr/listen.mp3`, écoute jusqu'au relâchement
du bouton (5 s au plus), son `asr/acquired.mp3`, puis l'événement, ou le son `asr/failed/*.mp3` si
rien n'est compris. Pendant l'écoute, `hold` et `up` ne sont pas envoyés comme `button_event`. Sans
`nabz-kws`, `hold` reste un `button_event`. Les intentions :

| Mot-clé | `nlu` |
|---|---|
| « dis-moi » | `{"intent": "nab8balld/8ball"}` |
| « dodo » | `{"intent": "nabclockd/sleep"}` |
| « heure » | `{"intent": "nabclockd/clock"}` |
| « météo » | `{"intent": "nabweatherd/forecast", "date": "2026-11-29T00:00:00+01:00"}` (aujourd'hui) |
| « météo demain » | `{"intent": "nabweatherd/forecast", "date": …}` (demain, à minuit) |
| « pollution » | `{"intent": "nabairqualityd/forecast"}` |
| « radio » | `{"intent": "nabradio/play"}` (propre à nabz : la première radio de la liste ; sans radio, le son d'échec) |
| « surprise » | `{"intent": "nabsurprised/surprise"}` |
| « tai chi » | `{"intent": "nabtaichid/taichi"}` |

## Paquets `ears_event`

Émetteur: nabd

Signifie aux services que les oreilles ont été bougées.
En mode `"idle"`, nabd calcule la position en lançant une détection et envoie aux services (pour le mariage d'oreilles).
Le paquet a alors cette forme :
- `{"type":"ears_event","left":ear_left,"right":ear_right}`

En mode `"interactive"`, nabd envoie un paquet `ear_event` au service interactif (voir ci-dessous).

## Paquets `ear_event`

Émetteur: nabd

En mode `"interactive"`, signifie au service interactif qu'une oreille a bougé (s'il demande les événements `"ears"`).

- `{"type":"ear_event","ear":ear}`

Le slot `"ear"` vaut `"left"` ou `"right"`.

## Paquets `button_event`

Émetteur: nabd

Signifie aux services que le bouton a été appuyé. Est envoyé aux services qui demandent ce type d'événements (mode `"idle"`/`"interactive"`).

- `{"type":"button_event","event":event}`

Le slot `"event"` peut être:
- `"down"`
- `"up"`
- `"click"`
- `"double_click"`
- `"hold"` (bouton maintenu 2 s)
- `"click_and_hold"`

Le triple clic éteint le lapin : il n'est pas diffusé aux services. Hors mode interactif sur le bouton, un clic annule la commande en cours si elle est annulable, et n'est alors pas diffusé non plus.

## Paquets `gesture_event`

Émetteur: nabd (propre à nabd-rs)

Signifie aux services qu'on a penché ou tapoté le lapin : un geste de l'accéléromètre de la carte
TagTagTag (un LIS3DH). Est envoyé aux services qui demandent les événements `"gesture"` (mode
`"idle"`/`"interactive"`). Par exception, `"gesture"` doit toujours être demandé : un service qui
ne le demande pas n'en reçoit aucun, en mode interactif aussi quand `"events"` n'est pas précisé.
Rien n'est envoyé quand le lapin dort, comme pour le bouton.

- `{"type":"gesture_event","gesture":gesture,"time":time}`

Le slot `"gesture"` peut être:
- `"tilt_left"`, `"tilt_right"`, `"tilt_forward"`, `"tilt_back"` : le lapin penché à gauche, à
  droite, en avant (vers son nez) ou en arrière, puis redressé. Le geste compte à partir de 20°
  environ (un geste doux va vers 30°), tenu de 0,4 s à 6 s : ni un choc, ni un lapin posé de
  travers. L'angle se mesure depuis la position de repos du lapin, apprise quand il reste immobile
  2 s, à moins de 25° de la verticale : un lapin posé un peu de travers se penche et se tapote
  comme un lapin droit. Un lapin couché (sur le flanc, sur le dos : 60° et plus de la verticale)
  n'envoie rien.
- `"tap"`, `"double_tap"` : une tape sur la tête ou le corps du lapin immobile et debout depuis 1 s,
  ou deux tapes à moins de 0,6 s. Ils sont envoyés une fois le geste fini, 0,8 s après la première
  tape. Un appui sur le bouton, qui secoue la tête aussi, n'est pas une tape : rien dans les 0,8 s
  qui l'entourent.

Ces seuils sont ceux du réglage d'origine, la sensibilité « normale ». Depuis nabz 1.14, la
rubrique Gestes de la page Lapin choisit une sensibilité pour les inclinaisons et une pour les
tapotements (table `nabd_gesture_tuning`, lue au démarrage et à chaque `config-update` au slot
`"gesture_tuning"`) : « faible », 25° tenus de 0,6 s à 6 s, et une tape au-delà de 500 mg d'un
échantillon au suivant (350 mg à « normale ») ; « forte », 15° tenus de 0,3 s à 7 s, et 300 mg,
toujours au-dessus des secousses des oreilles et du son (261 mg au plus, mesurés). Elle peut aussi
inverser gauche et droite, pour une carte montée autrement : `"tilt_left"` et `"tilt_right"` sont
alors échangés à la source, pour tous les services. Les gestes du paquet `sim` (lapin simulé)
restent ceux qu'il nomme.

Après un geste de l'accéléromètre, rien pendant 1 s. Les oreilles qui tournent et les sons ne font
pas de geste. Sans accéléromètre (une carte qui n'en a pas), aucun `gesture_event` ; la réponse à
`gestalt` le dit (voir plus bas).

Depuis nabz 1.12, nabd-rs fait aussi lui-même l'action choisie pour un geste dans la rubrique Gestes
de la page Lapin (table `nabd_gesture`, lue au démarrage et à chaque `config-update` au slot
`"gestures"`) : après le `gesture_event`, il envoie l'`asr_event` de la commande vocale du mot
choisi (`"heure"`, `"meteo"`, `"meteo_demain"`, `"pollution"`, `"radio"`, `"surprise"`, `"taichi"`,
`"dodo"`, `"dis_moi"` : `nabclient::gestures::ACTIONS`), le même, avec le même `"time"` que le
geste, aux services qui demandent `"asr/<app>"`. L'action `"climate"` n'est pas une commande
vocale : son `asr_event` a l'intent `"nabz/climate"` (`"asr/nabz"`), et nabz dit la température de
la pièce (voir [Le capteur de la pièce](#le-capteur-de-la-pièce)). L'action `"ears_home"` (nabz
1.14) n'envoie rien aux services : nabd-rs recale lui-même les oreilles (comme pour le paquet
[`ears_home`](#paquets-ears_home)), la commande `#` du pilote tagtagtag-ears 1.1 (le tour du
démarrage, qui retrouve la position), puis les remet à leur position de repos ; les paquets qui
arrivent pendant ce temps attendent la fin, et rien n'est envoyé à un pilote plus ancien
(`/sys/module/tagtagtag_ears/version` absent). Seulement quand le lapin est au repos, comme pour la
voix : rien pendant qu'il joue, écoute une commande vocale ou qu'un service est interactif, et rien
n'est mis en attente. Après une action, les gestes n'en font plus pendant 5 s (un geste refait parce
que la réponse tarde ne la fait pas deux fois) ; leur `gesture_event` est envoyé quand même. Au
départ, aucun geste n'a d'action.

## Champ `time` des événements

Les paquets `ears_event`, `ear_event`, `button_event`, `gesture_event` et `rfid_event` portent aussi un slot `"time"` : l'heure de l'événement, en secondes depuis le 1er janvier 1970 (UTC), avec une partie décimale.

## Paquets `rfid_event`

Émetteur: nabd

Signifie aux services qu'un tag NFC a été détecté ou retiré. Est envoyé aux services qui demandent ce type d'événements (mode `"idle"`/`"interactive"`).

- `{"type":"rfid_event", "tech":tech, "uid":uid, "event":event}`

Le slot `"event"` peut être:
- `"detected"`
- `"removed"`

Si `"detected"`, le paquet contient des slots supplémentaires `"support"` et `"tag_info"` décrivant le tag.

Le slot `"support"` peut être:
- `"formatted"`
- `"foreign-data"`
- `"locked"`
- `"empty"`
- `"unknown"`

Si `"formatted"`, le paquet contient des slots supplémentaires `"picture"`, `"app"` et `"data"` décrivant le contenu du tag.

Propre à nabd-rs : un tag **retenu par le lapin** (fichier `nabtags/etat/tags.json` sous
`/opt/nabz/donnees`, écrit par la page Tags NFC, voir la crate `nabtags`) porte `"remembered": true`,
et ses `"picture"`, `"app"` et `"data"` sont ceux du fichier, quel que soit son `"support"`, à
la détection comme au retrait ; ils passent avant ce que le tag contient. Le type d'événement
suit (`rfid/<app>`, ou `rfid/*` sans `"app"` ni `"data"` si l'application retenue est `none`).
Aux tags de l'application `nabshutdown` (numéro 15, propre à nabz), nabz répond par un paquet
`shutdown` (mode `reboot` si leur donnée vaut `"reboot"`, `shutdown` sinon), sauf dans la minute
qui suit son démarrage. Aux tags de l'application `nabpodcastd` (numéro 16, propre à nabz), nabz
répond par un paquet `command` qui joue le dernier épisode du podcast dont leur donnée est le
numéro du podcast (son numéro dans la ligne). À un tag dont la cible manque (radio retirée de la liste,
webhook sans URL, chorégraphie non enregistrée, podcast retiré ou sans épisode), nabz répond,
quelle que soit l'application, par un paquet `command` qui joue le son d'échec `nabd/abort.wav`.

## Paquets `response`

Émetteur: nabd

Réponse de nabd à un paquet d'un service.

- `{"type":"response","request_id":request_id,"status":"ok"}`
- `{"type":"response","request_id":request_id,"status":"canceled"}`
- `{"type":"response","request_id":request_id,"status":"expired"}`
- `{"type":"response","request_id":request_id,"status":"error","class":class,"message":message}`

Le statut `"ok"` signifie que l'info a été ajoutée ou que la commande a été exécutée ou le mode changé. Dans le cas d'une commande, cette réponse est envoyée lorsque la commande est terminée. Idem pour le paquet `"sleep"`. Le slot `"request_id"`, s'il est présent, reprend l'id fourni dans la requête.

Le statut `"canceled"` signifie que l'utilisateur a annulé la commande avec le bouton.

Propre à nabd-rs : un paquet `"command"` ou `"message"` dont un son n'a pas pu être joué (son
introuvable, impossible à décoder, échec du décodeur ou d'aplay) répond
`{"type":"response","request_id":request_id,"status":"error","class":"SoundError","message":"a sound could not be played"}`,
et non `"ok"` ; `"canceled"` l'emporte toujours. nabz ne compte alors pas l'épisode d'un podcast
comme écouté.

Propre à nabd-rs (nabz 1.13) : les réponses `"canceled"` et `"error"` (`SoundError`) d'un paquet
`"command"` ou `"message"` disent aussi où il s'est arrêté, dès qu'un de ses sons a commencé :
`"position":{"sound":rang,"seconds":secondes}`. `rang` est celui du son qui jouait, à partir de
0, dans l'ordre de la séquence (pour un message : la signature, le corps, la signature), chaque
ressource comptée, même introuvable ; tous joués, c'est leur nombre. `secondes` est le temps
atteint dans ce son, départ (`"start"`) compris, à la milliseconde : le son pris par aplay, en
avance d'une demi-seconde au plus sur ce qu'on entend (le tampon d'aplay).

- `{"type":"response","request_id":request_id,"status":"canceled","position":{"sound":0,"seconds":754.25}}`

Propre à nabd-rs (nabz 1.21) : quand le son en échec est un son à une adresse que `curl` n'a pas pu
ouvrir (avant toute réponse du serveur), la réponse `SoundError` porte aussi le code de sortie de
`curl` : `"curl":56` (6 nom introuvable, 7 connexion refusée, 22 erreur HTTP, 28 délai dépassé, 35
ou 60 connexion sécurisée refusée, 52 réponse vide, 56 connexion coupée). L'interface le dit en
clair ; le journal de nabd-rs garde le code et son sens. curl abandonne la connexion à un flux au
bout de 3 secondes (code 28). nabd-rs résout le nom d'un flux d'un message dès le début du message,
pendant le mouvement des oreilles et la signature (les deux premiers noms du message au plus), et
l'abandonne 7 secondes après ce début, redirections comprises (code 6 ; un autre flux : 7 secondes
après le début de sa propre résolution). Un son gardé dans le cache n'est pas résolu d'avance : il
attend son nom 15 secondes depuis le début de sa propre résolution, puis réessaie (nabz 1.22).

Le statut `"expired"` signifie que la commande est expirée.

Le statut `"error"` signifie une erreur dans le protocole, ou, pour la classe `SoundError`, un son qui n'a pas pu être joué. `class` et `message` sont des chaînes.

Propre à nabd-rs (nabz 1.14) : au plus **1000 paquets** attendent leur tour dans la file de nabd
(`command`, `message`, `sleep`, `mode` interactif, `test`, `rfid_write` qui attendent que le lapin
soit au repos). Un paquet de plus est refusé tout de suite, sans être joué :
`{"type":"response","request_id":request_id,"status":"error","class":"QueueFull","message":"Too many packets waiting (1000 at most)"}`.
La file se vide à mesure que le lapin joue ; un paquet envoyé ensuite est accepté.

## Paquets `rfid_write`

Utilisés en interne pour la configuration des tags RFID. Après une écriture réussie, nabd-rs
n'annonce pas de nouveau le tag (`rfid_event` `"detected"`) : il attend son retrait, comme
après une lecture, puis envoie `"removed"`.

## Paquets `gestalt`, `test`, `config-update` et `shutdown`

Utilisés en interne pour la communication entre le site web et nabd.

Propre à nabd-rs : sur un Raspberry Pi qui a le capteur `rpi_volt` du noyau, la réponse à
`gestalt` donne aussi
`"hardware":{…,"supply":{"low_now":low_now,"drops":drops,"last_drop_ago":last_drop_ago,"watched_for":watched_for}}` :
si la tension est trop basse en ce moment (`low_now`, `true` ou `false`) ; le nombre de baisses
de tension vues (`drops` ; une baisse compte une fois, quelle que soit sa durée, et des baisses à
moins de 2 s environ l'une de l'autre comptent pour une) ; depuis combien de secondes la dernière
a commencé (`last_drop_ago`, `null` s'il n'y en a pas eu : une durée et non une date, le Pi
n'ayant pas d'horloge à lui avant que le réseau la règle) ; et depuis combien de secondes la
tension est surveillée (`watched_for` : depuis le démarrage de nabd-rs, ou depuis qu'il a trouvé
le capteur). Le noyau remet l'alarme à zéro toutes les 2 s environ ; nabd-rs la lit chaque
seconde, dans un fil à lui, et n'en manque donc presque aucune (seule une lecture en retard de
plus d'une seconde le peut). Sans capteur, ou tant qu'il ne se lit pas, il n'y a pas de
`"supply"`. Le compte repart avec nabd-rs (une mise à jour, un redémarrage) ; le journal du noyau
(`journalctl -k`, « Undervoltage detected! ») garde les baisses précédentes quand le journal est
gardé d'un démarrage à l'autre, comme sur l'image de nabz.

Propre à nabd-rs aussi : `"left_ear_status"` et `"right_ear_status"` (`"ok (position=N)"`,
`"ok (position unknown)"` ou `"broken"`, comme pynab) n'attendent pas la fin d'un mouvement des
oreilles : pendant un mouvement (un paquet `ears`, un coucher), ils donnent la position visée, où
l'oreille s'arrêtera ; hors mouvement, la réponse du pilote. `"ok (position unknown)"` veut dire
que nabd-rs ne la connaît pas : une oreille bougée à la main, ou qui retrouve sa position
(démarrage, recalage), jamais une oreille simplement en route (1.15 ; avant, environ 1,5 s
d'`unknown` après un paquet `ears`). Le lapin simulé (`--simulated`), lui, donne pendant un
mouvement l'encoche que l'oreille passe.

Propre à nabd-rs aussi : `"hardware":{…,"accelerometer":accelerometer}`, `null` sans
accéléromètre, sinon `{"gravity":[x,y,z]}` : la pesanteur vue par la puce, moyenne des
dernières 200 ms, en millièmes de g (debout, `y` vers -1000), ou `{"gravity":null}` tant que la
puce ne se lit pas, et toujours sur le lapin simulé.

Propre à nabd-rs aussi : `"hardware":{…,"simulated":simulated}`, `true` si nabd-rs tourne sur
le matériel simulé d'une machine sans la carte (Docker, qemu), demandé par `nabd-rs run
--simulated` ou `NABD_SIMULATED=1`, et `false` sinon. Le lapin simulé est un `"2022_NFC"` sans
micro (`"sound_input":false`) ni `"supply"`, dont le bouton, les oreilles, le lecteur de tags
(`"rfid":true` s'il a démarré) et l'accéléromètre (`{"gravity":null}`) sont des modèles : le bouton
est lu comme le vrai, les oreilles prennent les commandes et bougent comme les vraies
(`"ok (position=0)"` au départ), le lecteur lit et écrit les tags comme le vrai, l'accéléromètre
envoie les gestes qu'on lui fait faire, et les paquets [`sim`](#paquets-sim) font la main qui les
touche, pose les tags et fait les gestes. Ses sons sont décodés comme sur le vrai, puis joués sans carte son, en silence, à
leur rythme : une commande dure ce que durent ses sons, et `SoundError` ne vient que d'un son
introuvable ou indécodable ; le journal de nabd-rs dit chaque son lancé. `shutdown` ne l'éteint ni
ne le redémarre. Sur un vrai lapin (oreilles, lecteur de tags, carte son TagTagTag ou HiFiBerry, ou
overlay du lapin dans le device tree, posé par le firmware même si un pilote manque), la simulation
est refusée : nabd-rs le note en erreur dans son journal et tourne sur le vrai matériel, avec
`"simulated":false`. Son capteur de la pièce mesure toujours 30,0 °C et 35 % (voir
[Le capteur de la pièce](#le-capteur-de-la-pièce)).

Propre à nabd-rs aussi, sur tout lapin, vrai ou simulé :
`"hardware":{…,"leds":[{"color":color,"pulse":pulse},…]}`, ce que nabd-rs fait montrer aux cinq
leds, dans l'ordre nez, gauche, centre, droite, bas (sans bande de leds, comme sur le lapin
simulé, rien ne s'allume). `color` est la couleur en `rrggbb`, toujours six chiffres
hexadécimaux en minuscules (une forme que les paquets `info` acceptent), `"000000"` pour
éteinte ; `pulse` vaut `true` si la led pulse vers cette couleur (elle passe alors du noir à la
couleur et revient au noir, en 4 s), `false` si elle la garde fixe. C'est la couleur demandée,
et non celle qu'affiche la led à un instant de la pulsation ; une animation `info`, elle, change
les couleurs à chacun de ses pas.

### Le capteur de la pièce

Propre à nabd-rs (nabz 1.12) : `"hardware":{…,"climate":climate}`, la température et
l'humidité de la pièce, mesurées une fois par minute par le capteur de la carte (un Si7020 ou un
Si7021 à l'adresse 0x40 du bus I2C, cherché au démarrage) :

```json
"climate": null                       // pas de capteur (le nabd de pynab : pas de champ)
"climate": {"reading": null}          // un capteur, pas de mesure depuis 3 minutes
"climate": {"reading": {
  "temperature": 20.4, "humidity": 61.0,              // la pièce, corrigée : ce qu'on affiche
  "board_temperature": 28.1, "board_humidity": 38.45, // la carte, brutes
  "board_steady_temperature": 28.1,                   // la carte sans la chaleur du lapin (1.14)
  "temperature_offset": -7.7, "humidity_offset": 0.0, // la correction appliquée
  "settled": true, "age": 23}}                        // stable, âge de la mesure en secondes
```

La carte est plus chaude que la pièce : la température de la pièce est la température stable de
la carte (`board_steady_temperature`) plus `temperature_offset` (°C) ; l'humidité de la pièce est celle de la carte, plus `humidity_offset`
(points), recalculée à la température de la pièce au même point de rosée (formule de Magnus),
bornée à 0–100 %. `temperature_offset` et `humidity_offset` valent −7,7 et 0 tant que personne ne
les a corrigés (table `nabd_climate`, page Lapin, relue au `config-update` du slot `"climate"`).
`settled` vaut `false` pendant les 45 premières minutes après le démarrage du Pi (la carte chauffe
encore : la correction n'est pas juste). Les valeurs sont arrondies au centième. Une mesure
aberrante est écartée : une température de la carte hors de −10 à 70 °C, une trame de zéros. Le
lapin simulé a un capteur qui mesure toujours 30,0 °C et 35 % sur la carte, `settled` à `true`.

Propre à nabd-rs (nabz 1.14) : `board_steady_temperature` écarte la chaleur du lapin lui-même.
Quand il joue un son, son amplificateur chauffe le capteur (+1,7 °C en 6 minutes d'une chanson,
mesuré sur un lapin, redescendu dès l'arrêt), alors qu'une pièce ne se réchauffe pas si vite.
Pendant un son et les 10 minutes qui suivent, elle garde sa dernière valeur (une baisse passe) ;
le reste du temps, elle suit la carte, mais ne monte pas de plus de 0,5 °C par quart d'heure ;
une baisse passe toujours, ce qui la ramène à la carte quand le lapin a refroidi. Pendant les
45 premières minutes, c'est la température de la carte. nabd-rs regarde si un son joue à chaque
mesure, une fois par minute. L'humidité de la pièce garde la vapeur d'eau mesurée (celle de la
carte à sa température brute) : la chaleur du lapin ne la change pas. Sans ce champ (le nabd de
pynab, nabd-rs avant la 1.14), c'est `board_temperature`.

nabz garde l'historique (table `nabd_climate_reading`, une ligne par minute, les valeurs brutes
de la carte et sa température stable, 8 jours), dit la température quand on le lui demande (action `"climate"`, bouton de
la page Lapin) et, si on les allume, les alertes « L'air est trop sec. » ou « trop humide. ». nabz
et la page Lapin corrigent eux-mêmes la carte avec la correction de la table : ils ne dépendent
pas du moment où nabd-rs l'a relue.

### Le paquet `config-update`

Le paquet `config-update` (`{"type":"config-update","service":"nabd","slot":slot}`) dit à nabd
qu'un réglage a changé en base. nabd-rs relit, selon `slot`, `"locale"` (la langue),
`"heartbeat"` (la couleur du battement de cœur, table `nabd_heartbeat`), `"gestures"` (les
actions des gestes, table `nabd_gesture`, voir [Paquets `gesture_event`](#paquets-gesture_event)),
`"climate"` (la correction du capteur de la pièce, table `nabd_climate`, voir
[Le capteur de la pièce](#le-capteur-de-la-pièce)) ou `"gesture_tuning"` (la sensibilité des
gestes, table `nabd_gesture_tuning`, voir [Paquets `gesture_event`](#paquets-gesture_event)),
puis répond `ok` ; un réglage qui ne se lit pas garde sa valeur. Il lit aussi ces réglages au
démarrage, jusqu'à y arriver (PostgreSQL peut démarrer après lui) : 5 s après un échec, puis
deux fois plus longtemps à chaque fois, une minute au plus.

## Paquets `mic_test`, `mic_apply` et `mic_restore`

Propres à nabd-rs : la vérification et le réglage du micro, pour la page « Micro » de nabweb-rs
(qui n'a accès ni à la carte son ni aux réglages du mixer). Voir `nabz-rs/kws/README.md`,
« Régler le micro ».

Émetteurs: services (nabweb-rs)

- `{"type":"mic_test","request_id":request_id,"step":step}`
- `{"type":"mic_test","request_id":request_id,"step":step,"capture":capture,"boost":boost}`

Une prise : `"step"` vaut `"silence"` (3 s) ou `"speech"` (4 s). Seulement si le lapin est en
état `"idle"` et qu'aucun paquet n'attend d'être joué ; il passe en état `"recording"` le temps
de la prise : nez violet, signal sonore `asr/listen.mp3`, enregistrement, puis retour à `"idle"`
avant la réponse. Avec `"capture"` (0 à 63) et `"boost"` (0 à 3, les deux ensemble), ces gains
sont réglés pour la prise seulement, mixerd mis en pause (SIGSTOP) car il remet aussitôt ses
propres gains, puis gains et mixerd remis comme avant (même après une erreur, et mixerd même si
la prise est abandonnée). Rien n'est gardé de l'enregistrement. La réponse arrive en 15 s au
plus. Réponses :

- `{"type":"response","request_id":request_id,"status":"ok","levels":levels,"gains":gains,"channel":channel,"channel_fixed":channel_fixed}`
- `{"type":"response","request_id":request_id,"status":"error","class":"StateError","message":message,"state":state}`
- `{"type":"response","request_id":request_id,"status":"error","class":"MicrophoneError","message":message}`

Par exemple :

```json
{"type":"response","request_id":request_id,"status":"ok",
 "levels":{"seconds":3.0,"channels":[{"offset":0.001,"rms_dbfs":-62.3,"hum":0.85,"peak_dbfs":-30.1,"clipped":0.0,"loudest_dbfs":-61.8}, …]},
 "gains":{"capture":[39,39],"boost":[3,3]},"channel":1,"channel_fixed":false}
```

`"levels"` : les niveaux de chaque canal mesurés par `nabz-kws micro measure --json` (décalage
continu en part de la pleine échelle, bruit après le passe-haut de 100 Hz, part de l'énergie sous
100 Hz, pic, part d'échantillons écrêtés, niveau de la seconde et demie la plus forte) ;
`"gains"` : ceux de la prise ; `"channel"` : le canal des commandes vocales ;
`"channel_fixed"` : `true` si la variable `NABD_KWS_CHANNEL` de nabd-rs.service le fixe.

`"StateError"` : le lapin n'est pas au repos, ou des paquets arrivés pendant la prise précédente
(l'heure, un `sleep`…) attendent d'être joués : ils passent avant. `"state"` donne l'état du
lapin (`"idle"` quand des paquets attendent) : la page réessaie un peu plus tard, sauf si le
lapin dort (`"asleep"`). `"MicrophoneError"` : une erreur matérielle (micro occupé, arecord ou
amixer absent, gains qui n'ont pas pu être remis).

- `{"type":"mic_apply","request_id":request_id,"capture":capture,"boost":boost,"channel":channel}`

Garde un réglage : les clés du micro de `/var/lib/tagtagtag-sound/mixer.conf`
(`microphone-enabled`, `input1-base`, `capture-base`) sont réécrites, les autres lignes gardées
telles quelles (copie `mixer.conf.avant-calibration` la première fois, vide s'il n'y avait pas de
fichier), `tagtagtag-mixerd` le relit (SIGUSR1), et le canal (0 ou 1) des commandes vocales va
dans `/var/lib/nabz/micro.json`. Réponses :

- `{"type":"response","request_id":request_id,"status":"ok","channel_fixed":channel_fixed}`
- `{"type":"response","request_id":request_id,"status":"error","class":class,"message":message}`

`"channel_fixed"` : `true` si `NABD_KWS_CHANNEL` décide du canal quoi que dise `micro.json`. La
classe d'erreur est `"MicrophoneError"`, ou `"StateError"` (avec `"state"`) pendant une prise ou
une commande vocale.

- `{"type":"mic_restore","request_id":request_id}`

Revient au réglage d'avant le premier `mic_apply` : les clés du micro de `mixer.conf` reprennent
les valeurs de la copie (retirées si elle n'en a pas), les autres lignes, comme le volume du
haut-parleur, restent telles qu'elles sont ; la copie et `micro.json` sont retirés, mixerd relit
le fichier. Réponses :

- `{"type":"response","request_id":request_id,"status":"ok","restored":restored}`
- `{"type":"response","request_id":request_id,"status":"error","class":class,"message":message}`

`"restored"` vaut `false` s'il n'y avait rien à rétablir (aucun `mic_apply` avant : le réglage en
place est déjà celui d'origine). La classe d'erreur est `"MicrophoneError"`, ou `"StateError"`
(avec `"state"`) pendant une prise ou une commande vocale.

## Paquets `song_signature`

Propre à nabd-rs : l'écoute de l'application « Quel est ce morceau ? » de nabz
([docs/morceau.md](docs/morceau.md)). nabd-rs enregistre le son autour du lapin et en calcule la
**signature** au format de Shazam (les pics de son spectre, l'algorithme de SongRec :
`nabz-rs/nabd-rs/src/signature.rs`) ; le son lui-même ne quitte jamais nabd-rs, et rien n'en est
gardé.

Émetteurs: services (nabz)

- `{"type":"song_signature","request_id":request_id}`

Seulement si le lapin est en état `"idle"` et qu'aucun paquet n'attend d'être joué ; il passe en
état `"recording"` le temps de l'écoute, comme pour une commande vocale : nez violet, signal
sonore `asr/listen.mp3`, 10 s d'enregistrement du canal des commandes vocales (16 kHz, le lecteur
NFC en pause : son champ ajoute un bourdonnement au micro), puis `asr/acquired.mp3` pendant le
calcul de la signature, et retour à `"idle"` avant la réponse. Les gains du micro sont ceux en
place. Réponses :

- `{"type":"response","request_id":request_id,"status":"ok","signature":signature,"samplems":samplems,"peaks":peaks}`
- `{"type":"response","request_id":request_id,"status":"error","class":"StateError","message":message,"state":state}`
- `{"type":"response","request_id":request_id,"status":"error","class":"MicrophoneError","message":message}`

`"signature"` : la signature, une adresse `data:audio/vnd.shazam.sig;base64,…` (quelques
kilooctets) ; `"samplems"` : la durée enregistrée, en millisecondes ; `"peaks"` : le nombre de
pics (0 pour un silence). `"StateError"` : le lapin n'est pas au repos, ou des paquets attendent
(`"state"` vaut alors `"idle"`), comme pour `mic_test`. `"MicrophoneError"` : l'enregistrement a
échoué (micro occupé, arecord absent).

## Paquets `ears_home`

Propre à nabd-rs (nabz 1.20) : le recalage des oreilles de l'action `"ears_home"` d'un geste (voir
[Paquets `gesture_event`](#paquets-gesture_event)), demandé par un service ; c'est la commande
`/recaler` des bots de nabz.

Émetteurs: services (nabz)

- `{"type":"ears_home","request_id":request_id}`

Réponses, en 2 s au plus (le tour des oreilles n'est pas attendu) :

- `{"type":"response","request_id":request_id,"status":"ok"}`
- `{"type":"response","request_id":request_id,"status":"error","class":"StateError","message":message,"state":state}`
- `{"type":"response","request_id":request_id,"status":"error","class":"EarsError","message":message}`

`"ok"` : le recalage commence (ou il était déjà en cours), sûrement : nabd-rs a déjà pris le verrou
du repos ; LED cyan, la commande `#` à chaque oreille, puis leur position de repos, comme pour le
geste. `"StateError"` : le lapin n'est pas au repos (il dort, joue, écoute une commande vocale, un
service est interactif, ou ce qu'il faisait ne finit pas dans les 2 s) ; rien n'est mis en attente.
nabz dit de réessayer plus tard, ou, si `"state"` vaut `"playing"` (une radio, par exemple),
d'arrêter d'abord ce qui joue d'un appui sur la tête. `"EarsError"` : le pilote des oreilles ne
prend pas `#` (avant tagtagtag-ears 1.1) ; rien ne lui est envoyé.

## Paquets `tone`

Les basses et les aigus du haut-parleur, appliqués par nabd-rs à tous les sons (la puce WM8960
n'a pas de réglage de tonalité) : deux filtres en plateau, vers 200 Hz et vers 4 kHz, de −6 à
+6 dB, en décibels entiers ; basses et aigus à 0 (le réglage par défaut) laissent le son tel
quel. Le réglage est gardé dans `/var/lib/nabz/tone.json` et s'applique aussi au son en cours.

- `{"type":"tone","request_id":request_id}` : le réglage en vigueur ;
- `{"type":"tone","request_id":request_id,"bass":bass,"treble":treble}` : le change et le garde.

Réponses :

- `{"type":"response","request_id":request_id,"status":"ok","bass":bass,"treble":treble}`
- `{"type":"response","request_id":request_id,"status":"error","class":class,"message":message}`

La classe d'erreur est `"MalformedPacket"` (une valeur absente, pas entière ou hors de −6 à 6) ou
`"ToneError"` (le fichier n'a pas pu être écrit : rien n'est changé).

## Paquets `sim`

Propres à nabd-rs : une main sur le lapin simulé (`nabd-rs run --simulated`, voir le paquet
`gestalt`), pour l'essayer sans lapin. Ce que la main fait passe par le même chemin que sur un
vrai lapin : les services reçoivent les mêmes `button_event`, `ears_event`, `ear_event`,
`gesture_event` et `rfid_event`.

Émetteurs: services, outils (`nabzctl sim`)

- `{"type":"sim","request_id":request_id,"button":button}`

`button` vaut `"down"` (le bouton appuyé, jusqu'à `"up"`), `"up"` (relâché) ou `"click"` (appuyé
puis relâché). Le bouton simulé est lu toutes les 5 ms, comme le vrai, et ses gestes (`"click"`,
`"double_click"`, `"hold"`, `"click_and_hold"`, le triple clic) viennent du même automate, aux
mêmes délais. La réponse vient une fois chaque changement tenu, au moins 100 ms appuyé et
20 ms relâché, si bien que deux `"click"` de suite sur une connexion font un
double clic, trois un triple clic, et `"down"` suivi de `"up"` plus de 2 s après un `"hold"`,
envoyé dès les 2 s passées. Le bouton est le même pour toutes les connexions : le dernier
changement l'emporte.

Le triple clic éteint le lapin, comme sur un vrai : le lapin simulé, que `shutdown` n'éteint pas,
n'exécute alors plus aucune commande mais nabd-rs répond encore aux paquets ; il faut relancer
nabd-rs.

- `{"type":"sim","request_id":request_id,"ear":ear,"position":position}`

L'oreille `ear` (`"left"` ou `"right"`) tournée à la main jusqu'à `position` (0 à 16). Comme
avec le vrai pilote, sa position devient inconnue (`"ok (position unknown)"` dans `gestalt`). En
mode interactif, le service reçoit `ear_event` et nabd-rs ne cherche pas la position. Sinon
nabd-rs, 0,5 s plus tard, la cherche : l'oreille tourne en avant jusqu'à passer le grand trou du
codeur (l'espace entre les trous 13 et 14, large comme 4 trous), où la position redevient
connue, puis revient à sa position, d'un tour au plus (4 s environ). nabd-rs garde les positions
trouvées et les envoie aux services dans un `ears_event`, sauf si le lapin dort : il les cherche
et les garde alors sans rien envoyer.

Un déplacement de l'oreille vers une position (`go` du pilote : paquet `ears`, chorégraphies qui
vont à une position) depuis une position inconnue commence lui aussi par cette recherche, dans
son sens : en avant, comme ci-dessus ; en arrière, l'oreille tourne en arrière jusqu'à passer le
grand trou, de 14 à 13. Elle va ensuite à la position demandée dans le même sens si celle-ci est
à 9 trous au plus, dans l'autre sinon. Un déplacement d'un nombre de trous (`move` du pilote)
laisse la position inconnue. Le pilote ne voit pas de main pendant que l'oreille tourne : la main
attend la fin du mouvement en cours, et la réponse vient après.

- `{"type":"sim","request_id":request_id,"tag":{"tech":tech,"uid":uid}}`
- `{"type":"sim","request_id":request_id,"tag":null}`

Un tag posé sur le nez, à la place de celui qui y était (retiré), ou le tag retiré (`null`).
`tech` vaut `"st25tb"` (un ztamp du Nabaztag) ou `"iso14443a_t2t"` (une étiquette NFC, une
NTAG213), `uid` est l'UID comme dans `rfid_event` et `rfid_write` (8 octets pour `"st25tb"`, 4, 7
ou 10 pour `"iso14443a_t2t"`, en hexadécimal, `:` facultatifs). Le tag est posé tel qu'il a été
retiré la dernière fois (écrit entre-temps : le lecteur garde les 16 derniers tags retirés), vierge
la première fois : un ST25TB effacé, un T2T formaté NDEF sans message, aucun verrouillé. Pour
programmer un tag, `rfid_write` l'écrit sur le nez, puis il est retiré et reposé : il revient écrit.
Reposer le tag déjà sur le nez le soulève : il est signalé `"removed"` puis `"detected"` (rien
pendant une pause, voir plus bas). Un ST25TB n'est lu que si pynab connaît son modèle par son UID
(l'UID d'un SRI512 commence par `d0:02:18` à `d0:02:1b`), sinon il est signalé `"unknown"` sans
être lu.

Le lecteur simulé suit la même marche que le vrai, sans la radio. La réponse vient tout de suite,
le `rfid_event` suit (sans ordre garanti entre les deux) : `"detected"`, avec le décodage du vrai
lecteur (`support`, `app`, `data`, `picture`, `tag_info` : `model` pour un ST25TB, `sak` pour un
T2T, et `ndef` s'il porte des enregistrements), puis
`"removed"` quand le tag est retiré. Un `rfid_write` écrit le tag posé si c'est celui demandé
(même `tech`, même `uid`), sans nouveau `"detected"` : le lecteur attend son retrait. Sans ce tag
sur le nez, il attend que le tag soit posé ou que le délai de `rfid_write` passe (`"timeout"`), et
ne découvre rien d'autre entre-temps, comme le vrai. Pendant une pause du lecteur (une commande
vocale, une prise de la vérification du micro), rien n'est lu, signalé ni écrit ; à la reprise, le
lecteur voit ce qui a changé : le tag suivi et toujours là n'est pas signalé de nouveau, un tag
parti est signalé `"removed"`, un tag posé entre-temps `"detected"`.

- `{"type":"sim","request_id":request_id,"gesture":gesture}`

Un geste de l'accéléromètre (voir [Paquets `gesture_event`](#paquets-gesture_event)) : `gesture`
vaut `"tilt_left"`, `"tilt_right"`, `"tilt_forward"`, `"tilt_back"`, `"tap"` ou `"double_tap"`.
Le geste est envoyé aux services comme celui de la vraie puce, sauf si le lapin dort.

Réponses :

- `{"type":"response","request_id":request_id,"status":"ok"}`
- `{"type":"response","request_id":request_id,"status":"error","class":class,"message":message}`

La classe d'erreur est `"NotSimulated"` sur un lapin qui n'est pas simulé (il refuse tout paquet
`sim`), `"ButtonUnavailable"` pour un paquet `button` si le bouton simulé n'a pas pu démarrer
(nabd-rs l'a noté en erreur dans son journal ; les oreilles et le lecteur de tags restent
utilisables), `"ReaderUnavailable"` pour un paquet `tag` si le lecteur simulé n'a pas pu démarrer
(nabd-rs l'a noté en erreur dans son journal ; le bouton et les oreilles restent utilisables),
ou `"MalformedPacket"` : pas exactement un de `"button"`, `"ear"`, `"tag"` et `"gesture"`, un
bouton autre que `"down"`, `"up"` ou `"click"`, une oreille autre que `"left"` ou `"right"`, une
position absente, pas entière ou hors de 0 à 16, un `tag` qui n'est ni un objet ni `null`, un
`tech` autre que `"st25tb"` ou `"iso14443a_t2t"`, un `uid` absent, pas hexadécimal ou d'une
longueur que le type n'a pas, un geste qui n'est pas dans la liste ci-dessus.

## Paquets `watch` et `visual`

Propres à nabd-rs : observer le lapin (ses leds, ses oreilles, son état), pour que la page
« Lapin » de nabweb-rs le dessine tel qu'il est. L'observation ne prend pas le contrôle du lapin :
elle n'interroge jamais les oreilles, ne change ni le mode interactif ni les destinataires des
événements.

Émetteurs: services (nabweb-rs)

- `{"type":"watch","request_id":request_id}`

La connexion observe le lapin jusqu'à sa fermeture. Réponses :

- `{"type":"response","request_id":request_id,"status":"ok"}`
- `{"type":"response","request_id":request_id,"status":"error","class":"TooManyWatchers","message":message}` :
  8 connexions observent déjà ; la connexion reste une connexion ordinaire.

Un second `watch` sur la même connexion répond `ok` sans rien changer. Une connexion qui observe ne
fait qu'observer : tout autre paquet y reçoit une erreur `"MalformedPacket"` (« This connection
watches: only watch packets »), et l'observation continue ; il faut une autre connexion pour les
commandes. Comme toute connexion, elle reçoit aussi les paquets `state`, et les événements qu'elle a
demandés avant d'observer : la page Lapin de nabweb-rs demande `"gesture"` (paquet `mode`) avant
`watch`, pour montrer le geste reconnu. Elle ne compte pas dans le `"connections"` de `gestalt`. Un
nabd plus ancien (nabd-rs avant la 1.11, le nabd de pynab) ne connaît pas `watch` : il répond une
erreur (`"MalformedPacket"`, « Packet of unknown type », pour nabd-rs) et n'envoie aucun `visual`.

Émetteur: nabd

```json
{"type":"visual","state":"idle","hardware":{
  "simulated":false,"turn_ms":4500,"ears":[{"target":3,"remaining_ms":-400},null],
  "leds":[{"color":"000000","pulse":false},{"color":"000000","pulse":false},
          {"color":"000000","pulse":false},{"color":"000000","pulse":false},
          {"color":"8000ff","pulse":true,"phase_ms":1250}]}}
```

Le premier `visual` suit la réponse `ok`. nabd-rs relève ensuite l'état toutes les 50 ms et envoie
un `visual` quand il a changé, et le même au moins toutes les 10 s : une connexion qui n'a rien
reçu depuis plus de 10 s peut tenir nabd pour parti. Un seul relevé sert à toutes les connexions
qui observent, et il n'y en a aucun quand aucune n'observe. Comme pour tout service, une
connexion qui ne lit pas ses paquets est fermée.

`state` est l'état du lapin, comme dans les paquets `state`. `simulated` est celui de `gestalt`.
`leds` suit l'ordre et le format des `"leds"` de `gestalt` ; une led qui pulse donne en plus
`phase_ms`, le temps passé dans son cycle de 4 s (0 à 3999, le cycle partant du noir), pour qu'un
dessin pulse en même temps qu'elle. La même pulsation demandée de nouveau continue son cycle.

`ears` donne les oreilles dans l'ordre gauche, droite. Chacune est `null` si sa position est
inconnue (tournée à la main, jusqu'à la recherche suivante) ou si elle est en panne, sinon
`{"target":target,"remaining_ms":remaining_ms}` : `target`, la position où l'oreille s'arrête (0 à
16), et `remaining_ms`, le temps estimé avant qu'elle y soit, en millisecondes, négatif si elle
tourne en arrière, nul à l'arrêt. Le mouvement est estimé d'après les commandes acceptées par le
pilote, chacune partant de la position où la précédente s'arrête, et un tour durant `turn_ms`
millisecondes (4500 sur un vrai lapin, mesuré sur une carte TagTagTag ; 4000 sur le lapin
simulé, dont le modèle donne le vrai mouvement). Une position rapportée par le pilote remplace
l'estimation une fois le mouvement estimé fini (pas avant : elle peut venir en chemin). Depuis
une position inconnue, une commande vers une position (`go` du pilote) est estimée à un tour qui
finit à cette position, le pilote cherchant d'abord la position ; une commande d'un nombre de
trous la laisse inconnue.
