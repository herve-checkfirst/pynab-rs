[English](README.en.md) · **Français**

# Nabz : le Nabaztag en Rust

[![Version](https://img.shields.io/github/v/release/herve-checkfirst/pynab-rs?label=version)](https://github.com/herve-checkfirst/pynab-rs/releases)
[![Publication](https://github.com/herve-checkfirst/pynab-rs/actions/workflows/release.yml/badge.svg)](https://github.com/herve-checkfirst/pynab-rs/actions/workflows/release.yml)
[![Licence GPL-3.0](https://img.shields.io/badge/licence-GPL--3.0-blue)](LICENSE)
[![Rust 1.88 ou plus](https://img.shields.io/badge/Rust-1.88%2B-orange?logo=rust)](nabz-rs)
[![Raspberry Pi Zero W et Zero 2 W](https://img.shields.io/badge/Raspberry%20Pi-Zero%20W%20%C2%B7%20Zero%202%20W-c51a4a?logo=raspberrypi)](docs/installation.md#quelle-image-pour-quelle-carte)
[![Versions signées (Ed25519)](https://img.shields.io/badge/versions-sign%C3%A9es%20Ed25519-2ea44f)](docs/mise-a-jour.md#des-versions-signées)

Fork de [pynab](https://github.com/nabaztag2018/pynab) (via le fork
[f-laurens](https://github.com/f-laurens/pynab)) pour les lapins Nabaztag et Nabaztag:tag
équipés d'une carte TagTagTag et d'un Raspberry Pi Zero W (ou Zero 2 W).

> **Pour commencer.** Téléchargez l'image de carte SD, sur la
> [page de l'image](https://github.com/herve-checkfirst/pynab-rs/releases/tag/v1.5.0) (le fichier
> `nabz-….img.xz`), gravez-la sur une carte micro-SD (avec Raspberry Pi Imager ou balenaEtcher),
> puis suivez [Installer depuis l'image](docs/installation.md#installer-depuis-limage) : le lapin
> passe ensuite à la dernière version par la page Système. La suite de cette page parle de ce qu'il
> y a dans le lapin et dans le dépôt.
>
> **Raspberry Pi Zero 2 W :** son image à lui est sur la
> [page de la 1.9.2](https://github.com/herve-checkfirst/pynab-rs/releases/tag/v1.9.2) (le fichier
> `nabz-1.9.2-…-armv7-….img.xz`). Des lapins tournent dessus depuis la 1.9.2 : radio, livres audio,
> tags NFC, bouton et interface web marchent ; les commandes vocales sont encore à l'étude
> ([issue #3](https://github.com/herve-checkfirst/pynab-rs/issues/3)). Dites-nous ce qu'il en est
> chez vous dans les [issues](https://github.com/herve-checkfirst/pynab-rs/issues).
> [Quelle image pour quelle carte](docs/installation.md#quelle-image-pour-quelle-carte).

Tout ce qui tourne sur le lapin est réécrit en Rust : les démons, l'interface web de réglage,
le Wi-Fi, le démarrage, la mise à jour. Plus de Python ni de Django sur le lapin. Il fait la
même chose qu'avec pynab, avec des commandes vocales par mots-clés et quelques services en plus,
pour une fraction de la mémoire :

| | pynab (Python) | Nabz (Rust) |
|---|---|---|
| nabd (matériel, protocole) | 157 Mo avec la voix, 18 Mo sans | **2,3 Mo** (`nabd-rs`) |
| Les services (horloge, météo, radio…) | ≈ 239 Mo, 14 processus | **4 Mo**, un processus (`nabz`) |
| RAM utilisée du Pi Zero (477 Mo) | ≈ 350 Mo, swap plein | **≈ 100 Mo** |

La RAM utilisée est la valeur qu'affiche la commande `/etat` du bot [Telegram](docs/telegram.md) :
la mémoire totale moins la mémoire disponible.

**La documentation pour les propriétaires de lapins est dans [docs/](docs/README.md)** :
interface web et mot de passe, réglage du micro, Telegram, commandes vocales, messages,
anniversaires, podcasts, Wi-Fi, mises à jour, installation, `nabzctl`, compilation. **Celle des
contributeurs est dans [docs/dev/](docs/dev/README.md)** (architecture, écrire un service,
sécurité, essais, publication) ; pour proposer un changement : [CONTRIBUTING.md](CONTRIBUTING.md).

La branche [`python`](https://github.com/herve-checkfirst/pynab-rs/tree/python) garde le fork
Python tel qu'il était avant le passage en Rust : un instantané, sans son historique ; l'historique
d'origine est chez [f-laurens](https://github.com/f-laurens/pynab) et
[nabaztag2018](https://github.com/nabaztag2018/pynab).

## L'interface

Le lapin se règle depuis un navigateur, sur un ordinateur ou un téléphone de la maison
([docs](docs/interface-web.md)). La page Lapin montre ce qu'il fait, ses horaires et sa voix,
avec les gestes du quotidien à portée de clic :

![La page Lapin de l'interface web, thème clair : le lapin dessiné, sa LED du bas allumée en violet, est éveillé ; réveil à 7 h, coucher à 22 h, personne à la maison ; boutons Tai chi, Jouer une humeur, Dire la météo, Faire dire un message, Dormir ; en dessous, les réglages de l'horloge.](docs/images/lapin-light-1.11.png)

Trois thèmes au choix, en haut de chaque page : clair, sombre et Psyché, plus coloré.

<img src="docs/images/lapin-dark-1.11.png" width="49%" alt="La même page Lapin en thème sombre."> <img src="docs/images/lapin-psyche-1.11.png" width="49%" alt="La même page Lapin en thème Psyché : fond crème, arcs-en-ciel, fleurs et champignons dessinés, boutons à bord épais.">

Sur un téléphone, le menu passe au-dessus et les boutons s'empilent :

<img src="docs/images/telephone-lapin-1.11.png" width="260" alt="La page Lapin sur un téléphone : le menu en haut, le lapin dessiné et son état, puis les boutons les uns sous les autres."> <img src="docs/images/telephone-services.png" width="260" alt="La page Services sur un téléphone : une ligne par service, avec son interrupteur.">

Chaque service tient sur une ligne, avec son interrupteur ; on l'ouvre pour le régler. Ici
l'accueil au retour à la maison, avec deux téléphones connus :

![La ligne Accueil de la page Services, ouverte : l'interrupteur allumé, deux téléphones enregistrés (Léa et Tom) avec leur adresse Bluetooth, et le formulaire pour en ajouter un.](docs/images/services-accueil.png)

La page Chorégraphies compose une danse des LED et des oreilles, qu'on regarde sur un lapin
dessiné avant de la faire jouer au vrai ([docs](docs/choregraphies.md)).

## Ce qui change par rapport à pynab

- **Interface web** ouverte sur le réseau de la maison, comme avec pynab ; un mot de passe
  facultatif la protège, à choisir sur la page Système ([docs](docs/interface-web.md)).
- **Commandes vocales par mots-clés** (`nabz-kws`, 10 Mo le temps d'une écoute) au lieu de Kaldi
  et Snips (environ 150 Mo, en swap sur le Pi Zero) ([docs](docs/commandes-vocales.md)).
- **Page Micro** : vérification du micro et recherche du meilleur réglage
  ([docs](docs/micro.md)).
- **Nouveaux services** : bot Telegram ([docs](docs/telegram.md)), messages lus par le lapin, aussi
  à une heure programmée ([docs](docs/messages.md)), anniversaires ([docs](docs/anniversaires.md)),
  podcasts ([docs](docs/podcasts.md)), accueil au retour à la maison (Bluetooth)
  ([docs](docs/accueil.md)).
- **Wi-Fi par `nabz-wifi`** au lieu de comitup ([docs](docs/wifi.md)).
- **Applications tierces** : des programmes qui s'ajoutent au lapin avec leur propre page,
  derrière la même connexion que l'interface, à commencer par un **Sudoku** auquel le lapin joue
  ([docs](docs/applications-tierces.md), [Sudoku](docs/sudoku.md)).
- **Mises à jour signées** depuis les versions publiées, avec retour arrière automatique et
  reprise après une coupure ([docs](docs/mise-a-jour.md)).
- **`nabzctl`**, le lapin en ligne de commande à la place des scripts de pynab_cli : état,
  oreilles, paquets du protocole, services, journaux, volume, sauvegarde et restauration
  complètes (base, données, réglages), y compris depuis un dump de pynab
  ([docs](docs/nabzctl.md)).
- Corrections faites au passage (bugs de pynab) : la météo de demain annonce le maximum de
  demain ; le tai chi et les humeurs sont planifiés dès le démarrage ; aqicn.org est interrogé en
  HTTPS ; le Gourou rend la main après 10 s ; la palette 7 des chorégraphies ne plante
  plus ; une demande de sommeil en attente ne boucle plus ; un triple clic éteint le lapin même
  pendant la radio.
- Le volume de l'interface passe par `tagtagtag-mixerd` (outil `nabz-volume` du lapin) : un
  réglage direct du mixeur était aussitôt annulé par ce démon.

## Ce qui tourne sur le lapin

| Programme | Langage | Rôle |
|---|---|---|
| `nabd-rs` | Rust | Pilote le matériel (LED, oreilles, bouton, son, lecteur NFC, micro) et sert le [protocole nabd](PROTOCOL.md) sur `127.0.0.1:10543`. |
| `nabz` | Rust | Les 23 services : horloge, météo, qualité de l'air, tai chi, humeurs, radio, webhook, IFTTT, Gourou, livres, Mastodon (les 11 de pynab), et nos 12 ajouts : accueil au retour à la maison, enceinte Bluetooth, anniversaires, podcasts, livres audio (LibriVox), Quel est ce morceau ?, messages (vocaux, programmés, voix préparées à l'avance), Telegram, la garenne (familles de lapins par Nostr), le lien MQTT avec Home Assistant, les automatisations (n8n, Node-RED…) et nabblockly. S'y ajoute la pièce (température et humidité), sur la page Lapin. |
| `nabz-bt` | Rust | La présence des téléphones par Bluetooth, pour l'accueil : petit démon qui ne garde qu'une capacité (`CAP_NET_RAW`), seul à toucher la puce, démarré à la demande ; ni historique ni journal des allées et venues. |
| `nabz-kws` | Rust | Les commandes vocales (mots-clés), lancé par nabd-rs le temps d'une écoute. |
| `nabweb-rs` | Rust | L'interface web : une ligne de réglages par service, tags NFC, chorégraphies, connexions, système (mise à jour comprise), micro. Sous l'utilisateur `nabweb`, démarrée à la demande (`nabweb.socket`), arrêtée après 15 min sans requête ; ses actions privilégiées passent par sudo (`nabz-rs/nabweb-rs/nabweb.sudoers`). Elle possède le schéma de la base (`nabweb-rs migrate`). |
| `nabz-wifi` | Rust | Le Wi-Fi, à la place de comitup : réseaux connus de NetworkManager, sinon point d'accès `Nabaztag-<nnn>` et portail. |
| `nabboot.service` | Rust (`nabd-rs boot`) | Les LED au démarrage et à l'arrêt, le pilote du lecteur NFC. |
| `nabz-upgrade` | sh | La mise à jour depuis les versions publiées et signées, avec retour arrière automatique. |
| `nabzctl` | Rust | Le lapin en ligne de commande (remplace pynab_cli) : protocole de nabd, services, journaux, volume, sauvegarde et restauration ([docs](docs/nabzctl.md)). |
| PostgreSQL | | Les réglages, partagés par `nabweb-rs` (qui écrit) et `nabz` (qui lit). |
| `nabz-sudoku` | Rust | Le [Sudoku](docs/sudoku.md), première [application tierce](docs/applications-tierces.md) : page sous `/applis/sudoku/`, derrière la même connexion que l'interface, sans droits (`DynamicUser`), arrêtée par défaut, démarrée depuis la page Services. |
| NabBlockly | Erlang | Programmation des chorégraphies par blocs ([dépôt séparé](https://github.com/pguyot/nabblockly), port 8080). |

Quand on enregistre une ligne de réglages, `nabweb-rs` écrit dans PostgreSQL puis envoie
SIGUSR1 à `nabz.service` (`systemctl kill`, par sudo) : `nabz` relit les réglages de ses
services.

## Le dépôt

| Dossier | Contenu |
|---|---|
| `docs/` | La documentation pour les propriétaires de lapins. |
| `nabz-rs/` | L'espace de travail Rust (`nabz`, `nabd-rs/`, `kws/`, `nabweb-rs/`, `nabz-wifi/`, `nabchor/`, `nabtags/`, `nabclient/`, `nabzctl/`, `nabweb-settings/`, `ws281x-sys/`), les applications tierces (`applis/`), `paquet/` (archive des versions, installation, mise à jour, retrait de Python) et `image/` (image de carte SD). Voir [nabz-rs/README.md](nabz-rs/README.md). |
| `donnees/` | Les sons et chorégraphies des services (`donnees/<service>/sounds`, `donnees/<service>/choreographies`), installés dans le dossier des données du lapin, `/opt/nabz/donnees/<service>/` (lus par `nabd-rs`, `nabz` et `nabweb-rs`). |
| `nabz-voix/` | Le serveur de messages (Python, Docker) : il transforme les textes en parole pour le service Messages. Voir [nabz-voix/README.md](nabz-voix/README.md). |
| `comitup-callback.sh` | Le rappel de comitup (Wi-Fi), gardé sur le lapin tant que comitup est installé ou que `/etc/nabz-wifi.conf` l'appelle ; `nabz-wifi` fait lui-même ce qu'il faisait. |
| `PROTOCOL.md`, `PROTOCOL.en.md` | Le protocole JSON entre `nabd-rs` et les services. |
| `pyproject.toml` | La configuration de `ruff` pour le Python qui reste hors du lapin. |
| `outils/` | Les outils de l'auteur : export de ce dépôt (`export-public.sh`), génération des sons d'erreur (`sons-erreur.py`). Seulement dans sa copie de travail. |
| `.forgejo/` | La CI de l'auteur (vérification à chaque envoi, versions), seulement dans sa copie de travail ; `.github/` publie les versions de ce dépôt. |

## Matériel

Testé sur un Nabaztag:tag avec la carte TagTagTag 2022 (lecteur NFC st25r391x) et un
Pi Zero W :

- **sous Raspbian 11** (DietPi, Debian 11), avec les pilotes de pguyot :
  [son wm8960](https://github.com/pguyot/wm8960/tree/tagtagtag-sound),
  [oreilles](https://github.com/pguyot/tagtagtag-ears),
  [NFC st25r391x](https://github.com/pguyot/st25r391x) (ou [CR14](https://github.com/pguyot/cr14),
  cartes 2019, non testé en Rust). Ils se compilent contre le noyau 5.15 : garder
  `raspberrypi-kernel` et `raspberrypi-kernel-headers` bloqués (`apt-mark hold`) ;
- **sous Debian 13 Trixie** (l'[image](nabz-rs/image/README.md), noyau 6), avec les forks de
  [Wulfaz](https://github.com/Wulfaz) portés au noyau 6 (branche `kernel-6.18`) :
  [wm8960](https://github.com/Wulfaz/wm8960),
  [tagtagtag-ears](https://github.com/herve-checkfirst/tagtagtag-ears) et
  [st25r391x](https://github.com/herve-checkfirst/st25r391x) (nos forks des siens, branche
  `nabz`, corrigés après une revue), et [cr14](https://github.com/Wulfaz/cr14), épinglés dans [pilotes.txt](nabz-rs/paquet/pilotes.txt) et recompilés à chaque noyau.

La carte Maker Faire 2018 (sans micro ni NFC) n'a pas été testée.

## Installer, mettre à jour

- **Lapin neuf, depuis l'image** : une carte SD à flasher, DietPi (Debian 13 Trixie) avec nabz
  installé et les pilotes compilés. Essayée sur un lapin ; restent à vérifier le lecteur NFC, le
  Bluetooth et le micro. Voir
  [docs/installation.md](docs/installation.md#installer-depuis-limage).
- **Lapin neuf** : `install.sh`, dans l'archive d'une version publiée, avec nabz-wifi à la place
  de comitup. Pas encore essayé sur un lapin. Voir [docs/installation.md](docs/installation.md).
- **Mise à jour** : page « Mise à jour » de l'interface (`nabz-upgrade`), depuis les versions
  publiées et signées. Voir [docs/mise-a-jour.md](docs/mise-a-jour.md).
- **Lapin installé avec pynab** : le passage se fait pièce par pièce, chacune avec son retour
  (voir [docs/installation.md](docs/installation.md) et
  [Déployer à la main](docs/dev/deployer-a-la-main.md#déployer)) ; une fois tout validé,
  `retrait-python.sh` retire Python, Django et leurs unités (tout `/opt/pynab`), en gardant les
  données, qu'une mise à jour depuis la 0.1.3 ou antérieure a déménagées dans `/opt/nabz/donnees`.

## Compiler et tester

Rien à installer sur le serveur de compilation à part Docker :

```sh
cd nabz-rs
./build.sh                                              # binaires ARMv6 statiques
./build.sh test --workspace --target x86_64-unknown-linux-gnu       # tests Rust
./build.sh clippy --workspace --all-targets --target arm-unknown-linux-musleabihf -- -D warnings
./build.sh fmt --all
./test-armv6.sh                                         # binaires ARMv6 sous qemu (arm1176)
nabweb-rs/test-web.sh                                   # base, schéma, adoption d'une base de pynab
nabweb-rs/test-bascule.sh                               # bascule de l'interface, à blanc
nabweb-rs/test-nginx.sh                                 # site nginx des applications tierces (nginx 1.18)
nabz-wifi/test-bascule.sh                               # bascule du Wi-Fi, à blanc
paquet/test-paquet.sh                                   # archive et mise à jour, à blanc
./batterie.sh                                           # tous les essais, une étape à la fois
cd dev && docker compose up                             # l'interface sans lapin : http://localhost:8080/
```

La batterie et ses étapes : [docs/dev/batterie.md](docs/dev/batterie.md) ; l'environnement
Docker (compilation, tests avec PostgreSQL, interface contre nabd-rs sans matériel) :
[docs/dev/environnement.md](docs/dev/environnement.md).

Le Pi Zero W est **ARMv6** : la cible est `arm-unknown-linux-musleabihf` (binaire statique). Un
binaire ARMv7 y plante (« Illegal instruction »). Voir
[docs/compilation.md](docs/compilation.md), avec ce qui est possible (et non essayé) pour
d'autres Raspberry Pi.

`nabz-rs/nabd-rs/tests/protocole.py` vérifie le protocole contre un `nabd-rs` lancé sur le
serveur, sans matériel. La CI vérifie chaque envoi : format, clippy, tests, compilation ARMv6 et
essai sous qemu côté Rust ; `ruff check` pour le Python qui reste (`nabz-rs/kws/entrainer.py`,
`protocole.py`, `outils/`). Django et le code Python de pynab ont quitté le dépôt après la 0.1.3 :
dans les essais (`test-web.sh`), un instantané figé de la base que Django créait sur un lapin
les remplace (`nabz-rs/nabweb-rs/migrations/reference-pynab.sql`) ; la branche `python` les
garde.

## Branches

| Branche | Contenu |
|---|---|
| `main` | Ce dépôt : tout en Rust sur le lapin. |
| `python` | Le fork Python avant le passage en Rust (démons Python, voix). |
| `release` | La base f-laurens (pynab `fl`), pour suivre l'amont. |

## Remerciements

- **Violet**, qui a créé le Nabaztag, et **Olivier Mével** ([omevel](https://github.com/omevel)),
  la maman des lapins : sans cette idée et cette tendresse, aucun lapin n'aurait remué les
  oreilles.
- **Paul Guyot** ([pguyot](https://github.com/pguyot)) et les contributeurs de
  [pynab](https://github.com/nabaztag2018/pynab) : pynab, dont nabz est la réécriture ; et, de
  Paul Guyot, la carte TagTagTag et les pilotes d'origine (son, oreilles, lecteurs NFC et RFID).
- **[Wulfaz](https://github.com/Wulfaz)** : le portage des pilotes au noyau 6, et
  [Wulfaz/pynab](https://github.com/Wulfaz/pynab) (branche `trixie`), qui a montré la voie vers
  Debian 13 ; le crochet `nabz-pilotes` reprend son `pynab-drivers`, et la météo en anglais
  reprend son classement des ciels.
- **F. Laurens** ([f-laurens](https://github.com/f-laurens)) : le fork
  [f-laurens/pynab](https://github.com/f-laurens/pynab) (branche `fl`), base d'origine de nabz ;
  ses contributions à pynab (PR #434, #441, #443, #444, #445…) ; et
  [pynab_cli](https://github.com/f-laurens/pynab_cli), dont `nabzctl` reprend les scripts et les
  paquets de test ([nabz-rs/nabzctl/tests/pynab_cli/](nabz-rs/nabzctl/tests/pynab_cli/README.md)).
- **[sgillott](https://github.com/sgillott)** : le rendu du Nabaztag des pages Lapin et
  Chorégraphies, modélisé dans Blender d'après des photos d'un vrai Nabaztag:tag, avec des
  oreilles qui tournent autour de leur axe incliné comme celles du vrai lapin (PR #6 ; images
  sous GPL 3 ou plus).
- **[DietPi](https://dietpi.com/)** ([MichaIng](https://github.com/MichaIng)) : le système de
  l'image.
- **Clara** ([ClaraVnk](https://github.com/ClaraVnk)) et
  [Le Terrier](https://github.com/ClaraVnk/nabaztag) : un serveur et des clients qui font revivre
  les Nabaztag d'origine, un travail superbe ; nabz 1.13 accueille son client comme service tiers
  (sons gardés sur le lapin, programmes en flottants logiciels), et nos échanges l'ont façonné.
- **[LibriVox](https://librivox.org/)** et ses bénévoles, dont les enregistrements de livres du
  domaine public sont lus par le lapin ([Livres audio](docs/livres-audio.md)), et
  [archive.org](https://archive.org/), qui les héberge.
- Et, crédités là où ils servent : le pilote des LED
  [rpi_ws281x](https://github.com/jgarff/rpi_ws281x) (BSD), la crate
  [nostr](https://github.com/rust-nostr/nostr) (MIT) et la liste française de
  [BIP-39](https://github.com/bitcoin/bips/blob/master/bip-0039/french.txt) (MIT) pour la
  [Garenne](docs/garenne.md#crédits), la configuration du point d'accès de
  [comitup](https://github.com/davesteele/comitup) (GPL 2 ou plus) pour nabz-wifi.

## Licence

GPL 3.0, comme pynab ([LICENSE](LICENSE)). Le pilote C des LED (`nabz-rs/ws281x-sys/vendor/`)
est sous licence BSD ([sa licence](nabz-rs/ws281x-sys/vendor/LICENSE)). Les pilotes du noyau
(pguyot, Wulfaz) sont sous licence GPL 2 : ils ne sont pas copiés dans ce dépôt, mais clonés à
leur commit épinglé à l'installation (voir
[l'image](nabz-rs/image/README.md#les-pilotes--merci-à-wulfaz)).
