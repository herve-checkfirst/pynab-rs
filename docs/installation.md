[English](en/installation.md) · **Français**

# Installation

Deux cas : installer nabz sur un lapin neuf, ou passer à nabz un lapin qui tourne déjà avec
pynab. Les commandes se lancent en SSH sur le lapin, en root.

[Retour au sommaire](README.md)

## Le matériel

nabz a été mis au point sur un Nabaztag:tag avec la carte TagTagTag 2022 (lecteur NFC
st25r391x), un Raspberry Pi Zero W et DietPi (Debian 11). Les pilotes de pynab restent
nécessaires (son, oreilles, lecteur NFC) ; ils se compilent contre le noyau 5.15, qu'il faut
garder bloqué :

```sh
apt-mark hold raspberrypi-kernel raspberrypi-kernel-headers
```

Non essayés : la carte de 2019 avec un lecteur RFID CR14, et la carte Maker Faire 2018 (sans
micro ni lecteur NFC).

## Lapin neuf

> **Attention.** `install.sh` n'a pas encore été essayé sur un vrai lapin. Ce qui demande le
> matériel (carte son, pilotes, LED, oreilles, lecteur NFC, Wi-Fi) n'a pas pu être vérifié.

### Ce qu'il faut

- Un Raspberry Pi Zero W sous DietPi ou Raspberry Pi OS 11, connecté à Internet, avec un accès
  SSH en root.
- Les quatre fichiers d'une version publiée (page Releases du dépôt public), dans un même
  dossier :
  - `nabz-X.Y.Z-armv6.tar.gz` : les programmes ;
  - `nabz-donnees-X.Y.Z.tar.gz` : les sons et chorégraphies ;
  - `SHA256SUMS` et `SHA256SUMS.sig` : les sommes de contrôle et leur signature.

### Vérifier la clé de signature

L'installation vérifie la signature des archives avec la clé publique contenue dans l'archive
elle-même. La confiance repose donc sur cette clé : avant d'installer, comparez son empreinte
avec celle du dépôt public.

```sh
tar -xzf nabz-X.Y.Z-armv6.tar.gz && cd nabz-X.Y.Z
sha256sum share/nabz-upgrade/signature-versions.pub
```

La valeur doit être la même que celle de `nabz-rs/paquet/signature-versions.pub` dans le dépôt
(`sha256sum` sur le fichier téléchargé depuis la page web du dépôt). `install.sh` l'affiche
aussi au début.

### Installer

Dans le dossier déballé :

```sh
./install.sh ../nabz-donnees-X.Y.Z.tar.gz
```

Le script :

1. vérifie la signature et les sommes des archives et de leur contenu ;
2. installe les paquets du système : PostgreSQL, nginx, NetworkManager, outils du son, de quoi
   compiler les pilotes ;
3. compile et installe les pilotes du noyau (son, oreilles, lecteur NFC ou RFID) ;
4. crée les utilisateurs du système et la clé secrète de l'interface ;
5. crée la base PostgreSQL, accessible seulement aux programmes de nabz, et règle PostgreSQL
   pour le Pi Zero (moins de mémoire, moins d'écritures sur la carte SD : voir
   [nabz-rs/README.md](../nabz-rs/README.md), « PostgreSQL : réglages pour le Pi Zero ») ;
6. pose les sons et chorégraphies ;
7. installe les programmes et crée le schéma de la base ;
8. active et démarre les services ;
9. met en place le Wi-Fi par nabz-wifi, à la place de comitup.

Il peut être relancé sans risque : chaque étape vérifie ce qui est déjà fait.

### Après l'installation

1. Choisissez le mot de passe de l'interface web (voir [Interface web](interface-web.md)) :

   ```sh
   /opt/nabz/bin/nabweb-rs password
   ```

2. Si le script le demande, redémarrez le lapin (`reboot`) : pour charger les pilotes, ou pour
   que nabz-wifi prenne la main.
