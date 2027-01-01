[English](README.en.md) · **Français**

# nabz-rs : les démons du Nabaztag en Rust

Espace de travail Cargo de vingt-deux crates :

| Crate | Binaire | Rôle |
|---|---|---|
| `nabz` (racine) | `nabz` | Les services de la page Services, dans un seul processus. |
| `nabd-rs` | `nabd-rs` | Le démon matériel : LED, oreilles, bouton, son, lecteur NFC, commandes vocales, et le [protocole nabd](../PROTOCOL.md). |
| `kws` | `nabz-kws` | La reconnaissance de mots-clés (tract) : entraînement sur le serveur, écoute sur le lapin ; voir [kws/README.md](kws/README.md). |
| `nabweb-rs` | `nabweb-rs` | L'interface web (à la place de Django) et le schéma de la base (`nabweb-rs migrate`) : voir [nabweb-rs/README.md](nabweb-rs/README.md). |
| `nabz-wifi` | `nabz-wifi` | Le Wi-Fi, à la place de comitup : réseaux connus de NetworkManager, sinon point d'accès et portail captif ; voir [nabz-wifi/README.md](nabz-wifi/README.md). |
| `nabchor` | | Les chorégraphies de la page Chorégraphies : modèle, encodage MTL, et le contrat des fichiers entre nabweb-rs (qui écrit) et nabz (qui lit) ; sans entrées-sorties. |
| `nabtags` | | Les tags NFC communs à nabd-rs, nabz et nabweb-rs : la table des applications (dont `nabchor`, 14, `nabshutdown`, 15, et `nabpodcastd`, 16, propres à nabz), le mode d'extinction, l'uid, et les tags retenus par le lapin (contrat du fichier entre nabweb-rs, qui écrit, et nabd-rs, qui lit) ; sans entrées-sorties. |
| `nabclient` | | Le client du protocole nabd (sorti de nabz, qui l'emploie), `Link`, une connexion reprise quand nabd redémarre, pour les applications tierces, `Packets` et `script`, les paquets tels quels et les fichiers de paquets (nabzctl), et `colours`, la règle des couleurs des infos (partagée avec nabd-rs). |
| `nabzctl` | `nabzctl` | L'administration du lapin en ligne de commande, à la place de pynab_cli : paquets du protocole (par `nabclient`, ou depuis un PC par `ssh -W`), services, journaux, volume, sauvegarde et restauration (base, dossiers écrits par les services, réglages) ; voir [docs/nabzctl.md](../docs/nabzctl.md) et [nabzctl](#nabzctl) plus bas. |
| `nabweb-settings` | | Les réglages de nabweb-rs que nabzctl partage, sans entrées-sorties : chemins, base de données, outil du volume. |
| `meteofrance` | | Météo-France pour nabz et nabweb-rs : le jeton, la recherche des lieux, des réponses bornées en taille. |
| `nabhttp` | | La lecture bornée d'une réponse HTTP, commune à nabz, nabweb-rs et `meteofrance` : au plus tant d'octets, une longueur annoncée au-delà refusée avant de lire, erreurs sans l'adresse. Et l'adresse du lapin sur Internet, demandée à un serveur STUN (`nabhttp::stun`), commune à nabz (`/etat`) et nabweb-rs (page Système). |
| `nablog` | | Les lignes du journal de chaque démon (nabz, nabd-rs, nabweb-rs, nabz-wifi, nabz-bt, les applications) : le niveau en tête, sans date ni couleur, et, vers journald, la priorité syslog de la ligne (`<3>`, `<4>`…) : voir [Les journaux](../docs/dev/architecture.md#les-journaux). |
| `applis/sudoku` | `nabz-sudoku` | Le [Sudoku](../docs/sudoku.md), première [application tierce](../docs/applications-tierces.md) : générateur et solveur écrits pour nabz, page web embarquée, le lapin joue avec. |
| `exemples/clignote` | `nabz-clignote` | Le service d'exemple d'une [application tierce](../docs/applications-tierces.md#publier-une-application) installée depuis une adresse : reste en `idle` et, à un double appui sur la tête, envoie une commande dont la chorégraphie fait clignoter les LED en jaune pendant 3 s (pas une info : nabd les montre à tour de rôle) ; son unité, telle que nabz l'écrit, dans `unites/` ; publié par `exemples/publier-appli.sh`. |
| `nabz-bt` | `nabz-bt` | Le Bluetooth de l'accueil au retour à la maison : petit démon, seul à toucher la puce (Remote Name Request sur une socket HCI brute, durée d'appel 2 s, une demande à la fois, espacées), démarré par sa socket sous un utilisateur dynamique avec `CAP_NET_RAW` seul ; `nabz-bt up`, lancé en root par systemd juste avant, allume le contrôleur ; voir [docs/accueil.md](../docs/accueil.md). |
| `nabz-piper` | `nabz-piper` | La voix locale du lapin, sans serveur de messages : un texte dit par une voix [Piper](https://github.com/OHF-Voice/piper1-gpl) (le modèle `.onnx` calculé par [rten](https://github.com/robertknight/rten), en Rust, MIT ou Apache), phrase par phrase, dans un WAV 16 bits mono. Les phonèmes viennent du programme `espeak-ng` (GPLv3, appelé à part), découpés et nettoyés comme Piper : le corpus `nabz-piper/corpus` et `test-piper.sh` le vérifient. Le texte arrive en JSON sur l'entrée standard, jamais en argument ; lancé par nabz au plus bas niveau de priorité, premier tué si la mémoire manque. |
| `nabpresence` | | Le contrat de l'accueil au retour à la maison, commun à nabz-bt, nabz et nabweb-rs, sans entrées-sorties : adresse Bluetooth, protocole de la socket de nabz-bt, réglages de la ligne, états et problèmes, rétention de 24 heures. |
| `nabnm` | | Les réglages des connexions de NetworkManager, communs à nabz-wifi et nabz (`/journal`, qui masque les noms des réseaux Wi-Fi connus), sans entrées-sorties : noms sur le bus, nom et SSID d'une connexion, client Wi-Fi ou non. |
| `nabvoices` | | Les voix préparées à l'avance (vœux d'anniversaire, messages programmés, phrases de l'accueil), communes à nabz, qui les fait fabriquer, et à nabweb-rs, qui dit si elles sont prêtes, sans réseau : dossier, nom du fichier tiré du texte et du ton, tons, longueur des textes, `{prénom}`, plafond et règles des messages programmés. Et la voix locale : réglages Piper de chaque ton (ceux du serveur), voix de chaque langue (`voix-piper.tsv` : adresse fixée à un commit de Hugging Face, SHA-256, taille), durée estimée du calcul, voix prête ou non. |
| `nabcadavre` | | Les [cadavres exquis](../docs/cadavres.md), communs à nabz et nabweb-rs, sans entrées-sorties ni dépendance : les phrases tirées au hasard (français et anglais, accords justes, tirage reproductible depuis sa graine), les listes de mots (`mots/`, sous CC0, annotées pour les enfants : rien de vivant mangé ni vendu), les prénoms de la famille et les noms des animaux vérifiés, ce que nabz et nabweb-rs partagent de la ligne (fréquence, sortes de phrases, réponse à « En dire une maintenant »). |
| `hci-sys` | | Les quatre appels système de la socket HCI brute (socket, bind, filtre, `HCIDEVUP`) derrière une interface sûre, pour nabz-bt. |
| `ws281x-sys` | | Le pilote C des LED (rpi_ws281x, commit 4b41a83) derrière une petite façade. Avec `hci-sys`, le seul code `unsafe`. |

Pourquoi : chaque démon Python pesait 11 à 47 Mo (Python, Django, une connexion PostgreSQL), et
nabd 157 Mo avec la reconnaissance vocale (Kaldi, Snips), sur les 477 Mo du Pi Zero. Les
binaires Rust statiques des démons (`nabz`, `nabd-rs`) en occupent 2 à 4 chacun ; `nabz-kws`
n'est chargé que pendant une commande vocale (10 Mo au plus, quelques secondes). comitup
(Python, 18 Mo en permanence) est remplacé par `nabz-wifi`, qui n'ouvre son portail web qu'en
mode point d'accès.

## nabz : les services

- Les nôtres : **nabtelegramd** (bot Telegram), **nabmessagesd** (messages du serveur de messages),
  les **messages programmés** (`src/scheduled/`, dans la ligne Messages, table
  `nabmessagesd_scheduled` : voir `docs/messages.md`), les **voix préparées à l'avance**
  (`src/messages/prepare.rs`, crate `nabvoices` : vœux, messages programmés, phrases de l'accueil,
  une demande au serveur à la fois, 10 par heure et 30 par jour au plus), **nabbirthdayd**
  (anniversaires), **nabpodcastd** (podcasts, pynab #22 : `src/podcasts/`, ligne Podcasts, tables
  `nabpodcastd_config` et `nabpodcastd_feed` : voir `docs/podcasts.md` ; épisodes en mp3, AAC, Ogg
  Vorbis ou FLAC, jamais pris sur le réseau local, retentés après 1, 2, 4… heures en cas d'échec ;
  un épisode n'est écouté que si c'est lui qui a été joué jusqu'au bout), **MQTT et Home Assistant**
  (`src/mqtt/`, ligne MQTT, table `nabmqttd_config` : voir `docs/mqtt.md`), et **l'accueil au
  retour à la maison** (`src/presence/`, ligne du même nom, tables `nabpresenced_config`,
  `nabpresenced_phone` et `nabpresenced_phrase` : voir `docs/accueil.md` ; nabz demande à nabz-bt si
  chaque téléphone répond, une demande à la fois, 6 s d'écart, chaque téléphone toutes les 60 s ± 15
  % quel que soit son état, parti après 3 ratés de suite ; une panne n'est jamais un départ ;
  accueil après l'absence réglée, une fois le téléphone revenu vu 30 s sans interruption, hors
  heures calmes et heure synchronisée, jamais pour le premier état ; rien d'une personne au journal,
  aucun état gardé plus de 24 h). Telegram et MQTT font les mêmes actions par `src/actions.rs`
  (sommeil, tai chi, humeur, danse, météo, podcast, extinction).
- Ceux de pynab : **nabclockd** (coucher, réveil, carillon), **nabweatherd** (météo),
  **nabairqualityd** (qualité de l'air), **nabtaichid** (tai chi), **nabsurprised** (humeurs),
  **nabradio** (ligne Radio et tags NFC ; en 1.16, les favorites et **l'annuaire des radios du
  monde** : `src/radio_directory.rs`, copie de l'annuaire IPRD un pays à la fois, une fois par
  mois, tables `nabradio_directory_config` et `nabradio_directory`, cherchée par la page Trouver
  une radio : voir `docs/radios.md`), **nabwebhook** et **nabiftttd** (tags NFC),
  **nab8balld** (Gourou),
  **nabbookd** (livres interactifs, avec signets : un livre laissé reprend au début de son
  chapitre, table `nabbookd_bookmark` par livre et par voix de 64 caractères au plus, pynab
  #121 ; aucun signet au chapitre 1, un signet au-delà du dernier chapitre est oublié),
  **nabmastodond** (mariage de lapins par Mastodon).
- Nostr au cœur (`src/nostr_hub/` : une connexion aux relais partagée par les services, la clé
  du lapin, le contrôle des messages reçus, NIP-17 et NIP-04) et son premier service, la
  **Garenne** (`src/warren/`, ligne Garenne, tables `nabwarrend_*`) ; puis, depuis 1.7, **les
  personnes autorisées** de la ligne Garenne (`src/people/`), qui commandent le lapin par
  messages privés avec les commandes de Telegram (`src/commands/`, communes aux deux), et la
  sonnette du serveur de messages : voir `docs/nostr.md` et `docs/garenne.md`.

nabz joue les chorégraphies composées dans la page Chorégraphies de nabweb-rs
(`nabz-rs/src/choreographies.rs`, sur la bibliothèque commune `nabchor`) : il lit
`/opt/nabz/donnees/nabchor/etat/usages.json` au moment de jouer et remplace la chorégraphie
habituelle des messages, anniversaires, carillon, réveil, coucher, humeurs et tai chi par celle
choisie (en boucle avec un son), joue celle d'un tag NFC de l'application `nabchor` (numéro 14,
propre à nabz, connu de nabd-rs) et celles de `/danse` (Telegram) et de Home Assistant (MQTT).
Voir `docs/choregraphies.md`. Les tags de l'application `nabshutdown` (numéro 15) éteignent ou
redémarrent le lapin, sauf dans la minute qui suit le démarrage de nabz (un tag oublié sur le
nez ne fait pas redémarrer le lapin en boucle). Ceux de `nabpodcastd` (numéro 16) jouent le
dernier épisode du podcast dont ils portent le numéro (son numéro dans la ligne) ; tout tag dont
la cible manque joue le son d'échec `nabd/abort.wav`. nabz s'abonne à tous les tags (`rfid/*`) :
en 0.1.1, ceux de `nabchor` n'arrivaient pas jusqu'à lui.

Les services interactifs (Gourou, livres) et Mastodon (qui n'écoute les oreilles que
marié) ont chacun leur propre connexion à nabd, comme en Python : passer en mode interactif ne
change jamais les abonnements des autres services.

Ce qui ne change pas par rapport à pynab :

- Les **lignes de réglage** sont celles de pynab, portées dans nabweb-rs. `nabz` lit et écrit
  les **mêmes tables PostgreSQL** (`nabtelegramd_config`, …), par le socket local
  (`/var/run/postgresql`, utilisateur `pynab`).
- Le rechargement : nabweb-rs envoie SIGUSR1 au processus principal de `nabz.service`
  (`systemctl kill`, par sudo) ; `nabz` relit alors la configuration de tous ses services. Le
  gestionnaire du signal est posé dès le démarrage.
- Les tests Python des services ont servi de spécification : ils sont portés en Rust.

Différences voulues : la météo de demain annonce la température maximale de demain (pynab disait
celle d'aujourd'hui) ; tai chi et humeurs sont planifiés au démarrage même sans date enregistrée ;
aqicn.org est interrogé en HTTPS ; le Gourou rend la main après 10 s si le bouton n'est
pas relâché ; `/dormir` et `/reveiller` du bot passent outre l'horaire de l'horloge, comme le tag
dodo ; la radio répond à la commande vocale « radio » (`nabradio/play`, absente de pynab) en
jouant la première radio de la liste (ligne Radio de la page Services : une favorite d'abord), et le son d'échec
sans radio. Météo
(pynab #371, #442, #292) : une description du ciel inconnue se rabat sur le pictogramme de
Météo-France (`p14bisj`…), sinon le jour et la température sont dits sans le ciel ; la pluie
dans l'heure n'est demandée que si `position.rain_product_available` vaut 1 ; une prévision
qui n'a pas pu être téléchargée est annoncée (`no-data-error.mp3`).

Fuseau horaire : celui de `/etc/timezone`, comme nabclockd ; la base des fuseaux du système
d'abord, celle embarquée par jiff en secours (changement d'heure toujours juste).

## nabd-rs : le matériel

Même protocole que le nabd de pynab (paquets `info`, `ears`, `command`, `message`, `cancel`,
`wakeup`, `sleep`, `mode`, `gestalt`, `config-update`, `test`, `rfid_write`, `shutdown`), même
file d'attente et mêmes états, chorégraphies (MTL et streaming), lecture et écriture des tags
ST25TB et NTAG (T2T, NDEF).

- **LED** : `ws281x-sys` (GPIO 13, DMA 12), libérées proprement à l'arrêt.
- **Son** : mp3, wav, AAC-LC (m4a ou ADTS, de MPEG-4 ou de MPEG-2), Ogg Vorbis (y compris
  les flux Ogg enchaînés des radios), Opus et FLAC, décodés par symphonia (Rust ; symphonia-opus
  pour l'Opus), joués par `aplay` sur la carte `tagtagtagsound` ; pas d'ALAC ; le HE-AAC est
  joué sans sa partie SBR (son étouffé, durée juste). Le décodage tourne dans un processus
  enfant, nabd-rs lui-même (`nabd-rs
  decode`, caché, interne), en `nobody`, avec `no_new_privs` et un espace d'adressage limité à
  48 Mio ; nabd-rs ouvre le fichier et le lui donne sur son entrée standard. Les radios passent
  par `curl`, en `nobody` lui aussi. Une panique ou un fichier forgé n'arrête que ce son-là
  (module `nabd-rs/src/hw/sound.rs`). Basses et aigus réglables pour tous les sons (paquet
  `tone`) : deux filtres en plateau, à 200 Hz et 4 kHz, de −6 à +6 dB, gardés dans
  `/var/lib/nabz/tone.json` (chemin par `NABD_TONE_FILE`) ; voir `nabd-rs/src/tone.rs`.
- **Bouton** : GPIO 17 lu toutes les 5 ms (les événements de front du pilote GPIO perdent des
  appuis sur le Pi Zero).
- **NFC** : `/dev/nfc0`, protocole nfcdev de pynfcdev, porté. Le lecteur NFC des cartes 2022
  est mis en pause pendant l'écoute et pendant une prise du micro (pynab #413) ; il reprend
  aussitôt après.
- **RFID** (cartes 2019) : `/dev/rfid0`, protocole du pilote cr14 (pynab : `nabd/rfid_dev.py`),
  si `/dev/nfc0` n'existe pas. Le CR14 ne lit que les tags ST25TB/SRI (les ztamps) : mêmes
  événements `rfid_event`, même écriture (`rfid_write`, technologie `st25tb`), même pause que
  le lecteur NFC. Un tag est retiré après 2 s sans le voir (le pilote interroge toutes les
  0,51 s) ; un tag retiré avant d'être lu n'est signalé que retiré, comme dans pynab. Module
  `nabd-rs/src/nfc/cr14.rs`, pas encore essayé sur un lapin.
- **Écriture des tags** (`rfid_write`, deux lecteurs) : `timeout` ramené à 30 s au plus, quatre
  écritures en attente au plus (la suivante répond `NFCWriteError`).
- **Commandes vocales** : bouton maintenu au repos, `arecord` sur la même carte, reconnaissance
  par `nabz-kws listen` dans un processus à part, puis `asr_event` aux services (`asr/<app>`).
  Seulement si `nabz-kws` et son modèle sont installés (sinon `hold` reste un `button_event`) ;
  chemins, seuil et canal du micro par `NABD_KWS`, `NABD_KWS_MODEL`, `NABD_KWS_CLASSES`,
  `NABD_KWS_THRESHOLD`, `NABD_KWS_CHANNEL`. Voir [kws/README.md](kws/README.md) (tableau des
  variables).
- **Micro** : pour la page « Micro » de nabweb-rs, prises (`mic_test` : amixer le temps de la
  prise, `arecord`, mesure par `nabz-kws micro measure`) et réglage (`mic_apply`,
  `mic_restore` : `mixer.conf` de tagtagtag-mixerd, canal dans `/var/lib/nabz/micro.json`) ;
  chemins par `NABD_MIXER_CONF`, `NABD_MIXERD_PID`, `NABD_MICRO_FILE` (tableau des variables de
  [kws/README.md](kws/README.md)) ; voir aussi sa section « Régler le micro ». Pendant une
  prise, tagtagtag-mixerd est mis en pause (SIGSTOP) ; il repart à la fin de la prise, même
  abandonnée, et `nabd-rs.service` le relance à l'arrêt de nabd-rs (`ExecStopPost`).
- **Morceaux** : pour l'application « Quel est ce morceau ? » de nabz, une écoute de 10 s
  (`song_signature`, lecteur NFC en pause) dont nabd-rs ne rend que la signature au format de
  Shazam, calculée hors de la boucle (`nabd-rs/src/signature.rs`, d'après SongRec, GPL-3.0) ;
  le son ne sort jamais de nabd-rs. Voir [docs/morceau.md](../docs/morceau.md).

Différences voulues : des mots-clés au lieu de phrases libres (Kaldi, Snips) ; la nouvelle
intention `nabradio/play` (la première radio de la liste) ; le son d'échec avant le retour au
repos ; la palette 7 des chorégraphies (hors de la liste, plantage en Python) est
tirée au hasard ; une demande de sommeil en attente derrière d'autres ne boucle plus ; un triple
clic éteint le lapin même pendant une radio ; une demande d'écriture de tag mal formée reçoit une
erreur au lieu d'arrêter la file ; les étiquettes ID3v2 sont sautées avant le décodage (symphonia
échouait sur celles des jingles de la radio) ; un tag écrit n'est pas redécouvert : le lecteur
attend son retrait, sans l'annoncer de nouveau (pynab #389, le tag dodo endormait le lapin dès
son écriture) ; la respiration des LED suit un cosinus en 40 paliers de 50 ms, 2 s dans chaque
sens (pynab #458 : 10 paliers linéaires visibles).

`nabd-rs test leds|ears|sound FICHIER|button|nfc` vérifie le matériel à la main, nabd arrêté.

`nabd-rs boot start|stop` remplace nabboot de pynab (`nabboot.py`) : au démarrage
(`nabboot.service`), petite LED verte du Raspberry Pi éteinte (`ACT` à partir du noyau 6, `led0` avant), cinq
LED magenta, puis, si ni `/dev/nfc0` ni `/dev/rfid0` n'existe, le lecteur présent sur le bus
I2C (st25r391x ou cr14, lu en SMBus à l'adresse 0x50) est activé dans `config.txt`
(`/boot/firmware/config.txt` s'il existe, Trixie, sinon `/boot/config.txt`, Raspbian 11) et le
lapin redémarre (LED bleues) ; à l'arrêt (`nabboot.shutdown`, lancé par systemd-shutdown), LED
éteintes. Une sous-commande de nabd-rs plutôt qu'un binaire de plus : même pilote des LED
(`ws281x-sys`), mêmes réglages, rien à installer de plus. Différence voulue : quand la ligne
`dtoverlay=` du lecteur manque, l'autre est aussi commentée (pynab les laissait toutes deux
actives jusqu'à un second redémarrage).

## Langues

Le code, ses commentaires et ses journaux sont en anglais. La documentation est en français (la
référence) et en anglais (`*.en.md`, `docs/en/`) ; les scripts et les unités systemd en
français.

## Compiler

Tout se passe dans Docker sur le serveur, rien n'est installé : image
`ghcr.io/rust-cross/rust-musl-cross:arm-musleabihf`, épinglée par empreinte. Sans
`--workspace`, cargo ne traite que la crate racine (`nabz`).

Toutes les images Docker des scripts sont épinglées par empreinte dans un seul fichier,
[epingles.sh](epingles.sh) (`IMAGE_RUST` pour celle-ci), lu par les scripts et par
`dev/compose.yaml`. Les copies qui restent, là où il ne peut pas être lu
(`paquet/github-release.yml`, les deux workflows de la CI de la forge, le Dockerfile de
nabz-voix), sont **à changer avec lui** : l'étape `epingles` de `batterie.sh` vérifie que toute empreinte du
dépôt est l'une des siennes, et qu'aucune image n'est prise sans empreinte.

```sh
./build.sh                                              # binaires ARMv6 (nabz, nabd-rs, nabz-kws, nabz-wifi…) : target/arm-unknown-linux-musleabihf/release/
./build.sh test --workspace --target x86_64-unknown-linux-gnu
./build.sh clippy --workspace --all-targets --target arm-unknown-linux-musleabihf -- -D warnings
./build.sh fmt --all
./test-armv6.sh                                         # binaires ARMv6 sous qemu-arm -cpu arm1176
nabweb-rs/test-web.sh                                   # nabweb-rs avec PostgreSQL 17, 15 et 13
nabzctl/test-sauvegarde.sh                              # sauvegarde et restauration, 17, 15, 13
./test-garenne.sh                                       # la garenne : trois lapins sur un relais Nostr local
paquet/test-paquet.sh && paquet/test-systemd.sh         # le paquet, à blanc puis sous un vrai systemd
```

Les images de PostgreSQL (17, celle de l'image de carte SD sous Trixie ; 15 ; 13, celle du lapin
sous Raspbian 11), dans `epingles.sh` elles aussi : leur psql doit connaître `\restrict` (13.22,
15.14 et 17.6 au moins), dont nabzctl ouvre la restauration.

`test-armv6.sh` lance les binaires sous l'émulation du processeur du Pi Zero (ARMv6, sans
NEON) : démarrage, mot de passe Argon2, connexion à nabweb-rs, poignée de main TLS (ring)
contre un serveur local, et le tirage de grilles difficiles par `nabz-sudoku` (temps moyen
affiché). Une instruction ARMv7 y arrête le programme. La CI le lance après la
compilation ARMv6.

Le Pi Zero W est **ARMv6** : la cible est `arm-unknown-linux-musleabihf` (binaire statique, sans
dépendance à la glibc du lapin). Un binaire ARMv7 (`armv7-…`, cible des tutoriels pour Pi 3/4) y
plante avec « Illegal instruction ». TLS : rustls (pas d'OpenSSL à compiler).

Noms des tests : une seule langue par fichier, celle des tests qui y sont déjà (français ou
anglais). Dans nabz, un test qui demande PostgreSQL a `postgres` dans son nom :
`nabweb-rs/test-web.sh` les choisit ainsi.

Test du protocole de `nabd-rs` sans matériel, sur le serveur (port 10543 libre) :

```sh
./build.sh build -p nabd-rs --target x86_64-unknown-linux-gnu
target/x86_64-unknown-linux-gnu/debug/nabd-rs run --pidfile /tmp/nabd.pid &
python3 nabd-rs/tests/protocole.py
```

Journaux : `RUST_LOG` règle ceux de `nabz` et de `nabd-rs` (syntaxe de
`tracing`, par exemple `debug` ou `nabd_rs=debug` ; `info` par défaut), à placer dans l'unité
(`Environment=`) ou sur la ligne de commande.

## nabzctl

Ce que [docs/nabzctl.md](../docs/nabzctl.md) ne dit pas au propriétaire du lapin : le format
de l'archive, les étapes de la restauration et ce qui les protège, les essais.

**L'archive** (`nabzctl/src/archive.rs`) : un tar en en-têtes GNU (un nom long dans un membre
`././@LongLink`), compressé par gzip, qui ne contient que des fichiers ordinaires :
`database/pynab.sql` (le `pg_dump` en SQL, sans propriétaires ni droits),
`data/<dossier>/…` (les dossiers écrits par les services, `WRITTEN_FOLDERS`, chaque fichier
avec ses droits, 0755 au plus), `settings/<nom>` (les réglages, `SETTINGS`), et en dernier
`manifest.json` : format (`nabzctl-backup`, version 1), version de nabz, date (UTC, RFC 3339),
dossiers sauvegardés, taille et SHA-256 de chaque fichier. À la lecture, en mode brut : nom
long borné (4 Kio), en-tête PAX, lien, dossier ou périphérique refusés, chemin vérifié
(ni absolu, ni `..`, ni `.`, ni caractère de contrôle, 16 niveaux au plus sous un dossier
connu), texte venu de l'archive assaini avant d'être affiché, taille décompressée bornée.
`WRITTEN_FOLDERS` est la copie des dossiers que crée la fin d'`installer-paquet.sh` avec un
autre propriétaire que root ; le test `dossiers_ecrits_de_l_installation` les compare, et
compare ceux de nabz aux `ReadWritePaths` de `nabz.service`.

**La restauration** (`restore.rs`, `database.rs`, `files.rs`), dans l'ordre :

1. verrou de `nabz-upgrade` (`/run/nabz-upgrade.lock`, 0600, `flock` non bloquant : 20 essais à
   50 ms d'écart, une seconde en tout, puis code de sortie 75 ; `upgrade_lock` de `system.rs`,
   le même que `nabzctl backup`) ; source refusée si
   un autre que root peut la changer ; première lecture entière (sommes, chemins, contenu des
   réglages : hash Argon2, JSON, lignes `clé: valeur` ou `clé = valeur` ; SQL filtré) bornée à
   la place libre des disques ; version de nabz comparée à celle du lapin ; place libre ;
2. reprise d'une restauration interrompue (voir plus bas) ;
3. à partir d'ici, SIGINT, SIGTERM et SIGHUP posent un drapeau au lieu de tuer nabzctl ;
   deuxième lecture : chaque dossier écrit à côté (`<nom>.nabzctl-new`, 0700 pendant
   l'écriture, chaque fichier borné à sa taille du manifeste), propriétaires posés à la fin ;
   le dump passe de l'archive à psql sans copie ; puis, chargé ou non, ce qu'il a pu poser par
   du SQL dynamique est remis à zéro par l'administrateur (`ALTER DATABASE … RESET ALL`,
   connexions permises, `ALTER ROLE pynab IN DATABASE … RESET ALL` sur `pynab`, `pynab_restore`
   et `pynab_before_restore`, `ALTER ROLE pynab RESET ALL` : pg_dump n'en écrit aucun, ni
   l'installation de nabz ou de pynab) ; arrêt des services, vérification qu'aucune connexion à
   `pynab` ne reste ; drapeau levé : abandon, rien n'a changé ;
4. le témoin : un jeton aléatoire (16 octets de `/dev/urandom`) écrit dans
   `/var/lib/nabzctl/restoration` (0600, dossiers à root seul), synchronisé avec son dossier ;
   l'échange, une transaction de l'administrateur : `COMMENT ON DATABASE pynab_restore IS
   'nabzctl: restoration not finished <jeton>'`, `pynab_before_restore` → `pynab_discarded`
   (rien n'est supprimé avant la fin : `DROP DATABASE` n'entre pas dans une transaction),
   `pynab` → `pynab_before_restore`, `pynab_restore` → `pynab` (refusé : rien n'a changé, le
   témoin et ce qui est préparé à côté sont retirés) ; puis chaque dossier et réglage
   (`cible` → `.nabzctl-old`, ou une marque `.nabzctl-absent` s'il n'y avait rien ;
   `.nabzctl-new` → `cible`) ; puis `nabweb-rs migrate`.
   Un échec : chaque dossier revient (`cible` → `.nabzctl-discard`, `.nabzctl-old` → `cible`,
   synchronisé, puis `.nabzctl-discard` supprimé), puis la base, puis le fichier du témoin ;
5. le commentaire est effacé (connexion à la base `postgres`), puis le fichier du témoin (la
   restauration est faite), puis `pynab_discarded` est supprimée, puis les anciens dossiers
   sont retirés (renommés `.nabzctl-discard` d'abord) et les services relancés.

Le témoin n'est pas le commentaire seul : le dump est joué par le propriétaire des bases, qui
peut écrire ce commentaire par du SQL dynamique (`EXECUTE 'COMMENT ON DATA' || 'BASE …'`) ; s'il
suffisait, `nabzctl recover` prendrait la base en service pour celle d'une restauration coupée,
et la supprimerait. Aucun service ne peut écrire le fichier de root, ni deviner son jeton.

Une coupure n'importe où laisse un état que `nabzctl recover` sait finir, dans le sens que donne
le témoin : le fichier et le même jeton sur `pynab`, coupure après l'échange, retour arrière
complet (services arrêtés, anciens dossiers et réglages remis, `pynab` → `pynab_restore` jetée,
`pynab_before_restore` → `pynab`, `pynab_discarded` → `pynab_before_restore`, fichier
retiré) ; le fichier seul, coupure avant l'échange ou après l'effacement du commentaire, les
restes sont retirés (dans ces deux cas, aucun dossier n'attend de retour), comme un
`pynab_discarded` laissé par une restauration faite ; le commentaire seul, rien (dit, sans rien
supprimer). Un fichier témoin qui n'est pas à root seul, ou sans jeton, fait refuser. Une place
dont un dossier au-dessus n'est plus à root seul (`check_parents`) est sautée et signalée : ce
qui est à côté pourrait être un lien posé par un service ; pendant un retour arrière, la base et
le témoin attendent alors (refus, à relancer une fois les droits rétablis). Si l'effacement du
témoin échoue à la fin, les anciens dossiers restent à côté : `recover` peut encore aller dans un
sens ou l'autre. Jamais « la cible existe, donc l'ancien est à jeter » pendant un retour arrière.
Une suppression coupée ne laisse qu'un `.nabzctl-discard`, jamais un dossier à moitié vidé sous
un nom qui compte. `renameat2(RENAME_EXCHANGE)` a été écarté : entre l'échange et le renommage
suivant, l'ancien contenu porterait le nom `.nabzctl-new`, et une reprise ne saurait plus
lequel garder. `nabzctl-reprise.service` lance `nabzctl recover` au démarrage, après PostgreSQL
et la reprise d'une mise à jour, avant nabz, nabweb.service et NabBlockly (pas avant
nabweb.socket : cycle) ; les services qu'il relance le sont sans attendre (`--no-block`).
nabd-rs n'attend ni PostgreSQL ni la reprise (1.17.0) : s'il tourne quand il y a une
restauration coupée à défaire, `recover` l'arrête puis le relance, comme les autres. Son psql
est celui de la version la plus récente de PostgreSQL (`/usr/lib/postgresql/<version>/bin/psql`),
pas le `/usr/bin/psql` de Debian (pg_wrapper, en Perl : 1,4 s de plus par appel sur un Pi Zero
W) ; pg_dump reste celui de Debian, qui suit la version du serveur.

**Le SQL** : l'administrateur de PostgreSQL (psql lancé sous `postgres`) ne joue que les
instructions de nabzctl. Le dump est joué par un psql connecté en rôle `pynab`, lancé sous
`nabweb` (jamais root), ouvert par `\restrict` et une clé aléatoire (32 chiffres hexadécimaux,
de `/dev/urandom`) : psql n'exécute alors aucune commande à lui. pg_dump tourne aussi sous
`nabweb`. L'un et l'autre partent sans l'environnement de root : `PATH`, la langue (`LANG`,
`LANGUAGE`, `LC_*`) et leurs `PG*` seulement. Tous les programmes lancés par nabzctl le sont
dans leur propre session (`setsid` : pas de terminal, donc pas de TIOCSTI), trouvés dans un
`PATH` fixe (`/usr/sbin:/usr/bin:/sbin:/bin`) quel que soit celui de l'appelant ; la base et le
rôle passent par `PGDATABASE` et `PGUSER`, jamais en argument. Le filtre (`database::filter`)
suit le lexique de psql (chaînes, identifiants, dollar-quotes, commentaires, sur plusieurs
lignes) et juge des instructions entières : il retire les instructions sur une base et le
`\connect`, `\restrict` et `\unrestrict` de pg_dump, refuse toute autre commande de psql (même
en milieu de ligne), les changements de rôle ou de session, `set_config` (hors le `search_path`
de pg_dump), les instructions sur les rôles, le mot `DATABASE` ailleurs, un COPY autre que
`FROM stdin`, `standard_conforming_strings` autre que `on`, y compris dans le corps des
fonctions ; un `$` ou un `E'` collé à un nombre ouvre une chaîne, comme pour psql. Un
garde-fou : du SQL dynamique (`EXECUTE 'ALTER DATA' || 'BASE …'`) le contourne ; la garantie
vient du rôle, de `\restrict`, du témoin de root et de la remise à zéro des réglages.

**Le mode essai** : `NABZCTL_RACINE` (un dossier autre que `/`) préfixe tous les chemins et
active les variables `NABZCTL_SYSTEMCTL`, `NABZCTL_JOURNALCTL`, `NABZCTL_PSQL`,
`NABZCTL_PSQL_OWNER`, `NABZCTL_PG_DUMP`, `NABZCTL_MIGRATE`, `NABZCTL_COUPURE` (un point où nabzctl
se tue par SIGKILL) et `NABWEB_*` ; sans lui, elles sont ignorées.

**`--host`** : `ssh -W 127.0.0.1:10543 -- HÔTE` plutôt que `ssh -L` (aucun port local à
choisir) ou `nc` sur le lapin. Le nom est vérifié (lettres, chiffres, `.-_:`, un `@`, jamais un
tiret en tête), puis passé après `--`. ssh reste dans le groupe de processus du terminal, pour
pouvoir demander un mot de passe ; Ctrl+C l'atteint aussi, et `monitor` ne compte pas comme un
échec une connexion perdue en même temps.

**`volume`** : l'outil `nabz-volume` de tagtagtag-mixerd, comme la page Services. `mixer.conf`
n'est pas écrit : nabd-rs y écrit le micro, et deux écrivains perdraient les changements l'un de
l'autre.

**Les essais** :

- `cargo test -p nabzctl` : le filtre (cas de la revue : `SELECT 1; \! id`, `SET  ROLE`,
  `SET` puis `ROLE` sur deux lignes, `/**/SET ROLE`, `set_config('role'…)`, `DO $$ … RESET ROLE
  … $$`, COPY dans un commentaire ou une chaîne suivi de `\!`…), l'archive (tronquée, abîmée,
  chemins hostiles, liens, PAX, nom trop long, trop profond, réglage invalide), les services
  (unité absente, `activating`), sauvegarde et restauration avec un faux PostgreSQL à états
  (`tests/faux/psql` : une base par dossier), la reprise sous témoin, le commentaire seul ou
  d'un autre jeton (sans effet), l'échange refusé (rien ne change, `pynab_before_restore`
  gardée), la version, le verrou ;
- `nabzctl/tests/coupures.rs` : le binaire tué (SIGKILL) une fois le fichier témoin écrit (avant
  l'échange), après l'échange des bases, entre deux dossiers, avant migrate, pendant le retour
  arrière, entre l'effacement du commentaire et celui du fichier, avant la suppression de
  `pynab_discarded` (avec une base gardée par la restauration d'avant, aussi rendue par un
  retour arrière), pendant le nettoyage, puis `recover` ou une nouvelle restauration ; un
  commentaire de témoin sans fichier ; SIGINT pendant la préparation (abandon), SIGTERM, SIGHUP
  et SIGINT après l'échange (fin normale) ;
- `nabzctl/test-sauvegarde.sh` : de bout en bout contre PostgreSQL 17 et 15 (règle `peer map=nabz`
  d'install.sh, le dump joué par l'utilisateur `nabweb`) et 13 (`trust`, comme un lapin installé
  avec pynab), base de référence d'un lapin pynab migrée ; base, fichiers et réglages comparés ;
  coupures et `recover` ; le dump de pynab_cli ; un dump piégé par du SQL dynamique (faux
  témoin sur la base en service, lecture seule, délai d'une milliseconde pour `pynab`) :
  réglages effacés, faux témoin sans effet sur `recover` ;
- `paquet/test-systemd.sh` : `nabzctl-reprise.service` sous un vrai systemd 247, sans cycle
  d'ordre, finie avant nabz ; sous Trixie, le vrai `nabzctl recover` et son psql ;
- nabd-rs rejoue les 22 fichiers de pynab_cli (ressources présentes, réponses, oreilles, sommeil).

Seulement sur le lapin : les vrais `systemctl` et comptes `postgres`, `nabweb` et `nabz`, la
place libre de la carte SD, la durée sur un Pi Zero, Dropbear pour `--host`.

## Publier, déployer, contribuer

Ces parties ont quitté ce README pour la documentation des contributeurs,
[docs/dev/](../docs/dev/README.md) :

- [Publier une version](../docs/dev/publier.md) : le paquet (`paquet/`), la mise à jour
  (`nabz-upgrade`), nabz-bt et nabz-wifi pendant la mise à jour, la signature des versions ;
- [Déployer à la main](../docs/dev/deployer-a-la-main.md) : la première mise en place de
  `nabz-upgrade`, les réglages de PostgreSQL pour le Pi Zero, le passage de « trust » à
  « peer », et le passage d'un lapin de pynab à nabz binaire par binaire (« Déployer ») ;
- [La batterie](../docs/dev/batterie.md) (`batterie.sh`) et
  [l'environnement Docker](../docs/dev/environnement.md) (`dev/compose.yaml`) ;
- [Contribuer](../CONTRIBUTING.md).
