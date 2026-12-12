[English](README.en.md) · **Français**

# nabz-rs : les démons du Nabaztag en Rust

Espace de travail Cargo de seize crates :

| Crate | Binaire | Rôle |
|---|---|---|
| `nabz` (racine) | `nabz` | Les 18 services (11 de pynab, 7 ajoutés), dans un seul processus. |
| `nabd-rs` | `nabd-rs` | Le démon matériel : LED, oreilles, bouton, son, lecteur NFC, commandes vocales, et le [protocole nabd](../PROTOCOL.md). |
| `kws` | `nabz-kws` | La reconnaissance de mots-clés (tract) : entraînement sur le serveur, écoute sur le lapin ; voir [kws/README.md](kws/README.md). |
| `nabweb-rs` | `nabweb-rs` | L'interface web (à la place de Django) et le schéma de la base (`nabweb-rs migrate`) : voir [nabweb-rs/README.md](nabweb-rs/README.md). |
| `nabz-wifi` | `nabz-wifi` | Le Wi-Fi, à la place de comitup : réseaux connus de NetworkManager, sinon point d'accès et portail captif ; voir [nabz-wifi/README.md](nabz-wifi/README.md). |
| `nabchor` | | Les chorégraphies de la page Chorégraphies : modèle, encodage MTL, et le contrat des fichiers entre nabweb-rs (qui écrit) et nabz (qui lit) ; sans entrées-sorties. |
| `nabtags` | | Les tags NFC communs à nabd-rs, nabz et nabweb-rs : la table des applications (dont `nabchor`, 14, `nabshutdown`, 15, et `nabpodcastd`, 16, propres à nabz), le mode d'extinction, l'uid, et les tags retenus par le lapin (contrat du fichier entre nabweb-rs, qui écrit, et nabd-rs, qui lit) ; sans entrées-sorties. |
| `nabclient` | | Le client du protocole nabd (sorti de nabz, qui l'emploie), `Link`, une connexion reprise quand nabd redémarre, pour les applications tierces, `Packets` et `script`, les paquets tels quels et les fichiers de paquets (nabzctl), et `colours`, la règle des couleurs des infos (partagée avec nabd-rs). |
| `nabzctl` | `nabzctl` | L'administration du lapin en ligne de commande, à la place de pynab_cli : paquets du protocole (par `nabclient`, ou depuis un PC par `ssh -W`), services, journaux, volume, sauvegarde et restauration (base, dossiers écrits par les services, réglages) ; voir [docs/nabzctl.md](../docs/nabzctl.md) et [nabzctl](#nabzctl) plus bas. |
| `nabweb-settings` | | Les réglages de nabweb-rs que nabzctl partage, sans entrées-sorties : chemins, base de données, outil du volume. |
| `applis/sudoku` | `nabz-sudoku` | Le [Sudoku](../docs/sudoku.md), première [application tierce](../docs/applications-tierces.md) : générateur et solveur écrits pour nabz, page web embarquée, le lapin joue avec. |
| `exemples/clignote` | `nabz-clignote` | Le service d'exemple d'une [application tierce](../docs/applications-tierces.md#publier-une-application) installée depuis une adresse : reste en `idle` et, à un double appui sur la tête, envoie une commande dont la chorégraphie fait clignoter les LED en jaune pendant 3 s (pas une info : nabd les montre à tour de rôle) ; son unité, telle que nabz l'écrit, dans `unites/` ; publié par `exemples/publier-appli.sh`. |
| `nabz-bt` | `nabz-bt` | Le Bluetooth de l'accueil par le téléphone : petit démon, seul à toucher la puce (Remote Name Request sur une socket HCI brute, durée d'appel 2 s, une demande à la fois, espacées), démarré par sa socket sous un utilisateur dynamique avec `CAP_NET_RAW` seul ; `nabz-bt up`, lancé en root par systemd juste avant, allume le contrôleur ; voir [docs/accueil.md](../docs/accueil.md). |
| `nabpresence` | | Le contrat de l'accueil par le téléphone, commun à nabz-bt, nabz et nabweb-rs, sans entrées-sorties : adresse Bluetooth, protocole de la socket de nabz-bt, réglages de la ligne, états et problèmes, rétention de 24 heures. |
| `hci-sys` | | Les quatre appels système de la socket HCI brute (socket, bind, filtre, `HCIDEVUP`) derrière une interface sûre, pour nabz-bt. |
| `ws281x-sys` | | Le pilote C des LED (rpi_ws281x, commit 4b41a83) derrière une petite façade. Avec `hci-sys`, le seul code `unsafe`. |

Pourquoi : chaque démon Python pesait 11 à 47 Mo (Python, Django, une connexion PostgreSQL), et
nabd 157 Mo avec la reconnaissance vocale (Kaldi, Snips), sur les 477 Mo du Pi Zero. Les
binaires Rust statiques des démons (`nabz`, `nabd-rs`) en occupent 2 à 4 chacun ; `nabz-kws`
n'est chargé que pendant une commande vocale (10 Mo au plus, quelques secondes). comitup
(Python, 18 Mo en permanence) est remplacé par `nabz-wifi`, qui n'ouvre son portail web qu'en
mode point d'accès.

## nabz : les services

- Les nôtres : **nabtelegramd** (bot Telegram), **nabmessagesd** (messages du serveur de
  messages), **nabbirthdayd** (anniversaires), **nabpodcastd** (podcasts, pynab #22 :
  `src/podcasts/`, ligne Podcasts, tables `nabpodcastd_config` et `nabpodcastd_feed` : voir
  `docs/podcasts.md` ; épisodes en mp3, AAC, Ogg Vorbis ou FLAC, jamais pris sur le réseau
  local, retentés après 1, 2, 4… heures en cas d'échec ; un épisode n'est écouté que si c'est
  lui qui a été joué jusqu'au bout), **MQTT et Home Assistant** (`src/mqtt/`, ligne MQTT, table
  `nabmqttd_config` : voir `docs/mqtt.md`), et **l'accueil par le téléphone** (`src/presence/`,
  ligne Accueil par le téléphone, tables `nabpresenced_config` et `nabpresenced_phone` : voir
  `docs/accueil.md` ; nabz demande à nabz-bt si chaque téléphone répond, une demande à la fois,
  6 s d'écart, chaque téléphone toutes les 60 s ± 15 % quel que soit son état, parti après 3
  ratés de suite ; une panne n'est jamais un départ ; accueil après l'absence réglée, hors
  heures calmes et heure synchronisée, jamais pour le premier état ; rien d'une personne au
  journal, aucun état gardé plus de 24 h). Telegram et MQTT font les mêmes actions par
  `src/actions.rs` (sommeil, tai chi, humeur, danse, météo, podcast, extinction).
