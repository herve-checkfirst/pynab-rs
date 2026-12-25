[English](en/compilation.md) · **Français**

# Compiler nabz

Pour qui veut compiler lui-même les programmes du lapin, plutôt que d'installer une version
publiée. Tout se passe dans Docker, sur un ordinateur Linux : rien d'autre à installer.

[Retour au sommaire](README.md)

## Prérequis

- Docker, utilisable par votre compte.
- Le dépôt cloné.
- Une connexion à Internet la première fois : l'image de compilation et les dépendances Rust
  sont téléchargées, puis gardées.

## ARMv6 : le Raspberry Pi Zero W

C'est la cible du lapin, et la seule qui soit en place dans le dépôt.

### Compiler

```sh
cd nabz-rs
./build.sh
```

Sans argument, `build.sh` lance, dans Docker :

```sh
cargo build --release --workspace --locked --target arm-unknown-linux-musleabihf
```

- **L'image** est `ghcr.io/rust-cross/rust-musl-cross`, épinglée par son empreinte (sha256)
  dans `build.sh` : la même chaîne de compilation à chaque fois. La même empreinte est recopiée
  dans les autres scripts et dans les workflows de la CI ; elle se change partout à la fois
  (la liste est dans [nabz-rs/README.md](../nabz-rs/README.md), « Compiler »).
- **La cible** `arm-unknown-linux-musleabihf` donne des binaires **ARMv6 statiques** (musl) : ils
  ne dépendent pas des bibliothèques du système du lapin.
- **Le profil release** optimise pour la taille, avec optimisation à l'édition de liens (LTO),
  une seule unité de compilation par crate, symboles retirés, et arrêt sur panique
  (`[profile.release]` de `nabz-rs/Cargo.toml`). C'est ce qui rend les binaires petits, au prix
  d'une compilation plus longue et plus gourmande en mémoire.
- **Le cache** : les dépendances téléchargées restent dans le volume Docker `nabz-cargo`, la
  compilation dans `nabz-rs/target/`. Les compilations suivantes sont bien plus rapides.

Les binaires sortent dans `nabz-rs/target/arm-unknown-linux-musleabihf/release/` : `nabz`,
`nabd-rs`, `nabz-kws`, `nabweb-rs`, `nabz-wifi`, `nabz-bt` (le Bluetooth de
l'[accueil au retour à la maison](accueil.md)) et `nabz-sudoku` (le [Sudoku](sudoku.md), une
[application tierce](applications-tierces.md)).

### Durée et mémoire

Le dépôt ne donne pas de mesure de durée ni de mémoire : elles dépendent de la machine. Sur une
machine qui manque de mémoire, limitez le nombre de tâches de compilation en parallèle :

```sh
CARGO_BUILD_JOBS=2 ./build.sh
```

`build.sh` transmet `CARGO_BUILD_JOBS` à cargo, dans le conteneur.

### Toute autre commande cargo

Avec des arguments, `build.sh` lance `cargo` avec ces arguments, dans la même image :

```sh
./build.sh test --workspace --target x86_64-unknown-linux-gnu        # les tests, sur la machine
./build.sh clippy --workspace --all-targets --target arm-unknown-linux-musleabihf -- -D warnings
./build.sh fmt --all
./build.sh build -p nabd-rs --target x86_64-unknown-linux-gnu        # un seul programme, pour la machine
```

Les tests se compilent et tournent pour la machine (`x86_64-unknown-linux-gnu`), pas pour le
lapin. Sans `--workspace`, cargo ne traite que la crate racine (`nabz`).

### Vérifier les binaires sous émulation

```sh
./test-armv6.sh
```

Le script lance les binaires ARMv6 sous `qemu-arm -cpu arm1176`, l'émulation du processeur du
Pi Zero W (ARMv6, sans NEON). Une instruction ARMv7 y arrête le programme : c'est le piège
classique, un binaire ARMv7 plante sur le Pi Zero avec « Illegal instruction ». Il vérifie :

- le démarrage de `nabd-rs`, `nabz` et `nabweb-rs` ;
- dans `nabweb-rs` : l'empreinte d'un mot de passe, le serveur, la connexion, et une poignée de
  main TLS contre un serveur local.

Sans `qemu-arm` sur la machine, il se relance dans l'image de `build.sh`. La CI le passe après
chaque compilation ARMv6.

### Fabriquer l'archive d'une version

```sh
nabz-rs/paquet/fabriquer-paquet.sh 0.2.0
```

À partir des binaires de `target/arm-unknown-linux-musleabihf/release/`, le script écrit dans
`nabz-rs/target/paquet/` :

- `nabz-0.2.0-armv6.tar.gz` : les programmes, unités systemd, fichiers de l'interface, modèle
  des commandes vocales, scripts d'installation ;
- `nabz-donnees-0.2.0.tar.gz` : les sons et chorégraphies, pour un lapin neuf ;
- `SHA256SUMS` : les sommes des deux archives.

