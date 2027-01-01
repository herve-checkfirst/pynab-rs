[English](en/nabzctl.md) · **Français**

# nabzctl : le lapin en ligne de commande

`nabzctl` administre le lapin depuis un terminal : son état, ses oreilles et ses LED, les
paquets du [protocole de nabd](../PROTOCOL.md), les services de nabz et leurs journaux, le volume,
la sauvegarde et la restauration. Il remplace les scripts utiles de
[pynab_cli](https://github.com/f-laurens/pynab_cli), écrits pour pynab. Livré avec nabz (à partir
de la 1.2.0) : `/opt/nabz/bin/nabzctl`, et la commande `nabzctl` pour root et sudo
(`/usr/local/sbin/nabzctl`).

[Retour au sommaire](README.md)

## En bref

```
sudo nabzctl state                  # l'état du lapin
sudo nabzctl ears 5 10              # les oreilles en 5 et 10
sudo nabzctl send surprise.json     # un fichier de paquets
sudo nabzctl services restart       # redémarrer les services de nabz
sudo nabzctl backup /root/lapin.tar.gz
sudo nabzctl restore /root/lapin.tar.gz
nabzctl --help                      # toutes les commandes (aide en anglais)
```

Sous l'utilisateur `dietpi` sans sudo, le programme est `/opt/nabz/bin/nabzctl` : les commandes
du lapin (état, oreilles…) marchent, celles d'administration demandent root. Code de sortie : 0
si tout s'est bien passé, 1 en cas d'échec, 2 pour une commande mal écrite, 75 (`EX_TEMPFAIL`)
quand une mise à jour, une restauration ou une sauvegarde tient déjà le verrou (à réessayer plus
tard).

En SSH direct sur le lapin (`ssh root@lapin nabzctl …`), Dropbear ne met pas `/usr/local/sbin`
dans le PATH : la commande `nabzctl` n'y est pas trouvée. Utiliser `/usr/local/sbin/nabzctl`,
`sudo nabzctl` ou une session interactive.

## De pynab_cli à nabzctl

| pynab_cli | nabzctl | Ce que ça fait |
|---|---|---|
| `nabaztag` (sans option), `nabaztag -g` | `nabzctl state` | L'état du lapin, et ce que nabd en dit (paquet `gestalt` : connexions, durée de marche, matériel, oreilles). |
| `nabaztag … HÔTE` | `nabzctl --host HÔTE …` | Le lapin d'un autre ordinateur, par SSH (voir plus bas). |
| `nabaztag -m` | `nabzctl monitor` | Affiche les événements (commandes vocales, bouton, oreilles, tags NFC) jusqu'à Ctrl+C. |
| `nabaztag -e`, `nabaztag -l` | `nabzctl test ears`, `nabzctl test leds` | Le test des oreilles ou des LED. |
| `nabaztag -s`, `nabaztag -w` | `nabzctl sleep`, `nabzctl wakeup` | Endort ou réveille le lapin. |
| `nabaztag -p G.D`, `nabaztag -r` | `nabzctl ears G D`, `nabzctl ears --random` | Les oreilles à une position (0 à 16, refusé au-delà) ou au hasard. |
| `nabaztag -c FICHIER` | `nabzctl send FICHIER` | Envoie un fichier de paquets et affiche les réponses. |
| `nabaztag -c reboot.json`, `nabaztag -c shutdown.json` | `nabzctl reboot`, `nabzctl shutdown` | Redémarre ou éteint le lapin, après confirmation (ou `--yes`). |
| `pynab` (sans option), `pynab -status`, `-start`, `-stop`, `-restart` | `nabzctl services status`, `start`, `stop`, `restart` | Les services de nabz. |
| `pynab -log N` | `nabzctl logs [SERVICE] [-n N] [-f]` | Leurs journaux (journalctl). |
| `backup_pynab_db` | `nabzctl backup FICHIER` | Sauvegarde la base, les dossiers écrits par les services et les réglages. |
| `restore_pynab_db` | `nabzctl restore FICHIER` | Restaure une sauvegarde de nabzctl, ou un dump de `backup_pynab_db`. |

