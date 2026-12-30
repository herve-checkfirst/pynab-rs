[English](../en/dev/demarrage.md) · **Français**

# Le temps de démarrage : mesures et optimisations

Ce qui a été fait, version après version, pour que le lapin (un Raspberry Pi Zero W : un seul
cœur ARMv6, 512 Mo, une carte SD) soit prêt plus tôt après son allumage. Pour chaque étape :
ce qui a changé, la mesure qui l'a motivé, et le gain mesuré. Le démarrage vu par le
propriétaire (LED, lecteur NFC) est dans [Le démarrage et l'arrêt](../demarrage.md).

[Retour au sommaire](README.md)

## Mesurer

Toujours **à froid** : couper le courant, le remettre, puis attendre deux minutes que tout soit
lancé. Un `reboot` ne suffit pas : le cache de la carte et l'arrêt propre faussent la mesure.
Ensuite, en root sur le lapin :

```sh
systemd-analyze                                     # noyau + espace utilisateur
systemd-analyze critical-chain nabd-rs.service      # ce qui a retenu nabd-rs
systemd-analyze critical-chain nabz.service         # ce qui a retenu nabz
systemd-analyze blame | head -n 25                  # durée de chaque unité (temps réel)
journalctl -b -o short-monotonic --no-pager |
  grep -E 'nabd ready|nabz started|postgresql@|nabzctl-reprise|Startup finished'
```

- Les instants de `journalctl -o short-monotonic` sont en secondes depuis l'allumage : ce sont
  eux que ce document cite.
- **Lapin prêt** : « nabd ready » (nabd-rs écoute, le lapin réagit au bouton et aux tags) ;
  **nabz prêt** : « nabz started » (les services : horloge, Telegram…).
- `blame` donne le temps réel de chaque unité, pas le processeur qu'elle prend : sur un seul
  cœur, une unité lente est souvent une unité qui attend son tour. Seul `critical-chain` dit ce
  qui retient vraiment un service.
- Le processeur pris par une unité : `systemctl show -p CPUUsageNSec UNITÉ`.

## Les étapes

### pynab, puis nabd-rs et nabz (novembre 2026)

pynab démarrait une dizaine de démons Python (nabd, un par service, l'interface Django). nabd-rs
(nabd en Rust) puis nabz (tous les services dans un seul processus Rust) les ont remplacés : des
binaires statiques, un seul fil d'exécution par programme (tokio `current_thread`), compilés pour
la taille (`opt-level="s"`, LTO). Aucune mesure chiffrée du démarrage n'a été gardée de cette
époque.

### Réglages à la main (2026-12-15)

Mesurés sur le lapin, avant d'entrer dans le paquet :

- **ifupdown-pre** : DietPi lui fait attendre `udevadm settle` (tous les périphériques), alors
  qu'ifupdown ne gère aucune interface (c'est NetworkManager). Une surcharge (`zz-nabz.conf`)
  remet la règle de Debian : **−5 s**.
- **PostgreSQL sans `After=network.target`** : PostgreSQL n'écoute que la boucle locale et sa
  socket, il n'a pas à attendre le réseau. Un drop-in ne peut pas retirer un `After=` : une copie
  de l'unité de Debian sans cette ligne. **nabd prêt : 58,7 → 46,9 s**.

### 1.9.3 (2026-12-19)

Ces deux réglages entrent dans le paquet (`installer-paquet.sh`, donc aussi l'image), avec :

- **nginx sans `network-online.target`** : l'unité de Trixie attendait le réseau (6,1 s sur le
  lapin), alors que le site écoute toutes les adresses et passe tout à des sockets Unix. Même
  copie de l'unité que pour PostgreSQL (`copie_sans_reseau`).
- **`nabzctl recover` en un seul psql** : `nabzctl-reprise.service` passe à chaque démarrage, avant
  les services (10,8 s sur un Pi Zero W) ; il lançait quatre psql, il n'en lance plus qu'un.
- **dpkg-db-backup et logrotate** ne sont plus rattrapés au démarrage après une coupure
  (`Persistent=false`), mais un quart d'heure après.
- **nabd** laisse une minute au Wi-Fi avant d'allumer la LED du problème de réseau.

Mesuré sur un Pi Zero W avec les deux premiers réglages : **nabd prêt : 68,1 → 59,9 s**.

### 1.10.0 (netplan)

Le NetworkManager de Raspberry Pi lançait `netplan generate` (Python, 10,7 s) puis
`systemctl daemon-reload` (5,2 s) à chaque démarrage, alors que nabz n'a aucun fichier netplan.
Le paquet détourne `/usr/sbin/netplan` vers un script qui rend la main tout de suite sans
fichier `.yaml`. Essayé sur un lapin : **démarrage de 58,7 à 46,1 s**.

### 1.14.1 (issue #26)

nabz-wifi envoie SIGUSR1 à nabz quand le Wi-Fi se connecte. Tant que nabz n'avait pas posé son
gestionnaire, plusieurs secondes après son lancement sur un Pi Zero, ce signal le tuait, et
systemd le relançait. L'unité le fait maintenant ignorer jusque-là. En 1.14.0, nabz était tué à
44,9 s, relancé à 53,0 s, prêt à 53,9 s ; en 1.16.3, il est prêt à 51,7 s, sans relance :
**nabz prêt : environ 54 → 52 s**.

### 1.17.0

Étude du démarrage de la 1.14.0 puis mesure de la 1.16.3 (voir les résultats plus bas). Le
constat : de `basic.target` (24,9 s) au lancement de nabd-rs (44,8 s), tout le démarrage
attendait PostgreSQL puis la reprise de nabzctl, et presque tout ce temps venait de scripts en
Perl de Debian. Mesuré ensuite sur un lapin mis à jour de la 1.16.3 à la 1.17.0, à froid :
**nabz prêt à 41,0 s au lieu de 51,7 s** (−10,7 s), nabd prêt à 31,6 s, ses réglages lus à 37,6 s,
le bot Telegram prêt à 46,7 s au lieu de 52,8 s. Le total de `systemd-analyze` monte (57,2 s) :
il attend `graphical.target`, que retient le réseau (NetworkManager et son attente), ce qui ne
retarde plus le lapin.

- **PostgreSQL démarré sans `pg_ctlcluster`.** PostgreSQL prenait 14 à 15 s, mais d'après son
  propre journal, il est prêt en **0,4 s** : `pg_ctlcluster` (Perl, modules de
  postgresql-common) passait 10,1 s avant de le lancer et 3,7 s après. Le binaire de Debian sait
  dire « prêt » à systemd. Le générateur systemd du paquet
  ([`nabz-postgresql-generator`](../../nabz-rs/paquet/nabz-postgresql-generator), dans
  `/etc/systemd/system-generators`) surcharge, à chaque démarrage et à chaque `daemon-reload`,
  l'instance de chaque cluster démarré automatiquement : `Type=notify`, le binaire `postgres` de
  sa version, arrêt « fast » (SIGINT), rechargement par SIGHUP, et aucun délai de démarrage,
  comme l'unité de Debian (`TimeoutStartSec=infinity`) : « prêt » n'arrive qu'à la fin de la
  récupération, quand PostgreSQL rejoue son journal après une coupure.
  - Un générateur plutôt qu'une surcharge écrite une fois pour toutes : la liste des clusters
    est relue à chaque démarrage, comme le fait celui de Debian. Un changement de version
    (`pg_upgradecluster`, mise à jour de Debian), un cluster arrêté, recréé ou ajouté sont
    suivis sans rien refaire. Rien n'est écrit dans `/etc`.
  - Un cluster qui n'est pas tel que `pg_createcluster` le fait (options dans `pg_ctl.conf` ou
    `environment`, `stats_temp_directory` de PostgreSQL 14 et avant, binaire sans libsystemd,
    données à root, un des réglages lus redéfini dans `conf.d` ou un autre fichier inclus…)
    reste à `pg_ctlcluster`.
  - `pg_ctlcluster 17 main stop|start|restart`, en root, passe par systemctl : rien ne change.
    Le journal de PostgreSQL va dans `journalctl -u postgresql@17-main`, plus dans
    `/var/log/postgresql` (rien dans nabz ne le lisait).
  - Retour arrière : le générateur ne dépend d'aucun fichier de nabz. Le retour arrière fait par
    le `nabz-upgrade` d'une 1.16.3 le laisse en place, et il continue de marcher seul ; celui
    d'une 1.17.0 ou après le retire. Pour revenir à `pg_ctlcluster` : supprimer le fichier,
    `systemctl daemon-reload`.
  - Gain attendu : **environ −13 s**, plus le processeur libéré pour NetworkManager et nginx.
