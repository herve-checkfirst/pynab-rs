[English](../en/dev/environnement.md) · **Français**

# L'environnement Docker

`nabz-rs/dev/compose.yaml` réunit, dans Docker, ce qu'il faut pour travailler sur nabz sans
rien installer d'autre : compiler pour le lapin, lancer les tests qui demandent PostgreSQL, et
ouvrir l'interface web contre une base et nabd-rs lancé sur le matériel simulé.

[Retour au sommaire](README.md)

## Prérequis

- Docker et son greffon `compose` (`docker compose version`).
- Le volume du cache de cargo, partagé avec `build.sh`, une fois :
  `docker volume create nabz-cargo` (il existe déjà si `./build.sh` a tourné).
- Si votre identifiant n'est pas 1000 (`id -u`), le donner, pour que les fichiers compilés
  vous appartiennent : `export NABZ_UID=$(id -u) NABZ_GID=$(id -g)`.

Les commandes se lancent dans `nabz-rs/dev/`.

## Compiler

```sh
docker compose run --rm cargo                     # les binaires ARMv6, comme ../build.sh
docker compose run --rm cargo test --workspace --locked --target x86_64-unknown-linux-gnu
docker compose run --rm cargo clippy --workspace --all-targets --locked -- -D warnings
```

Le service `cargo` est `cargo` lui-même, dans la même image que `build.sh`
(`rust-musl-cross`, épinglée par la même empreinte), le dépôt monté de la même façon, le même
cache. Les binaires sortent au même endroit : `nabz-rs/target/arm-unknown-linux-musleabihf/release/`.
`./build.sh` reste le plus court ; le service sert à qui préfère tout passer par compose.

## Les tests avec PostgreSQL

```sh
docker compose run --rm tests
docker compose --profile tests down               # arrêter la base des tests
```

`tests` lance, comme `nabweb-rs/test-web.sh`, les tests marqués `#[ignore]` de nabweb-rs et
ceux de nabz dont le nom contient `postgres`, sur PostgreSQL 17. Sa base, `base-tests`, est en
mémoire, chargée au démarrage avec la base de référence d'un lapin installé avec pynab
(`nabweb-rs/migrations/reference-pynab.sql`). `test-web.sh` fait en plus PostgreSQL 15 et 13, et
la comparaison des schémas : c'est lui qui compte avant une demande de fusion
([la batterie](batterie.md)).

## L'interface sans lapin

```sh
docker compose up                                 # puis http://localhost:8080/
docker compose down                               # arrêter (la base est gardée)
docker compose down -v                            # arrêter et tout effacer
```

`up` démarre, dans l'ordre :

