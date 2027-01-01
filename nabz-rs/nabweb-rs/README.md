[English](README.en.md) · **Français**

# nabweb-rs : l'interface web du lapin en Rust

`nabweb-rs` remplace l'interface Django `nabweb` (Django 4.2, Python 3.9, environ 46 Mo en
mémoire, pile en fin de vie) : c'est l'interface du lapin. Django a quitté le dépôt après la
0.1.3 : il n'en reste qu'un instantané figé de la base qu'il créait sur un lapin
(`migrations/reference-pynab.sql`), pour les essais de l'adoption (voir « Schéma de la base »).
La comparaison des pages avec celles de Django (parité) a servi au portage ; elle est retirée
depuis la 0.1.2. Depuis nabz 1.4, les pages sont : Lapin (`/` : état, horloge, voix), Services
(ce qu'il fait de lui-même, par rubriques), Connexions (ses liens avec d'autres systèmes), Tags
NFC, Chorégraphies, Système (mise à jour, état, matériel, accès, sauvegarde, alimentation) et
Aide ; la place de chaque service est dans `src/services.rs`.

La spécification du portage est [INVENTAIRE.md](INVENTAIRE.md) : toutes les routes, gabarits,
balises, appels JavaScript et pièges de l'interface Django (état de Django, gardé tel quel).

## Architecture

| Choix | Décision |
|---|---|
| Serveur | axum 0.8 (HTTP/1 seul), tokio sur un seul fil (le Pi Zero n'a qu'un cœur). |
| Gabarits | askama 0.16, compilés dans le binaire, dans `templates/` : ports des gabarits Django. |
| Base | Le schéma appartient à nabweb-rs : `nabweb-rs migrate` (voir « Schéma de la base »). Sans ORM : tokio-postgres, une connexion ouverte au premier besoin et rouverte si PostgreSQL redémarre. Les singletons de Django (`Config.load()`) sont la ligne `id = 1`, créée avec les valeurs par défaut du modèle, répétées dans le code. |
| Traductions | Les `.po` français, dans `locale/<application>/fr_FR/LC_MESSAGES/` : ceux des applications Django, déplacés ici sans changement, lus **à la compilation** (`build.rs`, `src/po.rs`) et fusionnés comme Django (la première application d'`INSTALLED_APPS` qui traduit gagne), plus `locale/nabweb-rs/fr_FR/LC_MESSAGES/nabweb-rs.po` pour les textes nouveaux. Sans traduction : l'anglais. Langue : celle du lapin (`nabd_config.locale`), comme le middleware de Django. |
| Connexion | Nouvelle (Django n'en avait pas) : mot de passe facultatif (sans lui, l'interface est ouverte, comme avec pynab), empreinte Argon2id dans `/etc/pynab/nabweb-password` (root:nabweb 0640), réglé depuis la page Système ou par `nabweb-rs password`. Session : cookie signé (HMAC-SHA256, clé `/etc/pynab/secret_key` de Django), `HttpOnly`, `SameSite=Strict`, 30 jours, rien sur le serveur ; changer le mot de passe ferme toutes les sessions. |
| CSRF | Jeton dérivé de la session, envoyé comme avec Django (champ `csrfmiddlewaretoken` ou en-tête `X-CSRFToken`, lu dans `<meta name="csrf-token">` par `static/nabweb/nabz/nabz.js`). En plus, toute requête qui modifie (POST, PUT…) dont l'en-tête `Origin` n'est pas l'adresse du lapin est refusée. |
| Fonctionnement | Comme nabweb : utilisateur `nabweb`, socket `/run/nabweb.sock` de `nabweb.socket` (www-data:nabweb 0660 : seuls nginx et le groupe nabweb s'y connectent ; activation `LISTEN_FDS`), arrêt après `NABWEB_IDLE_EXIT_S` secondes sans requête (systemd garde la socket), actions privilégiées par `sudo -n` avec les règles de `nabweb.sudoers` (mêmes commandes ; celle du volume est dans
`nabweb-volume.sudoers`, posée seulement si `/usr/local/sbin/nabz-volume` appartient à root),
demandes à nabd sur `127.0.0.1:10543`, mêmes messages d'erreur que `nabcommon/services.py`. Unité :
`nabweb.service` de ce dossier. |
| Statique | **nginx sert tout `/static/`** (Django ne servait jamais les fichiers statiques sur le lapin). Les fichiers sont dans `static/` de ce dossier (`static/nabweb/`, `static/nabbookd/`, venus de `nabweb/static/` et `nabbookd/static/`), installés dans `/opt/nabz/share/nabweb/static` (`NABWEB_STATIC`) ; site nginx : `nginx-site.conf`. nabweb-rs calcule seulement l'empreinte `?v=` du thème nabz (date de modification, comme la balise `nabz_static`). |
| JSON | Les réponses lues par le JavaScript gardent exactement leurs champs. |
| Services de l'Internet | Météo-France (recherche de lieu), Mastodon, Telegram (`getMe`), serveur de messages : reqwest avec rustls, comme nabz ; réponses lues jusqu'à 256 Kio (`src/http.rs`, comme `nabz-rs/src/http.rs`), aucune redirection suivie, erreurs sans l'URL. Leurs adresses sont des réglages : les tests les remplacent par de faux serveurs. |

Pages sans connexion :

- `/login`, qui n'utilise que des fichiers statiques (servis par nginx) ;
- `/nabz/shutdown` : le webhook du tag NFC « Éteindre », appelé par le lapin lui-même ; il ne
  répond qu'aux requêtes venues de 127.0.0.1 ou ::1 (dernière adresse de `X-Forwarded-For`,
  ajoutée par nginx), et refuse `HEAD` (qui, avec Django, éteignait aussi le lapin) ;
- `/nabmastodond/oauthcb` : le retour de l'instance Mastodon après autorisation. C'est une
  navigation venue d'un autre site : le cookie de session (`SameSite=Strict`) n'est pas
  envoyé. La page vérifie à la place le paramètre OAuth `state`, signé par nabweb-rs quand il
  a lancé la connexion ;
- `/session` (GET) : la question de nginx avant de servir une application tierce
  (`auth_request`, toujours en GET : l'application vérifie elle-même l'origine de ses
  modifications) ; 204 et la langue du lapin (en-tête `X-Nabz-Locale`) si la requête porte une
  session, 401 sinon. Voir « Applications tierces » ci-dessous.

Sans mot de passe enregistré (fichier absent ou vide), l'interface est ouverte, comme avec
pynab : toute requête reçoit une session sans connexion. Le mot de passe est facultatif ; il se
choisit ou se retire sur la page Système (voir ci-dessous). Si le fichier existe mais ne se lit
pas, aucune page n'est servie.

### Changer le mot de passe

Une fois connecté, page Système, section Accès, **Mot de passe de l'interface**
(`POST /system-info/password` ; jusqu'à nabz 1.3, sur l'accueil, avec la langue) : mot de passe
actuel, puis deux fois le nouveau (de 8 à 1024 caractères), et **Changer le mot de passe** ;
sans nouveau mot de passe ni confirmation, le mot de passe reste (le mot de passe actuel seul,
que le navigateur peut remplir, est ignoré). Les refus (mot de passe actuel faux, confirmation
différente, trop court ou trop long) s'affichent au-dessus du formulaire ; un mot de passe
actuel faux retient les essais suivants une seconde, comme la connexion. Deux changements en
même temps passent l'un après l'autre : le second vérifie son mot de passe actuel contre le
nouveau. Le changement ferme toutes les sessions : la page de
connexion s'ouvre, avec un message.

**Retirer le mot de passe** (même formulaire, `remove=true`, avec le mot de passe actuel) fait
écrire un fichier vide par le même outil : l'interface redevient ouverte, comme avec pynab. Sous
la sauvegarde, le conseil de changer le mot de passe si l'archive se perd ne paraît que s'il y
en a un.

nabweb-rs (utilisateur `nabweb`) ne peut pas écrire dans `/etc/pynab` : il calcule le hash
Argon2id du nouveau mot de passe et le passe, **sur l'entrée standard**, à l'outil
`/usr/local/sbin/nabweb-password` (fichier `nabweb-password` de ce dossier), lancé par
`sudo -n` (règle `nabweb-password.sudoers`, sans argument). L'outil refuse ce qui n'est pas un
hash Argon2id au format PHC avec les paramètres de nabweb-rs
(`$argon2id$v=19$m=19456,t=2,p=1$sel$empreinte`, base64) ou fait plus de 256 octets, puis écrit
`/etc/pynab/nabweb-password` d'un coup (fichier temporaire dans `/etc/pynab`, root:nabweb 0640,
renommé). Le mot de passe en clair ne quitte pas nabweb-rs : ni ligne de commande, ni journal.
`bascule.sh installer` pose l'outil et sa règle (vérifiée par `visudo -c`), `nabweb-rs check`
vérifie la règle.

### Sources

