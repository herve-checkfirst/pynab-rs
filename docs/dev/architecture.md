[English](../en/dev/architecture.md) · **Français**

# Architecture

Les programmes du lapin, qui parle à qui, où sont les données, et qui tourne en root. Chaque
affirmation renvoie au fichier qui la fixe : en cas de doute, c'est le fichier qui a raison.

[Retour au sommaire](README.md)

## Vue d'ensemble

```text
navigateur ──HTTP :80──▶ nginx ──/run/nabweb.sock──▶ nabweb-rs ──sudo──▶ outils root
                           │                          │    │             (systemctl, nabz-upgrade…)
                           │ /applis/<nom>/           │    └──SIGUSR1──▶ nabz
                           ▼                          │                   │
                  application tierce                  │ réglages          │ réglages
                           │                          ▼                   ▼
                           │                   ┌─────────────────────────────┐
                           │                   │   PostgreSQL (base pynab)   │
                           │                   └─────────────────────────────┘
                           │ /run/nabd-applis.sock
                           ▼
                    ┌─────────────┐ ◀──TCP 127.0.0.1:10543── nabz, nabweb-rs, nabz-wifi,
                    │   nabd-rs   │                          NabBlockly, nabzctl
                    └─────────────┘
                     matériel : LED, oreilles, bouton, son, lecteur NFC, micro
                     enfants : arecord et nabz-kws, décodeur du son et curl (nobody)

nabz ──/run/nabz-bt.sock──▶ nabz-bt (Bluetooth)
nabz ──D-Bus──▶ bluetoothd et BlueALSA de l'enceinte (root, seulement allumée)
nabz ──/run/nabz/aide-distance──▶ nabz-aide-distance (root, liste fermée)
nabz ──HTTP(S)──▶ webhook des automatisations (jamais le lapin)
nginx ──/api/command──▶ /run/nabz/automatisations.sock ──▶ nabz (jeton)
```

nabd-rs lit aussi la langue du lapin dans PostgreSQL. Chaque flèche est décrite plus bas.

## Les processus

| Programme | Unité | Utilisateur | Rôle |
|---|---|---|---|
| `nabd-rs` | `nabd-rs.service` | root | Le matériel et le [protocole nabd](../../PROTOCOL.md). |
| `nabd-rs boot` | `nabboot.service`, `nabboot.shutdown` | root | Les LED au démarrage et à l'arrêt, le choix du pilote du lecteur NFC. |
| `nabz-kws` | aucune (enfant de nabd-rs) | celui de nabd-rs | La reconnaissance des mots-clés, le temps d'une écoute. |
| `nabz` | `nabz.service` | `nabz` | Les vingt-quatre services, dans un processus. |
| `nabweb-rs` | `nabweb.socket`, `nabweb.service` | `nabweb` | L'interface web et le schéma de la base. |
| nginx | `nginx.service` (Debian) | `www-data` | Le port 80 : fichiers statiques, interface, applications tierces. |
| `nabz-wifi` | `nabz-wifi.service` | root | Le Wi-Fi : réseaux connus, sinon point d'accès et portail. |
| `nabz-bt` | `nabz-bt.socket`, `nabz-bt.service` | dynamique (`DynamicUser`) | La présence des téléphones par Bluetooth. |
| `nabz-upgrade` | `nabweb-upgrade.service`, `nabz-upgrade-reprise.service` | root | La mise à jour, et sa reprise au démarrage. |
| `nabzctl` | `nabzctl-reprise.service` (reprise seule) | root | L'administration en ligne de commande. |
| `nabz-aide-distance` (sh) | `nabz-aide-distance.path`, `.service` | root | L'aide à distance : la mise à jour, ou relancer un service, à la demande de nabz. |
| bluetoothd (BlueZ) | `nabz-enceinte-bluetoothd.service` | root | L'enceinte Bluetooth, éteinte par défaut ; sa politique D-Bus, `nabz-enceinte-dbus.conf`. |
| BlueALSA | `nabz-enceinte-bluealsa.service` | root | La musique du téléphone, décodée, pour nabd-rs ; liée à bluetoothd. |
| `enceinte.sh allumer` | `nabz-enceinte-allumer.service` | root | Allume l'enceinte (installe BlueALSA la première fois), par sudo depuis la page Services. |
| NabBlockly | `nabblockly.service` | `nabz` | La programmation par blocs (Erlang), port 8080, arrêtée par défaut. |
| applications tierces | `nabz-appli-<nom>.socket`, `.service` | dynamique | Les programmes ajoutés ([applications tierces](../applications-tierces.md)). |
| PostgreSQL | `postgresql.service` (Debian) | `postgres` | La base `pynab` : les réglages. |