- Ceux de pynab : **nabclockd** (coucher, réveil, carillon), **nabweatherd** (météo),
  **nabairqualityd** (qualité de l'air), **nabtaichid** (tai chi), **nabsurprised** (humeurs),
  **nabradio**, **nabwebhook** et **nabiftttd** (tags NFC), **nab8balld** (Gourou),
  **nabbookd** (livres interactifs, avec signets : un livre laissé reprend au début de son
  chapitre, table `nabbookd_bookmark` par livre et par voix de 64 caractères au plus, pynab
  #121 ; aucun signet au chapitre 1, un signet au-delà du dernier chapitre est oublié),
  **nabmastodond** (mariage de lapins par Mastodon).
- Nostr au cœur (`src/nostr_hub/` : une connexion aux relais partagée par les services, la clé
  du lapin, le contrôle des messages reçus, NIP-17 et NIP-04) et son premier service, la
  **Garenne** (`src/warren/`, ligne Garenne, tables `nabwarrend_*`) : voir `docs/nostr.md` et
  `docs/garenne.md`.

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
jouant le flux du premier tag radio (ordre des identifiants), et ne fait rien sans flux. Météo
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
- **Son** : mp3, wav, AAC-LC (m4a ou ADTS), Ogg Vorbis (y compris les flux Ogg enchaînés des
  radios) et FLAC, décodés par symphonia (Rust), joués par `aplay` sur la carte
  `tagtagtagsound` ; ni ALAC, ni Opus ; le HE-AAC est joué sans sa partie SBR (son étouffé,
  durée juste). Le décodage tourne dans un processus enfant, nabd-rs lui-même (`nabd-rs
  decode`, caché, interne), en `nobody`, avec `no_new_privs` et un espace d'adressage limité à
  48 Mio ; nabd-rs ouvre le fichier et le lui donne sur son entrée standard. Les radios passent
  par `curl`, en `nobody` lui aussi. Une panique ou un fichier forgé n'arrête que ce son-là
  (module `nabd-rs/src/hw/sound.rs`).
- **Bouton** : GPIO 17 lu toutes les 5 ms (les événements de front du pilote GPIO perdent des
  appuis sur le Pi Zero).
- **NFC** : `/dev/nfc0`, protocole nfcdev de pynfcdev, porté.
- **Commandes vocales** : bouton maintenu au repos, `arecord` sur la même carte, reconnaissance
  par `nabz-kws listen` dans un processus à part, puis `asr_event` aux services (`asr/<app>`).
  Seulement si `nabz-kws` et son modèle sont installés (sinon `hold` reste un `button_event`) ;
  chemins, seuil et canal du micro par `NABD_KWS`, `NABD_KWS_MODEL`, `NABD_KWS_CLASSES`,
  `NABD_KWS_THRESHOLD`, `NABD_KWS_CHANNEL`. Voir [kws/README.md](kws/README.md) (tableau des
  variables). Le lecteur NFC n'est pas mis en pause pendant l'écoute.
- **Micro** : pour la page « Micro » de nabweb-rs, prises (`mic_test` : amixer le temps de la
  prise, `arecord`, mesure par `nabz-kws micro measure`) et réglage (`mic_apply`,
  `mic_restore` : `mixer.conf` de tagtagtag-mixerd, canal dans `/var/lib/nabz/micro.json`) ;
  chemins par `NABD_MIXER_CONF`, `NABD_MIXERD_PID`, `NABD_MICRO_FILE` (tableau des variables de
  [kws/README.md](kws/README.md)) ; voir aussi sa section « Régler le micro ». Pendant une
  prise, tagtagtag-mixerd est mis en pause (SIGSTOP) ; il repart à la fin de la prise, même
  abandonnée, et `nabd-rs.service` le relance à l'arrêt de nabd-rs (`ExecStopPost`).

Différences voulues : des mots-clés au lieu de phrases libres (Kaldi, Snips) ; la nouvelle
intention `nabradio/play` (la radio du premier tag radio) ; le son d'échec avant le retour au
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

L'empreinte de cette image est recopiée dans neuf fichiers, **à changer ensemble** :
`build.sh`, `test-armv6.sh`, `nabweb-rs/test-web.sh`, `nabweb-rs/test-bascule.sh`,
`nabz-wifi/test-bascule.sh`, `paquet/test-paquet.sh`, `paquet/github-release.yml`, et les deux
workflows de la CI de la forge (`ci.yaml` et `release.yaml`).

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
sous Raspbian 11) sont épinglées par empreinte dans `nabweb-rs/test-web.sh` et
`nabzctl/test-sauvegarde.sh`, **à changer ensemble** ; leur psql doit connaître `\restrict`
(13.22, 15.14 et 17.6 au moins), dont nabzctl ouvre la restauration.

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
et la reprise d'une mise à jour, avant nabd-rs, nabz, nabweb.service et NabBlockly (pas avant
nabweb.socket : cycle) ; les services qu'il relance le sont sans attendre (`--no-block`).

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
  d'ordre, finie avant nabd-rs et nabz ;
- nabd-rs rejoue les 22 fichiers de pynab_cli (ressources présentes, réponses, oreilles, sommeil).

Seulement sur le lapin : les vrais `systemctl` et comptes `postgres`, `nabweb` et `nabz`, la
place libre de la carte SD, la durée sur un Pi Zero, Dropbear pour `--host`.

