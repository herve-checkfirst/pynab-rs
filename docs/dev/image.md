[English](../en/dev/image.md) · **Français**

# Fabriquer et tester l'image

Le résumé pour qui touche à l'image de carte SD. Le détail (étapes, vérifications, épingles,
mise à jour de l'image de DietPi, recette sur un lapin) est dans
[nabz-rs/image/README.md](../../nabz-rs/image/README.md) ; l'installation par le propriétaire,
dans [docs/installation.md](../installation.md#installer-depuis-limage).

[Retour au sommaire](README.md)

## En bref

```sh
cd nabz-rs
./build.sh && paquet/fabriquer-paquet.sh 1.6.0          # un paquet local, dans target/paquet
image/fabriquer-image.sh --emulation --paquet target/paquet --sortie /un/dossier
image/essai-qemu.sh /un/dossier/nabz-1.6.0-dietpi-trixie-armv6-AAAAMMJJ-COMMIT.img.xz 20
image/test-image.sh --paquet target/paquet --sortie /un/dossier   # les interruptions
image/fabriquer-image.sh --carte zero2 --paquet target/paquet --sortie /un/dossier  # Zero 2 W
```

- **Ce qu'il faut** : Docker, environ 8 Gio libres, trois quarts d'heure sur un PC à 8 cœurs.
- **Ce qui se passe** : l'image officielle de DietPi (vérifiée par sa somme et sa signature),
  agrandie, montée par des périphériques loop dans un conteneur **privilégié**, puis
  `install.sh --image` dans un chroot ARM confiné (bubblewrap) sous l'émulation `qemu-arm` de
  la machine (`--emulation`, une fois par démarrage du PC), puis les vérifications, la
  réduction et la compression.
- **Le résultat** : `nabz-X.Y.Z-dietpi-trixie-armv6-AAAAMMJJ-COMMIT.img.xz` et sa somme
  (`armv7` avec `--carte zero2`, pour le Raspberry Pi Zero 2 W).
- **La version** : celle du dépôt (`nabz-rs/Cargo.toml`) ou celle du paquet local donné par
  `--paquet`.

## Les pièges connus

- **Les noms des partitions** : sfdisk nomme les partitions du fichier de travail `FICHIER1` et
  `FICHIER2` parce que son nom (`.img.travail`) ne finit pas par un chiffre ; sinon ce serait
  `FICHIERp1`. Ne pas renommer ce fichier sans changer la lecture des partitions
  (`dans-conteneur.sh`).
- **Le DNS du conteneur** échoue parfois (téléchargement de DietPi, apt, git des pilotes) :
  relancer la fabrication. Le cache (`SORTIE/cache`) garde ce qui est déjà téléchargé.
- **Arrêter une fabrication** : Ctrl-C, ou `docker stop nabz-image` depuis un autre terminal.
  Le conteneur démonte et libère ses périphériques loop ; l'image déjà dans la sortie reste
  intacte. Jamais `docker kill -s KILL` : il laisse les périphériques loop attachés (à détacher
  à la main, `losetup -d`). Une seule fabrication à la fois : le nom `nabz-image` est fixe.
- **Ne pas modifier le dépôt pendant une fabrication** : le nom de l'image porte le commit, lu
  au départ (`git rev-parse`, suivi de « + modifié » si la copie de travail a des changements) ;
  un changement en cours de route donnerait une image qui ne correspond plus à son nom.
- **logind en panne en fin d'installation de DietPi** : `systemctl reboot` échoue alors.
  `nabz-suivi-installation` se rabat sur `systemctl start reboot.target
  --job-mode=replace-irreversibly` (`image/suivi-installation.sh`, essayé par
  `test-attente-reseau.sh`). Tout redémarrage demandé à la fin de l'installation doit garder ce
  repli.
- **L'horloge du Pi** : le Pi Zero n'a pas de pile. Jusqu'à l'heure du réseau, il repart de la
  date enregistrée par `fake-hwclock`, que l'image règle à la date de fabrication
  (`finir-image.sh`). Une vérification de date (certificat, signature) avant l'heure du réseau
  doit en tenir compte.
- **Le pays du Wi-Fi** : `cfg80211.ieee80211_regdom=FR` dans `cmdline.txt`, dès le démarrage
  (canaux 12 et 13) ; sans lui, le noyau reste en mode « monde » jusqu'à NetworkManager.
- **Tout ce que pynab installait doit être porté** : un lapin flashé n'a que ce que l'image
  pose. NabBlockly, par exemple, est cloné à son commit épinglé et compilé avec l'Erlang de
  Trixie (`dans-image.sh`), installé arrêté, sans root. Avant d'ajouter ou de retirer un
  morceau, comparer avec ce que faisait l'installation de pynab.
- **Raspberry Pi Imager** propose de « personnaliser » l'image : répondre Non (non essayé).

## Les essais

| Essai | Ce qu'il voit | Ce qu'il ne voit pas |
|---|---|---|
| `test-image.sh --syntaxe` | La syntaxe des scripts, en quelques secondes. | Tout le reste. |
| `test-image.sh` | Une fabrication interrompue (panne, Ctrl-C, terminal fermé) ne laisse ni périphérique loop, ni conteneur, ni fichier de travail. | Une image complète. |
| La fabrication | Ses vérifications : ce que l'installation a posé, le confinement. | Le premier démarrage. |
| `essai-qemu.sh` | Le noyau, systemd, le premier démarrage de DietPi et de nabz, sans matériel (`NABZ_SIMULE=1` : sur le matériel simulé de nabd-rs, voir [Travailler sans lapin](sans-lapin.md#un-lapin-simulé)). | Wi-Fi, Bluetooth, son, oreilles, LED, NFC. |
| Un vrai lapin | Tout : [la recette](../../nabz-rs/image/README.md#la-recette-sur-un-vrai-lapin). | |

## Le Raspberry Pi Zero 2 W (ARMv7)

`fabriquer-image.sh --carte zero2` fabrique l'image du Zero 2 W, en 32 bits : l'image de DietPi
ARMv7 (Debian armhf), son noyau `rpi-v7` (`kernel7.img`), les pilotes compilés pour lui. Ce qui
dépend de la carte n'est que dans `image/cartes.sh` ; tout le reste est commun avec l'image du
Zero W. Il n'y a **qu'un paquet** : les binaires ARMv6 (`arm-unknown-linux-musleabihf`)
tournent sur l'ARMv7, donc ni cible Rust `armv7`, ni archive `-armv7`, et `nabz-upgrade` ne
change pas. `essai-qemu.sh` démarre l'image sous `-M raspi2b` (Cortex-A7), avec l'arbre du Pi 2
B : qemu n'émule pas le Zero 2 W.

Des lapins tournent sur un vrai Zero 2 W depuis la 1.9.2 : radio, livres audio, tags NFC, bouton
et interface web marchent ; les commandes vocales sont encore à l'étude
([issue #3](https://github.com/herve-checkfirst/pynab-rs/issues/3)). Pas encore confirmés : les
oreilles, le pilote des LED (`ws281x-sys`, qui dépend du modèle de Pi) et le Bluetooth (voir la
recette de [nabz-rs/image/README.md](../../nabz-rs/image/README.md#la-recette-sur-un-vrai-lapin)).
Voir aussi [Compiler
nabz](../compilation.md#armv7--raspberry-pi-zero-2-w-pi-3-et-pi-4-en-32-bits).
