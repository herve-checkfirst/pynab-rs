[English](../en/dev/essai-enceinte-bluetooth.md) · **Français**

# Essai de l'enceinte Bluetooth

Le plan d'essai de la [note de conception](enceinte-bluetooth.md), sur un vrai lapin, pas à pas :
ce qu'il faut lancer, ce qu'il faut regarder, et comment tout défaire. Il dit si l'option
recommandée tient sur un Pi Zero W (mémoire, processeur, coupures du son et du Wi-Fi, accueil)
avant d'écrire le code.

[Retour au sommaire](README.md)

## Ce dont l'essai a besoin

- Le lapin de tous les jours, sous **Raspbian 13 Trixie** (ARMv6 ; l'image de nabz ou DietPi
  Trixie), le Bluetooth préparé (l'image le fait ; sinon `activer-bluetooth.sh`, voir
  [L'accueil](../accueil.md#préparer-le-bluetooth-une-fois)). L'essai se fait sur lui (décision 1
  de la note) : le script est réversible, et `defaire` remet tout comme avant.
- L'accueil réglé avec au moins un téléphone (étape 7).
- Un téléphone pour jouer la musique, un deuxième si possible (iPhone et Android, au mieux).
- Un PC sur le même réseau, avec un gros fichier (100 Mo au moins) pour charger le Wi-Fi.
- SSH en root sur le lapin (`ssh root@nabaztag.local`, ou son adresse, comme `192.0.2.10`).

Le script d'essai, `nabz-rs/nabz-bt/essai-enceinte.sh`, **n'est pas dans le paquet** de nabz. Il
ne change rien au démarrage du lapin : `bluetoothd`, `bluealsa` et `bluealsa-aplay` tournent dans
des unités passagères (`systemd-run`), qu'un redémarrage arrête. Il note ce qu'il ajoute
(paquets, masques, appairages) dans `/var/lib/nabz/essai-enceinte`, pour que `defaire` ne retire
que cela. Le son va **droit à la carte** (`bluealsa-aplay`), sans nabd-rs : pendant que le
téléphone joue, le lapin ne peut rien dire d'autre (c'est l'étape 6).

Depuis le dépôt, sur le PC :

```sh
scp -O nabz-rs/nabz-bt/essai-enceinte.sh root@nabaztag.local:/root/
```

`-O` : l'ancien protocole de `scp` ; le lapin n'a pas de `sftp-server`, que `scp` emploie sinon.

Ses commandes : `preparer`, `demarrer`, `appairer`, `etat`, `mesurer [SECONDES]`, `oublier`,
`arreter`, `defaire`. `mesurer` écrit une ligne toutes les 10 s : l'heure, la mémoire disponible
du lapin, puis pour chaque unité sa mémoire (Mo) et sa part d'un cœur (%) ; les unités suivies
sont celles de l'essai (`aplay`, `bluealsa`, `bluetoothd`), `nabd-rs` et `nabz-bt` ; enfin le
balayage de la puce (`PSCAN` : joignable, `ISCAN` : visible) et le nombre de flux qui jouent. À
la fin : la latence du Wi-Fi vers la box (un ping toutes les 0,5 s) et le nombre de creux de la
carte son (« underrun »). Gardez chaque mesure : `… mesurer 300 | tee /root/mesure-X.txt`.

**Ne collez dans un rapport ni adresse Bluetooth ni nom de téléphone** : le script n'en écrit
pas dans ses mesures ; le journal de `bluetoothd`, peut-être (étape 8).

## 0. La référence, avant tout

```sh
/root/essai-enceinte.sh mesurer 300 | tee /root/mesure-0-repos.txt
```

Puis la même chose **pendant une radio** (un tag, la commande vocale « radio », ou la page
Services) : c'est le coût de la chaîne de nabd-rs (décodeur, graves et aigus, `aplay`), que
l'option recommandée réutilisera (un flux Bluetooth brut coûtera moins à décoder qu'un MP3) :

```sh
/root/essai-enceinte.sh mesurer 300 | tee /root/mesure-0-radio.txt
```

## 1. Installer BlueALSA

Vérifié le 2026-12-27 sur le lapin de Hervé : Raspbian 13 Trixie, `armv6l`, `bluez-alsa-utils`
4.3.1-3 disponible. Une vérification rapide avant d'installer, sans rien changer :

```sh
grep PRETTY_NAME /etc/os-release; uname -m
LC_ALL=C apt-cache policy bluez-alsa-utils | grep Candidate
```

Attendu : `Raspbian GNU/Linux 13 (trixie)`, `armv6l`, `4.3.1-3` (ou plus récent). Puis :

```sh
df -h /
/root/essai-enceinte.sh preparer
df -h /
```

- Le script redit le système et la version candidate, puis masque `bluealsa.service` et
  `bluealsa-aplay.service` **avant** d'installer `bluez-alsa-utils` (sinon le paquet les démarre),
  puis liste les paquets ajoutés et leur taille.
- **À noter** : la liste et la taille ; la place prise (`df`). Si le paquet manquait (un autre
  lapin, un dépôt mal réglé), le script le dit et s'arrête sans rien changer.

## 2. Démarrer l'enceinte, accueil éteint

Dans l'interface, page Services, ligne **Accueil au retour à la maison** : éteignez
l'interrupteur (cela efface les états des téléphones ; ils reviennent en une minute quand on le
rallume). Puis :