## Publier une version, mettre à jour le lapin

Le lapin se met à jour depuis les versions publiées et signées (releases) du dépôt public, sans
Python ni git ni jeton. Les fichiers sont dans `paquet/` (l'image de carte SD, elle, dans
`image/` : voir [image/README.md](image/README.md)) :

| Fichier | Rôle |
|---|---|
| `fabriquer-paquet.sh VERSION` | L'archive `nabz-VERSION-armv6.tar.gz` (dossier `nabz-VERSION/` : `bin/` les binaires (`nabz-wifi` et `nabzctl` compris) et `nabz-upgrade`, `share/nabweb/static`, `share/kws`, `share/nabz-upgrade/signature-versions.pub`, `share/nabz-wifi/` (`bascule.sh` et `nabz-wifi.conf`, la configuration par défaut), `share/applis/resolv.conf` (les résolveurs DNS publics des services tiers), `systemd/` les unités (`nabz-wifi.service` comprise, et `nabblockly.service.d/nabz.conf`, la surcharge de l'unité de NabBlockly pour son nouveau dossier), `systemd-shutdown/nabboot`, `nginx/nabz`, `applis/` les applications tierces (chaque dossier `nabz-rs/applis/<nom>` qui a un manifeste : manifeste et programme `nabz-<nom>`, leurs unités dans `systemd/`), `sbin/` les outils (dont `nabweb-appli`, et `nabzctl`, qui lance `/opt/nabz/bin/nabzctl`), `sudoers/`, `donnees/` les sons ajoutés depuis l'archive des données (`sons-paquet.txt`), les scripts d'installation, `VERSION`, `SHA256SUMS` du contenu), `nabz-donnees-VERSION.tar.gz` (sons et chorégraphies du dossier `donnees/` du dépôt, déballés dans `/opt/nabz/donnees` sur un lapin neuf) et `SHA256SUMS` des deux. Reproductible. Échoue sans la clé publique (`signature-versions.pub`). Le modèle des commandes vocales (`kws/modele/kws-v1.onnx` et `.json`, ou le dossier `MODELE_KWS`) est facultatif, car absent du dépôt public : sans lui, pas de `share/kws` dans l'archive (« paquet sans commandes vocales »), et la mise à jour garde le modèle déjà installé sur le lapin. |
| `installer-paquet.sh` | Pose le contenu d'une archive déballée : règles sudo vérifiées par visudo d'abord, chaque fichier écrit à côté puis renommé, `VERSION` en dernier ; l'outil du volume `/usr/local/sbin/nabz-volume` (`paquet/nabz-volume`) seulement s'il manque, la règle du volume seulement s'il est à root seul ; `/etc/nabz-wifi.conf` (600) seulement si elle n'existe pas, jamais écrasée. Active `nabz-upgrade-reprise.service` et `nabzctl-reprise.service`, rien d'autre (pas nabz-wifi, ni les applications tierces, posées arrêtées). D'abord, **déménage les données** encore dans `/opt/pynab` (jusqu'à la 0.1.3) vers le dossier des données `/opt/nabz/donnees` : les dossiers `sounds`, `choreographies` et `etat` de chaque `nab*/`, et `nabblockly` en entier, chacun par `mv` (atomique, droits gardés). Tout est vérifié avant de rien arrêter ni déplacer : même système de fichiers, aucune destination déjà là (rien n'est écrasé), dossiers à déménager (NabBlockly compris) modifiables seulement par root et le propriétaire de `/opt/pynab`. Root ne parcourt jamais les dossiers que nabz et nabweb écrivent (messages reçus, vœux, épisodes, `nabchor/`, `nabtags/`). nabz et nabweb (service et socket) sont arrêtés pendant le déménagement, NabBlockly aussi s'il tourne ; la socket de nabweb est relancée (`--no-block`) à la sortie, réussie ou non, nabz par l'appelant, et NabBlockly par une unité passagère (`systemd-run … flock /run/nabz-upgrade.lock systemctl start --no-block nabblockly.service`) qui attend la fin de la mise à jour, retour arrière de la 0.1.3 compris : il part alors du bon dossier. Seuls les liens absolus de la release de NabBlockly sont réécrits (`find -P -xdev … -exec`), et seulement s'il en reste ; les sons et chorégraphies des services passent à root (en root seulement) ; un lien qui ne mène nulle part, un lien laissé à la place d'un dossier de données (jamais déplacé) et `/opt/pynab` encore écrit dans NabBlockly sont signalés au journal, sans caractères de contrôle. Relancé, il reprend. Le code Python reste. Crée aussi les dossiers écrits par nabz et nabweb (seule liste du paquet, à laquelle correspondent les `ReadWritePaths` de `nabz.service` et les `WRITTEN_FOLDERS` de nabzctl, comparés par un test). `--liste` donne les chemins remplacés ou créés, et les données à déménager à leur ancien endroit (`/opt/pynab/…`), après avoir vérifié que `/var/backups` a la place de les copier (la sauvegarde d'un `nabz-upgrade` de la 0.1.3 ou d'avant les copie, et son retour arrière les remet) ; `--donnees-pynab` donne les données vivantes encore dans `/opt/pynab` (pour `retrait-python.sh`). |
| `nabz-upgrade` | La mise à jour (POSIX sh, en root, lancée par `nabweb-upgrade.service`) : dernière release par l'API (HTTPS seulement), comparaison avec `/opt/nabz/VERSION`, téléchargement, **signature** de `SHA256SUMS` vérifiée par le `nabweb-rs` et la clé publique installés (`verify-signature`), somme de l'archive, archive refusée si elle contient un lien, un chemin absolu ou `..`, sommes du contenu, sauvegarde de la version en place dans `/var/backups/nabz-<ancienne>` (root seul, les deux dernières gardées ; sans le dossier des données `/opt/nabz/donnees`, que le retour arrière ne vide jamais), installation, `nabweb-rs migrate`, redémarrage de nabd-rs puis nabz, arrêt de nabweb (sa socket le relance), `nginx -t` et rechargement, puis, en dernier, nabz-wifi s'il est activé (jamais de bascule depuis comitup : voir plus bas) ; puis contrôle pendant 20 s (4 mesures) : nabd-rs, nabz, nabz-wifi s'il est activé, et `nabweb.socket` actifs à chaque mesure, aucun redémarrage automatique (`NRestarts`), et une requête à `http://127.0.0.1/` à travers nginx qui répond. Sinon, retour automatique à la sauvegarde ; les données déménagées par l'installation reviennent d'abord à `/opt/pynab` par `mv` (`ramener`), liens de NabBlockly réécrits dans l'autre sens, et `tar` n'écrit jamais dans `/opt/pynab`. En pratique, c'est le `nabz-upgrade` de la 0.1.3 qui fait la mise à jour suivante : il ne connaît pas le déménagement, sa sauvegarde copie les données listées, et son retour arrière (qui vide `/opt/nabz`) remet cette copie ; celui-ci ne ramène des données qu'en reprenant au démarrage une installation coupée après sa propre pose. Un témoin (`/var/lib/nabz/upgrade-en-cours`) couvre une installation interrompue (coupure, signal) : la sauvegarde est remise au lancement suivant ou au démarrage (`nabz-upgrade reprendre`, par `nabz-upgrade-reprise.service`). Une seule à la fois (verrou `/run/nabz-upgrade.lock`, à root seul, que `nabzctl restore` et `nabzctl backup` prennent aussi). Journal : `/var/lib/nabz/nabz-upgrade.log` (hors de `/var/log`, que le RAMlog de DietPi vide chaque heure ; ouvert en ajout), terminé par « Échec à l'étape n : … » après un échec. `nabz-upgrade verifier` (sans root) donne la version installée et la dernière publiée (section Mise à jour de la page Système). |
| `nabz-upgrade-reprise.service` | Au démarrage (sans les dépendances par défaut, qui faisaient un cycle d'ordre avec `nabweb.socket` ; voir `test-systemd.sh`), avant nginx, les services (nabz-wifi compris), leurs sockets et NabBlockly : recrée `/var/log/nginx` (RAMlog de DietPi) et remet la sauvegarde d'une mise à jour interrompue. Remplace `nabweb-boot.service`. |
| `signer-version.sh vX.Y.Z` | Sur le PC de celui qui publie : signe et publie le brouillon de la CI ; avec `--image`, signe ensuite la somme de l'image de carte SD (voir « Signature des versions »). |
| `signature-versions.pub` | La clé publique des versions (Ed25519, PEM), livrée dans l'archive. |
| `test-paquet.sh` | L'essai à blanc (Docker) : comparaison des versions, archive reproductible, mise à jour sur une arborescence jetable avec une fausse forge (faux `curl`), de faux `systemctl`, `nginx`, `visudo`, `psql` et `nabweb-rs verify-signature` (simulé par OpenSSL 3), et une clé de signature jetable : signature absente, d'une autre clé ou d'un `SHA256SUMS` changé, `nabweb-rs` installé trop ancien ; archives refusées (somme, tronquée, mauvaise version ou dossier, lien, `..`, adresse en http) ; retours arrière (services en panne ou en boucle, interface muette, `migrate`, visudo, `nginx -t`) ; paquet sans modèle des commandes vocales (le modèle installé est gardé, retour arrière compris) ; nabz-wifi (fichiers posés, configuration jamais écrasée, redémarré et contrôlé seulement s'il est activé, pas de bascule, retour arrière avec ou sans configuration d'avant) ; installation tuée puis reprise ; SIGTERM ; deux mises à jour à la fois ; rotation des sauvegardes ; déménagement des données depuis un lapin en 0.1.3 dont le `nabz-upgrade` est celui de la 0.1.3 tel que publié (`essais/nabz-upgrade-0.1.3`) : propriétaires, droits et liens gardés, liens de NabBlockly réécrits, retour arrière par l'ancien et par le nouveau `nabz-upgrade`, coupure puis reprise par l'un ou l'autre, déménagement ou retour à moitié faits finis, destination déjà pleine (rien d'écrasé), données ni copiées ni touchées par les mises à jour suivantes ; `retrait-python.sh` et `export-public.sh` à blanc. |
| `test-systemd.sh [UNITÉ]` | L'essai sous un vrai systemd (conteneur Debian 11 privilégié, systemd 247 comme sur le lapin, image épinglée par empreinte, effacée à la fin ; il faut le réseau) : lapin en 0.1.3 (unités, données dans `/opt/pynab`, NabBlockly activé, nginx et binaires factices), sauvegarde et témoin comme la 0.1.3, vraie installation (`installer-paquet.sh` d'une archive de `fabriquer-paquet.sh`), puis six fois coupure (`docker kill`) et démarrage (`docker start`) : reprise faite, aucun « ordering cycle » au journal, aucune tâche en attente, système « running », NabBlockly parti de `/opt/pynab` ; puis une installation suivie du retour arrière de la 0.1.3 : NabBlockly relancé ensuite, dans `/opt/pynab`. `UNITÉ` essaie une autre unité de reprise : `essais/nabz-upgrade-reprise-0.1.3.service` (celle de la 0.1.3) le fait échouer. |
| `install.sh` | L'installation d'un lapin neuf, sans Python, depuis l'archive déballée et celle des données (signature vérifiée par le `nabweb-rs` et la clé de l'archive, sommes) : paquets du système (NetworkManager compris, installé sans être démarré s'il manque), pilotes du noyau, utilisateurs, clé, PostgreSQL (accès « peer »), programmes, `migrate`, données (dans `/opt/nabz/donnees`), services, et nabz-wifi activé à la place de comitup (démarré tout de suite si le lapin est déjà client Wi-Fi de NetworkManager, sinon au redémarrage ; l'identifiant du lapin est généré par nabz-wifi lui-même). Relançable. Avec `--image` (dans le chroot de la fabrication de l'image) : rien n'est démarré, la signature n'est pas revérifiée (la fabrication l'a fait), les noyaux sont ceux de `/lib/modules`, PostgreSQL est arrêté à la sortie. Pas encore essayé sur un lapin ; ce qui demande le matériel (carte son, pilotes, LED…) n'a pas été essayé. |
| `nabz-pilotes`, `pilotes.txt` | Sous Debian 13 Trixie, le crochet du noyau (`/etc/kernel/postinst.d` et `header_postinst.d`, posé depuis `/opt/nabz/share/nabz-pilotes` par `installer-paquet.sh`) qui recompile les pilotes de la carte TagTagTag pour chaque noyau installé par apt, et la liste de ces pilotes, chacun épinglé par commit (lue aussi par `install.sh` et la fabrication de l'image). `--strict` : code ≠ 0 au moindre échec (`install.sh`). |
| `nabz-cle-secrete` | La clé secrète de l'interface (`/etc/pynab/secret_key`), générée si elle manque : par `install.sh`, ou au premier démarrage d'un lapin flashé avec l'image. |
| `retrait-python.sh` | Pour un lapin passé de pynab à nabz : à lancer depuis le dossier déballé de l'archive (il se sert d'`installer-paquet.sh --donnees-pynab`, même règle que le déménagement) ; refuse si une mise à jour tourne (même verrou), si la base n'est pas adoptée par `nabweb-rs migrate`, si nginx ne sert pas les statiques de `/opt/nabz`, si `/opt/nabz/donnees` manque, s'il reste une donnée vivante dans `/opt/pynab` (déménagement pas fait : mettre nabz à jour d'abord ; ou un lien à la place d'un dossier de données, à ranger à la main) ou un lien de `/opt/nabz/donnees` vers `/opt/pynab` (vérifié encore juste avant de supprimer), signale les fichiers de `/etc` qui citent encore `/opt/pynab`, dit ce qu'il va supprimer (unités Python, et `/opt/pynab` en entier : code Python, `venv`, `venv.avant-main`), demande confirmation (`--oui` pour ne pas demander), garde les données (`/opt/nabz/donnees`, NabBlockly et son unité compris), `comitup-callback.sh` (seul dans `/opt/pynab`) tant que comitup est là ou que `/etc/nabz-wifi.conf` l'appelle, la base ; ne touche à rien dont nabz-wifi se sert (`/var/lib/comitup`, NetworkManager). À lancer à la main, une fois tout validé. |
| `github-release.yml` | Le workflow du dépôt public (`.github/workflows/release.yml`) : sur une étiquette `v*`, tests, binaires ARMv6, archive, release GitHub **en brouillon** avec le `GITHUB_TOKEN`. |

