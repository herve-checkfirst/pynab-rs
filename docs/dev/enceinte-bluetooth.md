[English](../en/dev/enceinte-bluetooth.md) · **Français**

# Le lapin comme enceinte Bluetooth (conception)

Un téléphone joue sa musique par le lapin, comme par une enceinte Bluetooth (issue #4). Cette page
est la **note de conception** : elle compare les façons de le faire, en recommande une, dit ce que
devient l'accueil au retour à la maison, liste les cas limites et les décisions prises. L'essai
sur un vrai lapin a eu lieu ([Essai de l'enceinte Bluetooth](essai-enceinte-bluetooth.md)) ;
l'enceinte est livrée dans la 1.15 : ce qui a changé en la codant est dans
[Ce qui a été codé (1.15)](#ce-qui-a-été-codé-115), le mode d'emploi dans
[L'enceinte Bluetooth](../enceinte-bluetooth.md).

[Retour au sommaire](README.md)

## En bref

- **Recommandation** : `bluetoothd` et **BlueALSA** (rôle `a2dp-sink` seulement), dans des unités
  de nabz qui ne tournent **que pendant que l'enceinte est allumée** ; le son passe **par nabd-rs**,
  comme une radio : nabd-rs reste le seul à jouer sur la carte son, les graves et les aigus, le
  bouton, **Arrêter** et la chorégraphie de streaming marchent comme pour une radio.
- **Désactivée par défaut**, allumée dans la page Services, qui installe alors BlueALSA s'il
  manque ; l'appairage se fait depuis l'interface (une fenêtre de 2 minutes), sans terminal ni
  code.
- **L'accueil continue** quand l'enceinte est allumée, à une condition : `nabz-bt` ne doit plus
  remettre la puce « injoignable » à chaque demande (il le fait aujourd'hui). Pendant que la
  musique joue, les demandes aux autres téléphones risquent de la faire hacher : à mesurer.
- **Le système du lapin suffit** : Raspbian 13 Trixie (ARMv6) a `bluez-alsa-utils` 4.3.1 dans
  ses dépôts (vérifié le 2026-12-27 sur un lapin), comme l'image de nabz.
- Avant tout code, **un essai sur un vrai lapin** : mémoire, processeur, coupures du son et du
  Wi-Fi, accueil (voir le plan d'essai).

## Ce que demande une enceinte Bluetooth

Un téléphone envoie sa musique par le profil **A2DP** : il ouvre une connexion Bluetooth classique
(BR/EDR) vers l'enceinte, négocie un codec par AVDTP, puis envoie des paquets audio compressés.
Le seul codec obligatoire est **SBC** ; en qualité haute (44,1 kHz, stéréo, « bitpool » 53), c'est
**328 kbit/s** (en qualité moyenne, bitpool 35 : environ 230 kbit/s). Le profil **AVRCP** l'
accompagne : lecture, pause, morceau suivant, et le volume absolu.

Sous Linux, il faut deux morceaux :

1. **`bluetoothd`** (BlueZ) : l'appairage et ses clés, l'annuaire des services (SDP), la
   signalisation A2DP et AVRCP, et l'API D-Bus `org.bluez` (`Media1`) par laquelle un programme
   audio déclare qu'il sait recevoir du SBC ;
2. **un programme audio** qui se déclare auprès de `bluetoothd`, reçoit le flux (une socket
   L2CAP que `bluetoothd` lui passe), décode le SBC en PCM et le joue : BlueALSA, PulseAudio ou
   PipeWire.

Décoder du SBC est léger (c'est un codec pensé pour les casques) : une fraction d'un cœur
d'ARM1176, à mesurer sur le lapin.

## Ce qui existe dans nabz

- **Le Bluetooth sert déjà à l'accueil** ([L'accueil](../accueil.md)). `nabz-bt` parle à la puce
  sur une socket HCI brute (`HCI_CHANNEL_RAW`, crate `hci-sys`), partagée avec le noyau : il
  demande son nom à chaque téléphone (Remote Name Request), un à la fois, 2 s d'appel au plus,
  5 s au moins entre deux. Il est démarré à la demande (`nabz-bt.socket`), sous un utilisateur
  dynamique, avec la seule capacité `CAP_NET_RAW`.
- **`bluetoothd` est masqué** (`activer-bluetooth.sh`) : le lapin n'est ni visible ni joignable,
  n'offre aucun service, n'accepte aucun appairage.
- **À chaque demande, `nabz-bt` remet la puce ni visible ni joignable** (`Write Scan Enable` à 0,
  `nabz-bt/src/probe.rs`) et la durée d'appel à 2 s. C'est le point qui entre en conflit avec une
  enceinte : une enceinte doit rester **joignable** (`PSCAN`) pour que le téléphone s'y connecte.
- **nabd-rs possède la carte son** (WM8960, `nabd-rs/src/hw/sound.rs`) : un son à la fois, joué
  par `aplay -D plughw:CARD=tagtagtagsound`, sans mélange (`dmix`). Le décodage se fait dans un
  processus fils confiné (`nabd-rs decode`, sans root, espace d'adressage limité) ; une radio est
  lue par `curl`, autre fils, dont la sortie va au décodeur ; entre le décodeur et `aplay`, les
  graves et les aigus du lapin. Un autre programme qui ouvre la carte pendant que nabd-rs joue
  échoue (« périphérique occupé »), et inversement.
- **Une radio est un message** (`nabz-rs/src/actions.rs`, `radio`) : la file de nabd-rs le joue
  quand le lapin est libre ; pendant qu'il joue, les autres commandes attendent (jusqu'à leur
  expiration) ; un clic sur la tête ou **Arrêter** (page Lapin) l'annule ; le lapin ne s'endort
  qu'une fois la file vide. Le **mode interactif** (PROTOCOL.md) prend tout le lapin (plus d'infos,
  plus de commandes, plus de sommeil) : trop pour de la musique.

## Les options

Les mémoires sont des **ordres de grandeur, à mesurer** sur le lapin (mémoire résidente).

| | Option | Ce qu'elle ajoute | Mémoire | Accueil | Code à écrire | Avis |
|---|---|---|---|---|---|---|
| **A** | `bluetoothd` + BlueALSA à la demande, son par nabd-rs | `bluez-alsa-utils` (BlueZ est déjà là) | 5 à 10 Mo | continue, `nabz-bt` adapté | moyen (nabd, nabz, nabweb, unités) | **recommandée** |
| A′ | la même, mais `bluealsa-aplay` joue droit sur la carte | idem | idem | idem | petit | **pour l'essai seulement** : la carte est prise à nabd-rs (alertes, réveil, voix perdus pendant la musique) |
| B | `bluetoothd` toujours démarré, comme sur un Raspberry Pi ordinaire | idem | idem, toujours | idem | petit | non : un lapin toujours joignable et un démon root pour tous les lapins, même sans enceinte |
| C | `bluetoothd` + une pile A2DP maison (point de terminaison `Media1` en Rust, décodeur SBC) | `libsbc1` ou un décodeur SBC en Rust | 3 à 6 Mo | idem | gros (D-Bus, AVDTP par `bluetoothd`, SBC, tests) | non : rien à gagner, BlueALSA est empaqueté pour l'ARMv6 |
| D | PulseAudio ou PipeWire (+ WirePlumber) | une pile audio complète | 15 à 40 Mo | idem | petit, mais nabd-rs devrait jouer par eux | non : trop lourd pour 512 Mo, et nabd-rs perdrait la main sur la carte |
| E | une pile Bluetooth complète en espace utilisateur (BTstack, canal HCI « user ») | une bibliothèque | 2 à 4 Mo | **à refaire dedans** : le canal « user » prend la puce pour lui seul | gros | non : licence de BTstack (usage non commercial), et `nabz-bt` serait à réécrire |

**Pourquoi A** (Einstein : la plus simple qui marche) : BlueZ est déjà installé ; BlueALSA est
petit (`bluez-alsa-utils` 4.3.1 dans Trixie : 584 Kio installés, plus ses bibliothèques), fait
pour l'embarqué, sans serveur de son ; il ne fait rien d'autre que ce qu'on lui demande
(`-p a2dp-sink`). Le reste est de la colle, presque entièrement faite de morceaux de nabz qui
existent.

## La recommandation en détail

```
téléphone ──A2DP (SBC)──► bluetoothd (appairage, signalisation)
                          bluealsa (flux, SBC → PCM)
                              │  « bluealsa-cli open » : PCM brut
                              ▼
nabz (service Enceinte) ──message──► nabd-rs : fils lecteur → graves/aigus → aplay → WM8960
         ▲    pause (AVRCP) quand on arrête
         └── suit l'état des flux de bluealsa (D-Bus)
```

### 1. Les unités : `bluetoothd` et `bluealsa` seulement quand l'enceinte est allumée

- `bluetooth.service` (celui de Debian) **reste masqué**, ainsi que `bluealsa.service` et
  `bluealsa-aplay.service` du paquet (masqués **avant** son installation, comme
  `activer-bluetooth.sh` le fait pour `bluetoothd` : le paquet les active et les démarre sinon ;
  celui de `bluealsa` offrirait aussi `a2dp-source`).
- **L'installation** (décision 2) : allumer l'enceinte installe `bluez-alsa-utils` s'il manque,
  comme `activer-bluetooth.sh` installe les paquets de l'accueil (seulement ce qui manque, unités
  masquées d'abord). En root, donc par une unité `oneshot` lancée par la règle sudo
  « `systemctl start --no-block` » de nabweb, sur le modèle de `nabweb-systeme.service` : étapes
  codées dans un journal de `/var/lib/nabz`, que la page traduit. Rien dans l'image : un lapin
  sans enceinte n'a pas BlueALSA.
- nabz livre ses propres unités, non activées : `nabz-enceinte-bluetoothd.service`
  (`bluetoothd -n -f /opt/nabz/share/nabz-bt/enceinte.conf -P <greffons inutiles>`) et
  `nabz-enceinte-bluealsa.service` (`bluealsa -p a2dp-sink`, `BindsTo=` la première). Allumer
  l'enceinte les démarre, l'éteindre les arrête ; nabz les redémarre au démarrage du lapin si
  l'enceinte était allumée. Le chemin de nabweb vers `systemctl` existe déjà pour d'autres
  unités (nabweb-systeme) : à réutiliser.
- `enceinte.conf` (le `main.conf` de cette instance) : `Name`, `Class = 0x240414` (haut-parleur),
  `ControllerMode = bredr` (pas de Bluetooth Low Energy : moins de surface), `DiscoverableTimeout`
  et `PairableTimeout` à 180 s (filet si l'interface oublie de refermer), `JustWorksRepairing =
  never`, `ReconnectAttempts = 0` (le lapin n'appelle jamais un téléphone : c'est lui qui vient,
  et la puce n'appelle pas pendant que le Wi-Fi travaille).
- Greffons retirés (`-P`) : `input`, `hog` (claviers, souris : la faille CVE-2023-45866), `network`,
  `sap`, `midi`, `battery`, `deviceinfo`, `hostname` (le nom vient de la configuration),
  `autopair`, et ceux du Bluetooth LE Audio. Restent `a2dp`, `avrcp`, `policy`.
- Durcissement des unités (`ProtectSystem=strict`, `CapabilityBoundingSet=CAP_NET_ADMIN
  CAP_NET_BIND_SERVICE`, `MemoryMax=`…) à reprendre de celles de Debian et de `nabz-bt.service`
  (systemd 257 sous Trixie), essayé sur le lapin (BlueALSA doit posséder `org.bluealsa`, réservé à
  root par sa politique D-Bus).

### 2. nabd-rs : une ressource `bluetooth:` jouée comme une radio

- Dans `sound.rs`, une ressource `bluetooth:<chemin D-Bus du PCM>` : au lieu de `curl`, le fils qui
  alimente le décodeur est `bluealsa-cli open <chemin>`, qui écrit le PCM brut (S16_LE, au format du
  PCM : 44,1 ou 48 kHz, stéréo ; `etat` le montre pendant l'essai) sur sa sortie. Même type
  `Download`, même confinement (`nobody`, groupe `audio` en plus : la politique D-Bus de BlueALSA ne
  laisse parler que lui).
- Le décodeur gagne un mode brut (`nabd-rs decode --raw TAUX CANAUX`) qui découpe l'entrée en
  morceaux, sans symphonia. Tout le reste est celui des radios : graves et aigus, `aplay`,
  arrêt, fin à la fin du flux.
- Le lecteur s'arrête de lui-même après 10 s sans données (un téléphone en pause ne rend plus
  rien, et `bluealsa-cli open` attendrait sans fin) : la file de nabd-rs ne reste jamais
  bloquée, même si nabz n'est plus là pour annuler.
- Rien d'autre ne change dans nabd-rs : c'est un son de plus dans un message.

### 3. nabz : le service Enceinte

- Il suit les flux de BlueALSA (signaux D-Bus `org.bluealsa` : PCM ajouté, retiré, `Running`).
  Quand un flux d'un téléphone se met à jouer, il envoie à nabd-rs un message (son
  `bluetooth:…`, chorégraphie de streaming, annulable, avec une expiration courte : s'il ne peut
  pas jouer tout de suite, il ne joue pas).
- Quand le téléphone met en pause (`Running` faux pendant 5 s) ou s'en va (PCM retiré), il
  annule le message : sinon le lecteur attendrait des données qui ne viennent plus et bloquerait
  la file de nabd-rs.
- Quand nabd-rs répond « annulé » (clic sur la tête, **Arrêter**), il met le téléphone en pause
  par AVRCP (`org.bluez.MediaPlayer1.Pause`) : la musique s'arrête aussi sur le téléphone, et
  reprend par le lapin quand on relance la lecture.
- **L'agent d'appairage** : `bluetoothd` refuse tout appairage sans agent. Le service Enceinte en
  enregistre un (`NoInputNoOutput` : pas de code, « Just Works ») qui n'accepte que pendant la
  fenêtre ouverte depuis l'interface, la referme au premier téléphone appairé, et le marque « de
  confiance » (sans quoi chaque reconnexion redemande l'agent). Il refuse un cinquième téléphone
  (4 au plus, décision 8) ; la LED du bas est bleue pendant la fenêtre, un son dit l'appairage réussi
  (décision 9).
- **Deux téléphones** (décision 4) : le premier qui joue garde le lapin jusqu'à sa pause ou son
  départ ; un autre flux qui démarre pendant ce temps est ignoré (il joue sur son téléphone).
- **L'heure du coucher** (décision 3) : elle met le téléphone en pause (AVRCP) et annule le
  message ; une alerte, le réveil ou un message attendent la fin de la musique, comme pendant une
  radio.
- Pour tout cela, nabz parle D-Bus : la crate `zbus` (pure Rust, tokio), nouvelle dépendance
  acceptée (décision 7), à épingler et à peser (taille du binaire ARMv6). L'autre voie, piloter
  `bluetoothctl` par son entrée, se fait pour un essai, pas pour un produit (ses questions
  « yes/no » arrivent quand elles veulent). L'utilisateur `nabz` entre dans les groupes
  `bluetooth` et `audio` (politiques D-Bus de BlueZ et de BlueALSA).

### 4. nabz-bt : ne plus toucher au balayage quand l'enceinte est allumée

- Aujourd'hui, chaque demande commence par `Write Scan Enable(0)` : avec `bluetoothd` démarré, le
  lapin deviendrait injoignable après chaque demande de l'accueil (et le noyau le dirait à
  `bluetoothd`, qui verrait sa fenêtre d'appairage refermée). Quand l'enceinte est allumée, c'est
  `bluetoothd` qui décide du balayage : `nabz-bt` ne l'écrit plus.
- Le signe le plus simple : un dossier que crée l'unité de `bluetoothd`
  (`RuntimeDirectory=nabz-enceinte`, donc `/run/nabz-enceinte`, que seul root peut créer) ;
  `nabz-bt` le regarde avant chaque demande. La durée d'appel (2 s) reste écrite : elle ne gêne
  pas `bluetoothd`, qui n'appelle personne (`ReconnectAttempts = 0`).
- Le téléphone qui joue est connecté : sa demande passe par la connexion qui existe, sans appel,
  et il est à la maison. Les autres téléphones sont appelés comme d'habitude : **si l'essai montre
  que le son hache pendant un appel**, `nabz-bt` sautera les demandes pendant qu'un flux joue, en
  répondant « occupé » (un nouvel échec de `nabpresence::protocol::Failure`, qui ne change pas
  l'état, comme un problème, mais que la ligne Accueil n'affiche pas comme une panne). Ce n'est
  à écrire que si la mesure le demande.

### 5. Paquets

| Paquet | Où | Taille | Remarques |
|---|---|---|---|
| `bluez`, `bluez-firmware`, `pi-bluetooth` | déjà là (accueil) | | BlueZ 5.82 (`5.82-1.1+rpt3` sur le lapin) |
| `bluez-alsa-utils` | Raspbian 13 Trixie, ARMv6 : **4.3.1-3** (dépôts `raspbian.raspberrypi.com` trixie main, DietPi trixie main-armv6, `archive.raspberrypi.com` trixie) ; Debian 13 armhf pour le Zero 2 W | 584 Kio (armhf) + 144 Kio à télécharger | dépend de `libasound2-plugin-bluez`, `libsbc1`, `libglib2.0-0t64`, `libdbus-1-3`, `libbluetooth3`, et des codecs qu'il sait aussi (LDAC, aptX, LC3, Opus, MP3) : quelques Mo en tout, à mesurer (`preparer` du script d'essai les compte) |

- **Le lapin** : Raspbian GNU/Linux 13 (trixie), `armv6l`, vérifié le 2026-12-27 : `bluez` est
  installé, `bluez-alsa-utils` 4.3.1-3 est disponible. Ce n'est donc plus un prérequis ; la
  première étape de l'essai le revérifie en une commande.
- Un lapin resté sous Raspbian 11 n'a pas de BlueALSA (ni Debian 11 ni Raspberry Pi n'en ont pour
  Bullseye) : la ligne le dit et renvoie à la mise à jour du système, sans paquet maison.
- **Maintenance** : BlueALSA est un projet actif (arkq/bluez-alsa), empaqueté par Debian ; ses
  mises à jour de sécurité suivent celles de Debian, comme pour BlueZ.

### 6. Pi Zero 2 W

- Même nabz (binaires ARMv6), image à part (Debian armhf, ARMv7) : `bluez-alsa-utils` est dans
  Debian Trixie armhf.
- Quatre cœurs Cortex-A53 : le processeur n'est plus une question. Même mémoire (512 Mo).
- La puce change selon les lots (43436, 43436s, 43430B0 : voir `image/cartes.sh`), avec le même
  partage d'antenne entre Wi-Fi et Bluetooth : les coupures sont à mesurer sur ce modèle aussi.
- La branche `armv7` est à part : rien de ce qui est proposé ici n'en dépend.

## Wi-Fi et Bluetooth : une puce, une antenne

- La puce du Pi Zero W (BCM43438) fait le Wi-Fi 2,4 GHz et le Bluetooth avec **une seule
  antenne** ; elle les alterne dans le temps (coexistence matérielle, réglée par son microcode).
  Le Bluetooth évite de lui-même les canaux occupés (saut de fréquence adaptatif), pas le temps
  d'antenne.
- Déjà mesuré sur le lapin, pour l'accueil : pendant un appel Bluetooth, la latence du Wi-Fi
  passe de 11 ms à environ 320 ms en moyenne, avec des pointes de 1,9 s. Un appel est court ;
  un flux A2DP est **continu** : il prend une part du temps d'antenne tant que la musique joue
  (328 kbit/s en SBC haute qualité, plus les retransmissions).
- Ce qu'on peut attendre (rapporté pour les Raspberry Pi 3 et Zero W, à vérifier ici) : un
  Wi-Fi plus lent pendant la musique, et une musique qui hache quand le Wi-Fi travaille fort
  (mise à jour, téléchargement d'un podcast, balayage des réseaux à une reconnexion).
- À mesurer (plan d'essai) : la latence et les pertes du Wi-Fi vers la box pendant la musique ;
  les creux du son pendant un gros téléchargement ; les deux codecs de qualité (le téléphone
  choisit le « bitpool » ; une qualité moyenne prend moins d'antenne) ; la distance du téléphone.
- Leviers si ça hache (à essayer dans cet ordre, sans rien promettre) : la gestion d'énergie du
  Wi-Fi (`iw wlan0 set power_save off`), une qualité SBC plus basse imposée par BlueALSA, ne
  pas télécharger pendant la musique (les podcasts attendent).

## L'accueil pendant ce temps

| Enceinte | Accueil |
|---|---|
| Éteinte (par défaut) | Exactement comme aujourd'hui : `bluetoothd` ne tourne pas. |
| Allumée, rien ne joue | Les demandes continuent ; `nabz-bt` ne touche plus au balayage ; le lapin reste joignable des téléphones appairés. |
| Un téléphone joue | Ce téléphone est vu à la maison sans appel (déjà connecté). Les autres sont appelés : si l'essai montre que le son hache, leurs demandes attendent la fin de la musique (état gardé, aucun départ ni retour inventé). |
| Fenêtre d'appairage | Les demandes continuent ; le lapin est visible 2 minutes. |

- **Vie privée** : l'accueil ne journalise rien d'une personne ni de ses allées et venues. Or
  une connexion de téléphone à l'enceinte **est** une arrivée. `bluetoothd` et `bluealsa`
  écrivent-ils l'adresse du téléphone dans le journal à chaque connexion ? À regarder dans
  l'essai ; s'ils le font, leurs unités baissent le niveau du journal (`--loglevel=error` pour
  bluealsa ; `bluetoothd` sans `-d`) ou écrivent ailleurs que dans le journal persistant.
  **1.15** : en attendant l'étape 8 de l'essai, les deux unités ont `LogLevelMax=crit` (rien sous
  « critique » dans le journal ; les messages de systemd sur l'unité restent). Pour un
  diagnostic, le temps de le faire : `systemctl edit nabz-enceinte-bluetoothd` (ou
  `nabz-enceinte-bluealsa`), `[Service]` puis `LogLevelMax=debug`, et la remettre ensuite
  (`systemctl revert …`). nabd-rs n'écrit d'une ressource `bluetooth:` que son préfixe, et ne
  garde pas la sortie d'erreur de `bluealsa-cli`.
- **Le nom que donne un téléphone** (souvent le nom complet de son propriétaire) est affiché sur
  la page seulement, jamais écrit dans un journal de nabz (décision 6) : nabz le lit chez
  `bluetoothd` (`org.bluez.Device1`) à chaque affichage, sans le garder ; les journaux de nabz
  désignent un téléphone par son rang dans la liste.
- Les clés d'appairage sont dans `/var/lib/bluetooth/<adaptateur>/<téléphone>/`, en clair (comme
  partout sous Linux) : elles ne vont pas dans les sauvegardes de nabz (un téléphone se
  réappaire en 2 minutes), elles sont effacées quand on retire un téléphone.

## Sécurité

- **Aujourd'hui** : le lapin n'est ni visible ni joignable en Bluetooth ; aucun démon n'écoute.
  L'enceinte allumée change cela : **elle est joignable de tous ceux qui sont à portée**, en
  permanence. Un appareil inconnu peut ouvrir une connexion L2CAP, lire l'annuaire SDP (qui dit
  « enceinte A2DP »), tenter un appairage. C'est le prix de toute enceinte ; d'où **désactivée
  par défaut**, et rien de plus que `a2dp-sink` (ni téléphone mains libres, ni réseau, ni
  clavier, ni Bluetooth LE).
- **L'appairage** : sans écran ni clavier, c'est « Just Works » (pas de code), sans protection
  contre un intermédiaire. Seulement pendant une **fenêtre de 2 minutes** ouverte depuis
  l'interface, refermée au premier téléphone appairé, et rappelée par `bluetoothd` lui-même après
  180 s. Hors fenêtre, tout appairage est refusé, et un appareil non appairé ne peut ouvrir ni
  A2DP ni AVRCP (BlueZ exige un lien chiffré, donc un appairage, pour ces profils). La liste des téléphones
  appairés est dans l'interface, chacun avec **Oublier**.
- **Un code fixe** (« 0000 ») ne protège de rien (le code des appairages anciens se devine) ;
  un code dit par le lapin à voix haute serait mieux que « Just Works », mais demande un agent
  `DisplayOnly` et des téléphones qui acceptent de le saisir : une question pour plus tard.
- **Ce qu'un téléphone appairé peut faire** : jouer du son sur le lapin, à n'importe quelle
  heure, au volume du lapin. Rien d'autre (pas d'accès aux fichiers, au réseau, aux commandes).
  Les heures calmes ne s'appliquent pas : c'est la personne qui lance la musique.
- **Les démons** : `bluetoothd` et `bluealsa` tournent en root (BlueALSA doit posséder son nom
  D-Bus) et ont eu des failles (BlueZ : CVE-2023-45866 dans `input`, retiré ici ; failles d'AVRCP
  en 2022 ; noyau : BleedingTooth en 2020, dans L2CAP). D'où : unités durcies, greffons retirés,
  aucun démon Bluetooth quand l'enceinte est éteinte (seul le service Enceinte de nabz reste
  connecté au bus système, sans rien demander), les mises à jour de Debian.
- **Le nom Bluetooth** est visible de tous pendant la fenêtre, et de qui connaît l'adresse du
  lapin ensuite : il ne doit rien dire de la maison (pas de nom de famille).
- La présence reste **indicative** : un appareil qui imite l'adresse d'un téléphone appairé
  pourrait aussi tenter de jouer du son, mais il lui faudrait la clé d'appairage.

## Cas limites (à vérifier dans l'essai, puis à tester dans le code)

| Cas | Ce qui doit se passer |
|---|---|
| Le téléphone part (hors de portée) | Le flux s'arrête (PCM retiré, fin du lecteur) : le message de nabd-rs se termine, le lapin redevient libre ; le téléphone, lui, bascule souvent sur son haut-parleur. |
| Le téléphone met en pause | Après 5 s sans données, le message est annulé (sinon la file de nabd-rs reste bloquée) ; la reprise relance un message. |
| Deux téléphones connectés | Un seul joue : le premier qui joue garde le lapin jusqu'à sa pause (décision 4) ; l'autre joue ensuite, quand il relance (BlueALSA accepte les deux connexions). |
| Coupure du Wi-Fi | La musique ne passe pas par le Wi-Fi : elle continue ; la reconnexion du Wi-Fi (balayage) peut la faire hacher. |
| nabd-rs redémarre | Le lecteur meurt avec lui ; le service Enceinte voit sa connexion à nabd-rs coupée, et renvoie le message si le flux joue encore. |
| nabz redémarre | À vérifier : ce que nabd-rs fait d'un message en cours dont la connexion est rompue. S'il continue, le lecteur finit seul après 10 s sans données ; nabz relit l'état des flux au démarrage et reprend. |
| `bluetoothd` ou `bluealsa` tombe | Les flux disparaissent : fin du message ; l'unité redémarre (`Restart=on-failure`) ; le téléphone se reconnecte quand on relance la lecture. |
| L'heure du coucher (Horloge) | La musique s'arrête (décision 3) : pause AVRCP du téléphone, message annulé, puis le lapin s'endort. |
| « Va dormir » (commande vocale, page Lapin) | Question ouverte : comme l'heure du coucher (proposé), ou comme une radio (le lapin attend la fin) ? |
| La musique commence pendant le sommeil | Le message ne joue pas (expiration courte) : la musique sort du téléphone. Question ouverte : le réveiller ? |
| Une alerte, le réveil, un message pendant la musique | Comme pendant une radio : ils attendent la fin (ou expirent) (décision 3). nabd-rs n'a pas à gagner de priorité. |
| Une commande vocale (bouton maintenu) | À vérifier : ce que fait nabd-rs d'un appui long pendant un message en cours (comme pendant une radio). |
| Le volume | Le volume du lapin (Voix, page Lapin) s'applique ; celui du téléphone aussi, par BlueALSA (logiciel, `SoftVolume` : choisi à l'essai). |
| Une vidéo sur le téléphone | Le son arrive en retard (A2DP plus nos tampons) ; BlueALSA sait annoncer un retard au téléphone (`delay-adjustment`), à régler si c'est gênant. |
| Un appel téléphonique | Rien sur le lapin (pas de mains libres) : l'appel reste sur le téléphone, qui coupe sa musique. |
| Le lapin redémarre, enceinte allumée | Les unités redémarrent ; les téléphones appairés se reconnectent quand on joue. |
| `dietpi-config` remet la liste noire du Bluetooth | Comme pour l'accueil : le Bluetooth disparaît ; la ligne le dit (problème du Bluetooth). |
| Enceinte et accueil sur le même téléphone | Le téléphone joue : il est à la maison. Il ne joue plus : demandé comme les autres. |

## Le parcours de l'utilisateur (textes proposés)

Dans la page **Services**, rubrique **Maison**, une ligne **Enceinte Bluetooth**, éteinte par
défaut, sous l'Accueil (même puce, même préparation).

1. **Allumer** : l'interrupteur « Le lapin sert d'enceinte ». Texte sous la ligne : « Faites
   jouer la musique de votre téléphone par le lapin. Le lapin reste joignable en Bluetooth tant
   que l'enceinte est allumée. »
   - Bluetooth pas préparé (comme pour l'accueil) : « Le Bluetooth du lapin n'est pas prêt. » et
     **Détail pour l'aide**.
   - La première fois, BlueALSA s'installe (décision 2) : « Installation de l'enceinte… Le lapin
     doit être connecté à Internet. » ; en cas d'échec : « L'enceinte n'a pas pu s'installer.
     Vérifiez la connexion Internet du lapin, puis réessayez. » et **Détail pour l'aide**.
   - Système trop ancien (Raspbian 11) : « L'enceinte demande la nouvelle version du système du
     lapin. » avec un lien vers Installation.
2. **Appairer** : le bouton **Appairer un téléphone**, puis : « Le lapin est visible pendant
   2 minutes sous le nom « Nabaztag ». Sur votre téléphone, ouvrez Réglages, puis Bluetooth, et
   touchez « Nabaztag ». » avec le temps qui reste (le nom du lapin, « Nabaztag » par défaut :
   décision 5). La LED du bas du lapin est bleue pendant la fenêtre, pour savoir que c'est lui.
   - Réussi : un son du lapin, et « Le téléphone « iPhone » est appairé. Lancez une musique sur
     le téléphone : elle sort par le lapin. » (le nom que donne le téléphone, sur la page
     seulement : décision 6.)
   - Déjà 4 téléphones : le bouton est grisé, avec « Le lapin connaît déjà 4 téléphones : oubliez
     un téléphone pour en appairer un autre. »
   - Rien après 2 minutes : « Aucun téléphone ne s'est appairé. Rapprochez le téléphone du lapin,
     vérifiez que son Bluetooth est allumé, puis réessayez. »
3. **Écouter** : rien à faire sur le lapin ; la page Lapin dit « Le lapin joue la musique d'un
   téléphone. » et montre **Arrêter**, comme pour une radio ; un clic sur la tête aussi.
4. **La liste** « Téléphones appairés » (4 au plus), chacun sous le nom qu'il donne, avec
   **Oublier** (« Oublier ce téléphone ? Il faudra l'appairer de nouveau. Pensez à oublier aussi «
   Nabaztag » dans le téléphone. »).
5. **Éteindre** : l'interrupteur. « L'enceinte est éteinte : le lapin n'est plus joignable en
   Bluetooth. Les téléphones appairés restent connus : rallumez l'enceinte pour les retrouver. »

## Les décisions de Hervé

Prises le 2026-12-27 :

1. **L'essai** se fait sur le lapin de Hervé (Raspbian 13 Trixie), avec le script réversible :
   unités passagères, `defaire` à la fin.
2. **Le paquet** : BlueALSA s'installe quand on allume l'enceinte, comme l'accueil installe ses
   paquets ; il n'est pas dans l'image.
3. **La musique et le reste** : une alerte, le réveil ou un message attendent la fin de la
   musique, comme pour une radio ; **l'heure du coucher arrête la musique**.
4. **Deux téléphones** : le premier qui joue garde le lapin.
5. **Le nom Bluetooth** : le nom du lapin, « Nabaztag » par défaut.
6. **Le nom que donne le téléphone** : affiché sur la page seulement, jamais dans les journaux.
7. **`zbus`** : acceptée.
8. **4 téléphones appairés** au plus.
9. **La LED du bas bleue** pendant la fenêtre d'appairage, et **un son** quand l'appairage réussit.

## Ce qui reste ouvert

- **La mesure** : le son hache-t-il (Wi-Fi qui travaille, demandes de l'accueil, distance), et la
  mémoire tient-elle ? C'est l'essai qui le dit, et lui seul décide si l'enceinte se fait.
- ~~Le volume~~, ~~« Va dormir »~~, ~~la musique lancée pendant le sommeil~~, ~~le nom du
  lapin~~ : tranchés, voir [Ce qui a été codé (1.15)](#ce-qui-a-été-codé-115).
- **Un code d'appairage** dit par le lapin à voix haute, plutôt que « Just Works » : plus tard.

## Les résultats de l'essai

Sur le lapin de Hervé (Raspbian 13 Trixie, 2026-12-27) :

- **Le son et le retard** : très bons. Flux A2DP SBC, S16_LE, 2 canaux, 44 100 Hz.
- **Le volume du téléphone** marche avec `bluealsa-aplay --volume=software` : BlueALSA applique
  lui-même le volume du téléphone aux échantillons (`SoftVolume` du PCM) ; `--a2dp-volume` (le
  volume par AVRCP) n'est pas nécessaire. Le script d'essai le fait désormais.
- **Le coût** : environ 8 % du processeur et 16 Mo de mémoire pour les trois démons.
- **Un défaut** : hors de la fenêtre d'appairage, le lapin restait **visible** (balayage
  d'interrogation, `ISCAN`, encore actif dans la puce) alors que `bluetoothctl` disait
  `Discoverable: no`. Corrigé dans le code (voir plus bas), avec un test.

## Ce qui a été codé (1.15)

L'ordre prévu ci-dessous a été suivi ; ce qui diffère de la conception :

- **Invisible pour de bon** : après chaque fenêtre (refermée par nabz ou par `bluetoothd`), à
  l'arrivée de BlueZ et à son départ, nabz demande `hide` à `nabz-bt` (nouvelle question du
  protocole de `nabpresence`) : `nabz-bt` écrit `Write Scan Enable` (`0x02`, joignable seulement,
  si l'enceinte est allumée ; `0`, rien, sinon), puis **relit** `Read Scan Enable` ; il répond
  `hidden`, ou `visible` si la puce répond encore aux interrogations, et nabz réessaie (trois fois,
  à 2 s d'intervalle). Un seul démon parle donc à la puce par HCI, comme avant.
- **L'accueil et l'enceinte partagent la puce** : enceinte allumée (`/run/nabz-enceinte`), les
  demandes de l'accueil n'écrivent plus le balayage ; `bluetoothd` en décide.
- **Le volume** : nabz met `SoftVolume` à vrai sur chaque PCM d'un téléphone ; le flux que lit
  nabd-rs est déjà au volume du téléphone, le mélangeur de la carte reste celui de nabz.
- **Les droits D-Bus** : plutôt que les groupes `bluetooth` et `audio`, une politique de nabz
  (`nabz-enceinte-dbus.conf`, posée à chaque démarrage de l'enceinte) : `nabz` parle à BlueZ et à
  BlueALSA ; `nabweb` seulement à trois méthodes de BlueZ (lire les objets, régler une propriété,
  `RemoveDevice`) ; `nobody` (le lecteur `bluealsa-cli` de nabd-rs) seulement à BlueALSA ;
  `www-data` et `postgres`, à rien. La politique de BlueZ, elle, laisse tout utilisateur local
  appeler bluetoothd (`context="default"`) : chaque politique d'utilisateur de nabz commence donc
  par `<deny send_destination="org.bluez"/>`, puis donne ce qu'il faut (une politique `user=`
  s'applique après `context="default"`, la dernière règle gagne ; l'ordre des fichiers du dossier
  n'est pas garanti). D-Bus ne filtre pas sur le nom d'une propriété : `Properties.Set` laisse
  nabweb régler toute propriété de BlueZ. C'est accepté : nabz referme toute fenêtre au bout de
  120 s, et son agent n'accepte un téléphone que l'adaptateur appairable **et** visible.
- **La fenêtre** est ouverte par la ligne de la page Services (nabweb règle `Pairable`, puis
  `Discoverable`, par `busctl`) ; nabz voit la fenêtre s'ouvrir et fait le reste. Pas de table ni
  de migration : la page lit l'état chez BlueZ (fenêtre ouverte, téléphones et leur nom), sans
  rien garder.
- **Le message de la musique n'expire pas** : il attend dans la file de nabd-rs et nabz l'annule
  quand le téléphone s'arrête (5 s de pause, ou parti) ; le lecteur finit de lui-même après 10 s
  sans données.
- **La nuit** (décision de Hervé) : l'heure du coucher arrête la musique, mais pendant le sommeil
  un téléphone peut relancer volontairement la musique (une personne alitée) : nabz réveille le
  lapin et joue ; l'Horloge ne le rendort pas entre-temps et ne prend pas ce réveil pour un
  changement venu d'ailleurs. À la fin, l'Horloge le rendort, si c'est encore l'heure (elle
  décide aussitôt, sans le son du coucher) : une musique qui finit après l'heure du lever laisse
  le lapin éveillé. Un service Enceinte relancé (par `supervise`) remet ce drapeau à faux, et ses
  `request_id` portent l'instant de son lancement.
- **Le nom Bluetooth** est le nom du lapin des messages (celui de l'inscription), « Nabaztag »
  s'il n'en a pas, donné à BlueZ (`Alias`) à chaque arrivée de BlueZ et à chaque rechargement des
  réglages.
- « **Va dormir** » pendant la musique : à la voix, par un tag de l'Horloge, par Telegram, Nostr,
  MQTT ou l'adresse des automatisations, la musique s'arrête aussitôt (`actions::sleep_now` pose
  le forçage du sommeil et sonne `Bedtime`, comme l'heure du coucher) ; par **Dormir** de la page
  Lapin, dans la minute (l'Horloge relit le forçage) ; par `nabzctl`, la demande attend dans la
  file de nabd-rs, comme pendant une radio, et le lapin s'endort à la fin de la musique.

## Ce qui sera codé après l'essai (le plan, tel qu'il était)

Dans cet ordre, chaque morceau seulement si l'essai a confirmé ce qu'il suppose :

1. **nabd-rs : la ressource `bluetooth:`** (lecteur `bluealsa-cli open`, `nabd-rs decode --raw
   TAUX CANAUX`, arrêt après 10 s sans données), avec ses tests.
   *L'essai doit confirmer* : le coût de la chaîne de nabd-rs pendant une radio (étape 0) reste
   dans le budget ; le format du flux (`Format`, `Channels`, `Sampling` dans `etat`, étape 4).
2. **Les unités et l'installation** : `nabz-enceinte-bluetoothd.service`,
   `nabz-enceinte-bluealsa.service`, `enceinte.conf`, l'unité `oneshot` qui installe
   `bluez-alsa-utils` (masques d'abord), la règle sudo, `fabriquer-paquet.sh` et
   `test-paquet.sh`.
   *L'essai doit confirmer* : les paquets ajoutés et la place prise (étape 1) ; la mémoire des
   démons (étape 2) ; ce que leur journal écrit d'un téléphone (étape 8), qui fixe leur niveau de
   journal ; le durcissement s'essaie ensuite sur le lapin, unité par unité.
3. **nabz : le service Enceinte** (`zbus`) : suivi des flux, message à nabd-rs, pause AVRCP,
   agent d'appairage (fenêtre, 4 au plus, LED du bas bleue, son), le premier qui joue garde le lapin,
   l'heure du coucher qui arrête la musique, relecture de l'état au démarrage.
   *L'essai doit confirmer* : combien de temps un flux reste `Running` après une pause, la
   reconnexion seule d'un téléphone, le comportement à deux téléphones (étape 6) ; le choix du
   volume et le retard (étape 4).
4. **nabz-bt : plus de `Write Scan Enable(0)` quand l'enceinte est allumée** (signe :
   `/run/nabz-enceinte`), et, seulement si la mesure le demande, des demandes sautées pendant un
   flux (« occupé »).
   *L'essai doit confirmer* : `PSCAN` perdu et la fenêtre d'appairage refermée avec l'accueil
   allumé (étape 7, c'est le défaut à corriger) ; un son qui hache ou non à chaque demande.
5. **nabweb-rs : la ligne Enceinte Bluetooth** de la page Services (interrupteur, installation,
   appairage, liste, **Oublier**), la page Lapin (« Le lapin joue la musique d'un téléphone. »,
   **Arrêter**), les textes FR et EN.
   *L'essai doit confirmer* : ce que le téléphone montre et demande à l'appairage, et son icône
   (étape 3), pour que les textes disent ce que l'on voit vraiment.
6. **La documentation et la batterie** : `docs/enceinte.md` (et `docs/en/`), l'accueil
   (`docs/accueil.md` : ce qui change enceinte allumée), PROTOCOL.md (la ressource
   `bluetooth:`), les notes de version ; les cas limites ci-dessus en tests, et leur place dans
   `batterie.sh`.
   *L'essai doit confirmer* : les chiffres que la page donnera (mémoire, distance, Wi-Fi plus lent
   pendant la musique).

## Et ensuite

1. Hervé lance [l'essai](essai-enceinte-bluetooth.md) sur son lapin et rapporte les résultats.
2. Si la mesure tient (le son ne hache pas trop, la mémoire reste dans le budget) : le code,
   dans l'ordre ci-dessus.
3. Sinon : la page dit pourquoi, et l'issue #4 se ferme avec les mesures.