Les unités sont dans le dépôt : `nabz-rs/nabz.service`, `nabz-rs/nabd-rs/*.service`,
`nabz-rs/nabweb-rs/nabweb.{socket,service}` et `nabweb-upgrade.service`,
`nabz-rs/nabz-wifi/nabz-wifi.service`, `nabz-rs/nabz-bt/nabz-bt.{socket,service}`,
`nabz-rs/nabz-bt/nabz-enceinte-*.service`, `nabz-rs/paquet/nabz-upgrade-reprise.service`,
`nabz-rs/paquet/nabz-aide-distance.{path,service}`, `nabz-rs/nabzctl/nabzctl-reprise.service`,
`nabz-rs/image/nabblockly.service`, `nabz-rs/applis/<nom>/`.

### nabd-rs : le matériel

- Écoute sur **TCP 127.0.0.1:10543** (jamais le réseau : `nabclient::ADDRESS`,
  `nabd-rs/src/nabd.rs`) et sur la socket Unix **`/run/nabd-applis.sock`** (0666), par où les
  applications tierces, à qui la boucle locale est fermée, le joignent.
- Root : `/dev/mem` pour les LED, le GPIO, les oreilles, le lecteur NFC, l'arrêt du système
  (`nabd-rs.service`).
- Ses enfants n'ont pas ses droits quand il est root : le décodage du son (`nabd-rs decode`) et
  `curl` (radios, livres audio) tournent en `nobody` (`nabd-rs/src/hw/sound.rs`) ; nabd-rs écrit
  lui-même le cache des livres audio, `/var/cache/nabz/livres/` (`nabd-rs/src/hw/cache.rs`). Les commandes vocales
  lancent `arecord` et `nabz-kws listen` (`nabd-rs/src/voice.rs`).
- Lit la langue du lapin dans PostgreSQL, par la socket locale (`nabd-rs/src/config.rs`).

### nabz : les services

- Se connecte à nabd-rs sur 127.0.0.1:10543 ; les services interactifs (Gourou, livres) et
  Mastodon ouvrent chacun leur propre connexion (`nabz-rs/src/services/interactive.rs`).
- Lit ses réglages dans PostgreSQL (socket `/var/run/postgresql`, rôle `pynab`, base `pynab` :
  `nabz-rs/src/db.rs`), et y écrit ce que ses services tiennent eux-mêmes (dernière relève,
  état de l'accueil…).
- **SIGUSR1** : relit les réglages de tous ses services (`nabz-rs/src/main.rs`). C'est
  nabweb-rs qui l'envoie, après chaque enregistrement.
- Demande à nabz-bt si un téléphone répond, par `/run/nabz-bt.sock` (root:nabz, 0660 :
  `nabz-bt.socket`) ; pour l'enceinte Bluetooth, lui demande aussi de cacher le lapin (`hide`).
- L'enceinte Bluetooth (`nabz-rs/src/speaker`) : connectée au bus système D-Bus (`zbus`,
  politique `nabz-enceinte-dbus.conf`) ; ne parle à BlueZ et à BlueALSA que lorsqu'ils sont là
  (l'enceinte allumée).
- **Adresse des automatisations** (`nabz-rs/src/automations/api.rs`) : nabz écoute sur
  `/run/nabz/automatisations.sock` (`RuntimeDirectory=nabz` de `nabz.service`) ; nginx y passe
  `POST /api/command` sans session de l'interface (`nginx-site.conf`, corps de 4 Kio au plus,
  cookie retiré). La socket est ouverte à tous pour que nginx l'atteigne : nabz n'accepte que
  www-data, root et lui-même (`SO_PEERCRED`), puis vérifie le jeton (son empreinte SHA-256 en
  base), 30 requêtes par minute au plus. Éteinte par défaut.
- **Webhook des automatisations** (`nabz-rs/src/automations/webhook.rs`) : envoie les événements,
  signés (HMAC-SHA256), à l'adresse de la ligne Automatisations ; une machine de la maison est
  permise, le lapin lui-même jamais, par un nom comme par une adresse, sans redirection
  (`nabz-rs/src/http.rs`, `to_the_owner`).
- **Aide à distance** (`nabz-rs/src/commands/remote.rs`) : nabz écrit un seul mot dans
  `/run/nabz/aide-distance` (un tmpfs, jamais sauvegardé) ; `nabz-aide-distance.path` lance
  l'unité root, qui sort la demande du dossier de nabz avant de la lire et la compare à une liste
  fermée (`nabz-rs/paquet/nabz-aide-distance` : `upgrade`, ou relancer nabz, nabd-rs, nabweb,
  nabz-bt). C'est la frontière la plus sensible : nabz lit Internet (Nostr).