L'API interrogée par défaut est
`https://api.github.com/repos/herve-checkfirst/pynab-rs/releases/latest` ; une autre (HTTPS)
se règle dans `/etc/nabz/upgrade.conf` (`releases_url=…`) ou par `NABZ_RELEASES_URL`. La CI de
la forge privée fabrique la même archive sur une étiquette `v*` (avec les mêmes tests) et la
joint à une préversion de la forge : ces versions-là servent aux essais privés, elles ne sont
pas signées et `nabz-upgrade` ne les prend pas. Son jeton de job suffit d'ordinaire ; s'il est
refusé (403), créer sur la forge un jeton « write:repository » et le secret `RELEASE_TOKEN` du
dépôt, qui est alors pris à sa place.

Pourquoi un script shell plutôt que du Rust : la mise à jour enchaîne des commandes du système
(`curl`, `sha256sum`, `tar`, `install`, `systemctl`, `nginx -t`), remplace les
binaires Rust eux-mêmes, et s'essaie à blanc comme `bascule.sh`. Le script lit le JSON de l'API
avec `sed` (champs `tag_name` et `browser_download_url`, communs à GitHub et Forgejo) et refuse
toute étiquette qui n'est pas `X.Y.Z` ou `vX.Y.Z`.

Les migrations du schéma ne reviennent pas en arrière : une version doit garder un schéma
lisible par la précédente (voir `nabweb-rs/README.md`, « Schéma de la base »).

