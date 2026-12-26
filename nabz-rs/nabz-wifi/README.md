[English](README.en.md) · **Français**

# nabz-wifi : le Wi-Fi du lapin, à la place de comitup

> **Attention.** Si ce programme se trompe, le lapin devient injoignable. La bascule se fait
> le lapin **connecté** au Wi-Fi, et rien ne doit couper cette connexion : `bascule.sh` refuse
> de basculer un lapin qui n'est pas client Wi-Fi. Avant le premier essai, lisez
> [Dépannage](#dépannage) et gardez à portée de main un ordinateur sous Linux (ou une clé
> live) qui lit les cartes SD.

## Ce que ça fait

`nabz-wifi` remplace [comitup](https://github.com/davesteele/comitup) (1.47, Python, 18 Mo
de mémoire en permanence) pour ce qui sert au lapin, avec un seul périphérique Wi-Fi
(`wlan0`) qui sert tour à tour de client et de point d'accès. Il passe par NetworkManager, sur
D-Bus (zbus, sans libdbus), avec l'API de NetworkManager 1.30 (Raspbian 11). Chaque appel à
D-Bus est borné à 25 s : un NetworkManager figé donne une erreur, pas un blocage. Sans
périphérique Wi-Fi dans NetworkManager (lapin émulé par qemu, `wlan0` apparu tard), il le dit
dans le journal, de nouveau toutes les 10 min, et regarde de nouveau toutes les 5 s, sans
s'arrêter : systemd ne le relance pas en boucle, et une mise à jour ne revient pas en arrière
pour cela. Le service est alors actif sans rien gérer : `nabz-wifi check` dit tout de suite
pourquoi. Une erreur de NetworkManager l'arrête toujours.

1. **Connecté** comme client Wi-Fi : il surveille (état du périphérique toutes les 15 s).
2. **Pas connecté** (au démarrage, ou connexion perdue) : il laisse 30 s à NetworkManager pour
   se reconnecter tout seul, puis cherche les réseaux visibles et essaie les connexions Wi-Fi
   connues de NetworkManager dont le réseau est en vue (et les réseaux cachés), la plus
   récemment utilisée d'abord, 45 s au plus chacune. Si la recherche est refusée par le
   pilote, toutes les connexions connues sont essayées.
3. **Point d'accès** `Nabaztag-<nnn>` si rien ne marche : sans mot de passe comme comitup (voir
   [Sécurité](#sécurité)), à l'adresse fixe 10.41.0.1/24 (`ipv4.method manual`). Comme
   comitup, nabz-wifi lance **son propre dnsmasq** (`/usr/sbin/dnsmasq --keep-in-foreground`,
   configuration, baux et pid dans `/run/nabz-wifi/`) : DHCP de 10.41.0.100 à 10.41.0.150, et
   toute requête DNS renvoie l'adresse du lapin. dnsmasq est un processus enfant, relancé s'il
   meurt, arrêté à la sortie du point d'accès et avec le service. Pas de mode partagé de
   NetworkManager : la version 1.30 a besoin d'`iptables` pour lui, et le lapin n'a que `nft`.
   nginx est arrêté et le **portail** prend le port 80 de 10.41.0.1.
4. **Portail** (français ou anglais selon le navigateur ; anglais pour toute autre langue) : les réseaux vus avant l'ouverture
   du point d'accès, avec leur force, un mot de passe, « Connecter », et la saisie d'un réseau
   caché. Les adresses de détection des téléphones (Android `generate_204`, Apple
   `hotspot-detect.html`, Windows `connecttest.txt`…) et toute autre adresse sont redirigées
   vers le portail : le téléphone l'ouvre tout seul. « Actualiser la liste » relance une
   recherche (une toutes les 30 s au plus) ; si le pilote la refuse en mode point d'accès, la
   liste d'avant reste et la page le dit.
5. Après « Connecter » : la page « Le lapin essaie de se connecter… », puis le point d'accès
   est remplacé par la connexion du réseau choisi, **en mémoire** : la connexion connue de ce
   réseau (la plus récente), avec le nouveau mot de passe, ou à défaut une nouvelle :
   - succès : elle est enregistrée (connexion automatique), nginx est relancé, nez vert ;
   - échec (mot de passe refusé, réseau introuvable, pas d'adresse, erreur de
     NetworkManager…) : la connexion connue est remise telle qu'elle était (la nouvelle est
     supprimée), le point d'accès revient, et le portail affiche la raison quand le téléphone
     s'y reconnecte.