- Système en lecture seule sauf ses dossiers (`ReadWritePaths` de `nabz.service`).
- Les anniversaires (`nabz-rs/src/birthdays/`) attendent l'heure du réseau, et la dernière
  chanson faite (`played`, dans `schedule.rs`) n'est gardée qu'en mémoire, pas en base : une
  horloge reculée suivie d'un redémarrage de nabz juste avant l'heure prévue peut faire chanter
  deux fois la même chanson (limite connue).
- Les voix préparées à l'avance (`nabz-rs/src/messages/prepare.rs`, service « voices
  prepared ») : toutes, vœux d'anniversaire, messages programmés et phrases de l'accueil, dans
  un seul dossier, `nabbirthdayd/sounds/nabbirthdayd/voices`, sous un nom tiré du texte et du
  ton (crate `nabvoices`, partagée avec nabweb-rs) ; une voix est prête quand son fichier est
  là, sans table d'état. Un seul travailleur, une demande au serveur de messages à la fois, au
  plus 10 par heure et 30 par jour ; demandes en cours et échecs gardés en mémoire seulement
  (un redémarrage de nabz redemande, une fois, la voix en cours). Le ménage efface les fichiers
  qu'aucun texte ne demande plus, sans regarder l'horloge ni l'inscription.
- Les messages programmés (`nabz-rs/src/scheduled/`, service « scheduled messages », table
  `nabmessagesd_scheduled`) : rien avant l'heure du réseau ; à l'heure, la voix préparée si elle
  est là, sinon un carillon, sans rien demander au réseau ; un message dit est marqué (`said`) et
  jamais redit, même si l'horloge recule ; les lignes d'un jour passé sont effacées, dites ou non.

### nabweb-rs : l'interface

- nginx reçoit le port 80 et passe les requêtes à `/run/nabweb.sock`. La socket appartient à
  `www-data:nabweb`, 0660 : nginx et le groupe nabweb seuls s'y connectent (`nabweb.socket`). La
  première requête démarre `nabweb.service` ; il s'arrête après 15 minutes sans requête
  (`NABWEB_IDLE_EXIT_S=900`).
- Écrit les réglages dans PostgreSQL, puis envoie SIGUSR1 à nabz par
  `sudo systemctl kill --signal=SIGUSR1 --kill-who=main nabz.service`.
- Parle à nabd-rs (127.0.0.1:10543) pour jouer un son ou une chorégraphie, lire ou écrire un
  tag, régler le micro, endormir ou éteindre le lapin.
- **Possède le schéma de la base** : `nabweb-rs migrate` applique les migrations de
  `nabz-rs/nabweb-rs/migrations/` (voir [Écrire un service](ecrire-un-service.md)).