| Fichier | Rôle |
|---|---|
| `src/main.rs` | Ligne de commande : `serve [--listen ADRESSE]` (défaut), `password [--file FICHIER]`, `check`, `migrate`. |
| `src/migrate.rs`, `migrations/` | `nabweb-rs migrate` : migrations SQL embarquées, adoption d'une base faite par Django. |
| `src/check.rs` | `nabweb-rs check` : la configuration du lapin est-elle prête ? |
| `src/settings.rs` | Réglages par variables d'environnement (`NABWEB_*`), valeurs du lapin par défaut. |
| `src/server.rs` | Socket de systemd ou TCP, arrêt sur SIGTERM ou après inactivité. |
| `src/app.rs` | État partagé, routes, contrôles communs (activité, connexion, Origin, CSRF, en-têtes de sécurité comme Django), aides de rendu. |
| `src/auth.rs` | Mot de passe, sessions, jetons CSRF. |
| `src/i18n.rs`, `src/po.rs`, `src/catalogs.rs`, `build.rs` | Traductions : `t()` et `pt()` (avec contexte), échappées par askama ; `t_html()` pour les seuls messages qui contiennent du HTML (lien, gras), jamais dans une balise (test) ; `blocktrans` (valeurs échappées), pluriels, `escapejs`. |
| `src/dates.rs` | Le filtre `date` de Django pour les formats des lignes (noms des mois et des jours). |
| `src/http.rs` | Client des services de l'Internet. |
| `src/db.rs` | Connexion PostgreSQL, langue du lapin. |
| `src/nabd.rs` | Client du protocole nabd. |
| `src/commands.rs` | Commandes privilégiées (sudo). |
| `src/units.rs` | État d'une unité systemd (`systemctl show`), pour les lignes de nabblockly et des applications tierces. |
| `src/applis.rs` | Les applications tierces : manifestes (`/opt/nabz/applis/<nom>/manifeste.json`, `/opt/nabz-applis/<nom>/…`), unité écrite par nabz pour une application installée depuis une adresse et contrôle des unités (`external_unit`, `check_units`). |
| `src/externes.rs` | Les applications installées depuis une adresse : chemins, réglages, format d'une publication, vérification (`verify`, `admit`, partagée avec l'outil), `verify-appli`. |
| `src/fetch.rs` | Le téléchargement d'une publication : HTTPS seulement, adresses du lapin, du lien local et (sauf réglage) du réseau local refusées. |
| `src/appli_tool.rs` | L'outil root `nabweb-rs appli-tool` (lancé par `nabweb-appli`) : démarrer, arrêter, installer, désinstaller, remettre en ordre, SSH, réglages. |
| `src/ssh.rs` | Le serveur SSH du lapin : unités cherchées, connexions ouvertes (ligne et outil). |
| `src/pages/ssh_access.rs`, `nabweb-ssh`, `nabweb-ssh.sudoers` | La section « Accès avancé (SSH) » de la page Système, repliée : mot de passe de root et de dietpi, clés publiques. L'outil root `nabweb-ssh` (installé dans `/usr/local/sbin`, quatre actions permises par sa règle sudo) lit tout sur son entrée standard et revérifie la forme ; rien n'est journalisé. Avec un mot de passe sur l'interface, il est redemandé. |
| `src/files.rs` | Écriture tout ou rien des fichiers partagés avec les autres programmes (chorégraphies, tags retenus). |
| `src/services.rs` | Les services et leurs lignes (ordre de Django). |
| `src/pages/` | Une page ou ligne par module : `home`, `login`, `nabz`, `clock` (horloge), `eightball` (Gourou), `songs` (Quel est ce morceau ?), `cadavres` (Cadavres exquis), `frequency` (humeurs et tai chi), `weather` (météo et qualité de l'air), `tags` (IFTTT, tags radio, webhook), `radios` (ligne Radio), `books`, `birthdays`, `messages`, `telegram`, `mastodon`, `rfid` (tags NFC, et les tags retenus par le lapin), `system` (et le tag « Éteindre le lapin »), `upgrade`, `help`, `micro`, `choreographies` (le modèle et son encodage sont dans la crate commune `nabchor`), `nabblockly`, `applis` (lignes des applications tierces, route `/session`), `externes` (installer une application tierce depuis une adresse), `ssh` (ligne SSH de la page Système), `ssh_access` (section Accès avancé de la page Système), `tool_log` (journal de l'outil dans les lignes), `mqtt` (ligne MQTT et Home Assistant), `podcasts` (ligne Podcasts et tags de podcast), `presence` (ligne de l'accueil au retour à la maison), `warren` (ligne Garenne), `speaker` (ligne Enceinte Bluetooth), `automations` (ligne Automatisations), `offers` (partage d'un tag dans la Garenne, page Tags NFC). |
| `data/common_timezones.txt` | `pytz.common_timezones` de pytz 2024.1 (version de `requirements.txt` de pynab), liste des fuseaux de la ligne Horloge. |

Vocabulaire : une *ligne* est un bloc d'une page de l'interface (la ligne Horloge, la ligne
MQTT) ; le code l'appelle *card* (`card` dans les gabarits et les classes CSS). Une ligne d'une
table de la base est un *enregistrement*. Une *rubrique* est un groupe de lignes de la page
Services (Maison, Infos, Jeux et surprises, Messages ; `Category` dans le code, classe CSS
`category`) ; *famille* est réservé aux lapins mariés de la Garenne.

Mots des textes affichés :
- *Supprimer* (*Delete*) efface ce que la personne a écrit elle-même : un anniversaire, un
  message programmé, une chorégraphie, qu'il faudrait refaire. *Retirer* (*Remove*) ôte de la
  liste du lapin une chose qui existe ailleurs : un podcast, un téléphone, une personne, un
  relais, une clé, un compte, le mot de passe.
- *Annuler* (*Cancel*) ferme une fenêtre de confirmation, sans rien faire ; ailleurs, on écrit
  « Défaire les changements » (*Reset*). Une confirmation s'ouvre dans une *fenêtre* (*window*).
- Une erreur dit ce qui s'est passé, puis quoi faire ; la relance s'écrit « si cela recommence »
  (*if it happens again*), et l'anglais dit l'impératif sans « Please ».
- Les guillemets sont « » en français et “ ” en anglais (sans échappement dans les `.po`).

Variables d'environnement (toutes facultatives) : `NABWEB_DATA_DIR` (`/opt/nabz/donnees` : le
dossier des données, sons et chorégraphies des services, chorégraphies enregistrées, tags
retenus), `NABWEB_STATIC` (`/opt/nabz/share/nabweb/static`), `NABWEB_DATABASE`
(`host=/var/run/postgresql user=pynab dbname=pynab`), `NABWEB_SECRET_KEY_FILE`
(`/etc/pynab/secret_key`), `NABWEB_PASSWORD_FILE` (`/etc/pynab/nabweb-password`),
`NABWEB_TIMEZONE_FILE` (`/etc/timezone`), `NABWEB_NABD` (`127.0.0.1:10543`),
`NABWEB_METEOFRANCE_URL` (tests), `NABWEB_IDLE_EXIT_S` (0 : jamais), `RUST_LOG` (`info`).
`NABWEB_ROOT`, l'ancien nom de `NABWEB_DATA_DIR` (jusqu'à la 0.1.3), est refusé avec un message
clair : nabweb-rs ne démarre pas plutôt que de servir un autre dossier que nabd et nabz.

`NABWEB_ALLOWED_HOSTS` n'était lue que par Django (`nabweb/settings.py`, retiré) :
les noms du lapin acceptés dans l'en-tête `Host`, en plus de son nom d'hôte, de `.local` et de
ses adresses, séparés par des virgules (par exemple `NABWEB_ALLOWED_HOSTS=monlapin.example`).
nabweb-rs ne contrôle pas `Host` : il est derrière nginx, et refuse les modifications dont
l'en-tête `Origin` n'est pas l'adresse du lapin (voir CSRF).

Chiffres : binaire ARMv6 statique de 4,2 Mo depuis la phase 2 (2,3 Mo en phase 1 : rustls
et reqwest, pour les services de l'Internet, en font l'essentiel) ; en mémoire, 3,7 Mo en
phase 1 (mesuré sur le serveur, x86_64), avec une pointe de 23 Mo pendant la vérification d'un
mot de passe (Argon2id, 19 Mio, paramètres par défaut recommandés), rendue aussitôt ; Django :
environ 46 Mo.

## Fichiers statiques sur le lapin

Les fichiers statiques et le site nginx viennent de ce dossier, dans l'archive de version
(`nabz-rs/paquet/fabriquer-paquet.sh`) : `installer-paquet.sh` (installation et mise à jour)
les pose dans `/opt/nabz/share/nabweb/static` et `/etc/nginx/sites-enabled/pynab`.

Retour à l'ancien site, qui sert `/opt/pynab/nabweb/static` : possible seulement avant
`retrait-python.sh`, qui supprime ces fichiers (il refuse de le faire tant que le site nginx ne
sert pas `/opt/nabz/share/nabweb`).

## Applications tierces : vérifier une publication, outil root