6. En point d'accès, nabz-wifi regarde le périphérique toutes les 10 s : si NetworkManager
   s'est reconnecté tout seul, il quitte le point d'accès ; si le point d'accès est tombé, il
   le relance (ou réessaie les réseaux connus). Les réseaux connus sont réessayés après
   5 minutes si personne n'a utilisé le portail depuis 2 minutes, et après 15 minutes dans
   tous les cas : le point d'accès disparaît alors une minute environ (la box revient après
   une coupure de courant).

À chaque étape, ce que faisait `comitup-callback.sh`, sans script ni `nc` :

| Étape | Effet |
|---|---|
| `HOTSPOT` (point d'accès) | nabblockly arrêté s'il est activé ; nez rouge (`nabd/rouge.chor`) |
| `CONNECTING` (essais) | nez orange (`nabd/orange.chor`) |
| `CONNECTED` | SIGUSR1 à nabz s'il tourne (il relit ses réglages), nabblockly démarré s'il est activé ; nez vert (`nabd/vert.chor`) |

Le nez passe par le protocole de nabd (paquet `command` sur `127.0.0.1:10543`) ; la connexion
reste ouverte jusqu'à la réponse de nabd, qui ignore les commandes des connexions fermées. Un
script de rappel externe reste possible (`external_callback`), appelé avec les mêmes arguments
`HOTSPOT`, `CONNECTING`, `CONNECTED`, sous le propriétaire du fichier, comme le faisait
comitup ; il est refusé si lui ou son dossier est modifiable par d'autres que son
propriétaire.

## Sécurité

Le point d'accès est **sans mot de passe**, comme avec comitup : c'est ce qui permet de
configurer un lapin neuf avec n'importe quel téléphone. Cela a deux conséquences.

- **La clé Wi-Fi tapée sur le portail passe en clair par radio.** Quelqu'un à portée, pendant
  que vous la tapez, peut la lire.
- **Quelqu'un à portée peut détourner le lapin.** Il lui suffit de le priver de la box (en
  brouillant le Wi-Fi, ou pendant une coupure de courant), d'attendre le point d'accès, puis de
  lui faire rejoindre son propre réseau sur le portail. Le lapin garde ensuite ce réseau
  (connexion enregistrée) et s'y reconnecte au démarrage.

La parade : un mot de passe au point d'accès, `ap_password` dans `/etc/nabz-wifi.conf`
(WPA2, 8 à 63 caractères ASCII), puis `systemctl restart nabz-wifi`. Notez-le sous le lapin :
sans lui, plus de portail. Le reste est borné : le portail n'écoute que sur 10.41.0.1, 16
connexions au plus, 10 s pour les en-têtes, 4 Kio de formulaire ; les noms de réseaux, qui
viennent de l'extérieur, sont échappés dans les pages ; le mot de passe n'est jamais
journalisé ; une connexion existante n'est modifiée par le portail qu'après un essai réussi
avec le nouveau mot de passe.

## Pourquoi un service résident

`nabz-wifi.service` tourne en permanence. L'autre voie (sortir une fois connecté, et
surveiller par les signaux de NetworkManager) demande un second mécanisme pour relancer le
programme quand la connexion tombe (script de NetworkManager-dispatcher, unité à
déclenchement) : deux morceaux au lieu d'un, et un cas de plus où le lapin resterait sans
point d'accès. Le service résident est léger : un seul fil, une connexion D-Bus, deux appels
d'état toutes les 15 s (les réglages ne sont relus que si la connexion active change), aucun
abonnement aux signaux hors des activations ; le portail ne tourne qu'en mode point d'accès.
Binaire ARMv6 statique strippé : 2,4 Mo environ.