```sh
/root/essai-enceinte.sh demarrer
/root/essai-enceinte.sh etat
```

- Attendu : les trois unités `active` ; `hciconfig` montre `UP RUNNING PSCAN` (joignable, pas
  visible) ; `Discoverable: no`, `Pairable: no`.
- **À noter** : la mémoire de chaque unité au repos (`etat`). Si le noyau ne compte pas la
  mémoire par groupe de contrôle (les noyaux de Raspberry Pi coupent souvent ce compteur), le
  script additionne la mémoire résidente des processus de l'unité : c'est dit par un `~` devant
  le chiffre.

## 3. Appairer un téléphone

```sh
/root/essai-enceinte.sh appairer
```

Pendant 2 minutes, sur le téléphone : Réglages, Bluetooth, toucher **Nabaztag** (un autre nom :
`ESSAI_NOM="Lapin du salon" /root/essai-enceinte.sh demarrer`, après `arreter`).

- **À noter** : le téléphone voit-il « Nabaztag » tout de suite ? Demande-t-il quelque chose
  (Android : « Associer ? ») ? Combien de temps l'appairage prend ? Le téléphone le classe-t-il
  en enceinte (icône) ?
- Après la fenêtre, `etat` dit `Discoverable: no` et le nombre de téléphones appairés. Si
  l'appairage échoue, `/run/essai-enceinte/appairage.log` dit pourquoi.

## 4. Écouter, mesurer

Lancez une musique sur le téléphone, à 1 ou 2 mètres du lapin, et pendant ce temps :

```sh
/root/essai-enceinte.sh mesurer 300 | tee /root/mesure-4-musique.txt
```

- **À noter** : le son sort-il, propre ? Des coupures (combien en 5 minutes) ? La part de
  processeur de `bluealsa` et de `aplay`, leur mémoire, la mémoire disponible du lapin ; la
  latence du Wi-Fi comparée à la référence.
- Le volume : les boutons du téléphone changent-ils le volume du lapin ? Le volume du lapin
  (page Lapin) s'applique-t-il ? Puis la même chose avec le volume par AVRCP :
  `/root/essai-enceinte.sh arreter`, puis `ESSAI_BLUEALSA=--a2dp-volume /root/essai-enceinte.sh
  demarrer`, et rejouer.
- Le retard : une vidéo sur le téléphone, le son est-il gênant de retard ?
- Le format du flux : `etat` pendant la musique montre `Format`, `Channels` et `Sampling` (le
  taux, 44 100 ou 48 000 Hz) et le codec choisi ; notez-les, nabd-rs les lira (`decode --raw`).

## 5. Le Wi-Fi qui travaille, la distance

Sur le PC, dans un dossier qui contient un gros fichier (par exemple `gros.bin`) :

```sh
python3 -m http.server 8000
```

Sur le lapin, dans un deuxième terminal SSH, d'abord **sans musique**, puis **avec** :

```sh
curl -o /dev/null -w '%{speed_download} octets/s\n' http://192.0.2.20:8000/gros.bin
```