### nabz-bt et la mise à jour

Chaque version contient nabz-bt : son binaire, ses unités (`nabz-bt.socket`, `nabz-bt.service`)
et `/opt/nabz/share/nabz-bt` (`activer-bluetooth.sh` et la règle udev `99-nabz-serial1.rules`).
La mise à jour n'active ni ne démarre rien, n'installe aucun paquet et ne touche ni à la liste
noire de DietPi ni à udev : c'est `activer-bluetooth.sh`, lancé à la main une fois, qui prépare
le Bluetooth et active la socket (voir [docs/accueil.md](../docs/accueil.md)) ; l'image de carte
SD le lance à la fabrication (`activer-bluetooth.sh --image`). Un nabz-bt qui
tourne est arrêté avant le redémarrage de nabz : sa socket lance le nouveau à la demande
suivante, et elle est relancée si elle est activée (après un retour arrière qui l'avait laissée
arrêtée, par exemple). Le retour arrière arrête socket et service avant de remettre les fichiers, puis
relance la socket (`--no-block`) si la version remise la connaît et qu'elle est activée ; une
version qui ne la connaît pas la laisse arrêtée.

### nabz-wifi et la mise à jour

Chaque version contient nabz-wifi ; la mise à jour remplace son binaire, son unité et
`/opt/nabz/share/nabz-wifi/bascule.sh`, pose `/etc/nabz-wifi.conf` (600) si elle manque et ne
l'écrase jamais. Elle **ne bascule jamais** de comitup à nabz-wifi d'elle-même :

- **nabz-wifi activé** (bascule déjà faite) : il est redémarré après tous les autres services et
  après nginx, puis contrôlé comme eux (actif à chaque mesure, `NRestarts`). Le redémarrage ne
  coupe pas le Wi-Fi par lequel passe souvent la mise à jour : arrêté, nabz-wifi laisse le réseau
  tel quel ; relancé, il trouve la connexion active et ne fait que la surveiller.