## Différences avec comitup

- Le point d'accès est une connexion **en mémoire** (`nabz-wifi-ap`, jamais écrite sur
  disque) au lieu d'une connexion enregistrée ; dnsmasq est un enfant suivi par nabz-wifi au
  lieu d'un démon détaché retrouvé par son fichier pid. La seule connexion que nabz-wifi
  supprime est la sienne, avec celle du portail qui vient d'échouer (ou qu'un arrêt de
  nabz-wifi a interrompue). Il ne supprime jamais une connexion existante.
- Un réseau déjà connu, donné sur le portail, met à jour sa connexion (la plus récente s'il
  y en a plusieurs) au lieu d'en créer une seconde : nouveau mot de passe, le reste gardé
  (nom, adresses, connexion automatique ; « caché » aussi, car un réseau tapé à la main
  était peut-être seulement hors de portée à la recherche). Le changement reste en mémoire
  jusqu'au succès, puis il est enregistré ; en cas d'échec, ou d'arrêt de nabz-wifi au
  milieu, la connexion est remise telle qu'elle était, mot de passe compris. Un mot de passe
  faux tapé sur le portail ne peut donc pas abîmer la connexion qui marchait. Si son mot de
  passe ne peut pas être relu (gardé par un agent), elle n'est pas touchée : une nouvelle
  connexion est créée à part, nommée `<réseau> (nabz-wifi)`.
- Seuls les réseaux connus **en vue** sont essayés (et les cachés) : sans la box, le point
  d'accès s'ouvre plus vite.
- Un essai trop long n'est pas annulé (`DeactivateConnection`) : pour NetworkManager 1.30,
  c'est une demande de l'utilisateur, qui bloque ensuite la connexion automatique de ce réseau
  (« blocking autoconnect … by user request »). L'essai suivant, ou le point d'accès, le
  remplace.
- Le réessai depuis le point d'accès attend que personne n'utilise le portail (au plus
  15 minutes) ; comitup comptait les stations avec `iw`, que nabz-wifi n'utilise pas.
- Un seul nom mDNS en plus, `nabaztag.local` (depuis la 1.9.1, `src/alias.rs`) : comitup
  publiait `Nabaztag-664.local` et un service `_Nabaztag._tcp` par avahi. Le nom d'hôte
  (`nabaztag-664.local`) reste publié par avahi-daemon lui-même. nabz-wifi demande à Avahi, par
  D-Bus, l'adresse IPv4 du Wi-Fi sous `nabaztag.local`, sans enregistrement inverse, et la suit
  quand elle change (toutes les 30 s) ; si une autre machine a déjà le nom (un deuxième
  lapin), elle le garde, et nabz-wifi le redemande 5 minutes plus tard. Rien n'est publié si le
  nom d'hôte est déjà `nabaztag`.
- Le service web est toujours `nginx.service` (la clé `web_service` est ignorée). Pas de bouton
  « Locate », pas de mode à deux périphériques (`router`), pas de « nuke », pas de copie de
  `/boot/comitup.conf`.
- Le script de rappel externe n'est pas configuré par défaut : nabz-wifi fait déjà ce que
  faisait `comitup-callback.sh`.

## Configuration

`/etc/nabz-wifi.conf` (ou le fichier de `NABZ_WIFI_CONF`), même syntaxe que
`/etc/comitup.conf` (`clé: valeur`) ; voir [nabz-wifi.conf](nabz-wifi.conf). Défauts :
`ap_name: Nabaztag-<nnn>`, pas de mot de passe ni de script. Dans `ap_name`, `<n>`, `<nn>`,
`<nnn>` et `<nnnn>` prennent les 1 à 4 premiers chiffres de l'identifiant du lapin,
`<hostname>` le nom d'hôte. L'identifiant est dans `/var/lib/nabz/wifi.json` ; au premier
démarrage, nabz-wifi le reprend de `/var/lib/comitup/comitup.json` s'il existe (même nom de
point d'accès), sinon il en tire un au hasard.