(en remplaçant l'adresse par celle du PC), pendant qu'un `mesurer 120` tourne dans le premier.

- **À noter** : le débit sans et avec musique ; les coupures du son pendant le téléchargement ;
  la latence du Wi-Fi.
- Puis la musique seule, le téléphone à 5 mètres, puis dans une autre pièce : à partir d'où
  le son hache-t-il ?
- Facultatif : la même chose après `iw wlan0 set power_save off` (revient au redémarrage).

## 6. Les cas limites

| Essai | À noter |
|---|---|
| Pause sur le téléphone, puis lecture | Le son reprend-il ? Combien de temps `etat` montre-t-il le flux « en cours » après la pause ? |
| Le téléphone s'éloigne hors de portée, puis revient | Le téléphone reprend-il sur son haut-parleur ? Se reconnecte-t-il seul au retour, ou faut-il le choisir à la main ? |
| Bluetooth du téléphone éteint puis rallumé | Reconnexion seule ? |
| Un deuxième téléphone (`appairer` de nouveau), les deux jouent | Attendu (décision 4, `--single-audio`) : le premier qui joue s'entend. Le second prend-il la suite quand le premier s'arrête, ou faut-il qu'il relance ? |
| Pendant la musique, page Lapin, **Une humeur** | Attendu : pas de son du lapin (carte occupée) ; `journalctl -u nabd-rs --since -2min` dit pourquoi. |
| Une radio joue, puis le téléphone lance sa musique | Attendu : pas de son du téléphone ; `journalctl -u essai-enceinte-aplay --since -2min`. |
| Un appel sur le téléphone pendant la musique | L'appel reste-t-il sur le téléphone ? La musique reprend-elle après ? |
| `systemctl restart nabd-rs` pendant la musique | La musique continue-t-elle (elle ne passe pas par nabd-rs dans l'essai) ? |

## 7. L'accueil pendant l'enceinte

Musique arrêtée, téléphone toujours connecté, rallumez **l'accueil** dans l'interface et
attendez 2 minutes, puis :

```sh
/root/essai-enceinte.sh etat
```

- Attendu (c'est ce que la conception doit changer) : `PSCAN` a disparu, car `nabz-bt` remet la
  puce injoignable à chaque demande. Le téléphone connecté le reste.
- Rejouez la musique, et `mesurer 300 | tee /root/mesure-7-accueil.txt` : **le son hache-t-il à
  chaque demande de l'accueil** (une par téléphone de la liste et par minute environ) ? Le
  téléphone qui joue est-il bien **À la maison** sur la ligne ?
- Déconnectez le téléphone (dans ses réglages Bluetooth), puis essayez de le reconnecter :
  attendu, il n'y arrive pas tant que `PSCAN` manque. Notez-le.
- Une fenêtre d'appairage (`appairer`) avec l'accueil allumé : reste-t-elle ouverte 2 minutes ?
  (Attendu : non, refermée à la première demande.)

## 8. Le journal et la vie privée

```sh
journalctl -u essai-enceinte-bluetoothd -u essai-enceinte-bluealsa -u essai-enceinte-aplay |
  grep -cE '([0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}'
journalctl -u essai-enceinte-bluetoothd -u essai-enceinte-bluealsa -u essai-enceinte-aplay |
  grep -vE '([0-9A-Fa-f]{2}:){5}' | tail -n 40
```

- **À noter** : combien de lignes contiennent une adresse Bluetooth, et lesquelles (le type de
  message seulement : « connexion », « nouveau flux »…, sans recopier l'adresse) ; le nom des
  téléphones apparaît-il ?

## 9. Redémarrer, puis tout défaire

```sh
reboot
```

Après le redémarrage : les unités de l'essai ont disparu (`/root/essai-enceinte.sh etat`), et
l'accueil marche comme avant (ligne Accueil : les téléphones **À la maison** en une minute
environ). C'est la preuve que l'essai ne touche pas au démarrage.

Pour défaire :

1. Sur chaque téléphone : Bluetooth, **Nabaztag**, **Oublier cet appareil**.
2. Sur le lapin :

   ```sh
   /root/essai-enceinte.sh defaire
   reboot
   ```

   `defaire` oublie les téléphones (après un redémarrage du lapin, `bluetoothd` ne tourne plus :
   `demarrer` d'abord, puis `defaire`), arrête les unités, efface ce qui est apparu dans
   `/var/lib/bluetooth` et `/var/lib/bluealsa` pendant l'essai, retire les paquets ajoutés
   (`apt-get` demande confirmation : vérifiez la liste), démasque les deux unités qu'il avait
   masquées.
3. Après le redémarrage, vérifier :

   ```sh
   dpkg -l bluez-alsa-utils          # plus installé
   ls /etc/systemd/system/ | grep -i bluealsa   # rien
   readlink /etc/systemd/system/bluetooth.service   # /dev/null : toujours masqué
   hciconfig hci0                    # après une demande de l'accueil : UP RUNNING, sans PSCAN ni ISCAN
   rm /root/essai-enceinte.sh /root/mesure-*.txt
   ```

## Les résultats à rapporter

| Mesure | Zero W | Zero 2 W |
|---|---|---|
| Paquets ajoutés, place prise | | |
| Système, version de `bluez-alsa-utils` | Raspbian 13, armv6l, 4.3.1-3 | |
| Mémoire au repos : `bluetoothd`, `bluealsa`, `aplay` (Mo) | | |
| Pendant la musique : processeur de `bluealsa` et `aplay` (%) | | |
| nabd-rs pendant une radio (%, Mo) : la chaîne que l'option recommandée réutilise | | |
| Mémoire disponible du lapin, avant et pendant | | |
| Coupures en 5 min : téléphone à 1 m, à 5 m, autre pièce | | |
| Coupures pendant un téléchargement ; débit du Wi-Fi sans et avec musique | | |
| Latence du Wi-Fi (moyenne, au-delà de 100 ms, de 500 ms) : référence, musique | | |
| Volume : téléphone, lapin, `--a2dp-volume` | | |
| Format du flux : codec, `Format`, `Channels`, `Sampling` | | |
| Accueil : `PSCAN` perdu ? coupures à chaque demande ? téléphone qui joue à la maison ? | | |
| Journal : adresses, noms | À faire (1.15 : en attendant, `LogLevelMax=crit` dans les deux unités) | |
| Cas limites (étape 6) | | |

Avec ces résultats, la conception est tranchée : les décisions sont prises (voir la note), et
[ce qui sera codé après l'essai](enceinte-bluetooth.md#ce-qui-sera-codé-après-lessai) dit ce
que chaque mesure confirme.
