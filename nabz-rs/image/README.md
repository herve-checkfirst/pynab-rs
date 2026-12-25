[English](README.en.md) · **Français**

# L'image de carte SD de nabz

`fabriquer-image.sh` fabrique une image prête à flasher pour le lapin :
`nabz-X.Y.Z-dietpi-trixie-ARCH-AAAAMMJJ-COMMIT.img.xz` et sa somme `.sha256`. C'est l'image
officielle de [DietPi](https://dietpi.com/) (Debian 13 Trixie) du Raspberry Pi du lapin, une par
carte (`--carte`, voir [Quelle carte](#quelle-carte)), avec :

- nabz installé (`install.sh --image` du paquet : programmes, sons, PostgreSQL et sa base,
  nginx, services activés) ;
- les quatre pilotes de la carte TagTagTag (son wm8960, oreilles, lecteurs NFC st25r391x et
  RFID cr14) compilés pour le noyau que l'image démarre, avec leurs overlays, et le crochet
  `nabz-pilotes` qui les recompile à chaque nouveau noyau installé par apt ;
- le dernier noyau du dépôt de Raspberry Pi au jour de la fabrication : le méta-paquet des
  en-têtes, qu'installe `install.sh`, le tire ; celui de DietPi reste installé, sans les
  pilotes (il ne démarre plus) ;
- le Bluetooth préparé pour l'accueil au retour à la maison (`activer-bluetooth.sh --image`) :
  rien à lancer après le flash, il reste à allumer son interrupteur sur la page Services ;
- le Wi-Fi par nabz-wifi et NetworkManager : point d'accès `Nabaztag-<nnn>` et portail au
  premier démarrage (voir « Le Wi-Fi » plus bas) ;
- le serveur SSH (Dropbear) arrêté : il ne démarre que si on l'active dans l'interface
  (page Système, « Accès avancé (SSH) ») ;
- le pays du Wi-Fi (`cfg80211.ieee80211_regdom=FR` dans `cmdline.txt`) dès le démarrage ;
- logrotate, qui borne les journaux de `/var/log` (gardés sur la carte, pas en mémoire) ;
- rien d'unique : ni clé d'hôte SSH, ni machine-id (fichier vide), ni clé secrète de
  l'interface, ni certificat de PostgreSQL, ni identifiant du lapin ; ils sont générés au
  premier démarrage du lapin (`nabz-premier-demarrage.service`, puis DietPi et systemd).

Pour installer un lapin depuis l'image (graver, point d'accès, premier démarrage), voir
[docs/installation.md](../../docs/installation.md#installer-depuis-limage).

## Quelle carte

| `--carte` | Raspberry Pi | Image de DietPi | Noyau démarré | Nom de l'image |
|---|---|---|---|---|
| `zero` (défaut) | Zero W (ARMv6) | `DietPi_RPi1-ARMv6-Trixie` (Raspbian) | `kernel.img`, `rpi-v6` | `…-trixie-armv6-…` |
| `zero2` | Zero 2 W, en 32 bits (ARMv7) | `DietPi_RPi2-ARMv7-Trixie` (Debian armhf) | `kernel7.img`, `rpi-v7` | `…-trixie-armv7-…` |

Une carte SD préparée pour l'un ne démarre pas l'autre : le noyau et l'image de DietPi
diffèrent. Le paquet de nabz, lui, est le même (`nabz-X.Y.Z-armv6.tar.gz` : l'ARMv7 exécute les
binaires ARMv6), comme ses mises à jour (page Système, `nabz-upgrade`). Ce qui dépend de la
carte n'est qu'à un endroit, [cartes.sh](cartes.sh) : image de DietPi et sa somme, variante du
noyau, fichier du noyau démarré, arbre des périphériques, microcodes du Wi-Fi et du Bluetooth.
Tout le reste (pilotes, nabz-wifi, Bluetooth, réglages de DietPi, nettoyage) est commun.

L'image `zero2` : des lapins tournent dessus depuis la 1.9.2 : radio, livres audio, tags NFC,
bouton et interface web marchent ; les commandes vocales sont encore à l'étude
([issue #3](https://github.com/herve-checkfirst/pynab-rs/issues/3)) (voir [Limites](#limites)).

## Les pilotes : merci à Wulfaz

Les pilotes de pguyot s'arrêtent au noyau 5.15 (Raspbian 11). Ceux de l'image sont les forks
de [Wulfaz](https://github.com/Wulfaz), portés au noyau 6 (branche `kernel-6.18`) :
[wm8960](https://github.com/Wulfaz/wm8960),
[tagtagtag-ears](https://github.com/herve-checkfirst/tagtagtag-ears) et
[st25r391x](https://github.com/herve-checkfirst/st25r391x) (nos forks des siens, branche `nabz`),
et [cr14](https://github.com/Wulfaz/cr14).
Le crochet `nabz-pilotes` reprend son `pynab-drivers`
([Wulfaz/pynab](https://github.com/Wulfaz/pynab), branche `trixie`). Ces pilotes sont sous
licence GPL 2 : ils ne sont pas copiés dans ce dépôt, mais clonés à la fabrication, chacun à
son commit épinglé ([pilotes.txt](../paquet/pilotes.txt)), dans `/opt/<pilote>`
de l'image, où le crochet les retrouve ; leurs sources et leur licence sont donc dans l'image.

## Fabriquer l'image

Il faut Docker et environ 8 Gio libres. Tout se passe dans un conteneur Debian 13 épinglé par
empreinte, **privilégié** : il lui faut des périphériques loop pour monter les partitions de
l'image. Il ne se sert que de ceux qu'il crée sur son propre fichier, et les libère toujours.
L'installation se fait dans un chroot ARM, par l'émulation `qemu-arm` du noyau de la
machine (`binfmt_misc`), que `--emulation` enregistre (image `tonistiigi/binfmt` épinglée,
jusqu'au prochain redémarrage de la machine).

```sh
# La version du dépôt (nabz-rs/Cargo.toml), publiée (signature vérifiée par
# nabz-rs/paquet/signature-versions.pub) :
nabz-rs/image/fabriquer-image.sh --emulation

# Un paquet local (./build.sh puis paquet/fabriquer-paquet.sh) :
nabz-rs/image/fabriquer-image.sh --emulation --paquet nabz-rs/target/paquet --sortie /un/dossier

# L'image du Raspberry Pi Zero 2 W (même paquet) :
nabz-rs/image/fabriquer-image.sh --carte zero2 --paquet nabz-rs/target/paquet --sortie /un/dossier
```

Sans `--sortie`, l'image va dans `nabz-rs/target/image` ; les téléchargements (image de
DietPi, version publiée) sont gardés dans `SORTIE/cache`. Un paquet local sans
`SHA256SUMS.sig` est vérifié par ses seules sommes, et `nabz-image.txt` (partition de
démarrage) le dit : « non signé ». Un paquet local garde le modèle des commandes vocales s'il
l'a ; pour une image à publier, le fabriquer sans (`MODELE_KWS=/rien`, un dossier qui
n'existe pas), comme la CI.

L'image est toujours celle de la version du dépôt (ou du paquet local) : pour celle d'une autre
version, prendre le dépôt à son étiquette (à partir de la 1.5). Durée sur un ordinateur à 8 cœurs : trois quarts d'heure environ, surtout la compilation
émulée des pilotes (pour deux noyaux) et l'installation des paquets. Taille : environ 670 Mo
compressée, 3 Go décompressée. Pour `zero2` (essai du 2026-12-13) : une heure environ, 810 Mo
compressée, 3,3 Go décompressée. Dans les deux cas, 4 Go suffisent pour la flasher, 8 Go
sont conseillés (DietPi agrandit ensuite la partition à toute la carte). La limite d'un fichier de release GitHub est
de 2 Gio.

Une seule fabrication à la fois sur la machine : le conteneur porte un nom fixe,
`nabz-image`, que Docker refuse de donner deux fois. Ctrl-C, SIGTERM ou SIGHUP (terminal
fermé) l'arrêtent proprement (`docker run --init` transmet le signal à tout ce qui tourne
dedans) : le conteneur démonte, libère ses périphériques loop, et l'image déjà présente dans
la sortie reste intacte (une image n'est écrite qu'à la fin d'une fabrication réussie). Seul
un conteneur tué net (`docker kill -s KILL`) laisse ses périphériques loop : les détacher à la
main (`losetup -d /dev/loopN`, dans un conteneur privilégié).

### Publier

Pour une version publiée, la CI ([github-image.yml](github-image.yml), une proposition pas
encore activée) fabrique l'image à partir des archives publiées et signées, puis joint
`nabz-X.Y.Z-dietpi-trixie-armv6-AAAAMMJJ-COMMIT.img.xz` et son `.sha256` à la release (l'image
`zero` seulement ; une seule image par version : si la release en a déjà une, rien n'est joint). Ensuite, sur l'ordinateur de
celui qui publie, `nabz-rs/paquet/signer-version.sh --image vX.Y.Z` télécharge l'image,
vérifie sa somme (une seule ligne, au bon format), signe le fichier `.sha256` et joint la
signature, `.sha256.sig`. Celui qui flashe vérifie la somme puis la signature avec la clé
publique du dépôt, `nabz-rs/paquet/signature-versions.pub` : voir
[docs/installation.md](../../docs/installation.md), « Vérifier l'image ».

### Les étapes

[fabriquer-image.sh](fabriquer-image.sh) lit les options et lance
[dans-conteneur.sh](dans-conteneur.sh), qui :

1. télécharge l'image de DietPi et vérifie sa **somme** (épinglée) et sa **signature GPG**
   (clé de DietPi du dépôt, [dietpi-michaing.asc](dietpi-michaing.asc), épinglée par son
   empreinte), puis le paquet de nabz (signature et sommes) ;
2. décompresse l'image dans un fichier de travail, l'agrandit, monte ses deux partitions par deux périphériques loop (décalage et taille de
   chaque partition dans le fichier) ;
3. fait de l'image la racine d'un chroot **confiné** par
   [bubblewrap](https://github.com/containers/bubblewrap) (paquet de Debian 13) : `pivot_root`
   (l'arbre du conteneur n'y est plus visible, même par `/proc/1/root`), `/dev` minimal
   (aucun disque de la machine), `/proc/sys` et `/sys` en lecture seule, espaces de PID,
   d'IPC et de nom d'hôte à lui (tout processus laissé derrière est tué à la sortie),
   `no_new_privs`, et seulement les capacités qu'apt et les scripts des paquets demandent (ni
   `CAP_SYS_CHROOT`, ni `CAP_SYS_ADMIN`, ni `CAP_MKNOD` : voir `CAPACITES_CHROOT` dans
   dans-conteneur.sh). Risque résiduel, accepté (seuls des paquets signés y tournent) : pas
   de filtre seccomp, le réseau du conteneur, le noyau de la machine partagé. Le chroot y
   lance [dans-image.sh](dans-image.sh) : `install.sh --image`
   (en-têtes des noyaux, pilotes, nabz), `activer-bluetooth.sh --image`, service du premier
   démarrage ; puis [finir-image.sh](finir-image.sh), toujours dans le chroot : `dietpi.txt`
   (voir plus bas), SSH arrêté, pays du Wi-Fi, retrait de tout ce qui est unique ou propre à la
   fabrication. Le conteneur n'écrit plus rien dans l'image ensuite ;
4. **vérifie** ce que l'installation a posé (échec sinon), et le confinement lui-même ;
5. démonte, réduit le système de fichiers et la partition au plus juste (DietPi les agrandit
   au premier démarrage), compresse (xz) et écrit la somme.

### Les vérifications

À la fin, l'image montée, la fabrication échoue si l'une de ces vérifications rate.
`finir-image.sh` vérifie lui-même ce qu'il nettoie (le `fstab`, les clés, les journaux, les
historiques…) ; `dans-image.sh` échoue s'il rate une copie : les vérifications portent sur ce
qui dépend des paquets, de DietPi ou de la compilation. Les fichiers de l'image sont lus depuis le conteneur par leur chemin résolu, refusé
s'il sort de l'image (un lien laissé par un paquet ne fait rien lire du conteneur).

- rien d'unique laissé par l'installation : ni clé secrète ni mot de passe de l'interface ;
  pas de `policy-rc.d` ;
- la carte : le noyau de l'image de DietPi et tous les noyaux installés sont de la variante
  de la carte (`rpi-v6`, `rpi-v7`) ; `config.txt` sans `arm_64bit=1` ; l'arbre des
  périphériques de la carte met le Bluetooth sur l'UART PL011 (`serial1`), comme celui du Zero
  W que lit `activer-bluetooth.sh --image`, et la règle udev `99-nabz-serial1.rules` est
  posée ; les microcodes du Wi-Fi et du Bluetooth de la carte sont là (`CARTE_MICROCODES`) ;
- les pilotes : le noyau démarré (`kernel.img`, ou `kernel7.img` pour `zero2`) est l'un des
  noyaux installés, le plus récent (`sort -V`) ; les six modules des quatre pilotes, pour ce
  noyau exactement (`vermagic` : pas pour celui de DietPi qu'il remplace, qui ne démarrera
  pas), dans `modules.dep` ; pour ce noyau, la marque de `nabz-pilotes` (`/var/lib/nabz/pilotes/<noyau>`) porte les
  commits de `pilotes.txt` ; les quatre overlays dans `/boot/firmware/overlays` (gardés après
  le crochet `z50-raspi-firmware`, qui passe après `nabz-pilotes`) et leurs lignes dans
  `config.txt` (st25r391x en commentaire : nabboot active le bon lecteur au premier
  démarrage) ; `/boot/overlays`, lien vers `firmware/overlays` ; les crochets
  `nabz-pilotes`, liens vers celui de `/opt/nabz` ; les sources des pilotes dans `/opt`,
  chacune au commit de `pilotes.txt` ;
- les services : unités activées (nabboot, nabd-rs, nabz, nabweb, nabz-bt, reprises de
  nabz-upgrade et de nabzctl, premier démarrage, suivi de l'installation, nabz-wifi,
  NetworkManager, tagtagtag-mixerd, hciuart) ; netplan, s'il est là : `/usr/sbin/netplan` est
  celui de nabz (`nabz-netplan`), le vrai détourné vers `/usr/sbin/netplan.debian` ;
  bluetoothd masqué ; `dropbear` ni activé ni
  lancé par un lien SysV ; logrotate et son timer ; `systemd-analyze verify` des unités de
  nabz (systemd 257, celui de l'image) ;
- `dietpi.txt` : ses réglages réseau, heure et langue, et une seule copie (aucune sur la
  partition FAT) ; `cmdline.txt` porte `cfg80211.ieee80211_regdom=FR` ;
- `nabzctl --version` et `nabd-rs --version` exécutés sous émulation ; `/opt/nabz/VERSION` ;
  DietPi pas encore démarré (`.install_stage` à `-1`) ;
- le confinement, vu de dedans : d'abord un contrôle positif (`/proc/1/root` est la racine
  de l'image), puis capacités effectives et permises exactement celles de
  `CAPACITES_CHROOT`, et `no_new_privs` (la limite, ou *bounding set*, reste entière :
  bubblewrap lancé par root ne la réduit pas, et `no_new_privs` la rend sans effet) ; refusés : voir `/depot` ou `/sortie` du conteneur (directement ou par
  `/proc/1/root`), un chroot dans le chroot (l'appel lui-même, code 125 de `chroot`),
  `mknod`, `mount`, ouvrir en écriture `/proc/sys/kernel/hostname`, `/proc/sysrq-trigger`
  ou `/sys/kernel/uevent_helper`, voir un disque de la machine dans `/dev`. L'essai à blanc
  `PANNE=confinement` (voir « Les essais ») prouve que chacun de ces contrôles échoue quand
  le confinement manque ;
- après la réduction : table des partitions DOS, la racine finit au bout du fichier, son
  système de fichiers a la taille de la partition.

### Ce que l'image règle dans dietpi.txt

| Réglage | Valeur | Pourquoi |
|---|---|---|
| `AUTO_SETUP_AUTOMATED` | `1` | Premier démarrage sans question (pas d'écran sur le lapin). |
| `AUTO_SETUP_NET_HOSTNAME` | `nabaztag` | Remplacé au premier démarrage par `nabaztag-<nnn>` (`http://nabaztag-<nnn>.local/`), le numéro du point d'accès. |
| `AUTO_SETUP_NET_ETHERNET_ENABLED` | `0` | Les Pi Zero W et Zero 2 W n'ont pas d'Ethernet ; DietPi ne touche pas au réseau. |
| `AUTO_SETUP_NET_WIFI_ENABLED` | `0` | Le Wi-Fi est à nabz-wifi (NetworkManager), pas à DietPi. |
| `AUTO_SETUP_BOOT_WAIT_FOR_NETWORK` | `0` | Le démarrage n'attend pas le réseau (le point d'accès peut attendre longtemps). |
| `AUTO_SETUP_NET_WIFI_COUNTRY_CODE` | `FR` | Rien à éditer sur la carte. |
| `AUTO_SETUP_TIMEZONE` | `Europe/Paris` | Idem ; se change aussi dans l'interface. |
| `AUTO_SETUP_LOCALE` | `fr_FR.UTF-8` | Le système en français (dates, messages). |
| `AUTO_SETUP_KEYBOARD_LAYOUT` | `fr` | Clavier français, si on en branche un. |
| `CONFIG_NTP_MODE` | `4` | L'heure du réseau tenue en permanence (systemd-timesyncd ne s'arrête pas) : l'Horloge de nabz la reconnaît. Avec `2` (DietPi), timesyncd s'arrête après la mise à l'heure. |
| `AUTO_SETUP_LOGGING_INDEX` | `0` | `/var/log` sur la carte (pas de DietPi-RAMlog) : le journal de systemd est gardé d'un démarrage à l'autre (40 Mo au plus, `/etc/systemd/journald.conf.d/nabz.conf`), pour dépanner. DietPi-RAMlog, présent dans l'image de DietPi, est retiré par `finir-image.sh` (ligne `tmpfs /var/log` du `fstab`, unité `dietpi-ramlog`) : sinon le journal du démarrage d'installation, en mémoire, serait perdu. |
| `CONFIG_SERIAL_CONSOLE_ENABLE` | `0` | Comme l'image de pynab de Wulfaz : pas de console série. |
| `SURVEY_OPTED_IN` | `0` | Pas d'envoi de statistiques à DietPi. |

`AUTO_SETUP_GLOBAL_PASSWORD` reste `dietpi` : le mot de passe de `root` et de `dietpi` est celui
de l'image de DietPi tant que personne n'en choisit un dans l'interface (page Système, « Accès
avancé (SSH) », outil `nabweb-ssh` par sudo). Le serveur SSH est arrêté dans l'image : il ne
démarre que si on l'active sur cette page (choisir d'abord un mot de passe). SSH ne sert
qu'aux geeks : rien à lire sur la carte, rien à éditer.

Une seule copie de `dietpi.txt`, dans `/boot` : celle de la partition FAT est retirée de
l'image (DietPi la reprendrait au premier démarrage si elle était plus récente ; absente, il
l'ignore).

Au premier démarrage, `nabz-premier-demarrage` (avant `dietpi-firstboot`) demande le nom à
`nabz-wifi hostname` (qui tire l'identifiant du lapin s'il n'existe pas encore,
`/var/lib/nabz/wifi.json`, celui du point d'accès `Nabaztag-<nnn>`), l'écrit dans
`/etc/hostname` et `/etc/hosts`, puis met `AUTO_SETUP_NET_HOSTNAME=nabaztag-<nnn>` dans
`dietpi.txt` (tant que DietPi n'a pas démarré) : le portail, l'interface et la voix
annoncent le même nom. La partition de démarrage est montée en `fmask=0077,dmask=0077` (posé
dans le `fstab` de l'image) : ses fichiers ne sont lisibles que par root.

Pendant ses installations (après le Wi-Fi), DietPi arrête les services qu'il connaît
(`dietpi-services stop`) ; nginx et PostgreSQL en sont exclus
(`/boot/dietpi/.dietpi-services_include_exclude`, lignes `- nginx` et `- postgresql`) :
l'interface répond pendant toute l'installation.

### Le Wi-Fi : nabz-wifi, et la suite de DietPi qui l'attend

Le parcours : DietPi fait sa partie locale du premier démarrage (agrandissement, clés, nom) ;
nabz-wifi ne connaît aucun réseau et ouvre le point d'accès `Nabaztag-<nnn>` (nez rouge) et son
portail ; on y donne la box et son mot de passe ; le lapin passe dessus (nez vert) ; la suite
de DietPi (mise à jour, paquets) démarre alors.

- **DietPi à l'écart du réseau** : Wi-Fi et Ethernet de DietPi à `0`
  (`dietpi-firstboot.bash`, lignes 282 à 284, DietPi v10.9.3 : rien n'est écrit dans
  `/etc/network/interfaces`, NetworkManager gère `wlan0`). La liste noire Wi-Fi de DietPi
  (`/etc/modprobe.d/dietpi-disable_wifi.conf`, vide) est retirée de l'image : présente à la fin
  du premier démarrage, elle ferait poser `dtoverlay=disable-wifi` (`dietpi-software`, ligne
  15834).
- **La suite attend le Wi-Fi** : elle n'est lancée que par l'autologin root de tty1
  (`dietpi-login`). `nabz-attente-reseau.service` passe avant `getty@tty1` (surcharge
  `getty@tty1.service.d/nabz-attente-reseau.conf`) et ne rend la main qu'une fois le ping de
  DietPi réussi (`CONFIG_CHECK_CONNECTION_IP`).
- **Reprise sans écran** : à chaque démarrage tant que DietPi s'installe, `dpkg --configure -a`
  (une coupure pendant apt) ; si `dietpi-login` a abandonné (`Prompt_on_Failure` : question
  sur tty1, `AUTO_SETUP_AUTOMATED=0`, autologin retiré), tout est remis, puis
  `apt-get -f install` une fois le réseau là. Pendant le démarrage même,
  `nabz-suivi-installation` voit l'abandon (`/tmp/.dietpi-login_firstrun_setup_err`) et lance
  `nabz-attente-reseau --relancer`, qui tue la question : getty relance tty1 avec l'autologin.
  Au-delà de dix reprises, signe d'échec (voir plus bas).
- **Un réseau sans Internet** (box sans abonnement, réseau public à connexion) : le lapin y
  est connecté mais le ping n'aboutit pas. Au bout de trois minutes environ,
  `nabz-attente-reseau` oublie ce réseau : nabz-wifi rouvre son point d'accès, et le portail
  dit que ce réseau n'a pas Internet.
- **Signes** : nez de nabz-wifi (rouge : point d'accès ; orange, vert) ; pendant
  l'installation, une animation toutes les 30 s ; à la fin, bonjour (son et nez vert), une
  fois. Échec de l'installation (trop de reprises) : nez rouge **et** petit son toutes les
  30 s ; réseau sans Internet : nez orange et petit son. Un seul redémarrage, à la fin, s'il
  faut prendre un noyau installé pendant ce démarrage ou le pilote du lecteur choisi par
  nabboot (`nabz-suivi-installation`). L'interface affiche « Installation en cours… » tant que
  l'étape de DietPi n'est pas 2.
- `dietpi-wifi.txt` n'est pas lu. `dietpi-config` (Network Options) rendrait le Wi-Fi à
  DietPi : à éviter.

Essais à blanc : [test-attente-reseau.sh](test-attente-reseau.sh) (faux ping, systemctl, dpkg,
apt-get, nabzctl).

## Mettre à jour l'image de DietPi

DietPi republie ses images sous le même nom. La fabrication refuse alors l'image téléchargée
(somme différente de `DIETPI_SHA256_EPINGLEE` de la carte, dans [cartes.sh](cartes.sh)). Pour
passer à la nouvelle, carte par carte :

1. l'essayer sans rien changer : `DIETPI_SHA256=<nouvelle somme> fabriquer-image.sh --carte …`
   (la somme est dans `https://dietpi.com/downloads/images/<image>.sha256`, par exemple
   `DietPi_RPi1-ARMv6-Trixie.img.xz.sha256` ou `DietPi_RPi2-ARMv7-Trixie.img.xz.sha256` ; la
   signature GPG reste vérifiée par la clé épinglée) ;
2. si l'image est bonne (vérifications, puis un vrai lapin), reporter la somme et la date dans
   `DIETPI_SHA256_EPINGLEE` de la carte, et le noyau dans le commentaire ;
3. si le noyau change de branche (6.18 vers 6.19…), vérifier que les pilotes compilent
   encore (les vérifications de la fabrication le disent), sinon prendre les commits d'une
   branche plus récente des forks de Wulfaz ([pilotes.txt](../paquet/pilotes.txt)).

La clé de DietPi est dans le dépôt ([dietpi-michaing.asc](dietpi-michaing.asc)) : la
fabrication ne la télécharge pas. Si elle change, la nouvelle se recoupe sur
`https://github.com/MichaIng.gpg`, sur deux serveurs de clés (keys.openpgp.org,
keyserver.ubuntu.com) et dans la documentation de DietPi avant de remplacer le fichier et
`DIETPI_CLE_EMPREINTE`.

## Les épingles

| Quoi | Où |
|---|---|
| Images de DietPi, une par carte (2026-11-23, noyau 6.18.60) | `DIETPI_SHA256_EPINGLEE`, [cartes.sh](cartes.sh) |
| Clé de DietPi (MichaIng) | [dietpi-michaing.asc](dietpi-michaing.asc), vérifiée par `DIETPI_CLE_EMPREINTE` (dans-conteneur.sh) |
| Image Docker de fabrication | `IMAGE_DOCKER`, [../epingles.sh](../epingles.sh) |
| Émulation ARM | `IMAGE_BINFMT`, [../epingles.sh](../epingles.sh) |
| Pilotes (wm8960, tagtagtag-ears, st25r391x, cr14) | [paquet/pilotes.txt](../paquet/pilotes.txt) |

Les valeurs ne sont qu'à ces endroits (pas recopiées ici).

L'émulation ARM s'enregistre dans le noyau de la machine avec les drapeaux `POCF`, pour toute
la machine jusqu'à son prochain redémarrage : tout programme ARM y passe par qemu-arm, et le
drapeau `C` fait qu'un programme ARM setuid s'exécute avec ses droits (setuid). Sur une machine
partagée, à savoir ; `--emulation` n'est utile qu'une fois par démarrage.

Les paquets Debian, eux, sont ceux du jour de la fabrication (dépôts de Raspbian pour `zero`,
de Debian pour `zero2`, et de Raspberry Pi) : deux fabrications ne donnent pas la même image à
l'octet près.

## Les essais

Sans fabrication complète, [test-image.sh](test-image.sh) vérifie la syntaxe des scripts
(`sh -n`, `bash -n`) et `boucles.sh` sur un faux `/sys` (chemins avec `[1]`, comparaison
littérale), puis :

- fait échouer la fabrication à trois étapes (`PANNE=boucles`, `montage`, `chroot`) ;
- lance l'essai à blanc des contrôles du confinement (`PANNE=confinement`) : sur un chroot
  affaibli (`/dev`, `/proc` et `/sys` du conteneur, `/depot` et `/sortie` visibles, toutes les
  capacités), chacun doit échouer ;
- partitions montées, vérifie qu'une seconde fabrication est refusée (le nom du conteneur
  est pris), puis l'interrompt par un Ctrl-C au groupe de processus (comme le terminal) ;
- l'interrompt, partitions montées, par SIGHUP (terminal fermé).

Après chacun : ni périphérique loop, ni conteneur, ni fichier de travail ou `.nouveau` ne
doivent rester, et l'image déjà présente reste intacte. Quelques minutes par essai (l'image de
DietPi est décompressée à chaque fois). `--carte zero2` fait les mêmes essais sur l'image de
DietPi du Zero 2 W. `--syntaxe` ne fait que la partie sans Docker (quelques secondes), dont
[cartes.sh](cartes.sh) : les deux cartes, une carte inconnue refusée (aussi par
`fabriquer-image.sh`, avant Docker).

```sh
nabz-rs/image/test-image.sh --syntaxe
nabz-rs/image/test-image.sh --paquet nabz-rs/target/paquet --sortie /un/dossier
nabz-rs/image/test-image.sh --carte zero2 --paquet nabz-rs/target/paquet --sortie /un/dossier
```

[essai-qemu.sh](essai-qemu.sh) démarre une **copie** d'une image fabriquée sous
`qemu-system-arm`, dans un conteneur ordinaire (pas privilégié), puis contrôle ce
que les démarrages ont laissé (tous les contrôles, quoi qu'il arrive) : pas de « System cannot
boot » ni de « preset » sur la console (machine-id vide, pas absent), `/etc/machine-id` écrit
par systemd (33 octets), clés du premier démarrage de nabz (clé de l'interface, clé SSH), sa
marque, rien dans le dossier `/boot/firmware` de la partition racine (caché sous le montage :
un fichier là prouverait une écriture sans la partition de démarrage montée), l'identifiant
du lapin (`wifi.json`) et le nom `nabaztag-<nnn>` dans `dietpi.txt`. Sans Wi-Fi ni carte
TagTagTag dans qemu, la suite du premier démarrage de DietPi attend le réseau
(`nabz-attente-reseau`) : c'est attendu.

Avec `--reseau`, une carte Ethernet USB de qemu (`usb-net`) donne le réseau à l'image : la
surcouche `dwc2` de la carte est appliquée à l'arbre des périphériques (le pilote USB de
Linux, que qemu émule ; avec `dwc_otg`, celui des Raspberry Pi, le démarrage reste bloqué à
la détection de la carte réseau), NetworkManager la prend seul (`usb0`, DHCP de qemu), et le
premier démarrage de DietPi va jusqu'au bout. L'interface et SSH sont redirigés vers
`127.0.0.1:8081` et `127.0.0.1:2222` pendant l'essai ; à la fin, le journal du lapin est lu
sur la copie (`IMAGE.journal.txt`), et un contrôle de plus vérifie que l'attente du réseau a
été levée. La préparation (machine, arbre des périphériques, ligne de commande du noyau, réseau)
est dans [qemu-lapin.sh](qemu-lapin.sh), commune avec le lapin émulé de `dev/compose.yaml`
([environnement](../../docs/dev/environnement.md#un-lapin-émulé)).

La machine émulée suit le noyau de la partition de démarrage : `kernel.img` (`zero`), `-M
raspi0` et l'arbre du Zero W ; `kernel7.img` (`zero2`), `-M raspi2b` (Cortex-A7, 1 Go) et
l'arbre du Pi 2 B (`bcm2709-rpi-2-b.dtb`). qemu n'émule pas le Zero 2 W (son BCM2837 n'existe
qu'en 64 bits dans qemu, `raspi3b`) : sous `raspi2b`, le noyau, le système et nabz sont ceux de
l'image, seul l'arbre des périphériques est celui d'une autre carte.

Limite connue de qemu : systemd n'y monte pas la partition de démarrage sur `/boot/firmware`
(le `fstab` désigne pourtant le bon volume, et `dietpi-fs_partition_resize` arrive à la monter
lui-même) : la cause n'est pas connue. Sous `raspi0` (essai du 2026-12-24, image 1.5.0,
`--reseau`), le journal du lapin se lit sur la copie après l'arrêt de qemu, et les services
de nabz démarrent : l'interface répond. Sous `raspi2b` (essai du 2026-12-13, journal de systemd lu sur la copie), le
périphérique de la partition de démarrage n'apparaît pas (`dev-disk-by-uuid-….device`,
délai dépassé) : `local-fs.target` échoue et systemd passe en mode de secours, juste après
`nabz-premier-demarrage`. Les services de nabz n'y démarrent donc pas ; les contrôles
d'`essai-qemu.sh` portent sur ce qui se fait avant. Sur un vrai lapin, vérifier que systemd la monte (recette ci-dessous, point 1).

```sh
nabz-rs/image/essai-qemu.sh /un/dossier/nabz-X.Y.Z-dietpi-trixie-armv6-AAAAMMJJ-COMMIT.img.xz 20
nabz-rs/image/essai-qemu.sh --reseau /un/dossier/nabz-X.Y.Z-dietpi-trixie-armv6-AAAAMMJJ-COMMIT.img.xz 60
```

## La recette sur un vrai lapin

Ce que ni la fabrication ni qemu ne peuvent voir, à vérifier sur un lapin avant de publier
une image :

1. premier démarrage complet, sans rien éditer sur la carte : point d'accès `Nabaztag-<nnn>`,
   portail, mot de passe faux puis bon, nez rouge, orange, vert ; animation pendant
   l'installation, bonjour à la fin ; `http://nabaztag-<nnn>.local/` ouvert sans mot de passe ;
   `findmnt /boot/firmware` montre la partition de démarrage ; une coupure de courant pendant
   l'installation : reprise seule ;
2. s'il faut changer de pilote du lecteur, `nabboot` ne redémarre pas pendant le premier
   démarrage de DietPi : `/var/lib/nabz/redemarrage-differe` est posé, puis
   `nabz-suivi-installation` redémarre le lapin **une** fois, à la fin de l'installation
   (`/var/lib/nabz/redemarrage-fait`, `journalctl -u nabz-suivi-installation`) ; un réseau
   sans Internet donné au portail : point d'accès rouvert, phrase du portail, nez orange ;
   SSH fermé tant qu'on ne l'active pas (`ssh dietpi@nabaztag-<nnn>.local` refusé) ;
3. `/etc/machine-id` identique d'un démarrage à l'autre (`cat /etc/machine-id` avant et après
   un `reboot`) ;
4. si le premier démarrage installe un noyau, une seule recompilation des pilotes
   (`/var/lib/nabz/pilotes`), puis, après redémarrage, `lsmod` montre wm8960, tagtagtag-ears
   et le pilote du lecteur ;
5. son, oreilles, LED, lecteur NFC, accueil au retour à la maison (Bluetooth sous le noyau 6.18).

Pour l'image `zero2`, sur un Zero 2 W, la même recette, plus : `uname -m` donne `armv7l` et
`uname -r` un noyau `-rpi-v7` ; le Wi-Fi (puce 43436, 43436s ou 43430b0 selon le lot :
`dmesg | grep brcmfmac`), son point d'accès et le pays FR ; le Bluetooth (`hciuart`, puis
`hciconfig hci0`) ; les LED (le pilote `ws281x` dépend du modèle de Pi) ; la LED verte de la
carte (ACT, sur le GPIO 29 du Zero 2 W) qui bat pendant l'installation puis s'éteint.

## Limites

- Essayée sur un vrai lapin ; restent à vérifier : le lecteur NFC, le Bluetooth sous le noyau 6.18 (puce attachée par `hciuart` ou par le noyau)
  et le micro.
- L'image `zero2` tourne sur de vrais Zero 2 W depuis la 1.9.2 (radio, livres audio, tags NFC,
  bouton, interface web) ; les commandes vocales sont encore à l'étude
  ([issue #3](https://github.com/herve-checkfirst/pynab-rs/issues/3)), les oreilles et les LED pas
  encore confirmées (recette ci-dessus).
- Raspberry Pi Imager propose de « personnaliser » l'image (nom, Wi-Fi, SSH) : répondre
  **Non**. Ses réglages passent par un script de premier démarrage que l'image ne connaît pas
  (pas encore essayé avec l'image).
- Si le premier démarrage de DietPi met à jour le noyau, le crochet `nabz-pilotes` recompile
  les pilotes sur le lapin (un quart d'heure environ), puis il faut redémarrer.
