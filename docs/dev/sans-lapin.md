[English](../en/dev/sans-lapin.md) · **Français**

# Travailler sans lapin

Presque tout s'essaie sur un PC Linux avec Docker. Cette page dit quoi, avec quel outil, et ce
qui demande un vrai lapin.

[Retour au sommaire](README.md)

## Ce qui s'essaie sans lapin

| Quoi | Comment | Page |
|---|---|---|
| Le code, ses tests | `./build.sh test --workspace --target x86_64-unknown-linux-gnu` | [Compiler](../compilation.md) |
| Les tests avec une base | `docker compose run --rm tests` dans `nabz-rs/dev/`, ou `nabweb-rs/test-web.sh` | [Environnement](environnement.md) |
| L'interface web | `docker compose up` dans `nabz-rs/dev/`, puis `http://localhost:8080/` | [Environnement](environnement.md) |
| Le protocole de nabd-rs | nabd-rs sans matériel et `nabd-rs/tests/protocole.py` (ci-dessous) | [PROTOCOL.md](../../PROTOCOL.md) |
| Les binaires du Pi Zero | `./test-armv6.sh` : sous `qemu-arm -cpu arm1176` | [La batterie](batterie.md) |
| L'installation, la mise à jour | `paquet/test-paquet.sh` (à blanc), `paquet/test-systemd.sh` (vrai systemd) | [La batterie](batterie.md) |
| L'image de carte SD | `image/essai-qemu.sh`, sous `qemu-system-arm -M raspi0` (`raspi2b` pour l'image du Zero 2 W) (ci-dessous) | [L'image](image.md) |
| Un lapin complet, son interface, ses mises à jour | Le lapin émulé : une image sous qemu, avec le réseau (ci-dessous) | [Environnement](environnement.md#un-lapin-émulé) |
| La Garenne | `./test-garenne.sh` : trois lapins sur un relais Nostr local | [La Garenne](../garenne.md) |

## nabd-rs sans matériel

`nabd-rs` tourne sur un PC : il ne trouve ni LED, ni oreilles, ni bouton, ni lecteur NFC, le
dit dans son journal, et sert quand même le protocole. Ce n'est pas une imitation : c'est le
même programme, avec la même file d'attente et les mêmes états. Dans l'environnement Docker,
c'est le service `nabd`. À la main, dans `nabz-rs/` (le port 10543 doit être libre) :

```sh
./build.sh build -p nabd-rs --target x86_64-unknown-linux-gnu
target/x86_64-unknown-linux-gnu/debug/nabd-rs run --pidfile /tmp/nabd.pid &
python3 nabd-rs/tests/protocole.py           # les paquets des services de pynab, et leurs réponses
```

Le dossier des données manque hors du lapin : nabd-rs le dit, et ne joue ni son ni chorégraphie
des services. Un faux nabd plus petit existe dans les tests Rust (`fake_nabd` de
`nabweb-rs/src/nabd.rs`, de `nabclient`, de nabz) : il répond ce que le test lui fait répondre.

## L'image sous qemu

```sh
nabz-rs/image/essai-qemu.sh /un/dossier/nabz-X.Y.Z-dietpi-trixie-armv6-AAAAMMJJ-COMMIT.img.xz 20
```

Démarre une copie de l'image sous l'émulation du Raspberry Pi Zero, dans un conteneur ordinaire,
pendant 20 minutes, puis contrôle ce que les démarrages ont laissé (machine-id, clés du premier
démarrage, identifiant du lapin, nom). Les consoles série vont dans des fichiers à côté de
l'image. Voir [nabz-rs/image/README.md](../../nabz-rs/image/README.md#les-essais).

Avec `--reseau`, l'image a le réseau (une carte Ethernet USB de qemu) : le premier démarrage
de DietPi passe l'attente du réseau et va jusqu'au bout (compter 40 minutes ou plus),
l'interface du lapin est sur `http://127.0.0.1:8081/` et SSH sur le port 2222 pendant
l'essai, et le journal du lapin est écrit à côté de l'image à la fin :

```sh
nabz-rs/image/essai-qemu.sh --reseau /un/dossier/nabz-X.Y.Z-….img.xz 60
```

## Un lapin émulé

La même image, sous qemu avec le réseau, comme un service de l'environnement Docker, qui
garde sa carte SD d'un lancement à l'autre : son interface, ses réglages, ses chorégraphies,
ses mises à jour depuis la page Système, comme sur un lapin. Voir
[Environnement](environnement.md#un-lapin-émulé).

## Les limites

- **qemu** (`raspi0`, `raspi2b`) n'a **ni Wi-Fi, ni Bluetooth, ni carte TagTagTag** (son, oreilles, NFC,
  LED) : sans `--reseau`, le premier démarrage de DietPi y attend le réseau, c'est attendu.
  Sans la carte, `tagtagtag-mixerd` et `nabz-wifi` y redémarrent en boucle. systemd n'y monte
  pas la partition de démarrage sur `/boot/firmware` (cause inconnue) : à vérifier sur un
  lapin. Le lapin émulé n'a qu'un processeur ARMv6 : une mise à jour qui recompile les
  pilotes y prend longtemps, et il répond à peine pendant ce temps.
- **qemu-arm** (`test-armv6.sh`) ne vérifie que le jeu d'instructions et le démarrage, pas le
  matériel.
- **L'environnement Docker** n'a ni sudo ni nabz : les actions privilégiées échouent, et une carte
  enregistrée ne change rien au lapin.
- **Seul un vrai lapin** dit si le son, les oreilles, les LED, le lecteur NFC, le micro, le
  Wi-Fi (point d'accès, portail) et le Bluetooth marchent, et combien de mémoire et de temps
  prend chaque chose sur un Pi Zero. La recette d'une image sur un lapin :
  [nabz-rs/image/README.md](../../nabz-rs/image/README.md#la-recette-sur-un-vrai-lapin).