- Ses actions privilégiées passent par sudo, aux commandes figées (voir
  [Modèle de sécurité](securite.md#sudo-les-actions-privilégiées)).
- Les fichiers statiques ne passent pas par lui : nginx les sert depuis
  `/opt/nabz/share/nabweb/static` (`nabz-rs/nabweb-rs/nginx-site.conf`).

### Les autres

- **nabz-wifi** (root, comme comitup qu'il remplace) : NetworkManager par D-Bus, point d'accès
  `Nabaztag-<nnn>` et son portail sur le port 80 (nginx est arrêté en point d'accès), dnsmasq en
  enfant ; la couleur du nez par nabd-rs ; arrête NabBlockly quand le point d'accès s'ouvre et le
  relance au retour s'il était activé (`nabz-rs/nabz-wifi/src/host.rs`). Voir
  [nabz-wifi/README.md](../../nabz-rs/nabz-wifi/README.md).
- **nabz-bt** : démarré par sa socket, sous un utilisateur dynamique avec la seule capacité
  `CAP_NET_RAW` ; `nabz-bt up`, lancé en root juste avant (`ExecStartPre=+`), allume le
  contrôleur. Aucune adresse IP (`IPAddressDeny=any`).
- **nabz-upgrade** (sh, root) : nabweb-rs le démarre par
  `sudo systemctl start --no-block nabweb-upgrade.service` ; au démarrage,
  `nabz-upgrade-reprise.service` remet la sauvegarde d'une mise à jour coupée. Voir
  [Publier une version](publier.md#le-paquet-et-la-mise-à-jour).
- **nabzctl** : en root, à la main ; nabweb-rs lui demande seulement la sauvegarde
  (`sudo /opt/nabz/bin/nabzctl backup -`). `nabzctl-reprise.service` finit au démarrage une
  restauration coupée. Voir [docs/nabzctl.md](../nabzctl.md).
- **NabBlockly** : sous `nabz`, port 8080, joint nabd-rs sur 127.0.0.1:10543 ; sa distribution
  Erlang n'écoute que sur 127.0.0.1 (`ERL_EPMD_ADDRESS`, `nabz-rs/image/nabblockly.service`).
  Arrêté par défaut ; la ligne nabblockly de la page Connexions le démarre par sudo.
- **Applications tierces** : nginx sert leur page sous `/applis/<nom>/` après avoir demandé
  la session à nabweb-rs ; elles joignent nabd-rs par `/run/nabd-applis.sock`. Voir
  [Applications tierces](../applications-tierces.md).

## Qui parle à qui

| De | Vers | Par |
|---|---|---|
| navigateur | nginx | HTTP, port 80 (le portail de nabz-wifi en point d'accès) |
| nginx | nabweb-rs | `/run/nabweb.sock` |
| nginx | application tierce | `/run/nabz-appli-<nom>.sock`, après `/session` de nabweb-rs |
| nabweb-rs, nabz, nabz-wifi, NabBlockly, nabzctl | nabd-rs | TCP 127.0.0.1:10543 ([protocole](../../PROTOCOL.md)) |
| application tierce | nabd-rs | `/run/nabd-applis.sock` |
| nabweb-rs | PostgreSQL | socket `/var/run/postgresql`, rôle `pynab` (écrit les réglages) |
| nabz, nabd-rs | PostgreSQL | même socket (nabz lit et écrit ; nabd-rs lit la langue) |
| nabweb-rs | nabz | SIGUSR1, par `sudo systemctl kill` |
| nabweb-rs | root | sudo, règles de `nabz-rs/nabweb-rs/*.sudoers` |
| nabz | nabz-bt | `/run/nabz-bt.sock` |
| nginx | nabz | `/run/nabz/automatisations.sock` (`POST /api/command`, jeton) |
| nabz | webhook des automatisations | HTTP ou HTTPS, jamais le lapin |
| nabz | bluetoothd, BlueALSA | bus système D-Bus (`nabz-enceinte-dbus.conf`) |
| nabz | `nabz-aide-distance` (root) | le fichier `/run/nabz/aide-distance` |
| nabd-rs | nabz-kws, décodeur, curl | processus enfants |

Depuis un PC, `nabzctl --host` passe par `ssh -W 127.0.0.1:10543` : le port de nabd n'est
jamais ouvert au réseau ([docs/nabzctl.md](../nabzctl.md)).

## Où sont les données

| Chemin | Contenu | Écrit par |
|---|---|---|
| `/opt/nabz/bin/` | Les binaires, `nabz-upgrade` | l'installation |
| `/opt/nabz/share/` | Statiques de l'interface, modèle des commandes vocales (`kws/`), clé publique des versions (`nabz-upgrade/`), `nabz-wifi/`, `nabz-bt/`, `applis/resolv.conf`, `nabz-pilotes` | l'installation |
| `/opt/nabz/applis/<nom>/` | Les applications tierces livrées avec nabz (manifeste et programme) | l'installation |
| `/opt/nabz/VERSION` | La version installée, écrite en dernier | l'installation |
| `/opt/nabz/donnees/` | Le dossier des données : sons et chorégraphies de chaque service (`<service>/sounds`, `<service>/choreographies`), chorégraphies composées (`nabchor/`), tags retenus et leurs noms (`nabtags/`), NabBlockly | l'installation ; nabz et nabweb-rs pour leurs dossiers |
| `/opt/nabz-applis/<nom>/` | Les applications installées depuis une adresse | l'outil `nabweb-appli` (root) |
| `/etc/pynab/secret_key`, `/etc/pynab/nabweb-password` | Clé des sessions, empreinte Argon2 du mot de passe | `nabz-cle-secrete`, `nabweb-password` (root) |
| `/etc/nabz-wifi.conf` | Réglages de nabz-wifi (0600) | l'installation, jamais écrasé |
| `/etc/nabz/upgrade.conf` | Adresse des versions (facultatif) | l'administrateur |
| `/var/lib/nabz/` | Identifiant du lapin (`wifi.json`), canal du micro (`micro.json`), basses et aigus (`tone.json`), témoin et journal de la mise à jour | nabz-wifi, nabd-rs, nabz-upgrade |
| `/var/lib/nabzctl/restoration` | Le témoin d'une restauration en cours (root seul) | nabzctl |
| `/var/backups/nabz-<version>/` | Les deux dernières versions, pour le retour arrière | nabz-upgrade |
| PostgreSQL, base `pynab` | Les réglages de chaque service (`<service>_config`…) | nabweb-rs, nabz |

Les dossiers que nabz écrit sont exactement ses `ReadWritePaths` : messages reçus, voix
préparées, épisodes des podcasts, état de la Garenne (`nabz.service`). La même liste est dans
`installer-paquet.sh` (qui les crée) et dans `WRITTEN_FOLDERS` de nabzctl (qui les sauvegarde,
sauf les voix préparées, refaites d'après leurs textes) ; un test les compare. Jusqu'à la 0.1.3,
les données étaient dans `/opt/pynab` : voir
[docs/mise-a-jour.md](../mise-a-jour.md#le-déménagement-des-données).

## Qui tourne en root

| Root | Pourquoi |
|---|---|
| `nabd-rs`, `nabboot` | Le matériel (`/dev/mem`, GPIO, pilotes), l'arrêt du système. |
| `nabz-wifi` | NetworkManager, systemd, port 80 du portail, dnsmasq. |
| `nabz-upgrade`, `nabzctl` | Poser des fichiers système, arrêter et démarrer les services. |
| `nabz-bt up` | Allumer le contrôleur Bluetooth (le démon, lui, n'a que `CAP_NET_RAW`). |
| `nabz-aide-distance` | La mise à jour et `systemctl try-restart`, sur un mot d'une liste fermée. |
| bluetoothd, BlueALSA, `enceinte.sh` | L'enceinte Bluetooth : la puce, apt au premier allumage, la politique D-Bus. |
| les outils sudo | Une action chacun, sur des mots vérifiés (voir [sécurité](securite.md)). |

Sans root : `nabz` (`nabz`), `nabweb-rs` (`nabweb`), NabBlockly (`nabz`), nginx (`www-data`
pour ses processus de travail), `nabz-bt` et les applications tierces (utilisateurs
dynamiques), les enfants de nabd-rs qui lisent des données venues de l'extérieur (`nobody`).

## Les journaux

Chaque démon de nabz (nabz, nabd-rs, nabweb-rs, nabz-wifi, nabz-bt, les applications de
l'espace de travail) écrit ses lignes par la crate `nablog` (`nablog::init`), sur sa sortie
standard, que systemd envoie au journal : le niveau en tête (« ERROR », « WARN », « INFO »), sans
date (journald date les lignes) ni couleur. Depuis la 1.22, quand la sortie est le journal
(`JOURNAL_STREAM`), chaque ligne commence par sa priorité syslog, à la façon de sd-daemon :
`<3>` une erreur, `<4>` un avertissement, `<6>` une information, `<7>` un détail. journald
l'enlève de la ligne et la range à cette priorité (`SyslogLevelPrefix=`, activé par défaut) :

```sh
journalctl -p warning -u nabz -u nabd-rs   # les avertissements et les erreurs seulement
journalctl -p err -b                       # les erreurs depuis l'allumage
```

Ailleurs (un terminal, un test, un tube), la ligne reste la même, sans ce préfixe, en couleur
dans un terminal.

Un événement tient toujours sur une seule ligne : un retour à la ligne à l'intérieur (un texte
venu d'un serveur, une panique) est écrit `\n`, un retour chariot `\r`. Sans cela, journald
lirait la suite comme une autre ligne, rangée selon son début (`<0>` : une urgence), et
`/journal` pourrait y voir une fausse erreur. Une panique de Rust est écrite comme une erreur
(« ERROR panic: »), puis comme Rust l'écrit, sur la sortie d'erreur, en « info ».

Avant la 1.22, tout arrivait en « info » : `journalctl -p warning` ne voyait pas les erreurs de
nabz. `/journal` ([l'aide à distance](../garenne.md#laide-à-distance)) cherche toujours les mots
« WARN » et « ERROR » en tête de ligne (`nabz-aide-distance`). Ce mot est là quel que soit le
chemin de la ligne, alors que sa priorité reste « info » pour les lignes d'avant la mise à jour
ou d'une sortie qui n'est pas le journal. `/journal` lit aussi la priorité, pour dire le niveau
de ce que systemd écrit d'une unité (« Failed with result… »).

## Les langues du code

Le code, ses commentaires et ses journaux sont en anglais ; la documentation est en français (la
référence) et en anglais, alignées ; les scripts et les unités systemd sont commentés en
français.
