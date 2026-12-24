[English](../en/dev/environnement.md) · **Français**

# L'environnement Docker

`nabz-rs/dev/compose.yaml` réunit, dans Docker, ce qu'il faut pour travailler sur nabz sans
rien installer d'autre : compiler pour le lapin, lancer les tests qui demandent PostgreSQL, et
ouvrir l'interface web contre une base et nabd-rs lancé sans matériel.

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
| `binaires` | Compile `nabd-rs` et `nabweb-rs` pour la machine (x86_64), puis s'arrête. Rapide une fois la première compilation faite. |
| `donnees` | Copie `donnees/` du dépôt dans le volume `donnees`, la première fois, puis s'arrête. C'est le dossier des données du lapin, `/opt/nabz/donnees`. Prépare aussi le volume `etat`, l'état de nabd-rs (`/var/lib/nabz` : canal du micro, basses et aigus), et crée les dossiers où nabweb-rs et les services écrivent (tags retenus, chorégraphies…). |
| `base` | PostgreSQL 17, base `pynab` vide au départ, comme un lapin neuf, gardée dans le volume `base` ; joignable par sa socket locale seulement, comme sur le lapin. |
| `nabd` | Le vrai `nabd-rs`, **sans matériel** : ni LED, ni oreilles, ni bouton, ni son, ni lecteur NFC (il le dit dans son journal), mais il sert le protocole sur 127.0.0.1:10543 comme sur le lapin : file d'attente, états, sommeil, chorégraphies, réponses. |
| `nabweb` | `nabweb-rs migrate` (le schéma), puis l'interface sur 127.0.0.1:8000, dans le réseau de `nabd`. |
| `nginx` | Le site nginx du lapin (`nabweb-rs/nginx-site.conf`), à trois lignes près (port 8080, pas d'IPv6, nabweb-rs en TCP), avec les fichiers statiques du dépôt. |

L'interface n'écoute que sur la machine (`127.0.0.1:8080`) : elle n'a pas de mot de passe.
Un changement du code ou des gabarits (compilés dans nabweb-rs) demande de relancer
`docker compose up`, qui recompile ce qui a changé. Un fichier statique (CSS, JS) se voit en
rechargeant la page.

### Ce qui marche, ce qui ne marche pas

- **Marche** : les pages, en français et en anglais ; les cartes des services et leur
  enregistrement dans la base ; les chorégraphies, enregistrées dans le volume `donnees`, et
  leur aperçu (nabd-rs le joue, sans LED) ; le sommeil et le réveil ; les basses et aigus,
  gardés dans le volume `etat` (sans son à entendre).
- **Ne marche pas** : la lecture d'un son (pas de carte son : nabd-rs répond une erreur) ; tout
  ce qui passe par sudo (rechargement de nabz, mot de passe, volume, fuseau horaire, SSH, mise
  à jour, sauvegarde, applications tierces), dont le journal de nabweb dit l'échec. nabz ne
  tourne pas dans cet environnement : un service ne réagit pas à sa carte. Ni tag NFC, ni micro.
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
- **Ce qu'il n'a pas** : ni Wi-Fi, ni Bluetooth, ni carte TagTagTag (son, oreilles, LED,
  lecteur NFC) : nabd-rs le dit dans son journal, `tagtagtag-mixerd` et `nabz-wifi`
  redémarrent en boucle. Un seul processeur ARMv6 émulé : une mise à jour qui recompile les
  pilotes y prend longtemps. C'est le cas, pour l'instant, d'une mise à jour vers la 1.10.1
  depuis une image plus ancienne (la 1.5.0, dernière image ARMv6 publiée) : sa dernière étape
  recompile les pilotes de la carte, et le lapin ne répond presque plus pendant ce temps. Une
  prochaine image contiendra tous les pilotes déjà installés.
- **Le conteneur** est construit une fois (`../image/qemu-lapin.Dockerfile`, image
  `nabz-dev-lapin`) : la même image Debian que `image/essai-qemu.sh`, avec qemu installé.
  La préparation de la carte (arbre des périphériques, réseau USB) est celle de
  `image/qemu-lapin.sh`, commune avec `essai-qemu.sh --reseau`.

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
