[English](README.en.md) · **Français**

# Nabz : le Nabaztag en Rust

Fork de [pynab](https://github.com/nabaztag2018/pynab) (via le fork
[f-laurens](https://github.com/f-laurens/pynab)) pour les lapins Nabaztag et Nabaztag:tag
équipés d'une carte TagTagTag et d'un Raspberry Pi Zero W.

Tout ce qui tourne sur le lapin est réécrit en Rust : les démons, l'interface web de réglage,
le Wi-Fi, le démarrage, la mise à jour. Plus de Python ni de Django sur le lapin. Il fait la
même chose qu'avec pynab, avec des commandes vocales par mots-clés et quelques services en plus,
pour une fraction de la mémoire :

| | pynab (Python) | Nabz (Rust) |
|---|---|---|
| nabd (matériel, protocole) | 157 Mo avec la voix, 18 Mo sans | **2,3 Mo** (`nabd-rs`) |
| Les services (horloge, météo, radio…) | ≈ 239 Mo, 14 processus | **4 Mo**, un processus (`nabz`) |
| RAM utilisée du Pi Zero (477 Mo) | ≈ 350 Mo, swap plein | **≈ 70 Mo** |

La RAM utilisée est la valeur qu'affiche la commande `/etat` du bot [Telegram](docs/telegram.md) :
la mémoire totale moins la mémoire disponible.

**La documentation pour les propriétaires de lapins est dans [docs/](docs/README.md)** :
interface web et mot de passe, réglage du micro, Telegram, commandes vocales, messages,
anniversaires, podcasts, Wi-Fi, mises à jour, installation, `nabzctl`, compilation.

La branche `python` garde le fork Python tel qu'il était avant le passage en Rust ; `release`
est la base f-laurens d'origine.

## Ce qui change par rapport à pynab

- **Interface web protégée par un mot de passe**, changeable depuis la page Système
  ([docs](docs/interface-web.md)).
- **Commandes vocales par mots-clés** (`nabz-kws`, 10 Mo le temps d'une écoute) au lieu de Kaldi
  et Snips (environ 150 Mo, en swap sur le Pi Zero) ([docs](docs/commandes-vocales.md)).
- **Page Micro** : vérification du micro et recherche du meilleur réglage
  ([docs](docs/micro.md)).
- **Nouveaux services** : bot Telegram ([docs](docs/telegram.md)), messages lus par le lapin
  ([docs](docs/messages.md)), anniversaires ([docs](docs/anniversaires.md)), podcasts
  ([docs](docs/podcasts.md)), accueil par le téléphone (Bluetooth) ([docs](docs/accueil.md)).
- **Wi-Fi par `nabz-wifi`** au lieu de comitup ([docs](docs/wifi.md)).
- **Applications tierces** : des programmes qui s'ajoutent au lapin avec leur propre page,
  protégée par le mot de passe de l'interface, à commencer par un **Sudoku** auquel le lapin joue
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
| `nabz` | Rust | Les 18 services : horloge, météo, qualité de l'air, tai chi, humeurs, radio, webhook, IFTTT, Gourou, livres, Mastodon (les 11 de pynab), et nos 7 ajouts : Telegram, messages vocaux, anniversaires, podcasts, le lien MQTT avec Home Assistant, l'accueil par le téléphone, et la garenne (familles de lapins par Nostr). |
| `nabz-bt` | Rust | La présence des téléphones par Bluetooth, pour l'accueil : petit démon qui ne garde qu'une capacité (`CAP_NET_RAW`), seul à toucher la puce, démarré à la demande ; ni historique ni journal des allées et venues. |
| `nabz-kws` | Rust | Les commandes vocales (mots-clés), lancé par nabd-rs le temps d'une écoute. |
| `nabweb-rs` | Rust | L'interface web : une ligne de réglages par service, tags NFC, chorégraphies, connexions, système (mise à jour comprise), micro. Sous l'utilisateur `nabweb`, démarrée à la demande (`nabweb.socket`), arrêtée après 15 min sans requête ; ses actions privilégiées passent par sudo (`nabz-rs/nabweb-rs/nabweb.sudoers`). Elle possède le schéma de la base (`nabweb-rs migrate`). |
| `nabz-wifi` | Rust | Le Wi-Fi, à la place de comitup : réseaux connus de NetworkManager, sinon point d'accès `Nabaztag-<nnn>` et portail. |
| `nabboot.service` | Rust (`nabd-rs boot`) | Les LED au démarrage et à l'arrêt, le pilote du lecteur NFC. |
| `nabz-upgrade` | sh | La mise à jour depuis les versions publiées et signées, avec retour arrière automatique. |
| `nabzctl` | Rust | Le lapin en ligne de commande (remplace pynab_cli) : protocole de nabd, services, journaux, volume, sauvegarde et restauration ([docs](docs/nabzctl.md)). |
| PostgreSQL | | Les réglages, partagés par `nabweb-rs` (qui écrit) et `nabz` (qui lit). |
| `nabz-sudoku` | Rust | Le [Sudoku](docs/sudoku.md), première [application tierce](docs/applications-tierces.md) : page sous `/applis/sudoku/`, protégée par le mot de passe de l'interface, sans droits (`DynamicUser`), arrêtée par défaut, démarrée depuis la page Services. |
| NabBlockly | Erlang | Programmation des chorégraphies par blocs ([dépôt séparé](https://github.com/pguyot/nabblockly), port 8080). |

Quand on enregistre une ligne de réglages, `nabweb-rs` écrit dans PostgreSQL puis envoie
SIGUSR1 à `nabz.service` (`systemctl kill`, par sudo) : `nabz` relit les réglages de ses
services.

## Le dépôt

| Dossier | Contenu |
|---|---|
| `docs/` | La documentation pour les propriétaires de lapins. |
| `nabz-rs/` | L'espace de travail Rust (`nabz`, `nabd-rs/`, `kws/`, `nabweb-rs/`, `nabz-wifi/`, `nabchor/`, `nabtags/`, `nabclient/`, `nabzctl/`, `nabweb-settings/`, `ws281x-sys/`), les applications tierces (`applis/`) et `paquet/` (archive des versions, installation, mise à jour, retrait de Python). Voir [nabz-rs/README.md](nabz-rs/README.md). |
| `donnees/` | Les sons et chorégraphies des services (`donnees/<service>/sounds`, `donnees/<service>/choreographies`), installés dans le dossier des données du lapin, `/opt/nabz/donnees/<service>/` (lus par `nabd-rs`, `nabz` et `nabweb-rs`). |
| `nabz-voix/` | Le serveur de messages (Python, Docker) : il transforme les textes en parole pour le service Messages. Voir [nabz-voix/README.md](nabz-voix/README.md). |
| `comitup-callback.sh` | Le rappel de comitup (Wi-Fi), gardé sur le lapin tant que comitup est installé ou que `/etc/nabz-wifi.conf` l'appelle ; `nabz-wifi` fait lui-même ce qu'il faisait. |
| `PROTOCOL.md`, `PROTOCOL.en.md` | Le protocole JSON entre `nabd-rs` et les services. |
| `pyproject.toml` | La configuration de `ruff` pour le Python qui reste hors du lapin. |
| `outils/` | Les outils du dépôt : export du dépôt public (`export-public.sh`), génération des sons d'erreur (`sons-erreur.py`). Absent du dépôt public. |
| `.forgejo/` | La CI de la forge privée (vérification à chaque envoi, versions). Absente du dépôt public, qui a la sienne. |

## Matériel

Testé sur un Nabaztag:tag avec la carte TagTagTag 2022 (lecteur NFC st25r391x), un
Pi Zero W et DietPi (Debian 11). Les pilotes de pynab restent nécessaires :
[son wm8960](https://github.com/pguyot/wm8960/tree/tagtagtag-sound),
[oreilles](https://github.com/pguyot/tagtagtag-ears),
[NFC st25r391x](https://github.com/pguyot/st25r391x) (ou [CR14](https://github.com/pguyot/cr14),
cartes 2019, non testé en Rust). Ils se compilent contre le noyau 5.15 : garder
`raspberrypi-kernel` et `raspberrypi-kernel-headers` bloqués (`apt-mark hold`).

La carte Maker Faire 2018 (sans micro ni NFC) n'a pas été testée.

## Installer, mettre à jour

- **Lapin neuf** : `install.sh`, dans l'archive d'une version publiée, avec nabz-wifi à la place
  de comitup. Pas encore essayé sur un lapin. Voir [docs/installation.md](docs/installation.md).
- **Mise à jour** : page « Mise à jour » de l'interface (`nabz-upgrade`), depuis les versions
  publiées et signées. Voir [docs/mise-a-jour.md](docs/mise-a-jour.md).
- **Lapin installé avec pynab** : le passage se fait pièce par pièce, chacune avec son retour
  (voir [docs/installation.md](docs/installation.md) et [nabz-rs/README.md](nabz-rs/README.md),
  « Déployer ») ; une fois tout validé, `retrait-python.sh` retire Python, Django et leurs
  unités (tout `/opt/pynab`), en gardant les données, qu'une mise à jour depuis la 0.1.3 ou
  antérieure a déménagées dans `/opt/nabz/donnees`.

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
```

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

## Licence

GPL 3.0, comme pynab ([LICENSE](LICENSE)). Le pilote C des LED (`nabz-rs/ws281x-sys/vendor/`)
est sous licence BSD ([sa licence](nabz-rs/ws281x-sys/vendor/LICENSE)).