Les archives sont reproductibles : mêmes sources, mêmes archives. Une version installable par la
section Mise à jour de la page Système doit en plus être signée (`SHA256SUMS.sig`) avec la clé
de l'auteur : voir
[Publier une version](dev/publier.md#signature-des-versions). Un lapin refuse une
version non signée, ou signée par une autre clé que celle qu'il a.

### Fabriquer l'image de carte SD

```sh
nabz-rs/image/fabriquer-image.sh --emulation --version 1.10.1          # la version publiée
nabz-rs/image/fabriquer-image.sh --emulation --paquet nabz-rs/target/paquet   # un paquet local
```

Le script écrit dans `nabz-rs/target/image/` (ou `--sortie DOSSIER`)
`nabz-1.10.1-dietpi-trixie-armv6-AAAAMMJJ-COMMIT.img.xz` et sa somme : l'image officielle de DietPi
pour Raspberry Pi Zero W (Debian 13 Trixie), avec nabz installé, les pilotes de la carte TagTagTag
compilés pour son noyau et le Bluetooth préparé, sans rien d'unique. Tout se passe dans Docker, dans
un conteneur **privilégié** (périphériques loop pour monter les partitions de l'image) ;
`--emulation` enregistre l'émulation ARM dans `binfmt_misc` de la machine, le temps qu'elle reste
allumée. L'image se fabrique à partir de la 1.5. Comptez trois quarts d'heure et 8 Gio libres. Le
détail (étapes, vérifications, épingles, mise à jour de l'image de DietPi) :
[nabz-rs/image/README.md](../nabz-rs/image/README.md).

### Ce que fait la CI

À chaque envoi : format, clippy pour la cible ARMv6, tests sur x86_64, compilation ARMv6, essai
sous qemu, et `ruff check` pour le peu de Python qui reste dans le dépôt (scripts de test,
entraînement du modèle, outils ; Django l'a quitté après la 0.1.3). Sur une étiquette
`vX.Y.Z` du dépôt public, le workflow de publication (`nabz-rs/paquet/github-release.yml`, placé
en `.github/workflows/release.yml`) refait les tests, compile, fabrique l'archive et crée une
release en brouillon ; la signature se fait ensuite hors de la CI. Proposé, pas encore
activé : `nabz-rs/image/github-image.yml` (`.github/workflows/image.yml`), qui fabrique l'image
de carte SD d'une version quand elle est publiée (signée), et la joint à sa release ; sa somme
est ensuite signée hors de la CI (`signer-version.sh --image`).

## ARMv7 : Raspberry Pi Zero 2 W, Pi 3 et Pi 4 en 32 bits

Pas de compilation propre à ces cartes : le paquet ARMv6 sert aussi. Pour le Raspberry Pi
Zero 2 W, l'image de carte SD existe (`nabz-rs/image/fabriquer-image.sh --carte zero2`, voir
[nabz-rs/image/README.md](../nabz-rs/image/README.md#quelle-carte)).

- **Les binaires ARMv6 tournent tels quels** sous un système 32 bits : le jeu d'instructions
  ARMv7 comprend celui d'ARMv6, et les binaires sont statiques. On l'a vu sous émulation, à la
  fabrication de l'image du Zero 2 W (`nabzctl`, `nabd-rs`) puis à son premier démarrage sous
  `qemu-system-arm -M raspi2b` (Cortex-A7, noyau `rpi-v7` de l'image : `nabz-wifi`), et on le
  voit sur de vrais lapins (ci-dessous).
- **Une compilation native ARMv7** viserait `armv7-unknown-linux-musleabihf`. Elle n'est pas en
  place : il faudrait une image ou une chaîne de compilation pour cette cible (le projet
  rust-musl-cross en publie pour d'autres cibles, à vérifier et à épingler soi-même), passer la
  cible à `build.sh`, et donner à cargo l'éditeur de liens de cette cible (comme le fait
  `build.sh` avec `CARGO_TARGET_ARM_UNKNOWN_LINUX_MUSLEABIHF_LINKER` pour ARMv6). Le gain
  attendu est faible pour le lapin.
- **Le matériel** : des lapins tournent sur un Pi Zero 2 W depuis la 1.9.2 : radio, livres
  audio, tags NFC, bouton et interface web y marchent ; les commandes vocales sont encore à
  l'étude ([issue #3](https://github.com/herve-checkfirst/pynab-rs/issues/3)). Pas encore
  confirmés sur le Zero 2 W : les oreilles et les LED (leur pilote dépend du modèle de Pi). Sur
  un Pi 3 ou un Pi 4, rien n'a été essayé.
- **Les archives publiées et la mise à jour** ne connaissent que l'ARMv6 : la section Mise à jour de
  la page Système télécharge toujours `nabz-X.Y.Z-armv6.tar.gz`.

## AArch64 : système 64 bits

Pas configuré non plus. Une compilation pour `aarch64-unknown-linux-musl` demanderait, comme
pour l'ARMv7, une autre image et un autre éditeur de liens. De plus, le pilote C des LED
(`nabz-rs/ws281x-sys`) n'est compilé que pour l'architecture ARM 32 bits : ailleurs, l'ouverture
des LED échoue toujours. Un système 64 bits qui sait
exécuter des programmes 32 bits pourrait aussi faire tourner les binaires ARMv6 ; ce n'est pas
essayé.

## Pour aller plus loin

- [nabz-rs/README.md](../nabz-rs/README.md) : compiler, tester le protocole sans matériel.
- [La documentation des contributeurs](dev/README.md) : la batterie des essais,
  l'environnement Docker, déployer à la main, publier une version.
- [nabz-rs/nabweb-rs/README.md](../nabz-rs/nabweb-rs/README.md) : les tests de l'interface, et
  ceux de nabz, avec une base PostgreSQL (`test-web.sh`).
- [nabz-rs/kws/README.md](../nabz-rs/kws/README.md) : entraîner un modèle de commandes vocales.