| Service | Ce qu'il fait |
|---|---|
| `binaires` | Compile `nabd-rs`, `nabweb-rs` et `nabzctl` pour la machine (x86_64), puis s'arrête. Rapide une fois la première compilation faite. |
| `donnees` | Copie `donnees/` du dépôt dans le volume `donnees`, la première fois, puis s'arrête. C'est le dossier des données du lapin, `/opt/nabz/donnees`. Prépare aussi le volume `etat`, l'état de nabd-rs (`/var/lib/nabz` : canal du micro, basses et aigus), et crée les dossiers où nabweb-rs et les services écrivent (tags retenus, chorégraphies…). |
| `base` | PostgreSQL 17, base `pynab` vide au départ, comme un lapin neuf, gardée dans le volume `base` ; joignable par sa socket locale seulement, comme sur le lapin. |
| `nabd` | Le vrai `nabd-rs`, sur le **matériel simulé** (`NABD_SIMULATED=1`, voir [Un lapin simulé](sans-lapin.md#un-lapin-simulé)) : oreilles, LED, bouton, lecteur NFC et son sont des modèles. Il sert le protocole sur 127.0.0.1:10543 comme sur le lapin : file d'attente, états, sommeil, chorégraphies, réponses. `NABD_SIMULATED=0 docker compose up` : sans matériel (ni LED, ni oreilles, ni bouton, ni son, ni lecteur NFC) ; nabd-rs écrit alors dans son journal qu'il ignore la variable, c'est attendu. `NABZ_SIMULE` est l'interrupteur du lapin émulé, plus bas. |
| `nabweb` | `nabweb-rs migrate` (le schéma), puis l'interface sur 127.0.0.1:8000, dans le réseau de `nabd`. |
| `nginx` | Le site nginx du lapin (`nabweb-rs/nginx-site.conf`), à trois lignes près (port 8080, pas d'IPv6, nabweb-rs en TCP), avec les fichiers statiques du dépôt. |

L'interface n'écoute que sur la machine (`127.0.0.1:8080`) : elle n'a pas de mot de passe.
Un changement du code ou des gabarits (compilés dans nabweb-rs) demande de relancer
`docker compose up`, qui recompile ce qui a changé. Un fichier statique (CSS, JS) se voit en
rechargeant la page.

### Ce qui marche, ce qui ne marche pas

- **Marche** : les pages, en français et en anglais ; les cartes des services et leur
  enregistrement dans la base ; les chorégraphies, enregistrées dans le volume `donnees`, et
  leur aperçu (nabd-rs le joue : la page Lapin montre les oreilles et les LED du lapin simulé) ;
  le sommeil et le réveil ; les basses et aigus, gardés dans le volume `etat` ; les sons, lus à
  leur rythme sans être entendus ; la page Tags NFC, avec un tag posé par
  `docker compose exec nabd target/x86_64-unknown-linux-gnu/debug/nabzctl sim tag …`.
- **Ne marche pas** : entendre un son ; tout ce qui passe par sudo (rechargement de nabz, mot de
  passe, volume, fuseau horaire, SSH, mise à jour, sauvegarde, applications tierces), dont le
  journal de nabweb dit l'échec. nabz ne tourne pas dans cet environnement : un service ne
  réagit ni à sa carte, ni à un tag, ni au bouton (le lapin émulé, lui, a nabz). Ni micro.
- **Sur un Mac Apple Silicon**, le `nabd` de Docker tourne en x86_64 sous Rosetta : un son peut
  échouer par moments (le décodeur s'arrête, « rosetta error: mmap_anonymous_rw mmap failed »).
  Un PC Linux n'a pas ce souci.
- Après un changement dans `donnees/` du dépôt : `docker compose down -v`, puis `up`.

### Voir ce qui se passe

```sh
docker compose logs -f nabd nabweb                # les journaux
RUST_LOG=debug docker compose up                  # plus de détails dans les journaux
docker compose exec base psql -U pynab pynab      # la base
```

## Un lapin émulé

Une image de carte SD du lapin (une `nabz-….img.xz` publiée avec une version, ou fabriquée :
voir [L'image](image.md)) sous `qemu-system-arm`, avec le réseau. Ce n'est pas une
imitation : le noyau, DietPi, nabz et ses services sont ceux de l'image. Le service `lapin`
n'est lancé qu'avec son profil :

```sh
NABZ_IMAGE=/un/dossier/nabz-X.Y.Z-….img.xz docker compose --profile lapin up lapin
# puis http://localhost:8081/ ; SSH : ssh -p 2222 root@127.0.0.1
docker compose --profile lapin stop lapin        # l'éteindre (sa carte SD est gardée)
docker volume rm nabz-dev_lapin                  # effacer sa carte, pour repartir de l'image
```

- **Le premier lancement** décompresse l'image dans le volume `lapin`, puis le lapin fait
  son premier démarrage, comme une carte neuve : nabz, puis l'installation de DietPi, qui
  télécharge ses paquets (compter 25 à 40 minutes). La page Système le dit tant qu'il
  s'installe. Les lancements suivants repartent de la même carte.
- **Sa console série** est le journal du service : `docker compose logs -f lapin`. Après
  quelques secondes, DietPi n'y laisse plus passer que les erreurs graves du noyau : le
  reste est dans le journal du lapin (`journalctl`, en SSH).
- **Son matériel est simulé** (`NABZ_SIMULE`, à 1 par défaut ; `NABD_SIMULATED` est
  l'interrupteur du service `nabd`, plus haut) : `image/qemu-lapin.sh` ajoute
  `systemd.setenv=NABD_SIMULATED=1` à la ligne de commande du noyau : systemd donne cette
  variable à toutes ses unités, et nabd-rs y simule oreilles, LED, bouton, lecteur NFC et son
  ([Un lapin simulé](sans-lapin.md#un-lapin-simulé)), que la page Lapin montre. Il faut une
  image de la 1.11 ou plus récente, ou fabriquée depuis le dépôt (celles publiées jusqu'à la
  1.10.1 n'ont pas la simulation). La ligne est refaite à chaque lancement et rien n'est écrit
  sur la carte. Pour le relancer sans matériel :
  `NABZ_IMAGE=/un/dossier/nabz-X.Y.Z-….img.xz NABZ_SIMULE=0 docker compose --profile lapin up lapin`.
- **Sa carte ne va jamais sur un vrai lapin** : son premier démarrage y a fait les secrets du
  lapin (clé de l'interface, clés SSH de dropbear, machine-id). Pour un vrai lapin, graver
  l'image publiée, pas une copie du volume `lapin`.
- **Ce qu'il n'a pas** : ni Wi-Fi, ni Bluetooth, ni carte TagTagTag : `tagtagtag-mixerd` et
  `nabz-wifi` redémarrent en boucle ; ni micro, ni son à entendre. Un seul processeur ARMv6
  émulé : une mise à jour qui recompile les pilotes y prend longtemps. C'est le cas, pour
  l'instant, d'une mise à jour vers la 1.10.1 depuis une image plus ancienne (la 1.5.0,
  dernière image ARMv6 publiée) : sa dernière étape recompile les pilotes de la carte, et le
  lapin ne répond presque plus pendant ce temps. Une prochaine image contiendra tous les
  pilotes déjà installés.
- **Le conteneur** est construit une fois (`../image/qemu-lapin.Dockerfile`, image
  `nabz-dev-lapin`) : la même image Debian que `image/essai-qemu.sh`, avec qemu installé.
  La préparation de la carte (arbre des périphériques, réseau USB) est celle de
  `image/qemu-lapin.sh`, commune avec `essai-qemu.sh --reseau`.

### Un essai de bout en bout, à la main

Pas encore fait de bout en bout : à confirmer.

Le lapin émulé a toute la chaîne : nabz, ses services, PostgreSQL, nabd-rs simulé. Les
commandes `nabzctl` se lancent sur le lapin, en SSH (`ssh -p 2222 root@127.0.0.1`) :

0. **Le lapin est simulé** : `nabzctl state` montre `hardware.simulated: true`. Sinon, l'image
   est trop ancienne (avant la 1.11), ou le garde-fou a refusé la simulation : le journal de
   nabd-rs le dit (`journalctl -u nabd-rs`).
1. **Un tag retenu** : sur la page Tags NFC (`http://localhost:8081/`), lancer la lecture, puis
   poser un tag que le lecteur ne sait pas écrire, un ST25TB d'un modèle inconnu :
   `nabzctl sim tag d0:02:33:01:02:03:04:05`. La page propose « Retenir sur le lapin » :
   choisir le tai chi (ou une chorégraphie enregistrée), retenir, puis
   `nabzctl sim tag --remove`.
2. **Le poser** : `nabzctl sim tag d0:02:33:01:02:03:04:05`. `nabzctl monitor` montre le
   `rfid_event` avec `"remembered": true` ; nabz répond par une `command`, et nabd-rs la joue.
3. **Les oreilles tournent** : `nabzctl state` montre leurs positions changer (`"ok (position
   unknown)"` pendant le tai chi, qui tourne les oreilles d'un nombre de trous), et la page Lapin
   les montre bouger, LED comprises ; à la fin, elles reviennent à leur position de repos.
4. **Un clic** pendant la chorégraphie (`nabzctl sim button click`) l'arrête.

Le tag météo demande Internet et Météo-France : à essayer de même, quand le lapin a le réseau.

## Les images

Toutes les images sont épinglées par empreinte dans `nabz-rs/epingles.sh`, le fichier que lisent
aussi les scripts d'essai : rust-musl-cross (`IMAGE_RUST`), PostgreSQL 17 (`IMAGE_POSTGRES_17`),
nginx 1.18 (`IMAGE_NGINX`). Compose le lit par `nabz-rs/dev/.env`, un lien vers ce fichier :
d'où `docker compose` lancé dans `nabz-rs/dev/`. Une empreinte se change dans `epingles.sh`, et
dans les quelques copies qui restent (workflows) ; l'étape `epingles` de la
[batterie](batterie.md) vérifie qu'elles sont les mêmes.

## Vers ARMv7

Rien n'est en place pour l'ARMv7. Le jour venu, un service `cargo-armv7` sur le modèle de
`cargo`, avec une image de cette cible épinglée de même et son éditeur de liens : voir
[Fabriquer et tester l'image](image.md#vers-armv7).