- **comitup en place** : les fichiers sont posés, rien n'est activé ni démarré (le journal le
  dit). La bascule reste à la main, le lapin connecté : `/opt/nabz/share/nabz-wifi/bascule.sh
  activer` (voir [nabz-wifi/README.md](nabz-wifi/README.md)).

Le contrôle ne regarde jamais le réseau : les processus (actifs, `NRestarts`) et l'interface en
local (`http://127.0.0.1/`). Une brève reconnexion du Wi-Fi ne fait donc pas revenir en arrière :
nabz-wifi reste actif pendant ce temps, attend 30 s que NetworkManager se reconnecte, et
n'arrête nginx (ce qui ferait échouer la requête) qu'en point d'accès, après la recherche et
l'essai des réseaux connus, d'ordinaire après la fin du contrôle. Une coupure longue au même
moment peut faire revenir en arrière, sans danger. Un nabz-wifi qui plante en boucle fait
revenir en arrière : mieux vaut l'ancien qu'un lapin qui ne saurait plus ouvrir son point
d'accès. Le retour arrière remet l'ancien binaire et l'ancienne unité, et la configuration
telle qu'elle était (retirée si la version défaite l'avait créée).

### Signature des versions

Chaque version publiée porte `SHA256SUMS.sig`, la signature Ed25519 de son `SHA256SUMS`.

- **Signature** : sur le PC de celui qui publie, jamais en CI (la clé privée ne le quitte pas),
  par `openssl` 3 (`pkeyutl -sign -rawin`), pas de minisign.
- **Vérification sur le lapin** : par `nabweb-rs verify-signature CLÉ FICHIER SIGNATURE`
  (code 0 si valide, 1 sinon), pas par openssl : l'OpenSSL 1.1.1 de Raspbian 11 n'a pas
  `pkeyutl -rawin` et ne vérifie pas l'Ed25519 en ligne de commande. `nabz-upgrade` emploie le
  `nabweb-rs` et la clé publique **déjà installés** (`/opt/nabz/bin/nabweb-rs`,
  `/opt/nabz/share/nabz-upgrade/signature-versions.pub`), jamais ceux de l'archive
  téléchargée, avant toute extraction ; il refuse une version non signée ou mal signée, et
  aussi quand le `nabweb-rs` installé ne connaît pas encore `verify-signature` : la première
  version signée s'installe à la main (`installer-paquet.sh`, voir « Première mise en place »).
- **Installation neuve** (`install.sh`) : `SHA256SUMS.sig` est obligatoire, vérifié par le
  `nabweb-rs` et la clé publique **de l'archive** elle-même. La confiance repose donc sur cette
  clé : avant de lancer `install.sh`, comparer son empreinte (aussi affichée par `install.sh`)
  avec celle du dépôt public :

  ```sh
  sha256sum share/nabz-upgrade/signature-versions.pub     # dans l'archive déballée
  sha256sum nabz-rs/paquet/signature-versions.pub          # dans le dépôt (ou sa page web)
  ```

Une fois, créer la clé (phrase de passe demandée), la ranger, et mettre la clé publique dans le
dépôt :

```sh
mkdir -p ~/.config/nabz
openssl genpkey -algorithm ed25519 -aes-256-cbc -out ~/.config/nabz/signature-versions.pem
chmod 600 ~/.config/nabz/signature-versions.pem
# Sauvegarde hors du PC (clé USB, gestionnaire de mots de passe) : sans elle, plus de version
# que les lapins acceptent.
openssl pkey -in ~/.config/nabz/signature-versions.pem -pubout -out nabz-rs/paquet/signature-versions.pub
```

Puis, pour chaque version :

1. étiquette `vX.Y.Z` poussée sur le dépôt public : la CI (`github-release.yml`) crée la
   release **en brouillon** avec les archives et `SHA256SUMS` ;
2. sur le PC : `nabz-rs/paquet/signer-version.sh vX.Y.Z` (demande `gh` connecté, OpenSSL 3
   au moins, `sha256sum` ; `NABZ_CLE_SIGNATURE` désigne une autre clé). Il télécharge le brouillon,
   vérifie les sommes, signe, vérifie la signature avec `signature-versions.pub`, joint
   `SHA256SUMS.sig` et publie le brouillon. Les lapins la voient alors ;
3. si l'image de carte SD est fabriquée (`github-image.yml`, une fois activé) : quand elle est
   jointe à la release, `nabz-rs/paquet/signer-version.sh --image vX.Y.Z` télécharge l'image,
   vérifie sa somme, signe son `.sha256` et joint `.sha256.sig` (docs/installation.md,
   « Vérifier l'image »).

Changer de clé : la nouvelle clé publique doit d'abord arriver sur les lapins dans une version
signée par l'ancienne.

### Première mise en place sur le lapin

Avant, la page Mise à jour lançait `upgrade.sh` de pynab. Copier `paquet/nabz-upgrade`,
`paquet/signature-versions.pub`, `paquet/nabz-upgrade-reprise.service`,
`nabweb-rs/nabweb-upgrade.service`, `nabweb-rs/nabweb.sudoers` et
`nabweb-rs/nabweb-volume.sudoers`, puis, en root :

```sh
install -m 755 nabz-upgrade /opt/nabz/bin/nabz-upgrade
install -d /opt/nabz/share/nabz-upgrade
install -m 644 signature-versions.pub /opt/nabz/share/nabz-upgrade/signature-versions.pub
install -m 644 nabweb-upgrade.service nabz-upgrade-reprise.service /etc/systemd/system/
visudo -c -f nabweb.sudoers && install -m 440 nabweb.sudoers /etc/sudoers.d/nabweb
# La règle du volume a son fichier : seulement si l'outil est à root seul (root, pas de w
# pour le groupe ni les autres, son dossier aussi).
ls -ld /usr/local/sbin /usr/local/sbin/nabz-volume
visudo -c -f nabweb-volume.sudoers && install -m 440 nabweb-volume.sudoers /etc/sudoers.d/nabweb-volume
systemctl daemon-reload && systemctl enable nabz-upgrade-reprise.service
/opt/nabz/bin/nabz-upgrade verifier     # version installée et dernière publiée
```

Sans `/opt/nabz/VERSION`, la version installée compte pour 0.0.0. Le `nabweb-rs` du lapin doit
connaître `verify-signature` : sinon `nabz-upgrade` refuse toute version (« nabweb-rs installé
trop ancien »), et la première version signée s'installe à la main, après vérification de son
`SHA256SUMS.sig` par le `nabweb-rs` de l'archive (en root, dans le dossier déballé, les
fichiers publiés dans le dossier parent) :

