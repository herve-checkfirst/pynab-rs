[English](en/installation.md) · **Français**

# Installation

Trois cas : flasher une carte SD avec l'image de nabz (le plus simple pour un lapin neuf),
installer nabz sur un système déjà en place, ou passer à nabz un lapin qui tourne déjà avec
pynab. Avec l'image, les commandes se lancent sur votre ordinateur jusqu'au premier démarrage ;
ensuite, comme dans les autres cas, en SSH sur le lapin, en root.

[Retour au sommaire](README.md)

## Le matériel

nabz a été mis au point sur un Nabaztag:tag avec la carte TagTagTag 2022 (lecteur NFC
st25r391x), un Raspberry Pi Zero W et DietPi (Debian 11). Les pilotes de la carte restent
nécessaires (son, oreilles, lecteur NFC) :

- sous Debian 11 (Raspbian 11), ceux de pguyot, compilés contre le noyau 5.15, qu'il faut
  garder bloqué :

  ```sh
  apt-mark hold raspberrypi-kernel raspberrypi-kernel-headers
  ```

- sous Debian 13 Trixie (l'image de nabz, ou `install.sh` sur DietPi Trixie), les forks de
  [Wulfaz](https://github.com/Wulfaz) portés au noyau 6, épinglés par commit ; le crochet
  `nabz-pilotes` les recompile à chaque noyau installé par apt : rien à bloquer. Une mise à
  jour de nabz (ou son retour arrière) qui change de commit les y remet et les recompile
  (sauf un dossier modifié à la main, signalé) ; ils servent au redémarrage suivant. Elle ne
  les recompile que pour le noyau en service et le plus récent installé, celui qui démarrera :
  pas pour l'ancien noyau qu'apt garde après une mise à jour du noyau (9 min de gagnées sur
  un Pi Zero W).

Non essayés : la carte de 2019 avec un lecteur RFID CR14, et la carte Maker Faire 2018 (sans
micro ni lecteur NFC).

## Installer depuis l'image

> **Attention.** L'image a été essayée sur un vrai lapin, mais pas encore tout : le lecteur
> NFC, le Bluetooth et le micro restent à vérifier.

L'image `nabz-X.Y.Z-dietpi-trixie-armv6-AAAAMMJJ-COMMIT.img.xz` (voir
[Télécharger l'image](#télécharger-limage), avec son `.sha256` ; le nom porte la date de
fabrication et le commit, pour ne jamais confondre deux images) est DietPi pour Raspberry Pi Zero W
(Debian 13 Trixie ; pour un Zero 2 W, voir [Quelle image pour quelle carte](#quelle-image-pour-quelle-carte))
avec nabz déjà installé, les pilotes de la carte compilés et le Bluetooth
préparé. Elle ne contient rien d'unique : les clés (SSH, interface) sont générées au premier
démarrage de chaque lapin. Comment elle est faite :
[nabz-rs/image/README.md](../nabz-rs/image/README.md).

### Quelle image pour quelle carte

Il y a une image par modèle de Raspberry Pi, et **une carte SD préparée pour l'un ne démarre
pas l'autre** :

| Raspberry Pi du lapin | Image | Dans Raspberry Pi Imager |
|---|---|---|
| Raspberry Pi Zero W (le cas ordinaire) | `nabz-X.Y.Z-dietpi-trixie-armv6-….img.xz` | Raspberry Pi Zero |
| Raspberry Pi Zero 2 W | `nabz-X.Y.Z-dietpi-trixie-armv7-….img.xz` | Raspberry Pi Zero 2 W |

Le modèle est écrit sur la carte du Raspberry Pi, à l'intérieur du lapin : « Raspberry Pi Zero
W » ou « Raspberry Pi Zero 2 W » (sur le Zero 2 W, la puce est sous un capot métallique
carré). Une fois installé, c'est le même nabz, avec les mêmes mises à jour.

> **L'image du Zero 2 W** : des lapins tournent dessus depuis la 1.9.2 : radio, livres audio, tags
> NFC, bouton et interface web marchent ; les commandes vocales sont encore à l'étude
> ([issue #3](https://github.com/herve-checkfirst/pynab-rs/issues/3)). Elle est publiée depuis la
> 1.9.2 et se fabrique avec `fabriquer-image.sh --carte zero2`
> ([nabz-rs/image/README.md](../nabz-rs/image/README.md#quelle-carte)).

### Ce qu'il faut

- Une carte microSD et un lecteur de cartes : 4 Go suffisent pour flasher, 8 Go sont
  conseillés.
- Un ordinateur avec [Raspberry Pi Imager](https://www.raspberrypi.com/software/), pour graver
  la carte (voir plus bas ; [balenaEtcher](https://etcher.balena.io/) fait aussi l'affaire).
- Un téléphone, et le nom et le mot de passe du Wi-Fi de votre box. Le lapin ne capte que le
  Wi-Fi **2,4 GHz** (une box réglée en 5 GHz seulement n'apparaîtra pas).

Rien n'est à modifier sur la carte.

### Télécharger l'image

L'image dépend du Raspberry Pi du lapin (voir [Quelle image pour quelle carte](#quelle-image-pour-quelle-carte)) :

- **Raspberry Pi Zero W** (le cas ordinaire) : sur cette page,
  **<https://github.com/herve-checkfirst/pynab-rs/releases/tag/v1.5.0>** (le fichier
  `nabz-1.5.0-dietpi-trixie-armv6-20261212-1afee95.img.xz`) ;
- **Raspberry Pi Zero 2 W** : sur cette page,
  **<https://github.com/herve-checkfirst/pynab-rs/releases/tag/v1.9.2>** (le fichier
  `nabz-1.9.2-dietpi-trixie-armv7-….img.xz`). Des lapins tournent dessus depuis la 1.9.2 : radio,
  livres audio, tags NFC, bouton et interface web marchent ; les commandes vocales sont encore à
  l'étude ([issue #3](https://github.com/herve-checkfirst/pynab-rs/issues/3)). Vos retours sont
  les bienvenus dans les [issues](https://github.com/herve-checkfirst/pynab-rs/issues).

Le fichier `.sha256` à côté sert à vérifier l'image (facultatif) : voir
[Vérifier l'image](#vérifier-limage-facultatif).

L'image sert de base : une nouvelle version n'en a pas toujours une. Après l'installation, le
lapin passe à la dernière version par la page Système (dernière étape du pas à pas).

Sur cette page, tout en bas, dans **Assets**, cliquez sur le fichier dont le nom finit par
`.img.xz` : il se télécharge. Ne l'ouvrez pas et ne le décompressez pas, Raspberry Pi Imager
s'en charge.

### Graver la carte avec Raspberry Pi Imager

1. Mettez la carte microSD dans le lecteur de cartes de l'ordinateur, puis ouvrez Raspberry Pi
   Imager.
2. S'il demande le modèle de Raspberry Pi, choisissez celui du lapin : **Raspberry Pi Zero**
   pour un Raspberry Pi Zero W, **Raspberry Pi Zero 2 W** pour un Zero 2 W (voir
   [Quelle image pour quelle carte](#quelle-image-pour-quelle-carte)).
3. Pour le système d'exploitation, descendez tout en bas de la liste et choisissez **Utiliser
   une image personnalisée**. Choisissez ensuite le fichier `.img.xz` que vous venez de
   télécharger.
4. Pour le stockage, choisissez la carte microSD. Vérifiez que c'est bien elle (regardez sa
   taille) : tout ce qu'elle contient sera effacé.
5. Cliquez sur **Suivant**. Imager vous demande si vous voulez personnaliser le système (nom,
   Wi-Fi, SSH) : répondez **Non**. Le lapin choisit son nom et son Wi-Fi tout seul, et ces
   réglages pourraient gêner son installation.
6. Imager vous prévient que la carte va être effacée : acceptez. Il grave la carte, puis la
   vérifie ; cela prend quelques minutes.
7. Quand Imager dit que c'est fini, retirez la carte de l'ordinateur.

### Pas à pas

1. **Mettez la carte** gravée dans le lapin, branchez-le. Le corps
   s'allume en magenta ; tant que le lapin s'installe, la petite LED verte de sa carte bat
   comme un cœur (si vous la voyez : elle est souvent cachée par la coque).
2. Au bout d'une à deux minutes, **le nez passe au rouge** : le lapin a ouvert son propre
   réseau Wi-Fi, `Nabaztag-123` (le numéro change d'un lapin à l'autre).
3. Sur le téléphone, dans les réglages Wi-Fi, rejoignez **`Nabaztag-123`** (réseau sans mot
   de passe). Une page s'ouvre toute seule ; sinon, ouvrez n'importe quelle adresse
   `http://` dans le navigateur.
4. Choisissez votre box dans la liste, tapez son mot de passe Wi-Fi, puis **Connecter**. La
   page dit à quelle adresse vous retrouverez le lapin : **`http://nabaztag.local/`** (avec
   plusieurs lapins à la maison : `http://nabaztag-123.local/`, voir [L'adresse du
   lapin](interface-web.md#ladresse-du-lapin)).
5. Le nez passe à l'**orange** (le lapin essaie), puis au **vert** (il est sur la box). Le
   téléphone revient de lui-même sur votre box.
6. Le lapin **s'installe** : 15 à 20 minutes après le choix du Wi-Fi (essais réels :
   14 et 18 minutes, 23 à 25 minutes en tout depuis le branchement). Pendant ce temps, une animation
   des LED revient toutes les 30 secondes. **Ne le débranchez pas.** À la fin, il peut redémarrer
   une fois tout seul. L'interface s'ouvre déjà, avec un bandeau « Installation en cours » (elle
   peut être lente, quand le lapin installe ses logiciels) ; la mise à jour y attend la fin de
   l'installation.
7. Quand c'est fini, **il dit bonjour** (son et nez vert), et le bandeau de l'interface
   devient « C'est prêt ! ». Ouvrez
   `http://nabaztag.local/` (avec plusieurs lapins : `http://nabaztag-123.local/` ; sinon,
   l'adresse du lapin dans la liste des appareils de votre box). L'interface est ouverte : réglez la langue et les services.
8. **Mettez le lapin à jour** : page **Système**, section Mise à jour, cliquez sur **Mettre à
   jour**. L'image installe une version plus ancienne, la page propose la dernière. Ne
   débranchez pas le lapin pendant la mise à jour (quelques minutes) ; s'il n'y a rien à
   mettre à jour, la page le dit.

**Si le mot de passe Wi-Fi était faux**, ou la box éteinte : nez orange, puis le réseau
`Nabaztag-123` revient au bout d'une minute environ (nez rouge). Reconnectez-y le téléphone :
la page dit pourquoi, recommencez. Pas besoin de regraver. C'est pareil plus tard, si le
lapin perd le Wi-Fi (nouvelle box, nouveau mot de passe).

**Si votre box n'a pas accès à Internet** (abonnement coupé, réseau d'un hôtel ou d'une gare
qui demande de se connecter) : le lapin ne peut pas finir de s'installer. Au bout de trois
minutes environ, il fait un petit son, son nez passe à l'orange, et le réseau `Nabaztag-123`
revient. Reconnectez-y le téléphone : la page dit que ce réseau n'a pas Internet ; choisissez-en
un autre (ou vérifiez la box), sans regraver.

**Si le courant est coupé pendant l'installation**, rebranchez simplement le lapin : il
reprend où il en était (cela rallonge seulement l'attente). Après dix reprises sans
succès, le nez devient rouge et le lapin fait un petit son toutes les 30 secondes : regravez la
carte.

### Pour aller plus loin (facultatif)

- **Mot de passe de l'interface.** Par défaut, tout appareil de votre réseau peut ouvrir
  l'interface, comme avec pynab. Pour la protéger : page Système, ligne « Mot de passe de
  l'interface ». Il se retire au même endroit.
- **SSH.** Il est coupé : il ne s'allume que si vous l'activez, page Système, section repliée
  « Accès avancé (SSH) ». Le compte `root` (et `dietpi`) a le mot de passe de l'image de
  DietPi, `dietpi`, tant que vous n'en choisissez pas un, au même endroit, où l'on peut aussi
  coller sa clé publique SSH. Choisissez-le **avant** d'activer SSH.
- **Wi-Fi réglé d'avance, fuseau, pays.** L'image règle le pays `FR` (canaux Wi-Fi de la
  France dès le démarrage) et le fuseau
  `Europe/Paris` (le fuseau se change aussi dans l'interface). Le fichier `dietpi-wifi.txt` de
  la carte n'est pas lu : le Wi-Fi passe par le réseau `Nabaztag-<nnn>` (nabz-wifi, voir
  [nabz-rs/nabz-wifi/README.md](../nabz-rs/nabz-wifi/README.md)).
- **Le Bluetooth** est prêt dès le premier démarrage : l'accueil au retour à la maison se règle dans
  la page Services (voir [Accueil](accueil.md)). Le micro : [Micro](micro.md).
- **Ce qui se passe au premier démarrage** : clés propres au lapin et nom `nabaztag-<nnn>`
  (`nabz-premier-demarrage`), agrandissement de la partition par DietPi, réseau par nabz-wifi,
  puis mise à jour de DietPi (`nabz-attente-reseau` la retient jusqu'au Wi-Fi et la relance
  après une panne), suivi par `nabz-suivi-installation`. Détails :
  [nabz-rs/image/README.md](../nabz-rs/image/README.md).

Les mises à jour suivantes passent par la section Mise à jour de la page Système, comme pour
tout lapin.

### Vérifier l'image (facultatif)

Pour l'image du Zero 2 W, `armv7` au lieu de `armv6` dans les noms de fichiers ci-dessous.

Dans le dossier du téléchargement, la somme de contrôle (le fichier n'a pas été abîmé) :

```sh
sha256sum -c nabz-X.Y.Z-dietpi-trixie-armv6-AAAAMMJJ-COMMIT.img.xz.sha256         # Linux
shasum -a 256 -c nabz-X.Y.Z-dietpi-trixie-armv6-AAAAMMJJ-COMMIT.img.xz.sha256      # macOS
```

Sous Windows (PowerShell), comparez à l'œil la valeur affichée avec celle du fichier `.sha256` :

```powershell
Get-FileHash nabz-X.Y.Z-dietpi-trixie-armv6-AAAAMMJJ-COMMIT.img.xz -Algorithm SHA256
```

Puis, si la version a son `.sha256.sig`, la signature (celui qui publie nabz a vérifié cette
image et l'a prise pour la sienne) : elle se vérifie avec la clé publique du dépôt,
[`nabz-rs/paquet/signature-versions.pub`](../nabz-rs/paquet/signature-versions.pub), celle
qui signe aussi les mises à jour, et OpenSSL 3 (Linux ; sous macOS, celui de Homebrew,
`openssl@3`) :

```sh
openssl pkeyutl -verify -pubin -inkey signature-versions.pub -rawin \
  -in nabz-X.Y.Z-dietpi-trixie-armv6-AAAAMMJJ-COMMIT.img.xz.sha256 \
  -sigfile nabz-X.Y.Z-dietpi-trixie-armv6-AAAAMMJJ-COMMIT.img.xz.sha256.sig
```

La réponse attendue : `Signature Verified Successfully`. La signature porte sur le fichier
`.sha256`, pas sur l'image : elle dit que cette somme vient de celui qui publie nabz, et la
somme, que l'image est bien celle-là, entière. Il faut les deux. Sans `.sha256.sig`, la somme
seule dit que le téléchargement n'est pas abîmé, pas d'où vient l'image.

### Passer à une nouvelle carte

Pour changer de carte mémoire (une carte qui fatigue, une image neuve) sans rien perdre, ni
SSH ni ligne de commande (depuis la 1.9.3) :

1. Sur l'ancien lapin, mettez nabz à la dernière version (page Système, section Mise à jour) :
   une sauvegarde d'un nabz plus récent que celui de la nouvelle carte est refusée.
2. Page Système, section Sauvegarde : **Télécharger une sauvegarde…**. Gardez le fichier
   (`nabz-sauvegarde-….tar.gz`) en lieu sûr : il contient vos jetons et mots de passe.
3. Éteignez le lapin et **mettez l'ancienne carte de côté, intacte**. Gravez l'image sur la
   nouvelle carte et suivez le [pas à pas](#pas-à-pas).
4. Sur le lapin neuf, page Système, section Sauvegarde : **Restaurer une sauvegarde…**, choisissez
   le fichier, cochez la case, puis **Restaurer**. Le lapin vérifie l'archive, la restaure, puis
   redémarre. Connectez-vous ensuite avec le mot de passe de l'interface de l'ancien lapin.

Reviennent avec la sauvegarde : les réglages du lapin et de ses services (Telegram, Mastodon,
météo…), l'accueil et les anniversaires (leurs voix sont refaites par nabz à partir des textes),
les chorégraphies, les tags NFC retenus, les messages, les épisodes de podcast, le canal du micro,
les basses et aigus, et la clé de la [Garenne](garenne.md) : le lapin reste dans sa famille. Si
vous avez ajouté sa clé publique à un relais privé, rien à changer : elle est la même. Ne
reviennent pas : les réseaux Wi-Fi connus (le pas à pas les redemande), le volume, l'accès SSH.

Si l'ancienne carte est encore sous **pynab** (sans nabz), la sauvegarde se fait avec
`backup_pynab_db` : voir [La base de données](#la-base-de-données).

### Passer un lapin de Raspbian 11 à l'image

Un lapin qui tourne déjà avec nabz sous Raspbian 11 (Debian 11, PostgreSQL 13, pilotes de
pguyot) passe à l'image (Debian 13 Trixie, PostgreSQL 17) avec ses réglages et ses données par
une sauvegarde de [nabzctl](nabzctl.md#sauvegarde-et-restauration) :

1. Mettez l'ancien lapin à la dernière version (section Mise à jour…), la même que celle du lapin
   neuf après l'étape 8 du pas à pas ; une sauvegarde d'un nabz plus récent est refusée. Puis
   sauvegardez-le directement sur votre ordinateur (utilisateur `pi` sous Raspbian 11 ; l'archive
   passe par la sortie standard, rien n'est laissé sur le lapin) :

   ```sh
   ssh pi@nabaztag.local sudo nabzctl backup - > lapin.tar.gz    # depuis votre ordinateur
   ```

   Elle contient les secrets du lapin (mot de passe de l'interface, jetons) : gardez-la à
   l'abri.
2. Éteignez le lapin et **mettez l'ancienne carte de côté, intacte**. Flashez l'image sur une
   autre carte, et suivez le pas à pas ci-dessus. Puis, page Système : « Accès avancé (SSH) »,
   choisissez le mot de passe de root (ou collez votre clé publique), et activez SSH.
3. Sur le lapin neuf, restaurez la sauvegarde :

   ```sh
   scp -O lapin.tar.gz root@nabaztag-123.local:/root/   # depuis votre ordinateur (-O : le lapin n'a pas de sftp-server)
   nabzctl restore /root/lapin.tar.gz                # sur le lapin, en root
   ```

   La base de PostgreSQL 13 est rechargée dans PostgreSQL 17, puis mise à jour par
   `nabweb-rs migrate` ; les fichiers des services (tags NFC, chorégraphies, podcasts…), la
   clé des sessions et le mot de passe de l'interface reviennent avec elle : inutile de choisir
   ce mot de passe à nouveau. Effacez ensuite l'archive (`rm /root/lapin.tar.gz`) et
   redémarrez le lapin (`reboot`).
4. Vérifiez l'interface, les services et les tags NFC. La base vide de l'image reste sous le
   nom `pynab_before_restore` jusqu'à la restauration suivante.

**Retour arrière : l'ancienne carte, telle quelle, et rien d'autre.** Une sauvegarde faite sous
PostgreSQL 17 ne se recharge pas dans PostgreSQL 13 (le SQL d'un `pg_dump` récent n'est pas
compris par un PostgreSQL plus ancien) : ce que le lapin aura appris sur la nouvelle carte ne
reviendra pas sur l'ancienne. Gardez celle-ci tant que le lapin neuf n'a pas fait ses preuves.

## Lapin neuf, sans l'image

> **Attention.** `install.sh` n'a pas encore été essayé sur un vrai lapin. Ce qui demande le
> matériel (carte son, pilotes, LED, oreilles, lecteur NFC, Wi-Fi) n'a pas pu être vérifié.

### Ce qu'il faut

- Un Raspberry Pi Zero W sous DietPi ou Raspberry Pi OS 11, ou DietPi sous Debian 13 Trixie,
  connecté à Internet, avec un accès SSH en root.
- Les quatre fichiers d'une version publiée (page Releases du dépôt public), dans un même
  dossier :
  - `nabz-X.Y.Z-armv6.tar.gz` : les programmes ;
  - `nabz-donnees-X.Y.Z.tar.gz` : les sons et chorégraphies ;
  - `SHA256SUMS` et `SHA256SUMS.sig` : les sommes de contrôle et leur signature.

### Vérifier la clé de signature

L'installation vérifie la signature des archives avec la clé publique contenue dans l'archive
elle-même. La confiance repose donc sur cette clé : avant d'installer, comparez son empreinte
avec celle du dépôt public.

```sh
tar -xzf nabz-X.Y.Z-armv6.tar.gz && cd nabz-X.Y.Z
sha256sum share/nabz-upgrade/signature-versions.pub
```

La valeur doit être la même que celle de `nabz-rs/paquet/signature-versions.pub` dans le dépôt
(`sha256sum` sur le fichier téléchargé depuis la page web du dépôt). `install.sh` l'affiche
aussi au début.

### Installer

Dans le dossier déballé :

```sh
./install.sh ../nabz-donnees-X.Y.Z.tar.gz
```

Le script :

1. vérifie la signature et les sommes des archives et de leur contenu ;
2. installe les paquets du système : PostgreSQL, nginx, NetworkManager, outils du son, de quoi
   compiler les pilotes ;
3. compile et installe les pilotes du noyau (son, oreilles, lecteur NFC ou RFID) ;
4. crée les utilisateurs du système et la clé secrète de l'interface ;
5. crée la base PostgreSQL, accessible seulement aux programmes de nabz, et règle PostgreSQL
   pour le Pi Zero (moins de mémoire, moins d'écritures sur la carte SD : voir
   [Déployer à la main](dev/deployer-a-la-main.md#postgresql--réglages-pour-le-pi-zero)) ;
6. pose les sons et chorégraphies ;
7. installe les programmes et crée le schéma de la base ;
8. active et démarre les services ;
9. met en place le Wi-Fi par nabz-wifi, à la place de comitup.

Il peut être relancé sans risque : chaque étape vérifie ce qui est déjà fait.

### Après l'installation

1. Facultatif : protégez l'interface par un mot de passe (page Système, voir
   [Interface web](interface-web.md)).
2. Si le script le demande, redémarrez le lapin (`reboot`) : pour charger les pilotes, ou pour
   que nabz-wifi prenne la main.
3. Si le lapin ne connaissait aucun réseau Wi-Fi par NetworkManager (Raspberry Pi OS Lite, par
   exemple : le réseau de `wpa_supplicant.conf` n'est pas repris), il ouvre au redémarrage son
   point d'accès `Nabaztag-<nnn>`, nez rouge : donnez-lui le réseau sur le portail, voir
   [Wi-Fi](wifi.md).
4. Ouvrez l'adresse donnée par le portail Wi-Fi (`http://nabaztag.local/`, ou
   `http://nabaztag-<nnn>.local/`) : la page du
   lapin s'ouvre directement, sans mot de passe. Réglez la langue et les services.
5. Facultatif : réglez le micro (voir [Micro](micro.md)).

Sous DietPi, si `wlan0` est déclaré dans `/etc/network/interfaces`, NetworkManager le laisse de
côté et nabz-wifi ne peut rien : le script le signale, la ligne est à retirer à la main.

Le volume de l'interface passe par `/usr/local/sbin/nabz-volume`, posé par l'installation s'il
manque (`nabz-rs/paquet/nabz-volume`) : il règle le haut-parleur par tagtagtag-mixerd (clé
`speaker-base` de `/var/lib/tagtagtag-sound/mixer.conf`, gardée après un redémarrage). Un lapin
qui a déjà le sien le garde.

L'installation confie aussi le chien de garde du Raspberry Pi à systemd
(`/etc/systemd/system.conf.d/nabz-chien-de-garde.conf`). Le chien de garde est un minuteur
matériel qui redémarre le Pi si le système ne répond plus : si le système se fige au point que
systemd lui-même ne répond plus, le lapin redémarre de lui-même au bout d'une minute, au lieu de
rester muet jusqu'à ce qu'on le débranche. Il ne couvre pas un service bloqué alors que le
système tourne (nabd-rs, nabz) : systemd ne relance qu'un service qui s'arrête. Le chien de garde
entre en service dès l'installation. Une mise à jour de nabz repose ce fichier : pour le couper
durablement, créer `/etc/systemd/system.conf.d/zz-sans-chien-de-garde.conf` (lu après celui de
nabz) avec les deux lignes `[Manager]` et `RuntimeWatchdogSec=0`, puis lancer
`sudo systemctl daemon-reload`.

Les mises à jour suivantes passent par la section Mise à jour de la page Système : voir
[Mises à jour](mise-a-jour.md).

## Passer un lapin de pynab à nabz

Pour un lapin qui tourne avec pynab, le passage se fait **pièce par pièce**, chacune avec son
retour en arrière, pour qu'on puisse vérifier à chaque étape que tout marche. La marche à suivre
détaillée, avec les commandes, est dans [Déployer à la main](dev/deployer-a-la-main.md#déployer).
Dans l'ordre :

| Étape | Ce qui change | Retour |
|---|---|---|
| Services | `nabz` remplace les quatorze démons Python (arrêtés, masqués, unités retirées). | Aucun de prévu : les unités Python sont retirées. |
| Matériel | `nabd-rs` remplace nabd. | `systemctl disable --now nabd-rs && systemctl enable --now nabd.socket nabd.service` |
| Démarrage | `nabboot` en Rust (voir [Démarrage](demarrage.md)). | Voir [Déployer à la main](dev/deployer-a-la-main.md#nabboot). |
| Commandes vocales | `nabz-kws` et son modèle, facultatifs. | Retirer les fichiers, puis `systemctl restart nabd-rs`. |
| Interface web | `nabweb-rs` remplace Django, avec un mot de passe. | `bascule.sh retour` |
| Wi-Fi | `nabz-wifi` remplace comitup, le lapin connecté. | `bascule.sh retour` |
| Mise à jour | `nabz-upgrade` et la première version signée, à la main. | Voir [Déployer à la main](dev/deployer-a-la-main.md#première-mise-en-place-sur-le-lapin). |

### Les bascules

L'interface web et le Wi-Fi se changent par un script `bascule.sh`, qui vérifie avant d'agir, et
revient en arrière en une commande :

- **Interface web** (`nabz-rs/nabweb-rs/bascule.sh`) : `mot-de-passe` (choisir le mot de passe :
  la bascule refuse de se faire sans lui), `verifier`, `installer`, `etat`, `retour`. Django reste
  installé pendant l'observation. Voir
  [nabz-rs/nabweb-rs/README.md](../nabz-rs/nabweb-rs/README.md), « Bascule (phase 4) ».
- **Wi-Fi** (`/opt/nabz/share/nabz-wifi/bascule.sh` une fois posé par une version) : `etat`,
  `verifier`, `activer`, `retour`. Voir [Wi-Fi](wifi.md).

### Retirer Python

Une fois tout validé, `retrait-python.sh` retire Python, Django, leurs unités et leur
environnement, ainsi que tout `/opt/pynab`. Il se trouve dans le dossier déballé de l'archive
d'une version (et dans `nabz-rs/paquet/` du dépôt). En root :

```sh
./retrait-python.sh          # dit ce qu'il va supprimer, puis demande confirmation
./retrait-python.sh --oui    # sans demander
```

Il refuse de faire quoi que ce soit si nabz n'est pas installé et actif, si une mise à jour est
en cours, si la base n'a pas été reprise par nabz (`nabweb-rs migrate`), si le serveur web ne
sert pas encore l'interface de nabz, ou s'il reste une donnée dans `/opt/pynab` (un dossier pas
encore déménagé, ou un lien à la place d'un dossier de données : à ranger à la main). Il signale
les fichiers de `/etc` qui citent encore `/opt/pynab`, sans refuser. La première mise à jour faite
depuis la 0.1.3 ou antérieure déménage les sons, les chorégraphies, les tags retenus, les épisodes
des podcasts et NabBlockly dans `/opt/nabz/donnees` (voir
[Mises à jour](mise-a-jour.md#le-déménagement-des-données)) : elle doit donc avoir été faite avant.

Il garde :

- les données (`/opt/nabz/donnees`, NabBlockly compris) et l'unité de NabBlockly ;
- la base de données, la clé et le mot de passe de l'interface ;
- tout ce dont nabz-wifi se sert, et `comitup-callback.sh` (seul dans `/opt/pynab`) tant que
  comitup est installé ou que `/etc/nabz-wifi.conf` l'appelle.

Il n'y a pas de retour arrière par ce script : pour revenir à pynab, il faudrait le réinstaller
(branche `python` du dépôt). C'est pourquoi il ne se lance qu'à la main, une fois tout vérifié.

### La base de données

Un lapin installé par pynab laisse sa base ouverte à tous les utilisateurs du système (accès
« trust »). Une fois Python retiré, on peut la restreindre aux seuls programmes de nabz (accès
« peer »), comme sur un lapin neuf. La marche à suivre est dans
[Déployer à la main](dev/deployer-a-la-main.md#postgresql--de--trust--à--peer--sur-un-lapin-existant).