`nabz-wifi check` affiche la configuration, l'identifiant et son origine, le point d'accès,
dnsmasq, l'état du Wi-Fi, les connexions connues et les réseaux visibles, sans rien changer ;
il sort avec 0 seulement si le lapin est client Wi-Fi.

`nabz-wifi hostname` affiche le nom du lapin, `nabaztag-<nnn>` (les trois premiers chiffres de
l'identifiant, tiré et enregistré s'il n'existe pas encore) : le premier démarrage de l'image
le donne au système, pour que le portail, l'interface et la voix disent le même nom.

`nabz-wifi hand-over` (en root, lancé par l'unité ponctuelle `nabweb-hand-over.service`, bouton
« Confier ce lapin… » de la page Système) sert à confier le lapin à quelqu'un d'autre. Dans
l'ordre :

1. le verrou des mises à jour (`/run/nabz-upgrade.lock`) ; pris par une mise à jour, une
   restauration ou une sauvegarde : code 75, rien d'oublié ;
2. 3 s de pause, pour que la réponse de l'interface arrive au navigateur avant que le Wi-Fi
   tombe ;
3. la lecture des anciens fichiers Wi-Fi, que nabz ne lit pas mais qui gardent les mots de passe
   en clair : `/etc/wpa_supplicant/wpa_supplicant.conf` et `wpa_supplicant-wlan0.conf` (laissés
   par une installation de pynab sur Raspberry Pi OS ; leurs blocs `network={…}` et `cred={…}`
   seront retirés), `/boot/dietpi-wifi.txt` et `/var/lib/dietpi/dietpi-wifi.db` (DietPi ; leurs
   valeurs `aWIFI_SSID[N]`, `aWIFI_KEY[N]`, `aWIFI_IDENTITY[N]` et `aWIFI_PASSWORD[N]` seront
   vidées, `''`, la ligne gardée) ; un fichier illisible (un lien symbolique…) arrête tout ;
4. la suppression de tous les profils Wi-Fi de NetworkManager (client, ad hoc, mesh, avec ou
   sans SSID), sauf notre point d'accès ; jamais l'Ethernet ;
5. le remplacement des fichiers : nouveau contenu écrit à côté, synchronisé, puis renommé ; le
   reste de chaque fichier est gardé, son propriétaire et ses droits aussi quand le système de
   fichiers le permet (sur la partition FAT de `/boot`, le nouveau fichier reste à root en
   `0600`, avec un avertissement dans le journal) ;
6. l'extinction par nabd (lumières magenta, oreilles baissées, puis tout s'éteint), ou par
   `systemctl poweroff` si nabd ne répond pas.

Tout échec laisse le lapin allumé (code 1, la raison dans le journal). Si un profil de
NetworkManager reste, les fichiers ne sont pas touchés ; si un fichier ne peut être réécrit, les
précédents le sont déjà, et les réseaux de NetworkManager sont oubliés. Sans périphérique Wi-Fi
(Ethernet, qemu), il marche de même. Au démarrage suivant, sans réseau connu, le point d'accès
s'ouvre au bout de 30 s environ.

`nabz-wifi access-point` affiche en JSON le nom du point d'accès et s'il a un mot de passe
(`{"name": "Nabaztag-664", "password": false}`), sans rien changer : la page Système le dit
avant la cession, par sudo (la configuration est à root).

## Installation, bascule et retour