```sh
./bin/nabweb-rs verify-signature /opt/nabz/share/nabz-upgrade/signature-versions.pub ../SHA256SUMS ../SHA256SUMS.sig &&
  (cd .. && sha256sum -c --ignore-missing SHA256SUMS) && sha256sum -c --quiet SHA256SUMS &&
  ./installer-paquet.sh . && /opt/nabz/bin/nabweb-rs migrate &&
  systemctl restart nabd-rs nabz && systemctl stop nabweb && systemctl reload nginx
```

Les suivantes passent par la section Mise à jour de la page Système. Retour : retirer
`/etc/systemd/system/nabweb-upgrade.service` (celle de pynab, dans `/lib`, reprend),
`systemctl disable nabz-upgrade-reprise.service`, et remettre l'ancien `/etc/sudoers.d/nabweb`
(retirer `/etc/sudoers.d/nabweb-volume`).

### PostgreSQL : réglages pour le Pi Zero

Les réglages par défaut de PostgreSQL visent un serveur (128 Mo de tampons, 100 connexions,
réplication prête). [`paquet/postgresql-nabz.conf`](paquet/postgresql-nabz.conf) les ramène à
la taille du lapin : 16 Mo de tampons, 20 connexions, pas de réplication (`wal_level =
minimal`), points de reprise toutes les 15 minutes et entretien automatique toutes les 10
minutes, pour moins d'écritures sur la carte SD. La sûreté des données ne change pas (`fsync`
et `synchronous_commit` gardent leurs valeurs). Chaque valeur est commentée dans le fichier.

`install.sh` le pose sur un lapin neuf. Sur un lapin existant, en root :

```sh
D=$(ls -d /etc/postgresql/*/main/conf.d)
install -m 644 -o postgres -g postgres postgresql-nabz.conf "$D/nabz.conf"
systemctl restart postgresql      # nabz perd sa connexion et redémarre seul en 5 s
runuser -u postgres -- psql -At -c 'show shared_buffers' -c 'show wal_level'   # 16MB, minimal
```

Mesuré sur un lapin (base de 9,5 Mo) : PostgreSQL passe de 25,4 à 18,1 Mo de mémoire réelle
(PSS, la mémoire partagée comptée une fois), la mémoire partagée du système de 22 à 14 Mo.
Retour : supprimer `"$D/nabz.conf"` et `systemctl restart postgresql`.

### PostgreSQL : de « trust » à « peer » sur un lapin existant

`install.sh` règle l'accès des lapins neufs en « peer » : seuls les utilisateurs du système
nabz, nabweb et root (carte `nabz` de `pg_ident.conf`) entrent dans le rôle `pynab`, dans les
bases `pynab` et `pynab_restore` (celle d'une restauration de nabzctl en cours), par la socket
locale, comme le font nabz, nabd-rs et nabweb-rs (`host=/var/run/postgresql
user=pynab dbname=pynab`). Un lapin installé avec pynab est en `local all all trust`. Pour le
passer en « peer » (non fait automatiquement, à faire à la main une fois Python retiré, en
root) :

```sh
H=$(ls /etc/postgresql/*/main/pg_hba.conf); I=$(ls /etc/postgresql/*/main/pg_ident.conf)
cp "$H" "$H.trust"
sed -i '1i local   pynab,pynab_restore   pynab   peer map=nabz' "$H"
printf 'nabz nabz pynab\nnabz nabweb pynab\nnabz root pynab\n' >> "$I"
sed -i -E 's/^(local +all +all +)trust$/\1peer/' "$H"
systemctl reload postgresql
runuser -u nabz -- psql -U pynab -c 'select 1' pynab        # doit répondre
runuser -u nabweb -- psql -U pynab -c 'select 1' pynab
systemctl restart nabz nabd-rs && systemctl stop nabweb     # puis ouvrir l'interface
```

Retour : `cp "$H.trust" "$H"`, retirer les trois lignes de `pg_ident.conf`, `systemctl reload
postgresql`.

## Déployer

Les étapes à la main du passage d'un lapin de pynab à nabz, avant `nabz-upgrade` ; une fois
celui-ci en place, c'est la section Mise à jour de la page Système qui pose une version entière
(voir plus haut).
Après la 0.1.3, les unités du dépôt (`nabz.service`…) attendent les données dans
`/opt/nabz/donnees` : sur un lapin dont les données sont encore dans `/opt/pynab`, les déménager
d'abord en posant une archive, dont `installer-paquet.sh` fait le déménagement (voir « Première
mise en place sur le lapin ») ; les chemins ci-dessous sont ceux d'après. Cette section pose sur
le lapin les binaires, leurs unités, le crochet d'arrêt de nabboot et le modèle des commandes
vocales, dans `/opt/nabz/bin/`, `/opt/nabz/share/kws/`, `/etc/systemd/system/` et
`/lib/systemd/system-shutdown/`. Le lapin n'a ni `scp` ni `sftp` : depuis le serveur (dans
`nabz-rs/`), copier les neuf fichiers dans `/tmp/nabz/` du lapin, puis comparer les empreintes :

