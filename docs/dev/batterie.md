[English](../en/dev/batterie.md) · **Français**

# La batterie des essais

`nabz-rs/batterie.sh` lance la batterie complète des essais (hors image complète, bascules,
Garenne : voir plus bas), une étape à la fois, dans l'ordre, et s'arrête à la première qui
échoue. C'est ce qui doit passer avant une demande de fusion (pull request) et avant chaque
version.

[Retour au sommaire](README.md)

## Lancer

Il faut Docker et `shellcheck` sur la machine ; le reste tourne dans des conteneurs (images
épinglées par empreinte). Les étapes `image` et `image-zero2` demandent un conteneur privilégié (périphériques loop),
comme la fabrication de l'image.

```sh
cd nabz-rs
./batterie.sh                    # toutes les étapes
./batterie.sh tests web          # seulement celles-là, dans cet ordre
./batterie.sh --rapide           # les étapes rapides (environ 8 min)
./batterie.sh --sans-image       # toutes sauf fabrication, image et image-zero2 (environ 30 min)
./batterie.sh --liste            # les étapes
CARGO_BUILD_JOBS=4 ./batterie.sh # moins de compilations en parallèle (mémoire)
```

- **Journal** de chaque étape : `nabz-rs/target/batterie/<étape>.log`.
- **Résumé** (étape, code, durée) : `nabz-rs/target/batterie/resume.txt`.
- **Code de sortie** : 0 si toutes les étapes passent ; sinon celui de la première étape en
  échec, dont les 20 dernières lignes du journal sont affichées ; 64 pour une étape inconnue.

**Quand lancer quoi** :

- **pendant le travail et après une fusion** : `--rapide` (épingles, fmt, clippy x86, tests,
  `simule`, shellcheck) ; une étape plus lente seulement si le changement la touche (`web` pour
  le web, `paquet` pour le paquet…) ;
- **avant une version sans image** : `--sans-image`, une fois, sur la version finale ;
- **avant une version qui publie une image** (l'image ou ce qu'elle installe a changé) :
  toutes les étapes, une fois.

**Rejouer une étape** : `./batterie.sh <étape>`. Les étapes qui suivent `arm` lisent les
binaires de `target/arm-unknown-linux-musleabihf/release/`, et `image` le paquet de
`fabrication` : après un changement du code, rejouer d'abord `arm` (et `fabrication`).
Lancées sans `arm` avant elles, `fabrication`, `image` et `image-zero2` refusent de partir si les binaires sont
plus anciens que les sources Rust ou les gabarits : `./batterie.sh arm fabrication image`.

## Les étapes

Durées indicatives sur un PC à 8 cœurs, le cache de cargo déjà rempli ; la première compilation
prend bien plus longtemps.