- **nabzctl appelle le vrai psql.** `/usr/bin/psql` est le pg_wrapper de Debian, en Perl :
  1 442 ms pour `psql --version`, contre 93 ms pour `/usr/lib/postgresql/17/bin/psql`. La
  reprise de nabzctl, une seule requête, prenait 3,1 s en 1.14.0 et 5,3 s en 1.16.3. nabzctl
  prend le psql de la version la plus récente de PostgreSQL (celui que choisirait le wrapper),
  `psql` sinon, et vise le serveur de nabz, nabd-rs et nabweb-rs (la socket de Debian, port
  5432) ; pg_dump reste celui du wrapper, qui suit la version du serveur. Gain attendu :
  **2,5 à 4,5 s**, sur le chemin de nabz.
- **nabd-rs n'attend plus PostgreSQL.** Ni `After=postgresql.service`, ni la reprise de
  nabzctl avant lui. nabd-rs démarre déjà avec ses réglages par défaut (français, battement
  violet) et les relit après 1 s, puis 2, 4, 8, et ensuite toutes les 10 s jusqu'à ce que
  PostgreSQL réponde (au plus 10 s après lui) ; il le dit au journal (« setting read »). Une
  reprise à faire (après une coupure pendant une restauration, rarement) l'arrête puis le relance
  elle-même. À l'arrêt, l'ordre ne compte pas : nabd-rs ne fait que lire la base. Gain attendu :
  **nabd prêt environ 15 s plus tôt**, juste après nabboot.
  Il démarrait alors avant les pilotes du lapin (1.17.0 : la carte son à 32,2 s, nabd-rs à
  29,9 s, plus de lecteur de tags) ; depuis la 1.17.1, il attend ce qu'annoncent les overlays
  du device tree (carte son, oreilles, `/dev/nfc0` ou `/dev/rfid0`) avant d'ouvrir le matériel
  et de lire le modèle (`wait_for_drivers`, nabd-rs/src/hw/mod.rs) ; les LED s'allument avant.
  Un pilote qui ne vient jamais est attendu tant que le système tourne depuis moins de 90 s, puis
  nabd-rs part sans lui ; s'il redémarre ensuite (mise à jour, restauration), il ne l'attend plus
  du tout. nabboot fait le même pari d'ordre (il cherche `/dev/nfc0` ou `/dev/rfid0` avant que
  leur pilote soit chargé) : sans effet quand config.txt est juste, car l'overlay de la puce
  trouvée est déjà actif et rien ne change.