Compiler (`./build.sh` dans `nabz-rs/`), puis copier depuis le serveur dans `/root/nabz-wifi/`
du lapin (réservé à root : pas `/tmp`, où un autre compte pourrait changer les fichiers),
avec leurs empreintes : voir [Déployer à la main](../../docs/dev/deployer-a-la-main.md#nabz-wifi),
`F_WIFI`. Puis, en root dans `/root/nabz-wifi/`, le lapin **connecté** au Wi-Fi :

```sh
./bascule.sh etat        # qui gère le Wi-Fi
./bascule.sh verifier    # nabz-wifi check : ne change rien
./bascule.sh installer   # comitup désactivé (pas désinstallé), nabz-wifi activé
```

`installer` vérifie les empreintes (`SHA256SUMS`) avant tout, installe
`/opt/nabz/bin/nabz-wifi`, la configuration si elle n'existe pas (mode 600 : elle peut contenir
`ap_password`), vérifie (refus si le lapin n'est pas client Wi-Fi, sauf `FORCER=1`), installe
l'unité dans `/etc/systemd/system` et le script lui-même dans
`/opt/nabz/share/nabz-wifi/bascule.sh`, arrête et désactive comitup (qui laisse le réseau tel
quel), puis active et (re)démarre nabz-wifi, qui trouve la connexion active et ne fait que la
surveiller. Une nouvelle version s'installe de la même façon.

### Avec le paquet de nabz

Une version de nabz (`nabz-upgrade`, page Mise à jour, ou `install.sh`) contient nabz-wifi :
binaire, unité, `/opt/nabz/share/nabz-wifi/bascule.sh`, et `/etc/nabz-wifi.conf` posée en 600
seulement si elle n'existe pas (jamais écrasée). La mise à jour **ne bascule jamais** d'elle-même :
sous comitup, elle ne fait que poser les fichiers ; si nabz-wifi est déjà activé, elle le
redémarre en dernier et le compte dans son contrôle (voir
[Publier une version](../../docs/dev/publier.md#nabz-wifi-et-la-mise-à-jour)). La bascule d'un lapin
à jour se fait alors sans copier de fichiers, le lapin **connecté** au Wi-Fi :

```sh
/opt/nabz/share/nabz-wifi/bascule.sh activer   # même vérification qu'installer, puis la bascule
```

Un lapin neuf (`install.sh`) a nabz-wifi activé d'emblée, sans comitup.

### Retour à comitup

Retour à comitup, en une commande, sans les fichiers de la bascule :

```sh
/opt/nabz/share/nabz-wifi/bascule.sh retour
```

Il arrête nabz-wifi (portail et dnsmasq arrêtés, nginx relancé, son point d'accès fermé s'il
était ouvert) et réactive comitup, qui reprend la connexion active sans la couper.

### Durcissement de l'unité, à valider sur le lapin

`nabz-wifi.service` tourne en root avec `ProtectSystem=strict` (écriture dans
`/var/lib/nabz` et `/run/nabz-wifi` seulement ; NetworkManager écrit lui-même ses
connexions), `NoNewPrivileges`, `PrivateTmp`, `ProtectHome`, `ProtectKernelTunables`,
`ProtectKernelModules`, `ProtectControlGroups`, `LockPersonality`,
`SystemCallArchitectures=native`, `RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6 AF_NETLINK
AF_PACKET`, `LimitNOFILE=256`, `MemoryMax=32M`. dnsmasq hérite de tout cela. Il démarre en root
et passe ensuite sous son utilisateur à lui, comme avec comitup, qui gardait ses baux dans un
dossier de root (`/var/lib/comitup`) : dnsmasq ouvre son fichier de baux avant de changer
d'utilisateur. À vérifier sur le lapin :

- `systemd-analyze security nabz-wifi` ;
- en point d'accès, `pgrep -a dnsmasq` (un seul, enfant de nabz-wifi), et
  `/run/nabz-wifi/dnsmasq.leases` qui se remplit quand un téléphone se connecte ;
- `journalctl -u nabz-wifi -b` sans erreur de droits ;
- `journalctl -u NetworkManager -b | grep -i "blocking autoconnect"` : rien pour les
  connexions connues.

## Tests

- `./build.sh test -p nabz-wifi --target x86_64-unknown-linux-gnu`, sans matériel :
  - machine à états, avec de faux NetworkManager et lapin, en temps virtuel : connexion
    perdue, essais, point d'accès, identifiants reçus, succès, échec, NetworkManager figé ou en
    erreur, arrêt pendant une transition, point d'accès perdu, dnsmasq mort, réessais ;
  - portail : pages fr/en, adresses de détection, formulaire, échappement des noms, limites
    du serveur ;
  - nom du point d'accès, identifiant de comitup, paquets de nabd, configuration de dnsmasq,
    réglages des connexions NetworkManager.
- `nabz-wifi/test-bascule.sh` : la bascule et le retour, à blanc, dans Docker (faux systemctl).
- Le binaire de test ARMv6 passe aussi sous `qemu-arm -cpu arm1176`.

## Dépannage

**Le lapin est injoignable.** Partez de la couleur de son nez, **3 minutes au moins après
l'allumage** (démarrage du système, 30 s pour NetworkManager, recherche, 45 s par réseau
connu essayé).

- **Rouge** : le point d'accès est ouvert. Depuis un téléphone, rejoignez le réseau
  `Nabaztag-<nnn>` : le portail s'ouvre (sinon, allez sur `http://10.41.0.1/`) ; choisissez
  le réseau et tapez son mot de passe. Pendant les réessais (toutes les 5 à 15 minutes), le
  point d'accès disparaît une minute environ : attendez qu'il revienne.
- **Orange** : le lapin essaie les réseaux connus. Attendez 2 minutes : vert, ou rouge.
- **Vert, mais injoignable** : le lapin est connecté. Cherchez son adresse IP sur la box
  (liste des appareils), essayez `http://nabaztag.local/`, ou redémarrez-le (débranchez-le,
  rebranchez-le).
- **Rien ne marche** : la carte SD, ci-dessous.

**Par la carte SD**, depuis un ordinateur sous Linux (ou une clé live) : elle apparaît en
`/media/<utilisateur>/rootfs` (à adapter, avec `lsblk` au besoin) ; les fichiers sont à root,
d'où `sudo`.

```sh
R=/media/<utilisateur>/rootfs
```

- Revenir à comitup :

  ```sh
  ls $R/lib/systemd/system/comitup.service       # comitup est bien installé
  sudo rm $R/etc/systemd/system/multi-user.target.wants/nabz-wifi.service
  sudo ln -s /lib/systemd/system/comitup.service \
    $R/etc/systemd/system/multi-user.target.wants/comitup.service
  ```

  La cible du lien s'écrit sans `/media/…` : le lien est lu par le lapin à son démarrage,
  quand sa carte est montée en `/`.
- Ou écrire une connexion NetworkManager à la main (`NomDuReseau`, `MotDePasse` à adapter) :

  ```sh
  F=$R/etc/NetworkManager/system-connections/Maison.nmconnection
  sudo tee $F >/dev/null <<'FIN'
  [connection]
  id=Maison
  type=wifi
  autoconnect=true

  [wifi]
  mode=infrastructure
  ssid=NomDuReseau

  [wifi-security]
  key-mgmt=wpa-psk
  psk=MotDePasse

  [ipv4]
  method=auto

  [ipv6]
  method=auto
  FIN
  sudo chown root:root $F
  sudo chmod 600 $F                                 # sinon NetworkManager l'ignore
  ```

**Avec un clavier et un écran** sur le lapin : `nmcli device wifi connect NomDuReseau password
MotDePasse`, ou `/opt/nabz/share/nabz-wifi/bascule.sh retour`.

**Journal** : `journalctl -u nabz-wifi -b`. Pour plus de détails (états du périphérique
pendant les essais) :

```sh
sudo systemctl edit nabz-wifi          # ajouter les deux lignes suivantes
# [Service]
# Environment=RUST_LOG=nabz_wifi=debug
sudo systemctl restart nabz-wifi
```