| Étape | Ce qu'elle vérifie | Durée |
|---|---|---|
| `epingles` | Les images Docker sont épinglées par empreinte dans `nabz-rs/epingles.sh`, lu par les scripts et par `dev/compose.yaml`. L'étape vérifie que les copies qui restent (workflows, Dockerfile de nabz-voix, un commentaire) portent les mêmes empreintes, et qu'aucune ligne `image:`, `FROM` ou `docker run` ne prend une image sans empreinte (hors images fabriquées sur place). | 1 s |
| `fmt` | `cargo fmt --all -- --check` : le code est formaté. | 2 s |
| `clippy-x86` | `cargo clippy` sur tout l'espace de travail, tests compris, pour la machine, sans un seul avertissement (`-D warnings`). | 30 s à 1 min |
| `tests` | `cargo test --workspace` sur la machine (les tests qui demandent PostgreSQL sont sautés : voir `web`). | 2 min |
| `simule` | `nabd-rs/test-simule.sh` : le protocole de nabd-rs de bout en bout (`nabd-rs/tests/protocole.py`), nabd-rs lancé dans un conteneur sans matériel puis en simulé : un tag posé (et un tag retenu), un clic qui annule une commande, une chorégraphie qui tourne les oreilles, un son joué à son rythme. Compilé pour l'architecture du moteur Docker (aarch64 sur un Mac Apple Silicon, même avec `DOCKER_DEFAULT_PLATFORM=linux/amd64` : le décodeur des sons échoue par moments sous Rosetta). | 30 s, plus une première compilation aarch64 de quelques minutes sur un moteur arm64 |
| `piper` | `test-piper.sh` : les phonèmes de nabz-piper, la voix locale, comparés à ceux de Piper lui-même, phrase par phrase, sur le corpus `nabz-piper/corpus` (chiffres, dates, prénoms, apostrophes, émojis, mots anglais, ponctuation), dans Debian 13 avec son espeak-ng 1.52 (celui du lapin) ; les écarts connus (dictionnaires d'espeak-ng différents) sont listés dans `corpus/ecarts-connus.txt`. `test-piper.sh --refaire` refait le corpus avec piper-tts, celui du serveur de voix. | 1 min |
| `clippy-arm` | `cargo clippy` pour le lapin (`arm-unknown-linux-musleabihf`), sans avertissement. | 1 min |
| `arm` | `./build.sh` : les binaires ARMv6 du lapin, en release. | 3 à 8 min |
| `armv6` | `test-armv6.sh` : les binaires ARMv6 sous `qemu-arm -cpu arm1176` (le processeur du Pi Zero) : démarrage, Argon2, connexion, TLS, Sudoku, publication signée d'une application. Une instruction ARMv7 y arrête le programme. | 20 s |
| `shellcheck` | Les scripts du lapin et de l'image en entier (`shellcheck -x`), les scripts d'essai pour les avertissements seulement (`-S warning`). | 40 s |
| `web` | `nabweb-rs/test-web.sh` : les tests qui demandent PostgreSQL (17 et 15), et le schéma de `nabweb-rs migrate` comparé à celui d'un lapin pynab (17, 15, 13). | 1 à 3 min |
| `nginx` | `nabweb-rs/test-nginx.sh` : le site nginx du lapin (nginx 1.18), applications tierces et sauvegarde comprises. | quelques s |
| `paquet` | `paquet/test-paquet.sh` : l'archive et la mise à jour à blanc (signature, retours arrière, coupures, déménagement des données). | 1 min |
| `attente-reseau` | `image/test-attente-reseau.sh` : l'attente du réseau et le suivi de l'installation de l'image, à blanc. | quelques s |
| `systemd` | `paquet/test-systemd.sh` : l'installation et ses reprises sous un vrai systemd 247 (conteneur Debian 11 privilégié), puis PostgreSQL, nabd-rs et nabz au démarrage sous Debian 13 Trixie. | 6 min |
| `sauvegarde` | `nabzctl/test-sauvegarde.sh` : sauvegarde et restauration de bout en bout, PostgreSQL 17, 15 et 13. | 2 min |
| `fabrication` | `paquet/fabriquer-paquet.sh` : l'archive de la version du dépôt, dans `target/batterie/paquet`. | quelques s |
| `image` | `image/test-image.sh` : la fabrication de l'image interrompue à chaque étape (panne, Ctrl-C, terminal fermé) ne laisse rien derrière elle. L'image de DietPi est gardée dans `target/batterie/cache`. | plusieurs minutes par essai, six essais |
| `image-zero2` | `image/test-image.sh --carte zero2` : les mêmes essais sur l'image de DietPi du Raspberry Pi Zero 2 W (ARMv7), gardée dans le même cache. | plusieurs minutes par essai, six essais |

## Ce que la batterie ne fait pas

- **La fabrication complète de l'image** (trois quarts d'heure) et son essai sous qemu :
  [Fabriquer et tester l'image](image.md).
- **Les essais à blanc des bascules** (`nabweb-rs/test-bascule.sh`, `nabz-wifi/test-bascule.sh`)
  et **la Garenne** (`./test-garenne.sh`, trois lapins sur un relais Nostr local) : à lancer quand
  on touche à ces parties.
- **Le vrai lapin** : son, oreilles, LED, NFC, micro, Wi-Fi, Bluetooth, et les gestes de
  l'accéléromètre : face au lapin, pencher le lapin vers votre gauche doit afficher « Pencher
  vers votre gauche » dans la rubrique Gestes de la page Lapin (sinon, échanger `tilt_left` et
  `tilt_right` dans la table `SHOWN` de `nabweb-rs/src/pages/gestures.rs`, et nulle part
  ailleurs) ; « vers vous » et « loin de vous » de même ; un geste réglé fait son action au
  repos, rien quand le lapin joue, et une seule fois pour deux tapes à quelques secondes.
  Le capteur de la pièce : la rubrique Pièce montre une mesure (et « Le lapin vient de démarrer :
  la mesure sera juste dans N minutes environ. » pendant les 45 minutes après le démarrage), la
  correction tapée depuis un thermomètre change la mesure et le graphique, **Dire la
  température** parle, `nabd_climate_reading` gagne une ligne par minute une fois la mesure
  stable ; sur une carte sans capteur, une seule ligne, et le journal de nabd-rs le dit une fois.

Une compilation à la fois sur la machine : la batterie, `build.sh` et la fabrication de l'image
compilent dans le même dossier `target/` et le même volume `nabz-cargo`.