```sh
L=root@lapin.local                                      # le lapin (à adapter)
R=target/arm-unknown-linux-musleabihf/release
F="$R/nabz $R/nabd-rs $R/nabz-kws nabz.service nabd-rs/nabd-rs.service nabd-rs/nabboot.service nabd-rs/nabboot.shutdown kws/modele/kws-v1.onnx kws/modele/kws-v1.json"
ssh $L 'mkdir -p /tmp/nabz'
for f in $F; do
  ssh $L "cat > /tmp/nabz/$(basename $f)" < $f
done
sha256sum $F | sed 's|  .*/|  |'                        # noms courts, comme sur le lapin
ssh $L 'cd /tmp/nabz && sha256sum nabz nabd-rs nabz-kws nabz.service nabd-rs.service nabboot.service nabboot.shutdown kws-v1.onnx kws-v1.json'
```

Les commandes suivantes se lancent en root sur le lapin, dans `/tmp/nabz/`.

### nabz

Lancé par `nabz.service` (dans `/etc/systemd/system`) sous l'utilisateur système `nabz`, avec un
durcissement systemd (système en lecture seule, pas de nouveaux privilèges…). `nabz check`
vérifie PostgreSQL, nabd et HTTPS. Première installation :

```sh
cd /tmp/nabz
/usr/sbin/useradd --system --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin nabz
install -d /opt/nabz/bin
install -m 755 nabz /opt/nabz/bin/nabz
install -m 644 nabz.service /etc/systemd/system/
systemctl daemon-reload
chown -R nabz:nabz /opt/nabz/donnees/nabmessagesd/sounds/nabmessagesd/received \
                   /opt/nabz/donnees/nabbirthdayd/sounds/nabbirthdayd/voices
# Les épisodes des podcasts : écrits par nabz seul.
install -d -o nabz -g nabz /opt/nabz/donnees/nabpodcastd/sounds/nabpodcastd/episodes
# Les démons Python remplacés : arrêtés, masqués, unités retirées (plus d'interrupteur).
S="nabtelegramd nabmessagesd nabbirthdayd nabclockd nabweatherd nabairqualityd nabtaichid nabsurprised nabradio nabwebhook nabiftttd nab8balld nabbookd nabmastodond"
systemctl disable --now $S; systemctl mask $S
for s in $S; do rm -f /lib/systemd/system/$s.service; done
systemctl enable --now nabz
```

### nabd-rs

Lancé par `nabd-rs.service` en root (accès à `/dev/mem` pour les LED, au GPIO, aux oreilles, au
lecteur NFC, et arrêt du système). Il remplace `nabd.service` et `nabd.socket` (Conflicts=) :

```sh
cd /tmp/nabz
install -d /opt/nabz/bin
install -m 755 nabd-rs /opt/nabz/bin/nabd-rs
install -m 644 nabd-rs.service /etc/systemd/system/
systemctl daemon-reload
systemctl disable nabd.service nabd.socket
systemctl enable --now nabd-rs          # arrête nabd et nabd.socket
```

### nabboot

Remplace l'unité Python du même nom (celle de `/etc` masque celle de `/lib`) et le script
d'arrêt `nabboot.py` :

```sh
cd /tmp/nabz
install -m 644 nabboot.service /etc/systemd/system/nabboot.service
install -m 755 nabboot.shutdown /lib/systemd/system-shutdown/nabboot
rm -f /lib/systemd/system-shutdown/nabboot.py
systemctl daemon-reload && systemctl enable nabboot
```

Retour : `rm /etc/systemd/system/nabboot.service /lib/systemd/system-shutdown/nabboot`, remettre
`nabboot.py` (branche `python`) et `systemctl daemon-reload`.

### nabz-wifi

Lancé par `nabz-wifi.service` en root, comme comitup, qu'il remplace (Conflicts=). Ses
fichiers ne passent pas par `/tmp/nabz/` mais par `/root/nabz-wifi/` (réservé à root), avec
leurs empreintes (`SHA256SUMS`), que `bascule.sh` vérifie avant d'installer quoi que ce soit.
Depuis le serveur, avec `L` et `R` comme ci-dessus :

```sh
F_WIFI="$R/nabz-wifi nabz-wifi/nabz-wifi.service nabz-wifi/nabz-wifi.conf nabz-wifi/bascule.sh"
ssh $L 'install -d -m 700 /root/nabz-wifi'
for f in $F_WIFI; do
  ssh $L "cat > /root/nabz-wifi/$(basename $f)" < $f
done
sha256sum $F_WIFI | sed 's|  .*/|  |' | ssh $L 'cat > /root/nabz-wifi/SHA256SUMS'
```

Sur un lapin dont `nabz-upgrade` a déjà posé nabz-wifi, rien à copier : la bascule est
`/opt/nabz/share/nabz-wifi/bascule.sh activer`. Sinon, la bascule se fait le lapin connecté,
par `/root/nabz-wifi/bascule.sh installer` (comitup est désactivé, pas désinstallé), et le
retour par
`/opt/nabz/share/nabz-wifi/bascule.sh retour` : voir
[nabz-wifi/README.md](nabz-wifi/README.md), avec le dépannage d'un lapin injoignable.

### Commandes vocales (nabz-kws)

Facultatives : sans ces fichiers, nabd-rs fonctionne sans commandes vocales (voir
[kws/README.md](kws/README.md)). nabd-rs les cherche à son démarrage :

```sh
cd /tmp/nabz
install -d /opt/nabz/bin /opt/nabz/share/kws
install -m 755 nabz-kws /opt/nabz/bin/nabz-kws
install -m 644 kws-v1.onnx /opt/nabz/share/kws/kws.onnx
install -m 644 kws-v1.json /opt/nabz/share/kws/kws.json
/opt/nabz/bin/nabz-kws listen < /dev/null   # une ligne JSON, classe silence
systemctl restart nabd-rs
```

Retour au nabd Python, s'il est encore installé :

```sh
systemctl disable --now nabd-rs && systemctl enable --now nabd.socket nabd.service
```

Mise à jour d'un binaire déjà installé : `install -m 755` comme ci-dessus, puis
`systemctl daemon-reload` (si l'unité a changé) et `systemctl restart nabz` ou `nabd-rs`.

`nabz` quitte quand nabd ferme la connexion et systemd le relance : rien à faire de son côté.
