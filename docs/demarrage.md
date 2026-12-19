[English](en/demarrage.md) · **Français**

# Le démarrage et l'arrêt

Au démarrage, avant les services, le lapin allume ses LED et vérifie que le pilote de son lecteur
NFC (ou RFID) est le bon. À l'arrêt, il éteint ses LED. C'est ce que faisait nabboot dans pynab ;
nabz le fait en Rust, avec le même pilote des LED que le reste du lapin.

[Retour au sommaire](README.md)

## Ce que l'on voit

| Moment | LED |
|---|---|
| Démarrage | Les cinq LED en magenta ; la LED du Raspberry Pi s'éteint. |
| Changement de pilote du lecteur (rare, voir plus bas) | Les LED en bleu, puis le lapin redémarre tout seul. |
| Arrêt, à la toute fin | Les LED s'éteignent. |

Ensuite, `nabd-rs` prend la main sur les LED, et le Wi-Fi donne sa couleur au nez (voir
[Wi-Fi](wifi.md)).

## Le lecteur NFC ou RFID

Selon les cartes, le lapin a un lecteur NFC (st25r391x, carte TagTagTag) ou un lecteur RFID
(CR14). Les deux pilotes ne peuvent pas être actifs ensemble. Au démarrage :

1. si l'un des deux pilotes a trouvé son lecteur, rien à faire ;
2. sinon, le lapin regarde quel lecteur répond sur le bus de la carte ;
3. il active le bon pilote dans `config.txt` et met l'autre en commentaire
   (`/boot/firmware/config.txt` sous Debian 13 Trixie, `/boot/config.txt` sous Raspbian 11) ;
4. il redémarre (LED bleues) pour charger le bon pilote ; pas tant que DietPi s'installe
   (`/boot/dietpi/.install_stage` présent et différent de `2`), qu'un redémarrage couperait :
   avec l'image de nabz, le redémarrage est alors reporté à la fin de l'installation
   (`nabz-suivi-installation`, qui redémarre une seule fois : DietPi lui-même ne redémarre
   pas à la fin), sinon le bon pilote sert au redémarrage suivant.

Cela n'arrive qu'une fois, par exemple après un changement de carte. Une copie de l'ancien
fichier est gardée à côté, dans `config.txt.nabz-bak`, et le nouveau est écrit de façon à ne
jamais laisser un fichier à moitié écrit, même en cas de coupure.

Différence avec pynab : quand la ligne du bon pilote manque, l'autre est aussi mise en
commentaire. pynab les laissait toutes deux actives jusqu'à un second redémarrage.

Depuis la 1.9.3, l'installation et chaque mise à jour mettent aussi le bus de la carte (I2C : le
lecteur NFC et le son) à 400 kHz au lieu de 100 kHz : la ligne `dtparam=i2c_arm_baudrate=400000`
est ajoutée juste après `dtparam=i2c_arm=on`, au démarrage suivant. Le lecteur NFC, qui interroge
sans cesse, y passe quatre fois moins de temps. Une copie de l'ancien fichier est gardée une
fois, dans `config.txt.avant-i2c-400k`. Une vitesse déjà écrite dans `config.txt` est gardée :
pour revenir à 100 kHz, remplacer la ligne par `dtparam=i2c_arm_baudrate=100000`.

Depuis la 1.10.0, l'installation et chaque mise à jour remplacent aussi `/usr/sbin/netplan`. Le
NetworkManager de Raspberry Pi lance `netplan generate` à chaque démarrage (une quinzaine de
secondes sur un Pi Zero W, Wi-Fi en attente), alors que nabz n'a aucun fichier netplan : le Wi-Fi
est enregistré dans `/etc/NetworkManager/system-connections`. Le vrai netplan est mis de côté
(`/usr/sbin/netplan.debian`, par `dpkg-divert` : ses mises à jour vont là), et celui de nabz rend la
main tout de suite quand il n'y a aucun fichier `.yaml` dans `/etc/netplan`, `/run/netplan`,
`/lib/netplan` ou `/usr/lib/netplan` ; dans tous les autres cas, il lance le vrai. Le démarrage
passe de 58,7 à 46,1 s, et le Wi-Fi se connecte 12 s plus tôt. Pour revenir au vrai, en root :
`rm /usr/sbin/netplan && dpkg-divert --rename --remove /usr/sbin/netplan` (la mise à jour suivante
de nabz le remet).

## Vérifier le matériel à la main

Pour vérifier une pièce du lapin, en root, le programme du matériel arrêté :

```sh
systemctl stop nabz nabd-rs
/opt/nabz/bin/nabd-rs test leds                  # les LED
/opt/nabz/bin/nabd-rs test ears                  # les oreilles
/opt/nabz/bin/nabd-rs test sound FICHIER.mp3     # le haut-parleur
/opt/nabz/bin/nabd-rs test button                # le bouton
/opt/nabz/bin/nabd-rs test nfc                   # le lecteur NFC
systemctl start nabd-rs nabz
```

Depuis l'interface web, la page « Système » propose aussi un test des LED et des
oreilles, sans rien arrêter.

## Éteindre le lapin

- Triple clic sur le bouton : le lapin s'éteint, même pendant la radio (pynab l'ignorait
  pendant la radio).
- Depuis l'interface web : page « Système », section « Alimentation », bouton **Éteindre**.
- Depuis Telegram : `/eteindre` (voir [Telegram](telegram.md)).

Une fois éteint, on le rallume en le débranchant puis en le rebranchant.

Le détail technique est dans [nabz-rs/README.md](../nabz-rs/README.md), « nabd-rs : le
matériel ».