- `nabweb-rs verify-appli DOSSIER` vérifie la publication d'une application tierce dans
  `DOSSIER` (`SHA256SUMS`, `SHA256SUMS.sig`, `auteur.pub` et l'archive) comme le lapin avant de
  l'installer, et affiche ce qui serait posé, unités comprises. Pour les auteurs : voir
  [Publier une application](../../docs/applications-tierces.md#publier-une-application).
- `nabweb-rs appli-tool ACTION [ARGUMENT]` (cachée) : lancée en root par l'outil
  `nabweb-appli` (sudo, puis `systemd-run` dans une unité à elle) pour `start`, `stop`,
  `install`, `reinstall`, `uninstall`, `ssh`, `install_from_address` et `private_addresses`, et
  par `nabz-upgrade-reprise.service` pour `recover-all` au démarrage ; chemins fixes, rien de lu
  dans l'environnement (`src/appli_tool.rs`).

## Signature des versions

`nabweb-rs verify-signature CLÉ FICHIER SIGNATURE` vérifie la signature Ed25519 d'une version
(`SHA256SUMS`) pour `nabz-upgrade` : l'OpenSSL 1.1.1 du lapin ne sait pas vérifier une
signature Ed25519 en ligne de commande. Code 0 si elle est valide (rien n'est affiché),
1 sinon, avec la raison sur la sortie d'erreur (clé illisible ou d'un autre type, signature de
mauvaise taille, signature fausse, fichier de plus de 1 Mio).

- `CLÉ` : clé publique Ed25519 en PEM (SubjectPublicKeyInfo, comme `openssl pkey -pubout`) ;
  toute autre clé (RSA, EC…) est refusée ;
- `FICHIER` : le fichier signé, tel quel ;
- `SIGNATURE` : les 64 octets bruts d'une signature Ed25519 pure (pas Ed25519ph), comme
  `openssl pkeyutl -sign -rawin` d'OpenSSL 3.

Elle ne lit aucun réglage et ne se connecte à rien. La vérification est celle de ring, déjà
dans le binaire pour rustls. Tests (`src/signature.rs`) : vecteurs 1 et 2 de la RFC 8032, un
jeu fait par OpenSSL 3 (clé jetable), fichier modifié, signature d'une autre clé, tronquée,
clés RSA et EC, PEM invalide.

## Schéma de la base

`nabweb-rs migrate` crée ou met à jour le schéma de la base PostgreSQL (`NABWEB_DATABASE`),
que lisent et écrivent nabweb-rs, nabz et nabd-rs :

- les migrations sont des fichiers SQL de `migrations/`, embarqués dans le binaire et appliqués
  dans l'ordre ; chacune est notée dans la table `nabz_migrations` (numéro, nom, date,
  `adopted`). Un `migrate` est une seule transaction (tout ou rien), sous un verrou (deux
  `migrate` à la fois s'attendent, 30 s au plus : `lock_timeout`) ; un fichier de migration
  ne contient donc ni `BEGIN` ni `COMMIT` (un test le vérifie). Une version notée que le
  binaire ne connaît pas (base migrée par une version plus récente) est signalée ;
- la première, `0001_django.sql`, est l'état final exact des migrations Django de pynab
  (`pg_dump --schema-only` normalisé, fait une fois, quand Django était encore dans le dépôt),
  avec la liste des migrations Django appliquées, `migrations/django_migrations.txt`.
  `migrations/reference-pynab.sql` est un instantané figé de la base qu'elles créaient sur un
  lapin (schéma et lignes ; fabrication en tête du fichier) : `test-web.sh` le charge et
  vérifie que `nabweb-rs migrate` sur une base vide donne le même schéma, aux valeurs par
  défaut des réglages près (pg_dump normalisés
  par `migrations/normaliser-schema.sh`), hors des tables propres à nabz, dont il vérifie la
  présence à part ; un test de `src/migrate.rs` vérifie que `django_migrations.txt` et les
  lignes de `django_migrations` de l'instantané s'accordent ;
- les migrations suivantes sont celles de nabz, sans modèle Django : `0002_mqtt.sql` (table
  `nabmqttd_config` de la ligne MQTT), `0003_bookmarks.sql` (nom `bookmarks`, table
  `nabbookd_bookmark`, les signets des livres), `0004_podcasts.sql` (tables
  `nabpodcastd_config`, avec sa ligne unique, et `nabpodcastd_feed`), `0005_presence.sql` (tables
  `nabpresenced_config`, avec sa ligne unique, et `nabpresenced_phone`), `0006_warren.sql` (tables
  `nabwarrend_config`, avec sa ligne unique, `nabwarrend_member`, `nabwarrend_human` et
  `nabwarrend_relay`, avec trois relais par défaut), `0007_settings.sql` (nom `settings` : les
  valeurs par défaut des réglages de chaque service, en base (`ALTER COLUMN … SET DEFAULT`),
  celles des modèles de pynab ou de nabz pour ses propres services, et la ligne `id = 1` ;
  `ON CONFLICT DO NOTHING` : un lapin qui a déjà ses lignes les garde), `0008_people.sql` (les
  personnes de la Garenne : `admin`, `read_aloud`…), `0009_voices.sql` (nom `voices` : tables
  `nabmessagesd_scheduled` et `nabpresenced_phrase`, avec les trois phrases proposées, et colonne
  `nabpresenced_phone.speak_phrase`), `0010_heartbeat.sql` (table `nabd_heartbeat`, la couleur du
  battement de cœur), `0011_songs.sql` (tables `nabsongd_config`, avec sa ligne unique, et
  `nabsongd_song`, les morceaux reconnus), `0012_radios.sql` (table `nabradio_station`),
  `0013_gestures.sql` (table `nabd_gesture`, l'action de chaque geste), `0014_climate.sql`
  (tables `nabd_climate`, avec sa ligne unique, les réglages de la pièce, et `nabd_climate_reading`,
  son historique), `0015_librivox.sql` (tables `nablibrivox_*`, les livres audio), `0016_gesture_tuning.sql`
  (table `nabd_gesture_tuning`, avec sa ligne unique, la sensibilité des gestes),
  `0017_climate_steady.sql` (colonne `nabd_climate_reading.board_steady_temperature`, la carte
  sans la chaleur du lapin), `0018_nostr_help.sql` (colonnes des alertes dans `nabwarrend_human`
  et `nabwarrend_config`, la case de l'aide à distance, et table `nabwarrend_help`, ses
  dernières actions), `0019_automations.sql` (table `nabautomationsd_config`, avec sa ligne
  unique, la ligne Automatisations), `0020_radio_directory.sql` (colonne
  `nabradio_station.favorite`, les radios favorites, et tables `nabradio_directory_config`, avec
  sa ligne unique, et `nabradio_directory`, l'annuaire des radios copié par nabz),
  `0021_tag_offers.sql` (table `nabwarrend_offer`, ce que la famille partage, et colonnes
  `share_*` de `nabwarrend_config`, le bouton « Partager avec la famille », et colonne
  `nabpodcastd_feed.elsewhere`, un podcast reçu de la famille), `0022_kin.sql` (tables
  `nabwarrend_record`, les livrets de famille reçus, `nabwarrend_kin`, la lignée, et
  `nabwarrend_crush`, les béguins, colonne `nabwarrend_member.role` et colonnes du mariage dans
  `nabwarrend_config` : intention du code, nom de famille et date du mariage écrits par nabz
  seul, demandes de la ligne lues puis effacées par nabz, `family_name_request`,
  `wed_at_request`, `forget_request`, `let_pass_request` ; toutes les dates en millisecondes),
  `0023_chime.sql` (table `nabclockd_chime`, avec sa ligne unique : l'annonce des heures,
  l'heure seulement ou avec une petite phrase), `0024_automations_sent.sql` (colonnes de
  `nabautomationsd_config` : le dernier envoi écrit par nabz, `sent_at`, `sent_outcome`,
  `sent_status`, et le bouton « Envoyer un essai », `test_asked_at` écrit par la ligne,
  `test_answered_at`, `test_outcome` et `test_status` par nabz), `0025_remote_journal.sql` (un
  mot de plus, `journal`, dans le CHECK de `nabwarrend_help.action` : les dernières erreurs
  envoyées par l'aide à distance), `0026_messages_removed.sql` (table `nabmessagesd_removed`,
  les messages reçus retirés de la liste par la carte, leur ligne de `nabmessagesd_received`
  gardée pour nabz), `0027_rabbit_day.sql` (table `nabbirthdayd_rabbit_day`, avec sa ligne
  unique : la Journée internationale du lapin fêtée ou non, et le message dit à la place de la
  phrase de l'année), `0028_census.sql` (table `nabz_census`, avec sa ligne unique : la réponse
  du propriétaire au compte des lapins, `answer` NULL tant qu'il n'a pas répondu, vrai ou faux),
  `0029_no_default_town.sql` (plus de ville par défaut pour `nabweatherd_config.location` et
  `location_user_friendly` : une base neuve n'a pas de ville, un lapin déjà installé garde la
  sienne), `0030_rabbit_day_greeted.sql` (colonne `greeted` de `nabbirthdayd_rabbit_day` : le
  jour où nabz a salué la famille de la Garenne pour la Journée du lapin, pour ne la saluer qu'une
  fois ce jour-là, même après un redémarrage), `0031_scheduled_as_ready.sql` (colonne `as_ready`
  de `nabmessagesd_scheduled` : un message écrit dans la carte pour ce lapin, dit dès que sa voix,
  calculée par le lapin sans serveur, est prête), `0032_rain_within_the_hour.sql` (colonnes
  `rain_aloud` et `rain_ahead` de `nabweatherd_config` : la pluie dans l'heure annoncée à voix
  haute, 15, 30 ou 45 minutes avant ; colonne `rain_alerts` de `nabtelegramd_account` : l'alerte
  écrite demandée par ce compte avec /pluie ; les premières colonnes que nabz ajoute à des
  tables de pynab, que la 1.23 et la branche python ignorent), `0033_exquisite_corpses.sql`
  (tables `nabcadavred_config`, avec sa ligne unique : les cadavres exquis dits ou non, combien
  par jour au plus, les sortes de phrases cochées, le prochain moment, les phrases dites ce
  jour-là et le bouton « En dire une maintenant » ; `nabcadavred_name` : les prénoms de la
  famille et les noms des animaux ; `nabcadavred_phrase` : les phrases tirées d'avance par nabz,
  pour que leur voix soit prête ; `nabcadavred_voice` : leurs voix, retirées quand la phrase
  n'est plus là), tables nommées `<app>_<modèle>` comme celles de Django ;
- chaque migration notée dans `nabz_migrations` doit avoir le nom du fichier du même numéro :
  sinon (le même numéro pour une autre migration), `migrate` refuse et les nomme, avant de rien
  changer, au lieu de dire la base à jour (ainsi d'un lapin d'essai fait avec l'image d'avant
  la 1.5, qui notait les réglages en 0006, le numéro de la Garenne : il se répare à la main).
  `nabweb-rs migrate --check` dit ce qui serait fait, avec les mêmes refus : `nabz-upgrade` le
  demande à la nouvelle version avant de l'installer. Il joue les migrations dans une
  transaction annulée à la fin : rien n'est changé, mais leurs verrous sont pris le temps du
  contrôle (une table dont un service se sert le fait attendre, 30 s au plus). Codes de sortie
  de `migrate` et de `migrate --check` : 0 fait (ou rien à faire), **3** base refusée (elle le
  sera encore demain : un numéro qui porte une autre migration, une base de Django incomplète,
  une base inconnue), 1 toute autre erreur (PostgreSQL injoignable, verrou attendu trop
  longtemps… : à réessayer plus tard). Des tests Postgres mènent au même schéma une base neuve,
  une base de pynab et une base de la 1.4.0 ;
- **adoption** d'une base existante (un lapin installé avec Django) : sans `nabz_migrations`
  (ou si elle est vide), si `django_migrations` contient toutes les migrations de la liste,
  `0001_django` est notée appliquée (`adopted = true`) sans la jouer, puis les migrations
  suivantes sont appliquées, dans la même transaction ; s'il en manque, `migrate` refuse et les
  nomme (lancer d'abord `manage.py migrate` de Django) ; des migrations Django inconnues de
  la liste sont signalées et ignorées. Une base qui a des tables mais aucune des deux tables
  de suivi est refusée ;
- les tables `django_*` et `auth_*` restent ;
- les migrations Django n'insèrent aucune donnée ; les lignes de réglages (`id = 1`) viennent
  de `0007_settings` (et de leur propre migration pour `nabpodcastd_config`,
  `nabpresenced_config` et `nabwarrend_config`) ; nabweb-rs recrée à la première lecture celle
  qui manque, par `INSERT … (id) VALUES (1)` : les valeurs par défaut ne sont qu'en base. Une
  base neuve marche donc telle quelle ;
- une nouvelle migration : `migrations/0010_<nom>.sql` et une ligne de plus dans `MIGRATIONS`
  (`src/migrate.rs`). Les migrations ne reviennent pas en arrière : un retour à une version
  précédente du lapin garde le schéma, elles doivent donc rester compatibles avec la version
  d'avant (ajouts plutôt que suppressions).

Sur le lapin : `/opt/nabz/bin/nabweb-rs migrate`, lancé par l'installation et la mise à jour.
La connexion passe par la socket locale, en utilisateur PostgreSQL `pynab` : en « peer » avec
la carte `nabz` (nabz, nabweb et root → pynab, `pg_ident.conf`) sur une installation neuve
(`nabz-rs/paquet/install.sh`), en confiance locale (« trust ») sur un lapin installé par pynab.

## Différences voulues avec Django

- Connexion par mot de passe facultatif, contrôle de l'en-tête `Origin`.
- Contrôle de l'en-tête `Host` (comme `ALLOWED_HOSTS` de Django) : seuls le nom du lapin,
  ce nom suivi de `.local`, `localhost` et une adresse IP sont acceptés ; sinon 400 et un
  message qui dit d'ouvrir l'interface au nom en `.local` ou à l'adresse IP. Cela ferme la porte
  aux pages d'autres sites qui feraient passer leur nom pour celui du lapin (rebinding DNS).
- Ligne Horloge : une heure invalide (hors `HH:MM`, 0-23, 0-59) répond 400 sans rien
  enregistrer (Django enregistrait n'importe quel nombre, ou répondait 500) ; sans
  `/etc/timezone`, la ligne s'affiche quand même. L'enregistrement n'écrit plus
  `sleep_wakeup_override` (Django la réécrivait avec la valeur lue avant, écrasant celle de
  nabz). Nouveau en nabz : l'annonce des heures (`simple_chime`, l'heure seulement, dans
  `nabclockd_chime`), et **Écouter** (`PUT /nabclockd/settings`, `simple_chime=true|false`),
  qui fait dire l'heure tout de suite avec le choix de la ligne, enregistré ou non ; refusé
  (409) si le lapin dort.
- Page Lapin (l'Accueil jusqu'à nabz 1.3) : seule une langue de la liste est acceptée (400
  sinon) ; Django enregistrait n'importe quel texte, dont nabd fait des chemins de sons.
- `/nabz/shutdown` refuse `HEAD`.
- Champs absents ou invalides (fréquences, unité, type de prévision, `enabled`, `ifttt_uid`,
  corps JSON de Mastodon…) : 400, sans rien écrire, au lieu d'une erreur 500. Les valeurs des
  listes (animation météo, indice et animation de la qualité de l'air, type de prévision) sont
  vérifiées.
- Les réglages sont écrits colonne par colonne : jamais les colonnes que nabz écrit
  (`next_performance_*`, `last_poll`, `update_offset`…), que le `save()` de Django réécrivait
  avec les valeurs lues avant.
- Météo : le lieu choisi circule en JSON. Django envoyait le `repr` Python du lieu et le
  retransformait en JSON en remplaçant les apostrophes, ce qui cassait sur certains noms (et
  il retirait pour cela les apostrophes des noms). Un lieu illisible répond le 406
  `unknownLocationError` qu'attendait déjà le script de la ligne.
- Mastodon : les réponses d'erreur prévues par Django (JSON, 401, 404, 500) au lieu d'une erreur
  500 HTML ; le retour OAuth vérifie un `state` signé ; un conjoint saisi `@nom@instance` ne
  donne plus un message à `@@nom@instance` ; une adresse de conjoint illisible n'empêche plus
  l'affichage de la ligne (lien `#`). La ligne se recharge depuis `/nabmastodond/settings`
  (Django : depuis l'URL de la requête, parfois une URL sans GET). Le JavaScript de la ligne
  est inchangé : il ne lit toujours pas le corps des erreurs (message générique).
- Livres : la liste est triée (Django : l'ordre du système de fichiers).
- Mise à jour (une page à part jusqu'à nabz 1.3, une section de la page Système depuis) :
  refaite, plus de dépôts git sur le lapin. Elle montre la version installée
  (`/opt/nabz/VERSION`), la dernière publiée (`nabz-upgrade verifier`, réponse gardée un jour,
  dix minutes en cas d'erreur ; une seule vérification à la fois, les pages qui arrivent
  pendant ce temps attendent sa réponse ; « Vérifier maintenant » redemande) et la fin du
  journal de la dernière mise à jour (`/var/lib/nabz/nabz-upgrade.log`, ou celui d'avant la
  0.1.2, `/var/log/nabz-upgrade.log`, s'il est plus récent et non vide ; les 32 derniers Kio).
  « Mettre à jour » lance
  `nabweb-upgrade.service` (`nabz-upgrade installer`, voir `docs/dev/publier.md`) ; une mise à
  jour interrompue (coupure de courant) est reprise au démarrage par
  `nabz-upgrade-reprise.service` (`nabz-upgrade reprendre`, avant nginx et les services du
  lapin, `nabz-rs/paquet/`), qui remplace `nabweb-boot.service` ; la progression
  est la dernière ligne d'étape du journal (« [n/7 code] texte » ; « texte - n/7 » jusqu'à la
  1.9.3, le code tiré du numéro), traduite d'après son code (`STEPS` de `pages/upgrade.rs`),
  jamais d'après le texte : `/upgrade/now` répond `{"status": "ok", "message": "Téléchargement
  de la nouvelle version - 2/7"}`, la forme que lit le script de la page (celle d'une page
  ouverte avant le redémarrage de l'interface aussi) ; si le service finit en échec (`Result`
  de `systemctl show` autre que `success`, ou dernière ligne du journal commençant par
  « Échec à l'étape n : »), la page dit en clair ce qui s'est passé (fichier d'échec de
  nabz-upgrade, sinon « pas d'Internet » aux étapes 1 et 2, sinon un message général), jamais
  la ligne du journal. Juste après le
  lancement (`systemctl start --no-block`), systemd parle encore de la mise à jour d'avant :
  tant que `InactiveExitTimestampMonotonic` n'a pas changé (30 s au plus), `/upgrade/now`
  répond `{"status": "starting"}` et la page attend. `/upgrade/info/<dépôt>`
  n'existe plus ; `/upgrade/status` (le badge de chaque page) répond `{"status": "ok",
  "installed", "latest", "newer": bool}` (Django : `commits_count`), ou `{"status": "error",
  "message"}` (message absent : le badge affiche son message traduit).
- Messages : des dix derniers messages reçus, la ligne montre les trois plus récents ; les
  autres sont repliés sous « Messages plus anciens » (Django : les dix à la suite).
- Messages : « Écrire à un lapin » propose le ton du message (Normal, coché par défaut,
  Enjoué, Calme ; champ `tone`). Le ton est vérifié (inconnu : « Ton inconnu. », rien n'est
  envoyé ; absent : normal) et transmis au serveur dans le champ `ton`, seulement s'il n'est
  pas normal.
- Messages (nouveau en 1.8) : « Faire dire par ce lapin, plus tard » (`src/pages/scheduled.rs`,
  `templates/nabmessagesd/scheduled.html`) écrit la table `nabmessagesd_scheduled` (migration
  `0009_voices`), lue par nabz (`src/scheduled/`, voir `docs/messages.md`). Formulaire POST
  `action=schedule` (`date`, `time`, `tone`, `scheduled_text`) ou `unschedule` (`id`, un message
  pas encore dit, quel qu'en soit l'auteur) ; chacun prévient nabz (SIGUSR1). Au plus
  `nabvoices::MAX_SCHEDULED` messages non dits, comptés et ajoutés par la requête
  `nabvoices::SCHEDULE`, dans une transaction, la table verrouillée, sur une connexion à part,
  comme nabz pour Telegram et Nostr (qui ont en plus `MAX_SCHEDULED_EACH` par personne). Retirer
  un compte Telegram, oublier le bot ou retirer une personne de la Garenne supprime dans la même
  requête ses messages programmés pas encore dits.
- Messages (nouveau en 1.19) : chaque message reçu a son bouton « Retirer » (`action=remove`,
  `id`), et « Tout retirer » (`action=remove_all`, `id` : le plus grand id affiché, pour qu'un
  message arrivé depuis reste) les retire tous. Retirer note la ligne dans `nabmessagesd_removed`
  (migration `0026_messages_removed`) sans supprimer celle de `nabmessagesd_received`, que nabz
  lit pour ne jamais redire un message dont l'accusé de réception avait échoué. Le son du message
  reste dans le lapin jusqu'à deux jours après sa réception, puis nabz le supprime.
- Page Système (Information système avec Django) : hors d'un Raspberry Pi, l'ordinateur est
  `Linux-<noyau>-<machine>`, sans la bibliothèque C que donnait `platform.platform()` ; le
  modèle du Pi est lu sans son octet nul final.
- Les noms des langues autres que le français et l'anglais (allemand, italien…) restent en
  anglais dans la liste : seul le français a des catalogues (Django les traduisait avec son
  propre catalogue).

## Avancement

Phase 1 (faite) : squelette, connexion, traductions, gabarit de base, et ces routes :

| Route | Méthodes |
|---|---|
| `/` (page Lapin, choix de la langue) | GET, POST |
| `/services/` (et `/services` → 301) | GET |
| `/nabclockd/settings` | GET, POST (pas de PUT : la vue Django n'en a pas, 405 des deux côtés) |
| `/nabclockd/rfid-data` | GET, POST |
| `/nabz/volume` | GET, POST |
| `/nabz/sounds` | GET |
| `/nabz/sounds/play` | POST |
| `/nabz/shutdown` | GET (sans connexion, local seulement) |
| `/login`, `/logout` | GET, POST / POST |

Phase 2 (faite) : toutes les lignes des services, avec leurs vues telles que le JavaScript
les appelle :

| Application | Routes |
|---|---|
| nab8balld | `settings` GET, POST ; `rfid-data` GET, POST |
| nabsurprised, nabtaichid | `settings` GET, POST, PUT ; `rfid-data` GET, POST |
| nabweatherd | `settings` GET (et `?q=` : recherche Météo-France), POST, PUT ; `rfid-data` GET, POST |
| nabairqualityd | `settings` GET, POST, PUT ; `rfid-data` GET, POST |
| nabiftttd | `settings` GET, POST ; `rfid-data` GET, POST |
| nabradio | `settings` GET, POST ; `play` POST ; `rfid-data` GET, POST (la ligne Radio, nouvelle en 1.10.1 : voir « Radios » ci-dessous) |
| nabwebhook | `rfid-data` GET, POST (pas de ligne, comme avec Django) |
| nabbookd | `settings` GET, POST ; `rfid-data` GET, POST |
| nabbirthdayd, nabmessagesd | `settings` GET, POST, PUT (nabbirthdayd, nabz 1.20 : `action=rabbit_day_enabled` (son interrupteur) et `action=rabbit_day` (sa phrase) en POST, la Journée internationale du lapin, et `PUT ?feast=rabbit_day`, **Essayer maintenant**, toute autre fête refusée) |
| nabtelegramd | `settings` GET, POST |
| nabmastodond | `settings` GET ; `connect` POST, DELETE ; `oauthcb` GET ; `login` GET ; `wedding` PUT, POST, DELETE |

Phase 3 (faite) : le reste de l'interface.

| Page | Routes |
|---|---|
| Tags NFC | `/rfid/` GET ; `/rfid/read` POST (mode interactif de nabd, nez rouge, premier tag posé, 30 s) ; `/rfid/write` POST ; nouveaux : `/rfid/remember`, `/rfid/forget` POST (voir « Tags retenus » ci-dessous) ; nabz 1.16, le partage d'un tag dans la Garenne (`src/pages/offers.rs`) : `/rfid/offers/accept` POST (`id`, et `uid`, `picture` du tag lu ; `name` quand le nom est pris : réponse `taken` avec un nom proposé), `/rfid/offers/decline` POST (`id`), table `nabwarrend_offer` (écrite par nabz) ; `/rfid/share` POST (`type`, `ref`, `to`) et GET (`state`, `message`), colonnes `share_request`, `share_asked`, `share_state` de `nabwarrend_config`, puis SIGUSR1 ; `/rfid/read` donne aussi `shareable` |
| Système | `/system-info/` GET ; `/system-info/test/<leds|ears>` POST ; `/system-info/shutdown/<shutdown|reboot>` POST ; nouveaux : `/system-info/password` POST (mot de passe de l'interface, section Accès), `/system-info/backup` POST (voir « Sauvegarde » ci-dessous) ; nabz 1.20 : `/system-info/census` GET (section Compter les lapins), POST `answer=true\|false` (et `place=home` pour l'encadré de la page Lapin) ; nabz 1.21 : `/system-info/internet-address` GET (la ligne Adresse internet de la section État : demandée au serveur STUN `nabweb_settings::STUN_SERVER` à l'ouverture de la page, gardée 10 minutes, `nabhttp/src/stun.rs`) |
| Mise à jour (refaite) | `/upgrade/` GET (depuis nabz 1.4 : 301 vers `/system-info/#upgrade`, la section Mise à jour de la page Système) ; `/upgrade/status` GET ; `/upgrade/checknow` POST ; `/upgrade/now` GET (progression), POST (lance `nabweb-upgrade.service`) ; `/upgrade/system` GET (progression), POST (lance `nabweb-systeme.service`, la mise à jour du système du lapin, depuis nabz 1.10.0) |
| Aide | `/help/`, `/help/weather`, `/help/airquality` |
| Adresses sans `/` final | `/rfid`, `/system-info`, `/upgrade`, `/help`, `/micro`, `/choreographies`, `/history` (et `/services`, `/connections`) GET : 301 vers la même adresse suivie de `/` (`APPEND_SLASH` de Django) |

Nouveau, sans équivalent Django :

| Page | Routes |
|---|---|
| Micro | `/micro/` GET (lien depuis la page Système, section Matériel) ; `/micro/take`, `/micro/choose`, `/micro/apply`, `/micro/restore` POST (JSON) : prises et réglage du micro par nabd-rs (`mic_test`, `mic_apply`, `mic_restore`), jugées par la bibliothèque `kws` (voir `kws/README.md`, « Régler le micro ») |
| Chorégraphies | `/choreographies/` GET (menu) et ses routes JSON : `/choreographies/preview`, `/choreographies/stop` POST ; `/choreographies/usages` GET, PUT ; `/choreographies/library` GET ; `/choreographies/library/<nom>` GET, PUT, DELETE ; `/choreographies/library/<nom>/chor` GET ; `/choreographies/library/<nom>/rename` POST ; `/nabchor/rfid-data` GET, POST : voir « Chorégraphies » ci-dessous |
| nabblockly | `/nabblockly/settings` GET (ligne de la page Connexions) ; POST `action=start|stop|restart` (formulaire, jeton CSRF) : voir « nabblockly » ci-dessous |
| Applications tierces | `/services/applis/<nom>` GET (une ligne par manifeste : page Services, rubrique Jeux et surprises, pour les applications livrées avec nabz ; page Connexions pour celles installées depuis une adresse) ; POST `action=start\|stop\|uninstall\|confirm-uninstall\|cancel` (formulaire, jeton CSRF) ; `/services/externes` GET, POST `action=allow-install-from-address\|forbid-install-from-address\|allow-private-addresses\|forbid-private-addresses\|check\|install\|cancel` (ligne « Installer depuis une adresse », page Connexions ; mot de passe redemandé pour autoriser et installer) ; `/session` (pour nginx) : voir « Applications tierces » ci-dessous |
| SSH | `/system-info/ssh` GET (ligne de la page Système, section Accès), POST `action=enable\|disable\|confirm-disable\|cancel` (mot de passe redemandé pour activer) ; `/system-info/ssh-password` POST (mot de passe de root et de dietpi), `/system-info/ssh-key` POST (ajouter une clé publique), `/system-info/ssh-key/remove` POST (la retirer) : section « Accès avancé (SSH) », mot de passe de l'interface redemandé s'il y en a un |
| Installation de DietPi | `/install/status` GET : `{"status": "installing"}` tant que la première installation de DietPi tourne, puis `{"status": "done"}` (mêmes mots que `/upgrade/status`) ; le bandeau de chaque page le suit (`nabz.js`) |
| Sauvegarde | `/system-info/backup` POST `password` (formulaire, jeton CSRF ; mot de passe redemandé) : l'archive de `nabzctl backup -`, téléchargée ; voir « Sauvegarde » ci-dessous |
| MQTT | `/nabmqttd/settings` GET, POST (ligne de la page Connexions) : voir « MQTT » ci-dessous |
| Enceinte Bluetooth (nabz 1.15) | `/nabspeaker/settings` GET, POST (ligne de la page Services ; `action=on`, `off`, `pair`, `forget` avec `id`) : rien en base ; l'état est lu chez systemd et chez BlueZ (`busctl`), allumer et éteindre passent par les deux règles exactes de `nabweb.sudoers` ; un téléphone à oublier doit être l'un des téléphones appairés. Voir docs/enceinte-bluetooth.md |
| Automatisations (nabz 1.15) | `/nabautomationsd/settings` GET, POST (ligne de la page Connexions ; `action=new_secret`, `action=new_token`, `action=test` : enregistre puis attend l'essai envoyé par nabz, 20 s au plus) : table `nabautomationsd_config` ; le secret et le jeton faits par la carte ne sont montrés que dans la réponse qui les fait, le jeton gardé par son SHA-256 seulement ; une adresse refusée (pas http(s), ou le lapin lui-même) : rien d'enregistré. Voir docs/automatisations.md |
| Interface de nabz 1.4 | `/connections/` GET (et `/connections` → 301) : la page Connexions ; `/services/status` GET : `{"status": "ok", "problems": N}`, les services à vérifier (pastille du menu) ; `/nabz/state` GET : l'état du lapin (gestalt de nabd : endormi ou non, position des oreilles ; avec nabd-rs, `simulated` et les couleurs des LED : `leds`, avec `nose`, `left`, `center`, `right` et `bottom`, chacune `{"color": "#rrggbb", "pulse": bool}`, `"#000000"` pour éteinte ; `leds` vaut `null` avec le nabd de pynab ou une liste illisible), pour la page Lapin, qui ne dessine ces couleurs que pour un lapin simulé, suivi chaque seconde tant qu'elle est visible ; `/nabz/sleep` POST `{"asleep": true\|false}` : endormir ou réveiller tout de suite, comme le tag et Telegram (`sleep_wakeup_override` de l'horloge, puis `sleep` ou `wakeup` à nabd) ; `/system-info/password` POST : le formulaire du mot de passe de l'interface (page Système) |
| Interface de nabz 1.10.0 | `/nabz/stop` POST : le bouton Arrêter de la page Lapin, montré pendant une lecture (`playing` de `/nabz/state`) ; `stop` à nabd, comme un clic sur la tête ; répond l'état une fois la lecture finie (2 s au plus) ; rien à arrêter : l'état, sans erreur ; un clic ne l'arrêterait pas non plus : 409 |
| Interface de nabz 1.11 | `/nabz/live` GET (session requise) : un flux d'événements (Server-Sent Events) qui suit le lapin pour la page Lapin, tant qu'elle est visible. nabweb-rs ouvre une connexion `watch` à nabd-rs (PROTOCOL.md) et envoie chaque paquet `visual` reçu : l'objet de `/nabz/state`, plus `motion` (oreilles gauche et droite, chacune `{"target": N, "remaining_ms": ms}` : où elle s'arrête et le temps qu'il lui reste, négatif quand elle tourne en arrière ; `null` quand nabd-rs ne la connaît pas), `turn_ms` (la durée d'un tour d'oreille) et, pour une LED qui pulse, `phase_ms` (où elle en est de son cycle de 4 s) ; `ears` y donne les deux `target` quand elles sont connues. 503 avec le nabd de pynab, qui ne connaît pas `watch`, ou quand 4 flux sont déjà ouverts. Un flux se termine après 10 min (le navigateur en rouvre un, et la session est de nouveau vérifiée), quand nabd ferme la connexion ou se tait 15 s, et quand le serveur s'arrête. Depuis la 1.12, avant `watch`, nabweb-rs envoie un paquet `mode` (`"idle"`, événements `"gesture"`) : chaque `gesture_event` reçu part en événement nommé `gesture` (`{"gesture": "tap"}`), pour l'encadré Essayer de la rubrique Gestes ; l'objet de `/nabz/state` a aussi le champ `idle` (`true` si le lapin est éveillé et ne fait rien : un geste ferait son action) |
| Interface de nabz 1.12 | `/nabd/gestures` GET (la rubrique Gestes de la page Lapin), POST (formulaire, jeton CSRF : un champ par geste, son action ou `""` pour rien ; un geste ou une action inconnus : 400, rien d'enregistré) : table `nabd_gesture`, puis `config-update` au slot `gestures` ; `/nabd/climate` GET (la rubrique Pièce), POST (formulaire, jeton CSRF) `action=correct` (champs `temperature` et `humidity`, ce que montre un thermomètre), `action=reset` (le réglage d'origine) ou `action=alerts` (`alerts`, `too_dry`, `too_humid`) : table `nabd_climate`, puis `config-update` au slot `climate` ; un refus revient dans la carte sous le champ concerné ; PUT : le lapin dit la température maintenant (409 s'il dort ou sans mesure) |
| Interface de nabz 1.14 | `/nabd/gestures` POST `action=tuning` (champs `tilt` et `tap` : `low`, `normal` ou `high` ; `swap_sides` : `true` ou `false`) ou `action=reset` (le réglage d'origine) : table `nabd_gesture_tuning`, puis `config-update` au slot `gesture_tuning` ; une valeur inconnue : 400, rien d'enregistré |
| Interface de nabz 1.6 | `/nabz/tone` GET, POST : les basses et les aigus (page Lapin), gardés par nabd-rs (`tone.json`) ; `/history/` GET : la page « L'histoire du Nabaztag » |
| Tag « Éteindre le lapin » | `/nabshutdown/rfid-data` GET, POST (`nabshutdown_mode` : `shutdown` ou `reboot`, le texte écrit sur le tag), dans la page Tags NFC |
| Podcasts | `/nabpodcastd/settings` GET, POST (ligne de la page Services, rubrique Infos) ; `/nabpodcastd/rfid-data` GET, POST (`nabpodcastd_feed` : le numéro du podcast, son numéro dans la ligne Podcasts, texte écrit sur le tag), dans la page Tags NFC : voir « Podcasts » ci-dessous |
| Accueil au retour à la maison | `/nabpresenced/settings` GET, POST (ligne de la page Services, rubrique Maison) : voir « Accueil au retour à la maison » ci-dessous |
| Garenne | `/nabwarrend/settings` GET, POST (ligne de la page Services, rubrique Messages) : voir « Garenne » ci-dessous |
| Quel est ce morceau ? | `/nabsongd/settings` GET, POST (ligne de la page Services, rubrique Jeux et surprises) : `enabled` (interrupteur) ; `action=listen` (une écoute : `asked_at` écrit, nabz rechargé, la réponse attendue 45 s au plus) ; `action=delete` et `id` (retirer un morceau). Voir [docs/morceau.md](../../docs/morceau.md) |
| Cadavres exquis | `/nabcadavred/settings` GET, POST (ligne de la page Services, rubrique Jeux et surprises ; nouveau en 1.25) : `enabled` (interrupteur) ; `action=save`, `frequency` (0 à 3) et `style_<style>` (une sorte de phrases, `true` ou `false`, une au moins) ; `action=now` (« En dire une maintenant » : `asked_at` écrit, nabz rechargé, la réponse attendue 20 s au plus, la phrase dite écrite sur la carte) ; `action=example` (une autre phrase d'exemple) ; `action=add` et `name` (un prénom de la famille ou le nom d'un animal, vérifié par `nabcadavre::valid_name`, 30 au plus, la table verrouillée le temps de les compter) ; `action=delete` et `id` (retirer un nom). Voir [docs/cadavres.md](../../docs/cadavres.md) |

Comme avec Django, les paquets pour nabd sont construits en JSON, leurs valeurs prises dans des
listes fixes (`test` : leds ou ears ; `mode` : shutdown ou reboot ; sinon 400). Toutes les
routes de Django sont portées (les fichiers statiques restent à nginx), sauf
`/upgrade/info/<dépôt>` (mise à jour refaite).

### Chorégraphies

La page Chorégraphies (`src/pages/choreographies.rs`, `templates/choreographies.html`,
`templates/nabchor/rfid-data.html`) : une frise des LED et des oreilles, le lapin dessiné, et
la bibliothèque. Le modèle, son encodage au format MTL et le contrat des fichiers partagé avec
nabz (noms, moments, chemins, `usages.json`) sont dans la crate `nabchor` (`../nabchor`).

| Route | Rôle |
|---|---|
| `/choreographies/preview` POST | Le modèle (JSON), encodé, part vers nabd dans un paquet `command` (`data:` URI, `request_id` `choreography-preview`) ; le lapin doit être au repos. |
| `/choreographies/stop` POST | `cancel` de ce `request_id`. |
| `/choreographies/library` GET | Les chorégraphies enregistrées, par titre. |
| `/choreographies/library/<nom>` GET, PUT, DELETE | Le modèle ; enregistrer ou remplacer (`{title, choreography}`) ; supprimer. |
| `/choreographies/library/<nom>/chor` GET | Le fichier `.chor`, à télécharger. |
| `/choreographies/library/<nom>/rename` POST | `{to}` : jamais sur un nom pris ; moments et tags suivent. |
| `/choreographies/usages` GET, PUT | La chorégraphie de chaque moment (`{usage, name}`, `name` null : l'habituelle). |
| `/nabchor/rfid-data` GET, POST | Le tag NFC « Chorégraphie » (`nabchor_uid`, `nabchor_name`), dans la page Tags NFC. |

- **Fichiers** : `<NABWEB_DATA_DIR>/nabchor/choreographies/nabchor/` (`<nom>.chor`,
  `boucle/<nom>.chor` joué en boucle avec un son, `<nom>.json`) et
  `<NABWEB_DATA_DIR>/nabchor/etat/usages.json`. Seuls ces deux dossiers appartiennent à nabweb
  (`installer-paquet.sh`) : nabd (root) cherche les ressources dans tous les dossiers de
  `/opt/nabz/donnees`.
- **Écritures** : un verrou (`App::choreographies`) pour toute modification ; chaque fichier
  écrit à côté, synchronisé, renommé, puis le dossier synchronisé. Un `usages.json` illisible
  n'est jamais réécrit (erreur affichée, journal).
- **Limites** : 100 chorégraphies, 200 tags, corps JSON de 256 Kio, titres sans caractères
  invisibles, uid en hexadécimal et `:`.
- Le brouillon de la page reste dans le navigateur (`localStorage`). Voir
  `docs/choregraphies.md`.

### Tags retenus

Un tag que l'on ne peut pas écrire (verrouillé, en lecture seule, puce non gérée) peut être
retenu par le lapin, par son uid (pynab #419) : `/rfid/remember` POST (`uid`, `picture`,
`app` : un nom ou 255, `data` : celle que renvoie le formulaire de l'application, `name`
facultatif : voir « Noms » ci-dessous),
`/rfid/forget` POST (`uid`). Le script de la page Tags NFC qui propose « Retenir sur le lapin » et
« Oublier » est un bloc à part.

- **Fichier** : `<NABWEB_DATA_DIR>/nabtags/etat/tags.json` (crate `nabtags`, qui en décrit le
  contrat), lu par nabd-rs à chaque détection. Seul `etat` appartient à nabweb.
- **Noms** : `name` (facultatif, 60 caractères sans caractère de contrôle) va dans
  `<NABWEB_DATA_DIR>/nabtags/etat/tag-names.json` (`nabtags::Names`), que nabd-rs ne lit pas :
  `tags.json` garde le format de la 1.5. Un nom vide ou un tag oublié retire le nom ; un fichier
  des noms illisible donne une page sans noms ; invalide, il est mis de côté
  (`tag-names.json.invalide`, à la place d'un plus ancien) avant d'être réécrit. Jamais journalisé.
- **Écritures** : un verrou (`App::remembered_tags`), `write_whole` ; un fichier illisible ou
  invalide n'est jamais réécrit ; un fichier qui dépasserait 64 Kio (que nabd-rs refuserait en
  entier) n'est pas écrit.
- **Limites** : 200 tags, données de 256 caractères sans caractère de contrôle, applications de
  la table de `nabtags`.

### MQTT

La ligne MQTT et Home Assistant (`src/pages/mqtt.rs`, `templates/nabmqttd/settings.html`),
lue par nabz (`src/mqtt/`, voir `docs/mqtt.md`) : table `nabmqttd_config` (migration
`0002_mqtt`), une ligne. Enregistrer prévient nabz (SIGUSR1), qui ne se reconnecte que si ces
réglages changent.

- Le mot de passe n'est jamais renvoyé à la page ; un champ vide le garde, sauf si le broker, le
  port, TLS, l'autorité ou l'utilisateur changent (il faut alors le ressaisir : jamais envoyé à un
  autre broker) ; « Oublier le mot de passe » l'efface.
- Vérifiés : le broker (nom ou adresse), le port, l'autorité (PEM, 16 Kio), l'utilisateur et le
  mot de passe (sans caractère de contrôle), le sujet (128) et le préfixe de découverte (64),
  sans `+` ni `#` ; la ligne prévient d'une connexion sans TLS vers un broker hors du réseau
  local. Le redémarrage par MQTT est refusé sauf si la ligne l'autorise.

### Podcasts

La ligne Podcasts (`src/pages/podcasts.rs`, `templates/nabpodcastd/settings.html`, pynab #22),
lue par nabz (`src/podcasts/`, voir `docs/podcasts.md`) : tables `nabpodcastd_config` (une
ligne : `announce`, les LED signalent un épisode pas encore écouté) et `nabpodcastd_feed` (un
flux par ligne, avec son dernier épisode), migration `0004_podcasts`. Formulaire POST
`action=add` (`name`, `url`), `remove` (`id`) ou `announce` ; chaque enregistrement prévient
nabz (SIGUSR1), qui consulte aussitôt les flux.

- Vérifiés : 10 podcasts au plus (`MAX_FEEDS`) ; un nom de 1 à 60 caractères
  (`nabtags::MAX_PODCAST_NAME`) sans caractère de contrôle, donc sur une ligne (MQTT trouve un
  podcast par son nom), une adresse `http(s)://` de 500 caractères au plus, sans espace ni
  caractère de contrôle ; ni le nom ni l'adresse déjà dans la liste. Les limites citées par les
  messages viennent de ces constantes.
- Le problème de la dernière consultation est écrit par nabz sous forme de code (colonne
  `error`) et traduit par la ligne.
- Tags de l'application `nabpodcastd` (16) : le texte écrit est le numéro du podcast (son
  numéro dans la ligne), refusé s'il n'y est pas.
- Les épisodes (`<id>.mp3`, `.m4a`, `.aac`, `.ogg` ou `.flac`) sont dans
  `/opt/nabz/donnees/nabpodcastd/sounds/nabpodcastd/episodes`, écrit par nabz seul (créé par
  `installer-paquet.sh`) ; nabweb-rs n'y touche pas.

### Radios

La ligne Radio (`src/pages/radios.rs`, `templates/nabradio/settings.html`, nouvelle en 1.10.1,
nabz #5) : table `nabradio_station` (`id`, `name`, `url`), migration `0012_radios`, qui y range les
radios des tags d'avant. Formulaire POST `action=add` (`name`, `url`) ou `remove` (`id`) ;
POST `/nabradio/play` (`id`) : nabweb-rs envoie à nabd le paquet `message` d'un tag radio
(jingle, puis le flux ; refusé, 409, pendant le sommeil). Lue par nabz pour `/radio` et la
commande vocale « radio » (la première de la liste).

- Vérifiés : 30 radios au plus (`MAX_RADIOS`) ; un nom de 1 à 60 caractères sans caractère de
  contrôle ni caractère invisible (largeur nulle, sens d'écriture) ; une adresse comme celle d'un
  podcast ; ni le nom ni l'adresse déjà dans la liste.
- Tags de l'application `nabradio` (12) : comme avec Django, le tag porte `DATA_IN_LOCAL_DB` et
  le lapin garde l'adresse du flux sous son UID (`nabradio_config.json_data_base`) ; comme cette
  adresse reste sous l'UID, un retour à la 1.10.0 joue toujours les tags. Le formulaire du tag
  (`nabradio_station`) n'y écrit que l'adresse d'une radio de la ligne, dans la même requête
  qui vérifie qu'elle existe encore (vide : le tag garde la sienne, rien n'est écrit) ; chaque
  écriture est fusionnée dans l'objet par PostgreSQL (`jsonb ||`), sans le relire. Retirer une
  radio efface son adresse des tags qui la jouaient, dans la même requête.

### Livres audio

La ligne Livres audio et la page `/nablibrivox/` (`src/pages/librivox.rs`,
`templates/nablibrivox/`, nouvelles en 1.13), lues par nabz (`src/librivox/`, voir
`docs/livres-audio.md`) : tables de la migration `0015_librivox` — `nablibrivox_config` (une
ligne : `enabled`, désactivé au départ ; `stop_after_chapter`, l'arrêt à la fin de chaque
chapitre ; `languages`, les langues gardées, vide pour celle de
l'interface, règles partagées dans `nabweb_settings::librivox` ; l'état de la copie, écrit par
nabz ; `play_book` et `play_asked_at`, le bouton Écouter), `nablibrivox_book` (le catalogue
copié), `nablibrivox_library` et `nablibrivox_chapter` (la bibliothèque, ses chapitres, l'endroit
où chaque livre a été laissé : `chapter` et `chapter_seconds`, la seconde du chapitre). nabweb-rs ne contacte jamais LibriVox.

- La ligne : l'interrupteur (sans action, `enabled`), `action=languages` (`language`, une fois par
  langue gardée), puis SIGUSR1 : nabz commence ou reprend la copie ; `action=timer`
  (`stop_after_chapter=true`, ou rien quand la case est décochée), sans signal.
- La page (GET) : `q` (mots du titre, de l'auteur ou des genres, sans accents, cherchés au début
  des mots de `words`, plié par nabz), `language`, `genre`, `length` (`short` moins de 3 h,
  `hours` de 3 à 10 h, `long` plus de 10 h), `page` (20 résultats par page), `book` (un livre).
  Les livres qui ont le plus de mots dans leur titre d'abord, puis par titre.
- POST `/nablibrivox/add` (`id`, 100 livres au plus, dans la même requête), `remove`,
  `restart` (le livre repris au premier chapitre) et `listen` (refusé, 409, quand le lapin dort
  ou est occupé ; la demande est écrite sur la ligne, nabz la prend dans la minute).
- Tags de l'application `nablibrivox` (17) : le texte écrit est le numéro LibriVox d'un livre de
  la bibliothèque (`nabtags::librivox_book`). Le bouton Faire un tag mène à
  `/rfid/?app=nablibrivox&data=<numéro>` : la page des tags donne ce livre au tag lu.

### Accueil au retour à la maison

La ligne de l'accueil au retour à la maison (`src/pages/presence.rs`,
`templates/nabpresenced/settings.html`, page Services ; `presence` dans le code, `nabpresenced` pour
ses tables, comme les services de pynab), lue par nabz (`src/presence/`, voir `docs/accueil.md`) :
tables `nabpresenced_config` (une ligne : `enabled`, `absence_minutes`, `quiet_start` et `quiet_end`
en minutes depuis minuit, `sleep_when_away`, et `problem`, écrit par nabz) et `nabpresenced_phone`
(prénom, adresse, geste ; `state`, `state_at` et `last_seen` écrits par nabz), de la migration
`0005_presence`, avec `speak_phrase` (la case « Dire une phrase en l'accueillant »), ajoutée par
`0009_voices`, et `nabpresenced_phrase` (`0009_voices` : les phrases d'un téléphone, ou pour tout le
monde si `phone_id` est NULL, dont les trois proposées). Les contrats communs avec nabz sont la
crate `nabpresence` (bornes, clés des gestes, des états et des problèmes, rétention) et la crate
`nabvoices` (le fichier de la voix d'une phrase, que nabz fabrique à l'avance : la ligne affiche
combien sont prêtes). Formulaire POST `action=settings` (`absence_minutes`, `quiet_start`,
`quiet_end`, `sleep_when_away` ; jamais `enabled`), `switch` (l'interrupteur de la ligne, dans
son propre formulaire : `enabled`, `on` ou absent ; éteint, les états sont oubliés), `enable` (le
bouton « Allumer l'accueil »), `add` (`name`, `address`, `greeting`), `greeting` (`id`,
`greeting`), `remove` (`id`), `speak` (`id`, `speak`), `add_phrase` (`phone`, vide pour tout le
monde, `text`) ou `remove_phrase` (`id`) ; chaque enregistrement prévient nabz (SIGUSR1). Seuls
`switch`, `enable` et le premier téléphone ajouté à une liste vide (dans la transaction de
l'ajout) changent `enabled` : un onglet resté ouvert n'éteint pas ce qu'un autre a allumé. Après
une action, la ligne dit ce qui s'est passé à côté du formulaire concerné, dans un seul élément
`data-card-message` (`CardMessage`, `templates/nabpresenced/message.html`). Les phrases sont
grisées tant que le lapin n'est pas inscrit sur un serveur de messages.

- Vérifiés : 6 téléphones au plus (`MAX_PHONES` : un tour d'appels tient dans la plus courte
  période ; compte et ajout dans une transaction, la table verrouillée, sur une connexion à
  part) ; un prénom de 1 à 40 caractères sans caractère de contrôle ni invisible (catégorie
  Unicode Cf) ; une adresse Bluetooth stricte (`nabpresence::Address` : six paires
  hexadécimales, ni tout à zéro ni tout à un, gardée en majuscules, forme que la table vérifie
  aussi ; à la saisie, `Address::from_typed` est tolérant : 40 caractères au plus, minuscules,
  séparateurs `:`, `-`, `.` ou espaces entre deux paires, ou aucun, caractères invisibles Cf d'un
  copier-coller ignorés ; chaque refus dit quoi corriger, un caractère de contrôle montré par son
  code `U+XXXX`) ; un geste de la liste fermée ou une chorégraphie enregistrée qui existe ; un
  délai de 5 à 1440 minutes ; des heures `HH:MM`. Ni le prénom ni l'adresse déjà dans la liste
  (l'adresse d'abord, avec le prénom qui l'a). Une phrase de 1 à 120 caractères, sur une ligne, sans
  caractère invisible, avec au plus 5 `{prénom}` (le texte dit reste sous les 300 caractères du
  serveur avec le plus long prénom) ; 10 phrases au plus par téléphone et pour tout le monde
  (compte et ajout comme pour les téléphones).
- Vie privée : avant de lire, la ligne efface ce qui a plus de 24 heures
  (`nabpresence::status::PURGE`) et n'affiche rien de plus vieux ; accueil coupé, tous les états
  sont oubliés (`FORGET`). Elle ne connaît que le prénom saisi : jamais le nom Bluetooth d'un
  téléphone (nabz-bt ne le lit pas).
- Le problème du Bluetooth est écrit par nabz sous forme de clé et traduit par la ligne.

### Garenne

La ligne de la Garenne (`src/pages/warren.rs`, `templates/nabwarrend/settings.html`, page
Services, rubrique Messages ; `warren` dans le code, `nabwarrend` pour ses tables), lue par nabz
(`src/warren/`, voir `docs/garenne.md` et `docs/protocole-garenne.md`) : tables
`nabwarrend_config` (une ligne : `enabled`, `name`, `speak_messages`, l'appairage demandé
`pairing_role`, `pairing_code`, `pairing_expires`, `leave_requested` ; écrits par nabz :
`public_key`, `pairing_state`, les dernières oreilles, `relays_connected`, `state_at`,
`waiting_clock`), `nabwarrend_member` (écrite par nabz), `nabwarrend_human` et
`nabwarrend_relay`, migration `0006_warren`. Le contrat commun avec nabz (huit lapins au plus,
huit relais, adresse d'un relais) est le module `nabpresence::warren`. Formulaire POST
`action=settings`, `propose`, `accept` (`code`), `cancel`, `leave`, `add_human` (`name`, `key`),
`remove_human` (`id`), `add_relay` (`url`) ou `remove_relay` (`id`) ; chaque enregistrement
prévient nabz (SIGUSR1).

- Les codes : quatre mots tirés par le générateur du système dans `data/mots-garenne.txt` (liste
  française de BIP-39 sans accents, licence MIT, sa notice dans le fichier), dix minutes ; un code
  saisi est accepté quelle que soit sa casse, ses accents et ce qui sépare ses mots.
- Vérifiés : une clé `npub1…` (ou 64 chiffres hexadécimaux), 16 personnes au plus ; une adresse
  de relais lue par `nabpresence::warren::RelayUrl` (`wss://`, `ws://` seulement pour un relais de
  la maison), gardée sous sa forme écrite par `Display` ; 8 relais au plus (compte et ajout dans
  une transaction, la table verrouillée) ; un nom de 1 à 40 caractères sans caractère invisible.
- La ligne montre l'empreinte de trois mots de chaque clé (SHA-256, 33 bits) pour vérifier un
  mariage, « En attente de l'heure » tant que nabz attend l'heure du réseau, et masque « Donner
  un code » quand la famille a huit lapins.

### nabblockly

nabblockly (jeu de programmation par blocs, application Erlang à part,
`/opt/nabz/donnees/nabblockly`, port 8080) tourne sous `nabblockly.service`. Il est **arrêté par
défaut**, y compris au démarrage du lapin : rien dans l'installation (`install.sh`,
`installer-paquet.sh`, `nabz-upgrade`, `retrait-python.sh`) ne l'active, et nabz-wifi ne le
relance après le point d'accès que s'il est activé (`systemctl is-enabled`). La ligne
(`src/pages/nabblockly.rs`, `templates/nabblockly/settings.html`) :

- lit son état sans privilège : `/bin/systemctl show --property=LoadState
  --property=ActiveState --property=UnitFileState nabblockly.service` (`LoadState=not-found` :
  pas installé, aucun bouton ; en marche : `ActiveState` `active` ou `reloading` ; démarré avec
  le lapin : `UnitFileState=enabled`, comme le `is-enabled` de nabz-wifi ; autre chose, ou pas
  de réponse : état illisible, aucun bouton). Une seule commande plutôt que `is-active` et
  `is-enabled` : elle distingue l'unité absente d'un systemctl qui ne répond pas ;
- propose **Démarrer** sauf s'il est en marche et activé, **Arrêter** s'il est en marche ou
  activé, **Redémarrer** s'il est en marche ; le POST refait la même vérification et ne lance
  rien d'autre (rien du tout si l'unité manque), puis renvoie la ligne, avec l'erreur de la
  commande si elle a échoué. Une action à la fois (verrou dans nabweb-rs ; la ligne désactive
  ses boutons pendant l'action), 45 s au plus (nginx abandonne à 60 s) ;
- construit le lien « Ouvrir nabblockly » dans le navigateur (`http://` + nom d'hôte de la
  page + `:8080/`) : rien ne vient de l'en-tête `Host`.

Commandes, par `sudo -n`, avec les règles exactes (sans joker) de `nabweb.sudoers` :

| Bouton | Commande |
|---|---|
| Démarrer | `/bin/systemctl enable --now nabblockly.service` |
| Arrêter | `/bin/systemctl disable --now nabblockly.service` |
| Redémarrer | `/bin/systemctl restart nabblockly.service` |

`nabweb-rs check` les vérifie (`sudo -n -l`). La ligne est sur la page Connexions.

### Sauvegarde

Section Sauvegarde de la page Système (`src/pages/backup.rs`, `templates/system-info.html`) :
`POST /system-info/backup` (formulaire classique : le navigateur télécharge la réponse), session
et jeton CSRF comme toute modification, plus le **mot de passe de l'interface redemandé** dans
une fenêtre (`<dialog>`, `data-dialog` et `data-download` de `nabz.js`), vérifié comme à la
connexion (`Auth::check_password` : Argon2id, une seconde d'attente après un mot de passe faux).
Puis :

- un refus, quel qu'il soit, renvoie à la page Système (303 vers
  `/system-info/?refus=<code>#backup`), qui affiche une raison courte et traduite dans la section
  Sauvegarde (`system::Refusal`) : mot de passe faux (`backup-password`), autre téléchargement en
  cours (`backup-busy`), verrou des mises à jour tenu (`backup-locked`), échec (`backup-failed`),
  trop long (`backup-too-long`) ;
- une sauvegarde à la fois (permis du sémaphore `App::backups`, gardé jusqu'à la fin de
  nabzctl, pas seulement du téléchargement) ; nabzctl prend aussi le verrou des mises à jour ;
- `sudo -n /opt/nabz/bin/nabzctl backup -` (`commands::BACKUP`, mots figés, rien de la requête ;
  entrée standard fermée ; règle de `nabweb.sudoers`, vérifiée par `nabweb-rs check`) ; sudo
  tourne dans son propre groupe de processus ;
- nabzctl n'écrit rien sur sa sortie standard avant la fin du dump : sans premier octet (refus,
  échec), la page Système revient avec sa raison ; le verrou tenu se reconnaît au code de sortie
  75 de nabzctl (EX_TEMPFAIL, transmis par sudo) ; la sortie d'erreur de nabzctl va au journal
  seulement (elle nomme des chemins) ;
- avec un premier octet : 200, `Content-Type: application/gzip`, `Content-Disposition:
  attachment; filename="nabz-sauvegarde-AAAAMMJJ-HHMM.tar.gz"` (heure du lapin), `Cache-Control:
  no-store`, `X-Content-Type-Options: nosniff` ; l'archive part par morceaux d'au plus 64 Kio, à
  mesure que nabzctl l'écrit (rien de gros en mémoire). nabweb-rs ne s'arrête pas pour
  inactivité pendant l'envoi ;
- un échec en cours d'envoi (nabzctl qui échoue, ou silencieux 15 min) coupe la réponse (par
  morceaux, sans sa fin) : le navigateur marque le téléchargement en échec ; nginx la transmet
  coupée (`location = /system-info/backup` de `nginx-site.conf` : HTTP/1.1, sans tampon,
  `proxy_read_timeout 20m`) ;
- un navigateur qui s'en va, avant ou pendant l'envoi : nabweb-rs envoie SIGTERM à sudo, qui le
  relaie à nabzctl (sudo garde l'utilisateur réel nabweb : le noyau permet le signal ; dans son
  propre groupe de processus, sinon il ne relaierait rien) ; nabzctl arrête pg_dump s'il tourne,
  retire son dump et s'arrête. Encore là après `STOP_GRACE` (10 s) : SIGKILL, que sudo ne peut
  pas relayer (nabzctl s'arrête alors à sa prochaine écriture, la sortie étant fermée, et laisse
  son dossier dans `/var/backups`, que la sauvegarde suivante retire).

Pourquoi sudo et pas une unité systemd à part : `nabweb.service` n'a ni `NoNewPrivileges` ni
filtre d'appels système, et les autres actions privilégiées passent déjà par des règles sudo aux
mots figés ; nabzctl tourne alors dans le groupe de contrôle de `nabweb.service`.

### Applications tierces

Le contrat est dans [docs/applications-tierces.md](../../docs/applications-tierces.md). Côté
nabweb-rs :

- `src/applis.rs` lit les manifestes de `/opt/nabz/applis/*/manifeste.json` (champs exacts,
  longueurs bornées ; le nom est celui du dossier ; un dossier ou un manifeste en lien
  symbolique est refusé ; un manifeste invalide est ignoré, avec un message au journal) ;
- une ligne par application installée, page Services (rubrique Jeux et surprises) pour celles
  livrées avec nabz, page Connexions pour celles installées depuis une adresse
  (`/services/applis/<nom>`, `src/pages/applis.rs`, `templates/applis/card.html`) : nom et
  description dans la langue de l'interface (du texte, échappé), version, type, état de son
  unité principale (la socket d'une page, l'unité de service d'un service ; lu comme celui de
  nabblockly, `src/units.rs`), Démarrer et
  Arrêter (une action à la fois, verrou partagé avec nabblockly ; les boutons sont envoyés
  avec les champs du formulaire par `static/nabweb/nabz/nabz.js`, attribut `data-action`), lien
  `Ouvrir <nom affiché>` vers `/applis/<nom>/` ;
- Démarrer, Arrêter et Désinstaller passent par `sudo -n /usr/local/sbin/nabweb-appli`
  (`Privileged::appli_tool`), la demande (`start <nom>`, `stop <nom>`…) sur l'entrée standard ;
  règle sans argument dans `nabweb.sudoers`, vérifiée par `nabweb-rs check`. Le script (fichier
  `nabweb-appli` de ce dossier) ne fait que filtrer les mots (action connue, nom valide, rien de
  plus) et lance `nabweb-rs appli-tool` par `systemd-run` ; l'outil refuse une application sans
  manifeste ou sans unité principale, un dossier ou un manifeste en lien symbolique ; à l'arrêt,
  il arrête le programme même si une désactivation échoue ;
- les applications installées depuis une adresse (`src/externes.rs` : format de la
  publication, vérifications, réglages ; `src/fetch.rs` : téléchargement en HTTPS, adresses
  privées refusées ; `src/pages/externes.rs` : la ligne ; `src/appli_tool.rs` : l'outil root) :
  dans `/opt/nabz-applis`, des services sans page (une page serait servie sur la même origine
  que l'interface), leur unité de service écrite par nabz (`applis::external_unit`), jamais de
  socket ; leur ligne
  a en plus l'auteur, l'empreinte de sa clé et Désinstaller ; les actions qui donnent des
  droits redemandent le mot de passe (`Auth::confirm`, 5 minutes par session) ;
- `/session` répond à l'`auth_request` de nginx (`nginx-site.conf`), qui sert `/applis/<nom>/`
  depuis `/run/nabz-appli-<nom>.sock` et répond 303 vers `/login` sur 401 ; nginx lui donne le
  nom de l'application (`X-Nabz-Appli`) : 403 si elle n'est pas livrée avec nabz ; nginx ne transmet
  pas le cookie de session à l'application, retire ses `Set-Cookie`, ignore ses `X-Accel-*` et
  ajoute `frame-ancestors 'none'`. Le cookie de session a `Path=/` : il couvre `/applis/`.
  `test-nginx.sh` essaie ce site dans nginx 1.18 (Docker).

## Plan

- **Phase 2 : toutes les lignes.** Faite (voir Avancement). Aucune ligne n'envoie de
  formulaire `multipart`.
- **Phase 3 : système, tags NFC, mise à jour.** Faite (voir Avancement).
- **Phase 4 : bascule.** Faite (ci-dessous) : nabweb-rs sert l'interface du lapin.
- **Phase 5 : sans Python.** Le schéma appartient à nabweb-rs (`nabweb-rs migrate`, « Schéma
  de la base »), les fichiers statiques et les traductions sont dans ce dossier, la mise à
  jour passe par les archives de version (`nabz-upgrade`). Sur un lapin existant,
  `retrait-python.sh` (`nabz-rs/paquet/`) retire Django, gunicorn et le virtualenv, quand
  l'utilisateur l'a décidé. Django reste dans le dépôt comme référence des migrations.

## Bascule (phase 4)

Ce qui change : seule l'unité `nabweb.service`. Celle de nabweb-rs (`nabweb.service` de ce
dossier) est installée en `/etc/systemd/system/`, où elle masque celle de Django
(`/lib/systemd/system/`, posée par l'install.sh de pynab). nginx, `nabweb.socket`, l'utilisateur
`nabweb`, les règles sudo, la base et les fichiers statiques ne changent pas ; s'y ajoutent
l'outil du changement de mot de passe et sa règle sudo (ci-dessus, « Changer le mot de passe »),
que le retour laisse en place. Django reste installé pendant l'observation.

**Sans mot de passe enregistré, l'interface est fermée** : la bascule le demande d'abord, et
refuse de se faire sans lui.

1. Compiler (`./build.sh`) et copier sur le lapin, dans `/tmp/nabweb-rs/`, comme pour nabz
   (`docs/dev/deployer-a-la-main.md`, « Déployer ») :
   `target/arm-unknown-linux-musleabihf/release/nabweb-rs`, `nabweb-rs/nabweb.service`,
   `nabweb-rs/bascule.sh`, `nabweb-rs/nabweb-password`, `nabweb-rs/nabweb-password.sudoers`.
   Comparer les empreintes.
2. En root sur le lapin, dans `/tmp/nabweb-rs/` :
   ```sh
   ./bascule.sh mot-de-passe   # l'utilisateur choisit le mot de passe (8 caractères au moins)
   ./bascule.sh verifier       # nabweb-rs check sous nabweb : socket, base, clé, mot de passe, sudo, nabd
   ./bascule.sh installer      # outil nabweb-password et sa règle sudo, unité nabweb-rs, arrêt de gunicorn ; la requête suivante démarre nabweb-rs
   ```
3. Observer : se connecter à `http://<lapin>/`, parcourir les pages et lignes ;
   `journalctl -u nabweb -f`. `./bascule.sh etat` dit quelle interface sert.
4. **Retour à Django, en une commande** : `./bascule.sh retour` (l'unité de `/etc` est
   retirée ; le binaire et le mot de passe restent pour une autre bascule).

`nabweb-rs check` peut se lancer seul : `sudo -u nabweb /opt/nabz/bin/nabweb-rs check`. Il
vérifie la socket `/run/nabweb.sock`, les fichiers statiques (`NABWEB_STATIC`), la clé
secrète, le mot de passe, PostgreSQL, les règles sudo des pages (`sudo -n -l <commande>`) et nabd
(avertissement seulement : les pages s'affichent sans lui).

La procédure est essayée à blanc par `test-bascule.sh` (Docker, arborescence jetable,
systemctl remplacé par `echo`) : refus sans mot de passe, réglage du mot de passe, bascule (avec
l'outil du mot de passe et sa règle sudo), état, retour, refus quand la vérification échoue.

## Tests

```sh
cd nabz-rs
./build.sh test --workspace --target x86_64-unknown-linux-gnu   # tests sans base
nabweb-rs/test-web.sh                                          # avec base, schéma et adoption
nabweb-rs/test-bascule.sh                                      # bascule et retour, à blanc
nabweb-rs/test-nginx.sh                                        # site nginx des applications tierces
./test-armv6.sh                                                # binaires ARMv6 sous qemu (arm1176)
```

`test-web.sh` (Docker, images épinglées) crée trois PostgreSQL jetables, 17 (celui de l'image de
carte SD), 15 et 13 (celui du lapin sous Raspbian 11), et charge dans chacun la base de
référence `migrations/reference-pynab.sql` (voir « Schéma de la base ») ; il lance sur
PostgreSQL 17 et 15 les tests Rust marqués `#[ignore]` (ceux qui demandent la base : ceux de
nabweb-rs, dont les cartes sur leur base migrée `nabweb_cards`, et ceux de nabz dont le nom
contient `postgres`, voir `nabz-rs/src/testdb.rs`), puis
joue `nabweb-rs migrate` sur les trois (base neuve, puis adoption de la base de référence). Les
pages sont testées en Rust (faux nabd, faux `nabz-upgrade`) ; jusqu'à la 0.1.1, `parite.py` les
comparait aussi à celles de Django. Les appels aux services de l'Internet (Météo-France,
Mastodon, Telegram, serveur de messages) sont testés avec de faux serveurs. Toute page portée y
ajoute ses lignes.

En développement, sans systemd :

```sh
NABWEB_SECRET_KEY_FILE=clé NABWEB_PASSWORD_FILE=mdp NABWEB_DATA_DIR=../donnees NABWEB_STATIC=nabweb-rs/static \
  target/x86_64-unknown-linux-gnu/debug/nabweb-rs serve --listen 127.0.0.1:8000
```
