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
| Le protocole de nabd-rs | nabd-rs sans matériel ou simulé et `nabd-rs/tests/protocole.py` (ci-dessous) ; l'étape `simule` de la batterie | [PROTOCOL.md](../../PROTOCOL.md) |
| Le bouton, les oreilles, les tags, les LED, l'accéléromètre | nabd-rs simulé : `nabzctl sim …` (ci-dessous) | [PROTOCOL.md](../../PROTOCOL.md#paquets-sim) |
| Les binaires du Pi Zero | `./test-armv6.sh` : sous `qemu-arm -cpu arm1176` | [La batterie](batterie.md) |
| L'installation, la mise à jour | `paquet/test-paquet.sh` (à blanc), `paquet/test-systemd.sh` (vrai systemd) | [La batterie](batterie.md) |
| L'image de carte SD | `image/essai-qemu.sh`, sous `qemu-system-arm -M raspi0` (`raspi2b` pour l'image du Zero 2 W), sans simulation (`NABZ_SIMULE=1` pour l'avoir) (ci-dessous) | [L'image](image.md) |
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

## Un lapin simulé

`nabd-rs run --simulated`, ou la variable `NABD_SIMULATED=1` (seul `1` la demande) : nabd-rs
tourne sur un matériel simulé, un lapin 2022 (`2022_NFC`) sans micro. C'est le même programme,
seuls les périphériques sont des modèles :

- **les oreilles** prennent les commandes et tournent presque à la vitesse des vraies (un tour
  en 4 s, contre 4,5 s mesurées sur un vrai lapin), avec le codeur et sa recherche de position ;
- **les LED** gardent ce que nabd-rs leur fait montrer, sans bande à allumer : `gestalt` le dit
  (`"leds"`), et la page Lapin les montre et suit le lapin en direct, comme un vrai (`watch`) ;
- **le bouton** est lu comme le vrai, ses gestes (clic, double clic, appui long) viennent du
  même automate ;
- **le lecteur NFC** lit et écrit les tags posés comme le vrai (ST25TB et NTAG), tags retenus
  compris ;
- **l'accéléromètre** envoie les gestes qu'on lui fait faire (pencher, tapoter), par le même
  chemin que ceux de la vraie puce ; `gestalt` le dit (`{"gravity": null}`) ;
- **le son** est décodé comme sur le lapin, puis lu à son rythme sans être entendu : une
  commande dure ce que durent ses sons, le journal de nabd-rs dit chaque son lancé.

Il ne simule ni la puce des oreilles, ni le lecteur à la radio, ni la carte son : nabd-rs simule
ce qu'il en voit. Pas de micro (ni commande vocale, ni page Micro), et `shutdown` n'éteint pas la
machine. `gestalt` porte `"simulated": true` (`nabzctl state`). **Garde-fou** : sur un vrai lapin
(oreilles, lecteur, carte son du lapin, overlay du lapin), la simulation est refusée même
demandée : nabd-rs le note en erreur dans son journal et tourne sur le vrai matériel, avec
`"simulated": false`.

Où il tourne simulé, et l'interrupteur de chacun :

| Où | Interrupteur | Sans matériel |
|---|---|---|
| Le service `nabd` de l'[environnement Docker](environnement.md) | `NABD_SIMULATED`, celui de nabd-rs (défaut `1`) | `NABD_SIMULATED=0 docker compose up` (nabd-rs écrit qu'il ignore la variable : c'est attendu) |
| Le [lapin émulé](environnement.md#un-lapin-émulé) (qemu) | `NABZ_SIMULE`, celui de `image/qemu-lapin.sh` (défaut `1` ; `essai-qemu.sh` passe `0`) | `NABZ_IMAGE=… NABZ_SIMULE=0 docker compose --profile lapin up lapin` |

Sous qemu, `NABZ_SIMULE=1` ajoute `systemd.setenv=NABD_SIMULATED=1` à la ligne de commande du
noyau, refaite à chaque lancement : la carte n'en porte rien (l'image et `essai-qemu.sh` le
vérifient). Il faut une image de la 1.11 ou plus récente, ou fabriquée depuis le dépôt : les
images publiées jusqu'à la 1.10.1 ont un nabd-rs sans simulation. À la main, dans `nabz-rs/` :