Nouveau : `nabzctl volume [NIVEAU]` lit ou règle le volume du haut-parleur, comme la page
Lapin.

Nouveau aussi, pour un lapin simulé (`nabd-rs run --simulated`, refusé par un vrai lapin) :
`nabzctl sim button ACTION…` appuie sur le bouton (`down`), le relâche (`up`) ou clique dessus
(`click`), une action après l'autre (`click click` est un double clic) ; `nabzctl sim ear
left|right POSITION` tourne une oreille à la main (0 à 16), le lapin cherchant ensuite sa
position ; `nabzctl sim tag UID [--tech st25tb|iso14443a_t2t]` pose un tag sur le nez (un ST25TB
par défaut, `--tech t2t` pour une étiquette NFC), tel qu'il a été retiré la dernière fois (écrit
entre-temps par `rfid_write`), vierge la première fois, et `nabzctl sim tag --remove` le retire ;
`nabzctl sim gesture GESTE` fait un geste de l'accéléromètre (`tilt_left`, `tilt_right`,
`tilt_forward`, `tilt_back`, `tap` ou `double_tap`). Ce que reçoivent les services se voit dans
`nabzctl monitor` (paquets `sim` de
[PROTOCOL.md](../PROTOCOL.md#paquets-sim)).

Sans équivalent, volontairement :

- `pynab -public` (ouvrir le port 10543 au réseau) : le protocole de nabd n'a aucune
  authentification ; n'importe quel appareil du réseau pourrait faire parler le lapin, l'éteindre
  ou écrire ses tags. Pour piloter le lapin depuis un autre ordinateur, voir
  [Depuis un autre ordinateur](#depuis-un-autre-ordinateur).
- `pynab -local` : nabd n'écoute jamais que sur 127.0.0.1, rien à refermer.
- `pynab -enable`, `-disable` : `systemctl enable|disable` fait la même chose, service par
  service.
- `tagtagtag-sound` : il lit et règle les bornes basse et haute du volume (`-m`, `-M`) dans le
  fichier de réglages du démon du mixer, et corrige le micro (`-p`). nabzctl n'écrit pas ce
  fichier (voir [Le volume](#le-volume)) ; le micro se règle sur la page [Micro](micro.md).
- les outils de développement de pynab (Django, Python, traductions, tests) et le lapin virtuel
  Docker (`nabaztag -v`) : sans objet sous nabz.

Remplacés ailleurs : `upgrade_pynab` par la section [Mise à jour](mise-a-jour.md) de la page
Système,
`install_pynab` par [l'installation de nabz](installation.md), `migrate_pynab_models` par
`nabweb-rs migrate` (lancé par la mise à jour et par `nabzctl restore`) ;
`rebuild_pynab_drivers` est sans objet : nabz ne touche pas aux pilotes du noyau installés avec
pynab.

## Les commandes du lapin

Elles parlent à nabd (`nabd-rs`), sur le lapin ou depuis un autre ordinateur (`--host`), sans
droits particuliers. `--timeout SECONDES` borne l'attente de chaque réponse, de la demande à la
réponse (30 secondes par défaut ; pour `send`, pas de limite sans l'option).

- **`state`** : une ligne par information de nabd (`state: idle`, `connections: 3`,
  `uptime: …`, `hardware.model: …`, `hardware.left_ear_status: ok`…).
- **`monitor`** : passe en mode `idle` avec les événements `asr/*`, `button`, `ears`, `rfid/*`
  (ceux de pynab_cli), vérifie que nabd l'accepte, et affiche chaque paquet reçu, en JSON, une
  ligne par paquet. Si nabd redémarre, nabzctl se reconnecte, en attendant de plus en plus
  longtemps (1 s, 2 s… jusqu'à 30 s).
- **`test ears|leds`**, **`sleep`**, **`wakeup`** : la réponse de nabd est attendue ; un refus
  (lapin occupé…) est une erreur. `sleep` attend que le lapin s'endorme : s'il joue quelque chose
  de long, augmenter `--timeout`.
- **`ears G D`** : chaque position de 0 à 16 (refus au-delà, sans rien envoyer) ;
  **`ears --random`** : deux positions au hasard. Contrairement à pynab_cli, le paquet ne demande
  pas d'événement `ears_event` : les services (le mariage d'oreilles par Mastodon) ne le prennent
  pas pour un mouvement fait à la main.
- **`send FICHIER`** : un paquet JSON par ligne, comme les fichiers `json/*.json` de pynab_cli,
  acceptés tels quels (`FICHIER` ou `FICHIER.json`). Tout le fichier est vérifié avant d'envoyer
  quoi que ce soit : une ligne fautive est nommée et rien ne part. Les paquets partent à la suite
  pendant que nabzctl lit ce que nabd envoie ; il attend la réponse de chaque paquet qui a un
  `request_id` et affiche tout. Si nabzctl s'arrête avant (`--timeout` dépassé, nabd parti),
  nabd abandonne ce qui lui restait à jouer pour lui. Le bilan va sur la sortie d'erreur ; le
  code de sortie vaut 1 si une réponse signale un échec (`"status": "error"` ou `"failure"`) ou
  si une réponse manque.
- **`reboot`**, **`shutdown`** : demandent confirmation (`--yes` pour s'en passer ; sans terminal,
  `--yes` est obligatoire). Le paquet `shutdown` de nabd : LED magenta, oreilles baissées, puis
  arrêt. Un lapin éteint ne repart qu'en le rebranchant.

## L'administration

`services`, `logs`, `volume`, `backup`, `restore` et `recover` tournent **sur le lapin, en root**
(`sudo nabzctl …`) ; sinon nabzctl refuse en le disant. Depuis un autre ordinateur :
`ssh -t lapin sudo nabzctl …`.

### Les services

Dans leur ordre de démarrage : `nabd-rs` (les autres lui parlent), `nabz-bt` si sa socket est
installée (le Bluetooth de l'[accueil au retour à la maison](accueil.md), à qui `nabz` pose ses
demandes ; sa socket n'est activée qu'une fois le Bluetooth préparé), `nabz`, `nabweb` (sa socket,
qui lance l'interface à la première requête), `nabblockly` si son unité est installée, les
[applications tierces](applications-tierces.md) (leur socket), et `nabz-wifi` en dernier, comme
`nabz-upgrade` le redémarre, si son unité est installée. nabz-wifi est installé par le paquet
mais n'est activé (démarré avec le lapin) qu'une fois la bascule depuis comitup faite : tant
qu'il ne l'est pas, `services start` ne le démarre pas. Jamais les anciennes unités de pynab,
masquées par l'installation.

- **`services status`** : une ligne par unité : son état (`active`, `inactive`, `failed`…) et si
  elle démarre avec le lapin (`enabled`, `disabled`…).
- **`services start`** : démarre ce qui démarre avec le lapin : une application tierce arrêtée
  depuis l'interface le reste.
- **`services stop`** : arrête ce qui tourne (ou démarre), le dernier d'abord, la socket avant
  son service ; essaie chaque unité, puis vérifie que tout s'est arrêté. `nabz-wifi` arrêté
  laisse le réseau tel qu'il est.
- **`services restart`** : arrête ce qui tourne, puis le relance, avec ce qui démarre avec le
  lapin.

### Les journaux

`nabzctl logs` montre les 20 dernières lignes du journal de tous les services, dans l'ordre
ci-dessus ; `nabzctl logs nabz -n 100` les 100 dernières de `nabz` ; `-f` suit les nouvelles
lignes jusqu'à Ctrl+C. Le nom est celui du service, sans `.service` ni `.socket` (`nabd-rs`,
`nabz-bt`, `nabz`, `nabweb`, `nabblockly`, `nabz-wifi`, `nabz-appli-sudoku`…).

### Le volume

`nabzctl volume` affiche le volume du haut-parleur (0 à 100), `nabzctl volume 60` le règle (il
tient après un redémarrage), par l'outil `nabz-volume` de tagtagtag-mixerd, comme la page
Lapin. L'outil doit appartenir à root et n'être modifiable que par lui (son dossier aussi),
sinon nabzctl refuse de le lancer.

## Sauvegarde et restauration

### Sauvegarder

```
sudo nabzctl backup /root/lapin-2026-12-07.tar.gz
```

La sauvegarde se fait **services en marche** (`pg_dump` prend un instantané cohérent de la base).
L'archive est écrite en mode 0600 sous un nom provisoire, puis renommée : jamais d'archive à
moitié écrite sous le nom donné, jamais un fichier existant remplacé. Son dossier, et ceux
au-dessus, doivent appartenir à root (`/root`, `/var/backups`), sans quoi un autre utilisateur
pourrait détourner ce que root y écrit. La place libre est vérifiée avant. Ctrl+C, SIGTERM ou une
session SSH fermée arrêtent la sauvegarde proprement (`pg_dump` compris) et retirent ses fichiers
provisoires ; ce qu'une sauvegarde tuée (SIGKILL, coupure de courant) a laissé (`.nabzctl-…`) est
retiré par la suivante. Les téléphones de l'[accueil au retour à la
maison](accueil.md#vie-privée) y vont avec leurs réglages seulement, jamais leur état ni ses
heures : la sauvegarde n'emporte rien des allées et venues ; une restauration oublie aussi tout
état. L'historique de la [pièce](interface-web.md#la-pièce) (table `nabd_climate_reading`) n'y va
pas non plus : il se remplit de nouveau ; ses réglages, si.

> **L'archive contient les secrets du lapin** : la clé et le mot de passe de l'interface, les
> jetons de Telegram, de Mastodon et de MQTT (dans la base), le mot de passe du point d'accès
> Wi-Fi. La garder à l'abri, ne pas la publier.

`sudo nabzctl backup - > FICHIER` écrit la même archive sur la sortie standard (jamais vers un
terminal) : seul le dump de la base passe par le disque, dans un dossier privé de `/var/backups`,
retiré à la fin, y compris si le lecteur s'en va ou si la sauvegarde est annulée (SIGTERM ; seule
une sauvegarde tuée laisse ce dossier : la suivante le retire). Rien n'est écrit sur la sortie standard avant la fin du dump : un refus (place,
base, verrou) la laisse vide. La place libre (taille de la base et 64 Mio) est vérifiée avant le
dump.

Une seule sauvegarde à la fois, et aucune pendant une mise à jour ou une restauration : nabzctl
prend le verrou de `nabz-upgrade` (`/run/nabz-upgrade.lock`), comme `nabzctl restore` ; s'il est
déjà pris, nabzctl sort avec le code 75.

**Depuis l'interface web** : page Système, section Sauvegarde, **Télécharger une sauvegarde…**
(le mot de passe de l'interface est redemandé). nabweb-rs lance `nabzctl backup -` par sudo, avec
une règle aux mots figés (`nabweb.sudoers` : `/opt/nabz/bin/nabzctl backup -`, rien d'autre), et
envoie l'archive au navigateur à mesure qu'elle s'écrit, sous le nom
`nabz-sauvegarde-AAAAMMJJ-HHMM.tar.gz`. Voir [Interface web](interface-web.md).

**Ce qui est sauvegardé** :

- **la base `pynab`** (PostgreSQL) : tous les réglages des services, les comptes Telegram, le
  mariage Mastodon, MQTT, les podcasts suivis, les signets des livres… ;
- **les dossiers écrits par les services** dans `/opt/nabz/donnees`, avec les droits de chaque
  fichier : les chorégraphies enregistrées et leur usage (`nabchor/choreographies/nabchor`,
  `nabchor/etat`), les tags retenus (`nabtags/etat`), la clé Nostr de la
  [Garenne](garenne.md) (`nabwarrend/etat`), les messages reçus et les épisodes des podcasts
  (souvent le plus gros). Le reste du dossier (les sons et chorégraphies des services) vient
  avec nabz ;
- **les réglages** hors de la base : la clé des sessions et le mot de passe de l'interface
  (`/etc/pynab/secret_key`, `/etc/pynab/nabweb-password`), le point d'accès de nabz-wifi
  (`/etc/nabz-wifi.conf`) et l'identifiant du lapin qui le nomme (`/var/lib/nabz/wifi.json`), le
  canal du micro (`/var/lib/nabz/micro.json`) et les basses et aigus (`/var/lib/nabz/tone.json`),
  la source des mises à jour (`/etc/nabz/upgrade.conf`, s'il existe). Une sauvegarde faite avant
  la 1.9.3 n'a pas le micro ni les basses et aigus : sa restauration garde ceux du lapin.

**Sautés et signalés** (`not saved: …`) : un lien symbolique, un lien dur, un tube, une socket
ou un périphérique trouvé dans un dossier écrit par les services (jamais suivi : nabz ou nabweb
pourraient sinon faire lire à root un autre fichier), un nom qui n'est pas en UTF-8, un dossier
à plus de 16 niveaux. Un réglage qui serait un lien fait échouer la sauvegarde.

**Pas sauvegardés** : le volume (gardé par le démon du mixer), les réseaux Wi-Fi
connus (enregistrés par NetworkManager), le fuseau horaire du système, NabBlockly (une
application à part, avec ses propres données), le programme lui-même (la mise à jour le remet),
les voix préparées à l'avance (`nabbirthdayd/sounds/nabbirthdayd/voices` : vœux, messages
programmés, phrases de l'accueil), que nabz refait d'après leurs textes, gardés dans la base
(sans serveur de messages, le lapin les prépare de nouveau lui-même, la nuit : quelques minutes
chacune). La restauration d'une sauvegarde faite par une version plus ancienne, qui les
contient, les remet ; sinon elle laisse celles du lapin. La voix Piper du lapin (`voix-piper`,
1.23.0) non plus : elle se retélécharge, et la restauration laisse celle du lapin (une archive
qui en contient une est refusée).

### Restaurer

Sans SSH, la page Système le fait aussi (section Sauvegarde, **Restaurer une sauvegarde…**,
depuis la 1.9.3 : voir [Interface web](interface-web.md)). En SSH :

```
sudo nabzctl restore /root/lapin-2026-12-07.tar.gz
```

> **Ne restaurer que ses propres sauvegardes.** Une archive installe la clé des sessions et le
> mot de passe de l'interface (`secret_key`, `nabweb-password`) : qui l'a fabriquée a la main sur
> l'interface web (ses sessions, son mot de passe, donc aussi la réauthentification demandée
> pour les pages sensibles), et le SQL de sa base est exécuté (voir plus bas).

nabzctl demande confirmation (`--yes` pour s'en passer). Le fichier doit appartenir à root et
n'être modifiable que par lui (sinon, le copier d'abord : `sudo install -m 600 FICHIER /root/`).
Ce qui se passe :

1. **Tout est vérifié avant de toucher à quoi que ce soit** : l'archive entière (format, sommes,
   chemins, contenu des réglages, SQL de la base), la place libre. Une restauration ou une mise
   à jour déjà en cours fait refuser.
2. **Une sauvegarde faite par un nabz plus récent que celui du lapin** (ou d'une version qu'on
   ne peut pas comparer, `1.2.0-rc1`…) est refusée : sa base pourrait contenir ce que ce nabz ne
   connaît pas. Mettre nabz à jour d'abord, ou forcer avec `--force`.
3. Les dossiers, les réglages et la base sont préparés **à côté**, services en marche, puis les
   services sont arrêtés (pas `nabz-wifi` : le réseau reste). Un service qui ne s'arrête pas, une
   connexion à la base qui reste, ou Ctrl+C : rien n'a changé, les services sont relancés.
4. **L'échange** : la nouvelle base, puis les dossiers et réglages, prennent la place des
   anciens, puis `nabweb-rs migrate` met la base à jour (une sauvegarde d'un nabz plus ancien).
   **Si quoi que ce soit échoue, tout revient** comme avant. À partir de là, Ctrl+C ou une
   session SSH fermée n'interrompt plus nabzctl : il va au bout.
5. Les services sont relancés (ceux qui tournaient, et ceux qui démarrent avec le lapin),
   nabz-wifi aussi si ses réglages ont changé. **L'ancienne base reste** sous le nom
   `pynab_before_restore`, jusqu'à la restauration suivante ; pour libérer sa place :
   `sudo -u postgres psql -c 'DROP DATABASE pynab_before_restore'`.

Un dossier ou un réglage absent de la sauvegarde reste tel qu'il est sur le lapin.

**Après une coupure de courant** pendant une restauration : au redémarrage, avant les services,
`nabzctl-reprise.service` (`nabzctl recover`) remet tout comme avant la restauration coupée :
l'ancienne base, les anciens dossiers et réglages. Les services ne repartent jamais sur un
mélange de l'ancien et du nouveau. Il suffit ensuite de relancer la restauration. Sans
redémarrage, `sudo nabzctl recover` fait la même chose, et `nabzctl restore` le fait d'abord.
Une restauration en cours se reconnaît à son témoin, un fichier de root
(`/var/lib/nabzctl/restoration`) dont le jeton est aussi posé en commentaire sur la base :
il faut les deux. Un commentaire seul, que le SQL d'une sauvegarde aurait pu écrire, ne fait
rien supprimer (`recover` le signale).

**Le SQL d'une sauvegarde est exécuté** : ne restaurer que des sauvegardes dont on connaît
l'origine. Il est joué par le propriétaire de la base (`pynab`), jamais par l'administrateur de
PostgreSQL, ni par root ; psql n'y exécute aucune de ses propres commandes (`\!` lancerait un
shell). Un filtre refuse en plus ce qui n'a rien à faire dans une sauvegarde (commandes de psql,
changements de rôle…) : un garde-fou, pas une garantie. Une fois la base chargée, les réglages
que ce SQL aurait pu poser sur les bases de nabz ou sur le rôle `pynab` (lecture seule…) sont
remis à zéro.

### Passer de pynab à nabz en gardant ses réglages

Un dump de la base de pynab fait par `backup_pynab_db` de pynab_cli (un `pg_dump` en SQL de la
base `pynab`) se restaure de la même façon, sur un lapin déjà sous nabz (le décompresser d'abord
s'il est en `.sql.gz`) :

```
sudo install -m 600 /home/dietpi/pynab.db.sql /root/
sudo nabzctl restore /root/pynab.db.sql
```

nabzctl le reconnaît et ne restaure que la base : `nabweb-rs migrate` adopte alors la base de
pynab et y ajoute les tables de nabz. Les dossiers et réglages du lapin ne bougent pas.

Sur un lapin installé par nabz (et non par pynab), la restauration joue le dump en `pynab` sous
l'utilisateur `nabweb` : la règle de `pg_hba.conf` qu'écrit `install.sh` doit citer la base
`pynab_restore` (`local pynab,pynab_restore pynab peer map=nabz`) ; nabzctl le dit sinon.

## Depuis un autre ordinateur

Les commandes du lapin (`state` … `shutdown`) marchent depuis un ordinateur qui a un `nabzctl`
(compilé pour lui, voir [Compilation](compilation.md)) et un accès SSH au lapin :

```
nabzctl --host dietpi@lapin.local state
NABZCTL_HOST=dietpi@lapin.local nabzctl monitor
```

nabzctl lance `ssh -W 127.0.0.1:10543 -- HÔTE` : le serveur SSH du lapin (Dropbear) relie la
connexion à nabd, sans programme sur le lapin ni port ouvert, avec les clés et la configuration
SSH de l'utilisateur. Le nom d'hôte est vérifié (`[utilisateur@]nom`) : ni option, ni commande.
Si Dropbear refuse les redirections (option `-j`), `ssh -t lapin sudo nabzctl state` fait la même
chose depuis le lapin.

## Pour aller plus loin

- [Le protocole de nabd](../PROTOCOL.md) : les paquets que `send` envoie.
- [nabz-rs/README.md](../nabz-rs/README.md#nabzctl) : le format de l'archive, les étapes de la
  restauration en détail, ce qui est essayé et comment.
- `retrait-python.sh` (le retrait du code Python de pynab) demande sa confirmation par `--oui`,
  et non `--yes` comme nabzctl.