- **nabz n'attend plus le réseau** (`network-online.target`). Le réseau manque de toute façon
  quand le Wi-Fi est coupé ou au premier démarrage (point d'accès de nabz-wifi) : chaque service
  qui en a besoin réessaie seul, l'horloge attend sa synchronisation. Essayé sans réseau
  (`test-systemd.sh`) : aucun service ne tombe. Gain attendu : quelques secondes (l'attente de
  NetworkManager-wait-online, 8,4 s en 1.16.3, ne retient plus nabz).
- **Un processus de PostgreSQL en moins** : `max_logical_replication_workers = 0` dans
  `postgresql-nabz.conf` (le lapin ne fait aucune réplication ; 1,5 Mo). Posé par `install.sh`,
  donc sur un lapin neuf ou une image 1.17.0 ; le paquet ne touche pas aux réglages de
  PostgreSQL d'un lapin existant : sur un lapin mis à jour, le fichier se repose à la main
  ([Déployer à la main](deployer-a-la-main.md#postgresql--réglages-pour-le-pi-zero)), sinon ce
  processus reste.
- **`/boot/firmware` monté à la demande** (image ; **retiré en 1.17.1** : l'image Zero W de la
  1.17.0 ne démarrait pas sur un vrai lapin, et c'était le seul changement qui touchait l'ordre de
  démarrage de nabboot) : `x-systemd.automount` dans le `fstab`.
  `local-fs.target`, donc tout le démarrage, attendait ce montage : le périphérique (udev,
  occupé à charger le Wi-Fi, le Bluetooth et le son, le crée tard), puis le fsck de la partition
  FAT (1,1 s, gardé). La racine était prête à 14,2 s, ce montage fini à 21,3 s. Le premier accès
  est celui de nabboot (`RequiresMountsFor=/boot/firmware`), qui attend le montage ; DietPi,
  nabz-pilotes, les crochets du noyau et `activer-bluetooth.sh` la trouvent ensuite montée, ou la
  font monter en la lisant. Le périphérique a 5 minutes pour apparaître
  (`x-systemd.device-timeout=5min`, 90 s par défaut) : sous qemu, au premier démarrage,
  l'agrandissement de la racine par DietPi retarde udev de plus de 90 s, et le montage, donc
  nabboot, échouait au lieu d'attendre. Gain attendu : **jusqu'à 4 s**.
- **Ce qui prend le processeur au mauvais moment** :
  - `dietpi-motd.service` (la bannière SSH de DietPi) : 1,55 s de processeur à 44,4 s en 1.14.0
    (3,4 s de temps réel en 1.16.3), quand nabd-rs et nabz démarrent. Désactivé dans l'image ;
    sur les autres lapins, le paquet le passe à la priorité la plus basse (`Nice=19`, une
    surcharge que le retour arrière retire).
  - `epmd.service` (Erlang, pour NabBlockly, arrêté par défaut) : désactivé dans l'image, sa
    socket (sur 127.0.0.1) le lance quand NabBlockly en a besoin. Pas sur les lapins déjà
    installés : selon la façon dont NabBlockly y a été posé, sa socket n'est peut-être pas
    activée, et un epmd lancé par Erlang lui-même écouterait sur toutes les adresses.
- **Les `MemoryMax=` retirés des unités de nabz.** Sur un Pi Zero W, le microprogramme ajoute
  `cgroup_disable=memory` à la ligne de commande du noyau (avant `root=`, pas dans
  `cmdline.txt`) : `/sys/fs/cgroup/cgroup.controllers` ne donne que `cpu io pids`. Les plafonds
  de mémoire de nabz, nabd-rs, nabweb, nabz-wifi, nabz-bt, de l'enceinte et des applications
  tierces étaient ignorés en silence, alors que la documentation les présentait comme une
  protection. Ils sont retirés partout, le contrat des applications tierces compris (un
  `MemoryMax=` dans l'unité d'une application reste permis, sans effet sur un Pi Zero W).
  `TasksMax=` marche (contrôleur `pids`) et reste. Ce qui protège vraiment la mémoire : les
  tailles bornées dans le code (réponses HTTP, archives) et, pour le décodeur des sons de
  nabd-rs, sa limite d'espace d'adressage (`RLIMIT_AS`, 48 Mo). Ils sont retirés aussi pour le
  Zero 2 W, sans mesure : si son microprogramme n'ajoutait pas ce paramètre, rien n'y
  plafonnerait plus la mémoire non plus (un choix : le même contrat pour tous les lapins).

- **La carte SD lue par morceaux de 1 Mo** (1.17.2) : `read_ahead_kb` de `mmcblk0` passe de 128 Ko
  à 1 Mo (`paquet/udev-nabz-lecture-anticipee.rules`). Le démarrage attend surtout la carte, pas
  le processeur : 155 Mo lus, en 4 373 lectures de 36 Ko en moyenne (2,4 Mo/s), la carte occupée
  65 s sur les 115 premières secondes (`/sys/block/mmcblk0/stat`) ; `nabzctl recover`, 0,25 s au
  repos, y prenait 10 s. La plupart des fichiers lus le sont en entier (mesuré avec `mincore` juste
  après un démarrage) : bibliothèques 37 Mo, nos binaires 30 Mo, autres programmes 13 Mo,
  PostgreSQL 11 Mo. Mesuré : démarrage 52,5 → 48,3 s, nabz lancé 2,5 s plus tôt, réseau en ligne
  4,3 s plus tôt (une mesure).
- **La vérification du noyau disponible au plus bas** (1.17.2) : après l'`apt-get update` que DietPi
  lance juste après le démarrage (`CONFIG_CHECK_APT_UPDATES=1`), `nabz-systeme noter` (apt-cache,
  environ une minute de processeur et 62 Mo) tourne en `nice -n 19 ionice -c 3`.

## Les résultats

Démarrages à froid (coupure de courant) d'un Pi Zero W sous DietPi Trixie, en secondes depuis
l'allumage.

| Version (date de la mesure) | Démarrage (`systemd-analyze`) | PostgreSQL | nabzctl-reprise | nabd-rs lancé | nabd prêt | nabz prêt |
|---|---|---|---|---|---|---|
| 1.14.0 (2026-12-27) | 4,0 + 42,5 = 46,5 s | 14,2 s | 3,1 s | 44,8 s | 46,0 s | 53,9 s (tué par SIGUSR1, relancé) |
| 1.16.3 (2026-12-29) | 4,04 + 47,55 = 51,59 s | 15,06 s | 5,27 s | 48,2 s | non relevé | 51,7 s |
| 1.17.0 (2026-12-29, lapin mis à jour) | 4,05 + 53,15 = 57,20 s | 7,49 s | 2,1 s | 29,9 s | 31,6 s | 41,0 s |
| 1.17.1 (2026-12-30, lapin mis à jour) | 4,06 + 48,39 = 52,46 s | 6,15 s | 4,73 s | 28,2 s | 30,9 s (pilotes attendus 0,86 s) | 38,4 s |

En 1.16.3, `blame` donnait aussi : le périphérique de la racine 12,96 s, NetworkManager 8,6 s,
NetworkManager-wait-online 8,4 s, dietpi-preboot 4,6 s, nginx 4,5 s, dietpi-motd 3,4 s,
tagtagtag-mixerd 2,95 s, avahi-daemon 2,9 s, nabboot 2,9 s. Mémoire juste après : 58 Mo
utilisés sur 474, swap vide.

En 1.17.1, le total de `systemd-analyze` attend NetworkManager (14,2 s, puis wait-online 7 s : le
réseau vers 51 s), plus nos services. Le chemin critique (`critical-chain`, temps comptés depuis
le lancement de systemd, à 4,1 s) : la partition de démarrage n'a son périphérique qu'à 19,7 s
après l'allumage, faute d'udev plus tôt ; `basic.target` à 24,8 s. Le processeur, à 1 GHz tout du
long (`initial_turbo=20`, ondemand), est saturé : de petites unités prennent 1 à 2,5 s chacune
(kmod-static-nodes 2,45 s, les modprobe@ 2,2 à 2,3 s, fake-hwclock-load 2,4 s), et systemd-udevd
a pris 7,3 s de processeur. Le bot Telegram est prêt à 47 s, sans réseau encore : il réessaie seul.
Mémoire juste après : 59 Mo utilisés.

## Écarté, et pourquoi

- **Des priorités de processeur pendant le démarrage** (`StartupCPUWeight=`, essayé en 1.17.1) :
  le réseau et nabd-rs en haut, nginx, avahi, DietPi et nos services secondaires en bas. Le réseau
  arrivait 8 s plus tôt, mais nabz 9 s plus tard ; tout notre chemin en haut, pire partout. Le
  processeur n'est pas le goulot : la carte SD l'est, et ces poids n'y changent rien.
- **La mémoire des démons Rust** : 15 Mo de mémoire réelle (PSS) à eux cinq, moins de 2 Mo de
  mémoire anonyme, 400 Mo libres. Un autre allocateur, moins de fils dans nabd-rs ou un autre
  profil de compilation ne gagneraient que des Ko, au prix d'une dépendance ou de code.
- **`shared_buffers` de 16 à 8 Mo** : 8 Mo dont personne n'a besoin.
- **`ssl = off`, `jit = off`** dans PostgreSQL : coût nul ou négligeable, et un écart avec Debian
  sans gain mesurable.
- **postgresql.service** (`/bin/true`, 0,9 s sous charge) : s'en passer demanderait de viser
  `postgresql@17-main` dans nos unités, donc la version ; sans `pg_ctlcluster`, le processeur
  est libre et ce coût fond.
- **La CMA de 64 Mo** : le cache la réutilise ; la réduire touche au son et au Wi-Fi pour rien.
- **Le fichier d'échange de 1,5 Go** (swappiness 1) : jamais utilisé, il sert de filet pendant les
  mises à jour ; zram n'apporterait rien.
- **journald** (persistant, 40 Mo au plus) : bien réglé, hors du chemin critique.
- **keyboard-setup, console-setup, systemd-binfmt** (2,5 s, 0,7 s, 1,4 s de temps réel, en
  parallèle, hors du chemin critique) : les masquer gênerait le jour où l'on branche un écran.
- **Retirer le fsck de `/boot/firmware`** (1,1 s) : `config.txt` y est, et le lapin est souvent
  débranché.
- **`gpu_mem`** : déjà au minimum (16).
- **Les greffons de NetworkManager** : les charger coûte quelques dizaines de ms.
- **avahi-daemon et tagtagtag-mixerd** (environ 2,9 s chacun dans `blame` en 1.16.3) : aucune unité
  de nabz ne les attend, ils ne sont pas sur le chemin de nabd-rs ni de nabz. Rien n'est coupé
  sans preuve qu'ils prennent du processeur au mauvais moment (`CPUUsageNSec`, à relever).

## Pistes restantes

- **dietpi-preboot** (4,6 s, avant `network-pre.target`, donc avant NetworkManager) : le sortir du
  chemin du Wi-Fi demanderait une copie de l'unité de DietPi, mise à jour à part. À remesurer après
  la 1.17.0, le processeur étant moins chargé à ce moment.
- **Les 3 s de systemd avant la première tâche** (de 4,8 à 7,8 s : 13 générateurs, 313 unités
  lues sur la carte) : cause à établir par un démarrage avec `systemd.log_level=debug` dans
  `cmdline.txt`, puis `journalctl -b -o short-monotonic | grep -i generator` (retirer le
  paramètre ensuite).
- **nabz-upgrade-reprise** (1,5 s avant `sockets.target`, donc avant tous les services) : à
  chronométrer commande par commande ; rien à faire si le gain est sous 0,5 s.
- **NetworkManager** (8,6 s) : à regarder entre « NetworkManager (version) is starting » et
  « startup complete » (`journalctl -b -u NetworkManager -o short-monotonic`).