```sh
target/x86_64-unknown-linux-gnu/debug/nabd-rs run --simulated --pidfile /tmp/nabd.pid &
python3 nabd-rs/tests/protocole.py --simulated   # avec /opt/nabz/donnees/nabd, pour le son
```

**La main sur le lapin** : le paquet `sim` ([PROTOCOL.md](../../PROTOCOL.md#paquets-sim)),
refusé par un lapin qui n'est pas simulé (`NotSimulated`), et `nabzctl sim`, sur le lapin ou
avec `--host` :

```sh
nabzctl sim button click              # un clic ; « click click » : un double clic
nabzctl sim button down               # appuyé, jusqu'à « nabzctl sim button up »
nabzctl sim ear left 8                # l'oreille gauche tournée à la main jusqu'à 8 (0 à 16)
nabzctl sim tag d0:02:1b:05:04:03:02:01            # un ztamp (ST25TB) posé sur le nez
nabzctl sim tag 04:76:5a:12:34:56:78 --tech t2t   # une étiquette NFC (NTAG)
nabzctl sim tag --remove              # le tag retiré
nabzctl sim gesture tilt_left         # penché à gauche puis redressé (tilt_right, tilt_forward,
                                      # tilt_back, tap, double_tap)
nabzctl monitor                       # ce que reçoivent les services
nabzctl state                         # l'état, les oreilles et les LED (gestalt)
```

Trois clics de suite éteignent le lapin, comme sur un vrai : nabd-rs ne joue plus rien, il faut
le relancer.

`nabd-rs/test-simule.sh` (l'étape `simule` de la [batterie](batterie.md)) joue
`protocole.py` dans un conteneur, sans matériel puis simulé : un tag posé et un tag retenu
(`rfid_event`), un clic qui annule une commande (`canceled`), une chorégraphie qui tourne les
oreilles (leurs positions dans `gestalt`), un son joué à son rythme.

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
ses mises à jour depuis la page Système, comme sur un lapin. Avec une image de la 1.11 ou plus
récente, son nabd-rs est simulé (ci-dessus), et nabz devrait y répondre aux tags et au bouton
comme sur un lapin : pas encore vu de bout en bout. Voir
[Environnement](environnement.md#un-lapin-émulé), et l'essai à faire à la main.

## Les limites

- **qemu** (`raspi0`, `raspi2b`) n'a **ni Wi-Fi, ni Bluetooth, ni carte TagTagTag** (son,
  oreilles, NFC, LED : nabd-rs les simule, voir plus haut) : sans `--reseau`, le premier démarrage
  de DietPi y attend le réseau, c'est attendu. Sans la carte, `tagtagtag-mixerd` et `nabz-wifi` y
  redémarrent en boucle. systemd n'y monte pas la partition de démarrage sur `/boot/firmware`
  (cause inconnue) : à vérifier sur un lapin. Le lapin émulé n'a qu'un processeur ARMv6 : une mise
  à jour qui recompile les pilotes y prend longtemps, et il répond à peine pendant ce temps.
- **qemu-arm** (`test-armv6.sh`) ne vérifie que le jeu d'instructions et le démarrage, pas le
  matériel.
- **L'environnement Docker** n'a ni sudo ni nabz : les actions privilégiées échouent, et une carte
  enregistrée ne change rien au lapin.
- **Le lapin simulé** ne dit pas si le vrai matériel suit : ses modèles reprennent ce que nabd-rs
  voit du pilote, pas la puce, et son son ne s'entend pas.
- **Seul un vrai lapin** dit si le son, les oreilles, les LED, le lecteur NFC, le micro, le
  Wi-Fi (point d'accès, portail) et le Bluetooth marchent, et combien de mémoire et de temps
  prend chaque chose sur un Pi Zero. La recette d'une image sur un lapin :
  [nabz-rs/image/README.md](../../nabz-rs/image/README.md#la-recette-sur-un-vrai-lapin).