3. Si le lapin ne connaissait aucun réseau Wi-Fi par NetworkManager (Raspberry Pi OS Lite, par
   exemple : le réseau de `wpa_supplicant.conf` n'est pas repris), il ouvre au redémarrage son
   point d'accès `Nabaztag-<nnn>`, nez rouge : donnez-lui le réseau sur le portail, voir
   [Wi-Fi](wifi.md).
4. Ouvrez `http://nabaztag.local/`, connectez-vous, réglez la langue et les services.
5. Facultatif : réglez le micro (voir [Micro](micro.md)).

Sous DietPi, si `wlan0` est déclaré dans `/etc/network/interfaces`, NetworkManager le laisse de
côté et nabz-wifi ne peut rien : le script le signale, la ligne est à retirer à la main.

L'outil de volume `/usr/local/sbin/nabz-volume` (de tagtagtag-sound) ne fait pas partie de ce
dépôt : sans lui, le réglage du volume de l'interface est indisponible.

Les mises à jour suivantes passent par la section Mise à jour de la page Système : voir
[Mises à jour](mise-a-jour.md).

## Passer un lapin de pynab à nabz

Pour un lapin qui tourne avec pynab, le passage se fait **pièce par pièce**, chacune avec son
retour en arrière, pour qu'on puisse vérifier à chaque étape que tout marche. La marche à suivre
détaillée, avec les commandes, est dans [nabz-rs/README.md](../nabz-rs/README.md), section
« Déployer ». Dans l'ordre :

| Étape | Ce qui change | Retour |
|---|---|---|
| Services | `nabz` remplace les quatorze démons Python (arrêtés, masqués, unités retirées). | Aucun de prévu : les unités Python sont retirées. |
| Matériel | `nabd-rs` remplace nabd. | `systemctl disable --now nabd-rs && systemctl enable --now nabd.socket nabd.service` |
| Démarrage | `nabboot` en Rust (voir [Démarrage](demarrage.md)). | Voir « Déployer ». |
| Commandes vocales | `nabz-kws` et son modèle, facultatifs. | Retirer les fichiers, puis `systemctl restart nabd-rs`. |
| Interface web | `nabweb-rs` remplace Django, avec un mot de passe. | `bascule.sh retour` |
| Wi-Fi | `nabz-wifi` remplace comitup, le lapin connecté. | `bascule.sh retour` |
| Mise à jour | `nabz-upgrade` et la première version signée, à la main. | Voir [nabz-rs/README.md](../nabz-rs/README.md). |

### Les bascules

L'interface web et le Wi-Fi se changent par un script `bascule.sh`, qui vérifie avant d'agir, et
revient en arrière en une commande :

- **Interface web** (`nabz-rs/nabweb-rs/bascule.sh`) : `mot-de-passe` (choisir le mot de passe :
  la bascule refuse de se faire sans lui), `verifier`, `installer`, `etat`, `retour`. Django reste
  installé pendant l'observation. Voir
  [nabz-rs/nabweb-rs/README.md](../nabz-rs/nabweb-rs/README.md), « Bascule (phase 4) ».
- **Wi-Fi** (`/opt/nabz/share/nabz-wifi/bascule.sh` une fois posé par une version) : `etat`,
  `verifier`, `activer`, `retour`. Voir [Wi-Fi](wifi.md).

### Retirer Python

Une fois tout validé, `retrait-python.sh` retire Python, Django, leurs unités et leur
environnement, ainsi que tout `/opt/pynab`. Il se trouve dans le dossier déballé de l'archive
d'une version (et dans `nabz-rs/paquet/` du dépôt). En root :

```sh
./retrait-python.sh          # dit ce qu'il va supprimer, puis demande confirmation
./retrait-python.sh --oui    # sans demander
```

Il refuse de faire quoi que ce soit si nabz n'est pas installé et actif, si une mise à jour est
en cours, si la base n'a pas été reprise par nabz (`nabweb-rs migrate`), si le serveur web ne
sert pas encore l'interface de nabz, ou s'il reste une donnée dans `/opt/pynab` (un dossier pas
encore déménagé, ou un lien à la place d'un dossier de données : à ranger à la main). Il signale
les fichiers de `/etc` qui citent encore `/opt/pynab`, sans refuser. La première mise à jour faite depuis la 0.1.3
ou antérieure déménage les sons, les chorégraphies, les tags retenus, les épisodes des podcasts
et NabBlockly dans `/opt/nabz/donnees` (voir
[Mises à jour](mise-a-jour.md#le-déménagement-des-données)) : elle doit donc avoir été faite
avant.

Il garde :

- les données (`/opt/nabz/donnees`, NabBlockly compris) et l'unité de NabBlockly ;
- la base de données, la clé et le mot de passe de l'interface ;
- tout ce dont nabz-wifi se sert, et `comitup-callback.sh` (seul dans `/opt/pynab`) tant que
  comitup est installé ou que `/etc/nabz-wifi.conf` l'appelle.

Il n'y a pas de retour arrière par ce script : pour revenir à pynab, il faudrait le réinstaller
(branche `python` du dépôt). C'est pourquoi il ne se lance qu'à la main, une fois tout vérifié.

### La base de données

Un lapin installé par pynab laisse sa base ouverte à tous les utilisateurs du système (accès
« trust »). Une fois Python retiré, on peut la restreindre aux seuls programmes de nabz (accès
« peer »), comme sur un lapin neuf. La marche à suivre est dans
[nabz-rs/README.md](../nabz-rs/README.md), « PostgreSQL : de « trust » à « peer » sur un lapin
existant ».
