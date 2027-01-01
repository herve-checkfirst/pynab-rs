**English** · [Français](README.md)

# nabweb-rs: the rabbit's web interface in Rust

`nabweb-rs` replaces the Django interface `nabweb` (Django 4.2, Python 3.9, about 46 MB of
memory, an end-of-life stack): it is the rabbit's interface. Django left the repository after
0.1.3: all that remains is a frozen snapshot of the database it created on a rabbit
(`migrations/reference-pynab.sql`), to test the adoption (see "Database schema"). The
page-by-page comparison with Django (parity) was used for the port; it has been removed
since 0.1.2. Since nabz 1.4, the pages are: Rabbit (`/`: state, clock, voice), Services
(what it does by itself, by category), Connections (its links with other systems), NFC tags,
Choreographies, System (upgrade, state, hardware, access, backup, power) and Help; the place of
each service is in `src/services.rs`.

The porting specification is [INVENTAIRE.md](INVENTAIRE.md) (in French): all the routes, templates,
tags, JavaScript calls and pitfalls of the Django interface (state of Django, kept as is).

## Architecture

| Choice | Decision |
|---|---|
| Server | axum 0.8 (HTTP/1 only), tokio on a single thread (the Pi Zero has only one core). |
| Templates | askama 0.16, compiled into the binary, in `templates/`: ports of the Django templates. |
| Database | The schema belongs to nabweb-rs: `nabweb-rs migrate` (see "Database schema"). No ORM: tokio-postgres, one connection opened when first needed and reopened if PostgreSQL restarts. Django's singletons (`Config.load()`) are the record `id = 1`, created with the model's default values, repeated in the code. |
| Translations | The French `.po` files, in `locale/<application>/fr_FR/LC_MESSAGES/`: those of the Django applications, moved here unchanged, read **at compile time** (`build.rs`, `src/po.rs`) and merged as Django does (the first application of `INSTALLED_APPS` that translates wins), plus `locale/nabweb-rs/fr_FR/LC_MESSAGES/nabweb-rs.po` for the new texts. Without a translation: English. Language: the rabbit's (`nabd_config.locale`), like Django's middleware. |
| Login | New (Django had none): optional password (without one, the interface is open, as with pynab), Argon2id hash in `/etc/pynab/nabweb-password` (root:nabweb 0640), set from the System page or by `nabweb-rs password`. Session: signed cookie (HMAC-SHA256, Django's key `/etc/pynab/secret_key`), `HttpOnly`, `SameSite=Strict`, 30 days, nothing on the server; changing the password closes all sessions. |
| CSRF | Token derived from the session, sent as with Django (field `csrfmiddlewaretoken` or header `X-CSRFToken`, read from `<meta name="csrf-token">` by `static/nabweb/nabz/nabz.js`). In addition, any modifying request (POST, PUT…) whose `Origin` header is not the rabbit's address is refused. |
| Operation | Like nabweb: user `nabweb`, socket `/run/nabweb.sock` from `nabweb.socket` (www-data:nabweb 0660: only nginx and the nabweb group connect to it; `LISTEN_FDS` activation), exits after `NABWEB_IDLE_EXIT_S` seconds without a request (systemd keeps the socket), privileged actions through `sudo -n` with the rules of `nabweb.sudoers` (same commands; the volume one is in
`nabweb-volume.sudoers`, installed only if `/usr/local/sbin/nabz-volume` is owned by root), requests
to nabd on `127.0.0.1:10543`, same error messages as `nabcommon/services.py`. Unit: `nabweb.service`
in this directory. |
| Static files | **nginx serves all of `/static/`** (Django never served the static files on the rabbit). The files are in `static/` of this directory (`static/nabweb/`, `static/nabbookd/`, taken from `nabweb/static/` and `nabbookd/static/`), installed in `/opt/nabz/share/nabweb/static` (`NABWEB_STATIC`); nginx site: `nginx-site.conf`. nabweb-rs only computes the `?v=` fingerprint of the nabz theme (modification date, like the `nabz_static` tag). |
| JSON | The responses read by the JavaScript keep exactly their fields. |
| Internet services | Météo-France (place search), Mastodon, Telegram (`getMe`), message server: reqwest with rustls, like nabz; responses read up to 256 KiB (`src/http.rs`, like `nabz-rs/src/http.rs`), no redirect followed, errors without the URL. Their addresses are settings: the tests replace them with fake servers. |

Pages without login:

- `/login`, which uses only static files (served by nginx);
- `/nabz/shutdown`: the webhook of the "Shut down" NFC tag, called by the rabbit itself; it
  only answers requests coming from 127.0.0.1 or ::1 (last address of `X-Forwarded-For`,
  added by nginx), and refuses `HEAD` (which, with Django, also shut the rabbit down);
- `/nabmastodond/oauthcb`: the return from the Mastodon instance after authorisation. It is a
  navigation coming from another site: the session cookie (`SameSite=Strict`) is not
  sent. Instead, the page checks the OAuth `state` parameter, signed by nabweb-rs when it
  started the connection;
- `/session` (GET): nginx's question before serving a third-party application
  (`auth_request`, always a GET: the application checks the origin of its changes itself); 204
  and the rabbit's language (header `X-Nabz-Locale`) if the request carries a session, 401
  otherwise. See "Third-party applications" below.

Without a stored password (file missing or empty), the interface is open, as with pynab: every
request gets a session without logging in. The password is optional; it is chosen or removed on
the System page (see below). If the file exists but cannot be read, no page is served.

### Changing the password

Once logged in, System page, Access section, **Interface password**
(`POST /system-info/password`; up to nabz 1.3, on the home page, with the language): current
password, then the new one twice (8 to 1024 characters), and **Change the password**; with
neither a new password nor a confirmation, the password stays (the current password alone,
which the browser may fill in, is ignored). Refusals (wrong current password, different
confirmation, too short or too long) are shown above the form; a wrong
current password delays the following attempts by one second, like the login. Two
simultaneous changes go through one after the other: the second checks its current password
against the new one. The change closes all sessions: the login page opens, with a message.

**Remove the password** (same form, `remove=true`, with the current password) has the same tool
write an empty file: the interface is open again, as with pynab. Under the backup, the advice to
change the password if the archive gets lost only shows when there is one.

nabweb-rs (user `nabweb`) cannot write to `/etc/pynab`: it computes the Argon2id hash of the
new password and passes it, **on standard input**, to the tool
`/usr/local/sbin/nabweb-password` (file `nabweb-password` in this directory), run through
`sudo -n` (rule `nabweb-password.sudoers`, without argument). The tool refuses anything that is
not an Argon2id hash in PHC format with nabweb-rs's parameters
(`$argon2id$v=19$m=19456,t=2,p=1$sel$empreinte`, base64) or is longer than 256 bytes, then writes
`/etc/pynab/nabweb-password` in one go (temporary file in `/etc/pynab`, root:nabweb 0640,
renamed). The clear-text password never leaves nabweb-rs: neither command line nor log.
`bascule.sh installer` installs the tool and its rule (checked by `visudo -c`), `nabweb-rs check`
checks the rule.

### Sources

| File | Role |
|---|---|
| `src/main.rs` | Command line: `serve [--listen ADDRESS]` (default), `password [--file FILE]`, `check`, `migrate`. |
| `src/migrate.rs`, `migrations/` | `nabweb-rs migrate`: embedded SQL migrations, adoption of a database created by Django. |
| `src/check.rs` | `nabweb-rs check`: is the rabbit's configuration ready? |
| `src/settings.rs` | Settings through environment variables (`NABWEB_*`), the rabbit's values by default. |
| `src/server.rs` | systemd socket or TCP, stop on SIGTERM or after inactivity. |
| `src/app.rs` | Shared state, routes, common checks (activity, login, Origin, CSRF, security headers as with Django), rendering helpers. |
| `src/auth.rs` | Password, sessions, CSRF tokens. |
| `src/i18n.rs`, `src/po.rs`, `src/catalogs.rs`, `build.rs` | Translations: `t()` and `pt()` (with context), escaped by askama; `t_html()` for the messages that hold HTML only (link, bold), never in a tag (test); `blocktrans` (escaped values), plurals, `escapejs`. |
| `src/dates.rs` | Django's `date` filter for the rows' formats (names of months and days). |
| `src/http.rs` | Client for the Internet services. |
| `src/db.rs` | PostgreSQL connection, the rabbit's language. |
| `src/nabd.rs` | nabd protocol client. |
| `src/commands.rs` | Privileged commands (sudo). |
| `src/units.rs` | State of a systemd unit (`systemctl show`), for the rows of nabblockly and of the third-party applications. |
| `src/applis.rs` | The third-party applications: manifests (`/opt/nabz/applis/<name>/manifeste.json`, `/opt/nabz-applis/<name>/…`), the unit written by nabz for an application installed from an address and the check of the units (`external_unit`, `check_units`). |
| `src/externes.rs` | The applications installed from an address: paths, settings, format of a publication, verification (`verify`, `admit`, shared with the tool), `verify-appli`. |
| `src/fetch.rs` | Downloading a publication: HTTPS only, addresses of the rabbit, link-local and (unless the setting allows it) of the local network refused. |
| `src/appli_tool.rs` | The root tool `nabweb-rs appli-tool` (run by `nabweb-appli`): start, stop, install, uninstall, put back in order, SSH, settings. |
| `src/ssh.rs` | The SSH server of the rabbit: units looked for, open connections (row and tool). |
| `src/pages/ssh_access.rs`, `nabweb-ssh`, `nabweb-ssh.sudoers` | The "Advanced access (SSH)" section of the System page, folded: the password of root and dietpi, public keys. The root tool `nabweb-ssh` (installed in `/usr/local/sbin`, four actions allowed by its sudo rule) reads everything on its standard input and checks the form again; nothing is logged. With a password on the interface, it is asked again. |
| `src/files.rs` | All-or-nothing writing of the files shared with the other programs (choreographies, remembered tags). |
| `src/services.rs` | The services and their rows (Django's order). |
| `src/pages/` | One page or row per module: `home`, `login`, `nabz`, `clock`, `eightball` (Magic 8 Ball), `songs` (What's this song?), `cadavres` (Exquisite corpses), `frequency` (Surprise and tai chi), `weather` (weather and air quality), `tags` (IFTTT, radio tags, webhook), `radios` (Radio row), `books`, `birthdays`, `messages`, `telegram`, `mastodon`, `rfid` (NFC tags, and the tags remembered by the rabbit), `system` (and the "Shut down the rabbit" tag), `upgrade`, `help`, `micro`, `choreographies` (the model and its encoding are in the shared crate `nabchor`), `nabblockly`, `applis` (rows of the third-party applications, route `/session`), `externes` (installing a third-party application from an address), `ssh` (SSH row of the System page), `ssh_access` (Advanced access section of the System page), `tool_log` (log of the tool in the rows), `mqtt` (MQTT and Home Assistant row), `podcasts` (Podcasts row and podcast tags), `presence` (row of Welcome home), `warren` (Warren row), `speaker` (Bluetooth speaker row), `automations` (Automations row), `offers` (sharing a tag in the Warren, NFC tags page). |
| `data/common_timezones.txt` | `pytz.common_timezones` from pytz 2024.1 (version in pynab's `requirements.txt`), list of time zones of the Clock row. |

Vocabulary: a *row* is one block of a page of the interface (the Clock row, the MQTT row);
the code calls it a *card* (`card` in the templates and CSS classes). A line of a table of the
database is a *record*. A *category* is a group of rows of the Services page (House, News, Games
and surprises, Messages; `Category` in the code, CSS class `category`); *family* is kept for the
rabbits married in the Warren.

Words of the displayed texts:
- *Delete* (*Supprimer*) erases what the person wrote themselves: a birthday, a scheduled
  message, a choreography, which would have to be made again. *Remove* (*Retirer*) takes off the
  rabbit's list a thing that exists elsewhere: a podcast, a phone, a person, a relay, a key, an
  account, the password.
- *Cancel* (*Annuler*) closes a confirmation window without doing anything; elsewhere, the text
  is *Reset* (« Défaire les changements »). A confirmation opens in a *window* (*fenêtre*).
- An error says what happened, then what to do; the retry reads "if it happens again" (« si cela
  recommence »), and the English uses the plain imperative, without "Please".
- Quotation marks are « » in French and “ ” in English (no escaping in the `.po` files).

Environment variables (all optional): `NABWEB_DATA_DIR` (`/opt/nabz/donnees`: the data
directory, sounds and choreographies of the services, saved choreographies, remembered tags),
`NABWEB_STATIC` (`/opt/nabz/share/nabweb/static`), `NABWEB_DATABASE` (`host=/var/run/postgresql
user=pynab dbname=pynab`), `NABWEB_SECRET_KEY_FILE` (`/etc/pynab/secret_key`),
`NABWEB_PASSWORD_FILE` (`/etc/pynab/nabweb-password`), `NABWEB_TIMEZONE_FILE` (`/etc/timezone`),
`NABWEB_NABD` (`127.0.0.1:10543`), `NABWEB_METEOFRANCE_URL` (tests), `NABWEB_IDLE_EXIT_S` (0:
never), `RUST_LOG` (`info`). `NABWEB_ROOT`, the former name of `NABWEB_DATA_DIR` (up to
0.1.3), is refused with a clear message: nabweb-rs does not start rather than serve another
folder than nabd and nabz.

`NABWEB_ALLOWED_HOSTS` was read only by Django (`nabweb/settings.py`, removed):
the rabbit's names accepted in the `Host` header, in addition to its host name, `.local` and
its addresses, comma-separated (for example `NABWEB_ALLOWED_HOSTS=monlapin.example`).
nabweb-rs does not check `Host`: it sits behind nginx, and refuses modifications whose
`Origin` header is not the rabbit's address (see CSRF).

Figures: static ARMv6 binary of 4.2 MB since phase 2 (2.3 MB in phase 1: rustls
and reqwest, for the Internet services, make up most of it); in memory, 3.7 MB in
phase 1 (measured on the server, x86_64), with a peak of 23 MB while checking a
password (Argon2id, 19 MiB, recommended default parameters), released at once; Django:
about 46 MB.

## Static files on the rabbit

The static files and the nginx site come from this directory, in the release archive
(`nabz-rs/paquet/fabriquer-paquet.sh`): `installer-paquet.sh` (installation and upgrade)
puts them in `/opt/nabz/share/nabweb/static` and `/etc/nginx/sites-enabled/pynab`.

Going back to the old site, which serves `/opt/pynab/nabweb/static`: possible only before
`retrait-python.sh`, which deletes those files (it refuses to do so as long as the nginx site
does not serve `/opt/nabz/share/nabweb`).

## Third-party applications: checking a publication, root tool

- `nabweb-rs verify-appli FOLDER` checks the publication of a third-party application in
  `FOLDER` (`SHA256SUMS`, `SHA256SUMS.sig`, `auteur.pub` and the archive) as the rabbit does
  before installing it, and shows what would be written, units included. For authors: see
  [Publishing an application](../../docs/en/applications-tierces.md#publishing-an-application).
- `nabweb-rs appli-tool ACTION [ARGUMENT]` (hidden): run as root by the `nabweb-appli` tool
  (sudo, then `systemd-run` in a unit of its own) for `start`, `stop`, `install`, `reinstall`,
  `uninstall`, `ssh`, `install_from_address` and `private_addresses`, and by
  `nabz-upgrade-reprise.service` for `recover-all` at boot; fixed paths, nothing read from the
  environment (`src/appli_tool.rs`).

## Release signatures

`nabweb-rs verify-signature CLÉ FICHIER SIGNATURE` checks the Ed25519 signature of a release
(`SHA256SUMS`) for `nabz-upgrade`: the rabbit's OpenSSL 1.1.1 cannot verify an Ed25519
signature from the command line. Exit code 0 if it is valid (nothing is printed),
1 otherwise, with the reason on standard error (unreadable key or key of another type,
signature of the wrong size, wrong signature, file larger than 1 MiB).

- `CLÉ`: Ed25519 public key in PEM (SubjectPublicKeyInfo, as from `openssl pkey -pubout`);
  any other key (RSA, EC…) is refused;
- `FICHIER`: the signed file, as is;
- `SIGNATURE`: the 64 raw bytes of a pure Ed25519 signature (not Ed25519ph), as from
  OpenSSL 3's `openssl pkeyutl -sign -rawin`.

It reads no setting and connects to nothing. The verification is ring's, already
in the binary for rustls. Tests (`src/signature.rs`): vectors 1 and 2 of RFC 8032, a
set made by OpenSSL 3 (throwaway key), modified file, signature from another key, truncated
signature, RSA and EC keys, invalid PEM.

## Database schema

`nabweb-rs migrate` creates or updates the schema of the PostgreSQL database
(`NABWEB_DATABASE`), which nabweb-rs, nabz and nabd-rs read and write:

- the migrations are SQL files in `migrations/`, embedded in the binary and applied
  in order; each one is recorded in the `nabz_migrations` table (number, name, date,
  `adopted`). A `migrate` is a single transaction (all or nothing), under a lock (two
  simultaneous `migrate` runs wait for each other, 30 s at most: `lock_timeout`); a migration
  file therefore contains neither `BEGIN` nor `COMMIT` (a test checks it). A recorded version
  that the binary does not know (database migrated by a newer version) is reported;
- the first one, `0001_django.sql`, is the exact final state of pynab's Django migrations
  (`pg_dump --schema-only` normalised, made once, while Django was still in the repository),
  with the list of applied Django migrations, `migrations/django_migrations.txt`.
  `migrations/reference-pynab.sql` is a frozen snapshot of the database they created on a
  rabbit (schema and data; how it was made is at the top of the file): `test-web.sh` loads it
  and checks that
  `nabweb-rs migrate` on an empty database gives the same schema, apart from the default
  values of the settings (pg_dump normalised by
  `migrations/normaliser-schema.sh`), apart from the nabz-specific tables, whose presence it
  checks separately; a test of `src/migrate.rs` checks that `django_migrations.txt` and the
  `django_migrations` records of the snapshot agree;
- the following migrations are nabz's, without a Django model: `0002_mqtt.sql` (table
  `nabmqttd_config` of the MQTT row), `0003_bookmarks.sql` (name `bookmarks`, table
  `nabbookd_bookmark`, the books' bookmarks), `0004_podcasts.sql` (tables `nabpodcastd_config`,
  with its single record, and `nabpodcastd_feed`), `0005_presence.sql` (tables
  `nabpresenced_config`, with its single record, and `nabpresenced_phone`), `0006_warren.sql`
  (tables `nabwarrend_config`, with its single record, `nabwarrend_member`, `nabwarrend_human` and
  `nabwarrend_relay`, with three default relays), `0007_settings.sql` (name `settings`: the default
  values of the settings of every service, in the database (`ALTER COLUMN … SET DEFAULT`), those of
  pynab's models or of nabz for its own services, and the record `id = 1`; `ON CONFLICT DO NOTHING`:
  a rabbit that already has its records keeps them), `0008_people.sql` (the people of the Warren:
  `admin`, `read_aloud`…), `0009_voices.sql` (name `voices`: tables `nabmessagesd_scheduled` and
  `nabpresenced_phrase`, with the three phrases offered, and column
  `nabpresenced_phone.speak_phrase`), `0010_heartbeat.sql` (table `nabd_heartbeat`, the colour
  of the heartbeat), `0011_songs.sql` (tables `nabsongd_config`, with its single row, and
  `nabsongd_song`, the songs recognised), `0012_radios.sql` (table `nabradio_station`),
  `0013_gestures.sql` (table `nabd_gesture`, the action of each gesture), `0014_climate.sql`
  (tables `nabd_climate`, with its single row, the settings of the room, and `nabd_climate_reading`,
  its history), `0015_librivox.sql` (tables `nablibrivox_*`, the audio books), `0016_gesture_tuning.sql`
  (table `nabd_gesture_tuning`, with its single row, the sensitivity of the gestures),
  `0017_climate_steady.sql` (column `nabd_climate_reading.board_steady_temperature`, the board
  without the heat of the rabbit), `0018_nostr_help.sql` (columns of the alerts in
  `nabwarrend_human` and `nabwarrend_config`, the box of the remote help, and table
  `nabwarrend_help`, its last actions), `0019_automations.sql` (table `nabautomationsd_config`,
  with its single row, the Automations row), `0020_radio_directory.sql` (column
  `nabradio_station.favorite`, the favourite radios, and tables `nabradio_directory_config`, with
  its single row, and `nabradio_directory`, the directory of radios copied by nabz),
  `0021_tag_offers.sql` (table `nabwarrend_offer`, what the family shares, and columns `share_*`
  of `nabwarrend_config`, the button "Share with the family", and column
  `nabpodcastd_feed.elsewhere`, a podcast received from the family), `0022_kin.sql` (tables
  `nabwarrend_record`, the family records received, `nabwarrend_kin`, the lineage, and
  `nabwarrend_crush`, the crushes, column `nabwarrend_member.role` and columns of the marriage in
  `nabwarrend_config`: intent of the code, family name and wedding date written by nabz alone,
  requests of the row read then cleared by nabz, `family_name_request`, `wed_at_request`,
  `forget_request`, `let_pass_request`; every date in milliseconds),
  `0023_chime.sql` (table `nabclockd_chime`, with its single row: the announcement of the
  hours, just the time or with a short remark), `0024_automations_sent.sql` (columns of
  `nabautomationsd_config`: the last send written by nabz, `sent_at`, `sent_outcome`,
  `sent_status`, and the button "Send a test", `test_asked_at` written by the row,
  `test_answered_at`, `test_outcome` and `test_status` by nabz), `0025_remote_journal.sql` (one
  more word, `journal`, in the CHECK of `nabwarrend_help.action`: the last errors sent by the
  remote help), `0026_messages_removed.sql` (table `nabmessagesd_removed`, the messages received
  removed from the list by the card, their row of `nabmessagesd_received` kept for nabz),
  `0027_rabbit_day.sql` (table `nabbirthdayd_rabbit_day`, with its single row: International
  Rabbit Day celebrated or not, and the message said in place of the phrase of the year),
  `0028_census.sql` (table `nabz_census`, with its single row: the answer of the owner to the
  count of the rabbits, `answer` NULL until answered, true or false),
  `0029_no_default_town.sql` (no default town any more for `nabweatherd_config.location` and
  `location_user_friendly`: a new database has no town, a rabbit already installed keeps its
  own), `0030_rabbit_day_greeted.sql` (column `greeted` of `nabbirthdayd_rabbit_day`: the day
  nabz greeted the family of the Warren for Rabbit Day, to greet it only once that day, even
  after a restart), `0031_scheduled_as_ready.sql` (column `as_ready` of
  `nabmessagesd_scheduled`: a message written in the card for this rabbit, said as soon as its
  voice, made by the rabbit without a server, is ready), `0032_rain_within_the_hour.sql`
  (columns `rain_aloud` and `rain_ahead` of `nabweatherd_config`: the rain within the hour said
  aloud, 15, 30 or 45 minutes ahead; column `rain_alerts` of `nabtelegramd_account`: the written
  alert this account asked for with /pluie; the first columns nabz adds to tables of pynab,
  which 1.23 and the python branch ignore), `0033_exquisite_corpses.sql` (tables
  `nabcadavred_config`, with its single row: the exquisite corpses said or not, how many a day
  at most, the kinds of sentences checked, the next moment, the sentences said that day and the
  "Say one now" button; `nabcadavred_name`: the names of the family and the pets;
  `nabcadavred_phrase`: the sentences drawn in advance by nabz, so that their voice is ready;
  `nabcadavred_voice`: their voices, removed once the sentence is gone), tables named `<app>_<model>` like Django's;
- each migration recorded in `nabz_migrations` must have the name of the file of the same
  number: otherwise (the same number for another migration), `migrate` refuses and names them,
  before changing anything, instead of saying the database is up to date (so is a test rabbit
  made with the image before 1.5, which recorded the settings as 0006, the number of the
  Warren: it is mended by hand). `nabweb-rs migrate --check` says what would be done, with the
  same refusals: `nabz-upgrade` asks the new version before installing it. It runs the
  migrations in a transaction rolled back at the end: nothing is changed, but their locks are
  taken while it checks (a table a service is using makes it wait, 30 s at most). Exit codes of
  `migrate` and `migrate --check`: 0 done (or nothing to do), **3** database refused (it will
  still be tomorrow: a number holding another migration, an incomplete Django database, an
  unknown database), 1 any other error (PostgreSQL out of reach, a lock waited for too long…:
  worth trying again later). Postgres tests bring to the same schema a new database, a pynab
  database and a 1.4.0 database;
- **adoption** of an existing database (a rabbit installed with Django): without `nabz_migrations`
  (or if it is empty), if `django_migrations` contains all the migrations of the list,
  `0001_django` is recorded as applied (`adopted = true`) without running it, then the
  following migrations are applied, in the same transaction; if any are missing, `migrate`
  refuses and names them (run Django's `manage.py migrate` first); Django migrations unknown to
  the list are reported and ignored. A database that has tables but neither of the two tracking
  tables is refused;
- the `django_*` and `auth_*` tables stay;
- the Django migrations insert no data; the settings records (`id = 1`) come from
  `0007_settings` (and from their own migration for `nabpodcastd_config`,
  `nabpresenced_config` and `nabwarrend_config`); nabweb-rs makes a missing one again on first
  read, with `INSERT … (id) VALUES (1)`: the default values are only in the database. A fresh
  database therefore works as is;
- a new migration: `migrations/0010_<name>.sql` and one more line in `MIGRATIONS`
  (`src/migrate.rs`). Migrations are never rolled back: going back to a previous version of
  the rabbit keeps the schema, so they must remain compatible with the version
  before (additions rather than removals).

On the rabbit: `/opt/nabz/bin/nabweb-rs migrate`, run by installation and upgrade.
The connection goes through the local socket, as PostgreSQL user `pynab`: "peer" with
the `nabz` map (nabz, nabweb and root → pynab, `pg_ident.conf`) on a fresh installation
(`nabz-rs/paquet/install.sh`), local "trust" on a rabbit installed by pynab.

## Intentional differences from Django

- Login with an optional password, check of the `Origin` header.
- Check of the `Host` header (as Django's `ALLOWED_HOSTS`): only the rabbit's name, that name
  followed by `.local`, `localhost` and an IP address are accepted; otherwise 400 and a message
  saying to open the interface at the `.local` name or at the IP address. This shuts the door on
  pages of other sites that would pass their name off as the rabbit's (DNS rebinding).
- Clock row: an invalid time (not `HH:MM`, 0-23, 0-59) answers 400 without saving
  anything (Django saved any number, or answered 500); without
  `/etc/timezone`, the row is shown anyway. Saving no longer writes
  `sleep_wakeup_override` (Django rewrote it with the value read before, overwriting
  nabz's). New in nabz: the announcement of the hours (`simple_chime`, just the time, in
  `nabclockd_chime`), and **Listen** (`PUT /nabclockd/settings`, `simple_chime=true|false`),
  which has the rabbit tell the time at once with the choice of the row, saved or not;
  refused (409) while the rabbit sleeps.
- Rabbit page (Home up to nabz 1.3): only a language from the list is accepted (400
  otherwise); Django saved any text, which nabd turns into sound paths.
- `/nabz/shutdown` refuses `HEAD`.
- Missing or invalid fields (frequencies, unit, forecast type, `enabled`, `ifttt_uid`,
  Mastodon JSON body…): 400, without writing anything, instead of a 500 error. The values of the
  lists (weather animation, air quality index and animation, forecast type) are
  checked.
- Settings are written column by column: never the columns that nabz writes
  (`next_performance_*`, `last_poll`, `update_offset`…), which Django's `save()` rewrote
  with the values read before.
- Weather: the chosen place travels as JSON. Django sent the Python `repr` of the place and
  turned it back into JSON by replacing the quotes, which broke on some names (and
  for that reason it removed apostrophes from names). An unreadable place answers the 406
  `unknownLocationError` that the row's script already expected.
- Mastodon: the error responses planned by Django (JSON, 401, 404, 500) instead of an HTML 500
  error; the OAuth return checks a signed `state`; a spouse entered as `@nom@instance` no
  longer gives a message to `@@nom@instance`; an unreadable spouse address no longer prevents
  the row from being shown (link `#`). The row reloads from `/nabmastodond/settings`
  (Django: from the request URL, sometimes a URL without GET). The row's JavaScript
  is unchanged: it still does not read the body of errors (generic message).
- Books: the list is sorted (Django: file system order).
- Upgrade (a page of its own up to nabz 1.3, a section of the System page since): redone, no
  more git repositories on the rabbit. It shows the installed version
  (`/opt/nabz/VERSION`), the latest published one (`nabz-upgrade verifier`, answer kept for a day,
  ten minutes on error; only one check at a time, pages arriving
  meanwhile wait for its answer; "Check now" asks again) and the end of the
  log of the last upgrade (`/var/lib/nabz/nabz-upgrade.log`, or the pre-0.1.2 one,
  `/var/log/nabz-upgrade.log`, if it is more recent and not empty; the last 32 KiB).
  "Upgrade now" starts
  `nabweb-upgrade.service` (`nabz-upgrade installer`, see `docs/en/dev/publier.md`); an
  interrupted upgrade (power cut) is resumed at boot by
  `nabz-upgrade-reprise.service` (`nabz-upgrade reprendre`, before nginx and the rabbit's
  services, `nabz-rs/paquet/`), which replaces `nabweb-boot.service`; the progress
  is the last step line of the log ("[n/7 code] texte"; "texte - n/7" up to 1.9.3, the code
  taken from the number), translated from its code (`STEPS` of `pages/upgrade.rs`), never
  from the text: `/upgrade/now` answers `{"status": "ok", "message": "Downloading the new
  version - 2/7"}`, the form the script of the page reads (also that of a page opened before
  the interface restarted); if the service ends in failure (`Result` of `systemctl show` other
  than `success`, or last line of the log starting with "Échec à l'étape n :"), the page says
  plainly what happened (failure file of nabz-upgrade, else "no Internet" at steps 1 and 2,
  else a general message), never the line of the log. Right after the start
  (`systemctl start --no-block`), systemd still speaks of the previous upgrade: as long as
  `InactiveExitTimestampMonotonic` has not changed (30 s at most), `/upgrade/now` answers
  `{"status": "starting"}` and the page waits. `/upgrade/info/<dépôt>`
  no longer exists; `/upgrade/status` (the badge on every page) answers `{"status": "ok",
  "installed", "latest", "newer": bool}` (Django: `commits_count`), or `{"status": "error",
  "message"}` (message missing: the badge shows its own translated message).
- Messages: of the last ten messages received, the row shows the three most recent; the
  others are folded under "Older messages" (Django: all ten in a row).
- Messages: "Write to a rabbit" offers the tone of the message (Normal, checked by default,
  Cheerful, Calm; field `tone`). The tone is checked (unknown: "Unknown tone.", nothing is
  sent; missing: normal) and passed to the server in the `ton` field, only if it is
  not normal.
- Messages (new in 1.8): "Have this rabbit say it later" (`src/pages/scheduled.rs`,
  `templates/nabmessagesd/scheduled.html`) writes the table `nabmessagesd_scheduled` (migration
  `0009_voices`), read by nabz (`src/scheduled/`, see `docs/en/messages.md`). POST form
  `action=schedule` (`date`, `time`, `tone`, `scheduled_text`) or `unschedule` (`id`, a message
  not said yet, whoever asked it); each warns nabz (SIGUSR1). At most `nabvoices::MAX_SCHEDULED`
  messages not said, counted and added by the query `nabvoices::SCHEDULE`, in a transaction, the
  table locked, on a connection of its own, as nabz does for Telegram and Nostr (which also have
  `MAX_SCHEDULED_EACH` per person). Removing a Telegram account, forgetting the bot or removing
  a person of the Warren deletes in the same query their scheduled messages not said yet.
- Messages (new in 1.19): each message received has its button "Remove" (`action=remove`,
  `id`), and "Remove all" (`action=remove_all`, `id`: the largest id shown, so that a message
  arrived since stays) removes them all. Removing writes the row down in `nabmessagesd_removed`
  (migration `0026_messages_removed`) without deleting that of `nabmessagesd_received`, which
  nabz reads so as never to say again a message whose acknowledgement had failed. The sound of
  the message stays in the rabbit up to two days after it was received, then nabz deletes it.
- System page (System information with Django): outside a Raspberry Pi, the computer is
  `Linux-<noyau>-<machine>`, without the C library that `platform.platform()` gave; the Pi
  model is read without its final null byte.
- The names of languages other than French and English (German, Italian…) stay in
  English in the list: only French has catalogues (Django translated them with its
  own catalogue).

## Progress

Phase 1 (done): skeleton, login, translations, base template, and these routes:

| Route | Methods |
|---|---|
| `/` (Rabbit page, choice of language) | GET, POST |
| `/services/` (and `/services` → 301) | GET |
| `/nabclockd/settings` | GET, POST (no PUT: the Django view has none, 405 on both sides) |
| `/nabclockd/rfid-data` | GET, POST |
| `/nabz/volume` | GET, POST |
| `/nabz/sounds` | GET |
| `/nabz/sounds/play` | POST |
| `/nabz/shutdown` | GET (without login, local only) |
| `/login`, `/logout` | GET, POST / POST |

Phase 2 (done): all the service rows, with their views as the JavaScript
calls them:

| Application | Routes |
|---|---|
| nab8balld | `settings` GET, POST; `rfid-data` GET, POST |
| nabsurprised, nabtaichid | `settings` GET, POST, PUT; `rfid-data` GET, POST |
| nabweatherd | `settings` GET (and `?q=`: Météo-France search), POST, PUT; `rfid-data` GET, POST |
| nabairqualityd | `settings` GET, POST, PUT; `rfid-data` GET, POST |
| nabiftttd | `settings` GET, POST; `rfid-data` GET, POST |
| nabradio | `settings` GET, POST; `play` POST; `rfid-data` GET, POST (the Radio row, new in 1.10.1: see "Radios" below) |
| nabwebhook | `rfid-data` GET, POST (no row, as with Django) |
| nabbookd | `settings` GET, POST; `rfid-data` GET, POST |
| nabbirthdayd, nabmessagesd | `settings` GET, POST, PUT (nabbirthdayd, nabz 1.20: `action=rabbit_day_enabled` (its switch) and `action=rabbit_day` (its phrase) in POST, International Rabbit Day, and `PUT ?feast=rabbit_day`, **Try now**, any other feast refused) |
| nabtelegramd | `settings` GET, POST |
| nabmastodond | `settings` GET; `connect` POST, DELETE; `oauthcb` GET; `login` GET; `wedding` PUT, POST, DELETE |

Phase 3 (done): the rest of the interface.

| Page | Routes |
|---|---|
| NFC tags | `/rfid/` GET; `/rfid/read` POST (nabd's interactive mode, red nose, first tag laid down, 30 s); `/rfid/write` POST; new: `/rfid/remember`, `/rfid/forget` POST (see "Remembered tags" below); nabz 1.16, sharing a tag in the Warren (`src/pages/offers.rs`): `/rfid/offers/accept` POST (`id`, and `uid`, `picture` of the tag read; `name` when the name is taken: answer `taken` with a name proposed), `/rfid/offers/decline` POST (`id`), table `nabwarrend_offer` (written by nabz); `/rfid/share` POST (`type`, `ref`, `to`) and GET (`state`, `message`), columns `share_request`, `share_asked`, `share_state` of `nabwarrend_config`, then SIGUSR1; `/rfid/read` also gives `shareable` |
| System | `/system-info/` GET; `/system-info/test/<leds|ears>` POST; `/system-info/shutdown/<shutdown|reboot>` POST; new: `/system-info/password` POST (password of the interface, Access section), `/system-info/backup` POST (see "Backup" below); nabz 1.20: `/system-info/census` GET (Count the rabbits section), POST `answer=true\|false` (and `place=home` for the box of the Rabbit page); nabz 1.21: `/system-info/internet-address` GET (the row Internet address of the State section: asked of the STUN server `nabweb_settings::STUN_SERVER` when the page opens, kept 10 minutes, `nabhttp/src/stun.rs`) |
| Upgrade (redone) | `/upgrade/` GET (since nabz 1.4: 301 to `/system-info/#upgrade`, the Upgrade section of the System page); `/upgrade/status` GET; `/upgrade/checknow` POST; `/upgrade/now` GET (progress), POST (starts `nabweb-upgrade.service`); `/upgrade/system` GET (progress), POST (starts `nabweb-systeme.service`, the update of the rabbit's system, since nabz 1.10.0) |
| Help | `/help/`, `/help/weather`, `/help/airquality` |
| Addresses without a final `/` | `/rfid`, `/system-info`, `/upgrade`, `/help`, `/micro`, `/choreographies`, `/history` (and `/services`, `/connections`) GET: 301 to the same address followed by `/` (Django's `APPEND_SLASH`) |

New, with no Django equivalent:

| Page | Routes |
|---|---|
| Microphone | `/micro/` GET (link from the System page, Hardware section); `/micro/take`, `/micro/choose`, `/micro/apply`, `/micro/restore` POST (JSON): recordings and microphone setting by nabd-rs (`mic_test`, `mic_apply`, `mic_restore`), judged by the `kws` library (see `kws/README.en.md`, "Setting the microphone") |
| Choreographies | `/choreographies/` GET (menu) and its JSON routes: `/choreographies/preview`, `/choreographies/stop` POST; `/choreographies/usages` GET, PUT; `/choreographies/library` GET; `/choreographies/library/<nom>` GET, PUT, DELETE; `/choreographies/library/<nom>/chor` GET; `/choreographies/library/<nom>/rename` POST; `/nabchor/rfid-data` GET, POST: see "Choreographies" below |
| nabblockly | `/nabblockly/settings` GET (row of the Connections page); POST `action=start|stop|restart` (form, CSRF token): see "nabblockly" below |
| Third-party applications | `/services/applis/<name>` GET (one row per manifest: Services page, Games and surprises category, for the applications delivered with nabz; Connections page for those installed from an address); POST `action=start\|stop\|uninstall\|confirm-uninstall\|cancel` (form, CSRF token); `/services/externes` GET, POST `action=allow-install-from-address\|forbid-install-from-address\|allow-private-addresses\|forbid-private-addresses\|check\|install\|cancel` ("Install from an address" row, Connections page; the password asked again to allow and install); `/session` (for nginx): see "Third-party applications" below |
| SSH | `/system-info/ssh` GET (row of the System page, Access section), POST `action=enable\|disable\|confirm-disable\|cancel` (the password asked again to enable); `/system-info/ssh-password` POST (password of root and dietpi), `/system-info/ssh-key` POST (add a public key), `/system-info/ssh-key/remove` POST (remove it): "Advanced access (SSH)" section, the interface password asked again if there is one |
| DietPi installation | `/install/status` GET: `{"status": "installing"}` while the first DietPi installation runs, then `{"status": "done"}` (the words of `/upgrade/status`); the banner of every page follows it (`nabz.js`) |
| Backup | `/system-info/backup` POST `password` (form, CSRF token; password asked again): the archive of `nabzctl backup -`, downloaded; see "Backup" below |
| MQTT | `/nabmqttd/settings` GET, POST (row of the Connections page): see "MQTT" below |
| Bluetooth speaker (nabz 1.15) | `/nabspeaker/settings` GET, POST (row of the Services page; `action=on`, `off`, `pair`, `forget` with `id`): nothing in the database; the state is read from systemd and BlueZ (`busctl`), turning on and off go through the two exact rules of `nabweb.sudoers`; a phone to forget must be one of the paired phones. See docs/enceinte-bluetooth.md |
| Automations (nabz 1.15) | `/nabautomationsd/settings` GET, POST (row of the Connections page; `action=new_secret`, `action=new_token`, `action=test`: saves, then waits for the test sent by nabz, 20 s at most): table `nabautomationsd_config`; the secret and the token made by the card are shown only in the answer that makes them, the token kept by its SHA-256 only; a refused address (not http(s), or the rabbit itself): nothing saved. See docs/automatisations.md |
| Interface of nabz 1.4 | `/connections/` GET (and `/connections` → 301): the Connections page; `/services/status` GET: `{"status": "ok", "problems": N}`, the services that need attention (badge of the menu); `/nabz/state` GET: the state of the rabbit (nabd's gestalt: asleep or not, position of the ears; with nabd-rs, `simulated` and the colours of the LEDs: `leds`, with `nose`, `left`, `center`, `right` and `bottom`, each `{"color": "#rrggbb", "pulse": bool}`, `"#000000"` when off; `leds` is `null` with pynab's nabd or an unreadable list), for the Rabbit page, which draws these colours only for a simulated rabbit, followed every second while it is visible; `/nabz/sleep` POST `{"asleep": true\|false}`: sleep or wake up now, as the tag and Telegram do (`sleep_wakeup_override` of the clock, then `sleep` or `wakeup` to nabd); `/system-info/password` POST: the form of the password of the interface (System page) |
| Interface of nabz 1.10.0 | `/nabz/stop` POST: the Stop button of the Rabbit page, shown during a playback (`playing` of `/nabz/state`); `stop` to nabd, as a click on the head; answers the state once the playback is over (2 s at most); nothing to stop: the state, no error; a click would not stop it either: 409 |
| Interface of nabz 1.11 | `/nabz/live` GET (session required): a stream of events (Server-Sent Events) that follows the rabbit for the Rabbit page, while it is visible. nabweb-rs opens a `watch` connection to nabd-rs (PROTOCOL.md) and sends each `visual` packet received: the object of `/nabz/state`, plus `motion` (left and right ears, each `{"target": N, "remaining_ms": ms}`: where it stops and the time it has left, negative when it turns backward; `null` when nabd-rs does not know it), `turn_ms` (how long a turn of an ear takes) and, for a pulsing LED, `phase_ms` (where it is in its 4 s cycle); `ears` gives both `target` there when they are known. 503 with pynab's nabd, which does not know `watch`, or when 4 streams are already open. A stream ends after 10 min (the browser opens another, and the session is checked again), when nabd closes the connection or is silent for 15 s, and when the server stops. Since 1.12, before `watch`, nabweb-rs sends a `mode` packet (`"idle"`, `"gesture"` events): each `gesture_event` received goes out as an event named `gesture` (`{"gesture": "tap"}`), for the Try it box of the Gestures section; the object of `/nabz/state` also has the field `idle` (`true` if the rabbit is awake and doing nothing: a gesture would do its action) |
| Interface of nabz 1.12 | `/nabd/gestures` GET (the Gestures section of the Rabbit page), POST (form, CSRF token: a field per gesture, its action or `""` for nothing; an unknown gesture or action: 400, nothing saved): table `nabd_gesture`, then `config-update` of the `gestures` slot; `/nabd/climate` GET (the Room section), POST (form, CSRF token) `action=correct` (fields `temperature` and `humidity`, what a thermometer shows), `action=reset` (the default setting) or `action=alerts` (`alerts`, `too_dry`, `too_humid`): table `nabd_climate`, then `config-update` of the `climate` slot; a refusal comes back in the card under the field concerned; PUT: the rabbit tells the temperature now (409 while it sleeps or without a measure) |
| Interface of nabz 1.14 | `/nabd/gestures` POST `action=tuning` (fields `tilt` and `tap`: `low`, `normal` or `high`; `swap_sides`: `true` or `false`) or `action=reset` (the default setting): table `nabd_gesture_tuning`, then `config-update` of the `gesture_tuning` slot; an unknown value: 400, nothing saved |
| Interface of nabz 1.6 | `/nabz/tone` GET, POST: bass and treble (Rabbit page), kept by nabd-rs (`tone.json`); `/history/` GET: the History page |
| "Shut down the rabbit" tag | `/nabshutdown/rfid-data` GET, POST (`nabshutdown_mode`: `shutdown` or `reboot`, the text written on the tag), in the NFC tags page |
| Podcasts | `/nabpodcastd/settings` GET, POST (row of the Services page, News category); `/nabpodcastd/rfid-data` GET, POST (`nabpodcastd_feed`: the podcast's number, its number in the Podcasts row, the text written on the tag), in the NFC tags page: see "Podcasts" below |
| Welcome home | `/nabpresenced/settings` GET, POST (row of the Services page, House category): see "Welcome home" below |
| Warren | `/nabwarrend/settings` GET, POST (row of the Services page, Messages category): see "Warren" below |
| What's this song? | `/nabsongd/settings` GET, POST (row of the Services page, Games and surprises category): `enabled` (switch); `action=listen` (one listening: `asked_at` written, nabz reloaded, the answer awaited 45 s at most); `action=delete` and `id` (remove a song). See [docs/en/morceau.md](../../docs/en/morceau.md) |
| Exquisite corpses | `/nabcadavred/settings` GET, POST (row of the Services page, Games and surprises category; new in 1.25): `enabled` (switch); `action=save`, `frequency` (0 to 3) and `style_<style>` (a kind of sentences, `true` or `false`, one at least); `action=now` ("Say one now": `asked_at` written, nabz reloaded, the answer awaited 20 s at most, the sentence said written on the card); `action=example` (another example sentence); `action=add` and `name` (a name of the family or of a pet, checked by `nabcadavre::valid_name`, 30 at most, the table locked while they are counted); `action=delete` and `id` (remove a name). See [docs/en/cadavres.md](../../docs/en/cadavres.md) |

As with Django, the packets for nabd are built as JSON, their values taken from fixed
lists (`test`: leds or ears; `mode`: shutdown or reboot; otherwise 400). All of Django's
routes are ported (static files stay with nginx), except
`/upgrade/info/<dépôt>` (upgrade redone).

### Choreographies

The Choreographies page (`src/pages/choreographies.rs`, `templates/choreographies.html`,
`templates/nabchor/rfid-data.html`): a timeline of the LEDs and ears, the drawn rabbit, and
the library. The model, its encoding in MTL format and the file contract shared with
nabz (names, moments, paths, `usages.json`) are in the `nabchor` crate (`../nabchor`).

| Route | Role |
|---|---|
| `/choreographies/preview` POST | The model (JSON), encoded, goes to nabd in a `command` packet (`data:` URI, `request_id` `choreography-preview`); the rabbit must be idle. |
| `/choreographies/stop` POST | `cancel` of that `request_id`. |
| `/choreographies/library` GET | The saved choreographies, by title. |
| `/choreographies/library/<nom>` GET, PUT, DELETE | The model; save or replace (`{title, choreography}`); delete. |
| `/choreographies/library/<nom>/chor` GET | The `.chor` file, for download. |
| `/choreographies/library/<nom>/rename` POST | `{to}`: never onto a taken name; moments and tags follow. |
| `/choreographies/usages` GET, PUT | The choreography of each moment (`{usage, name}`, `name` null: the usual one). |
| `/nabchor/rfid-data` GET, POST | The "Choreography" NFC tag (`nabchor_uid`, `nabchor_name`), in the NFC tags page. |

- **Files**: `<NABWEB_DATA_DIR>/nabchor/choreographies/nabchor/` (`<nom>.chor`,
  `boucle/<nom>.chor` played in a loop with a sound, `<nom>.json`) and
  `<NABWEB_DATA_DIR>/nabchor/etat/usages.json`. Only these two directories belong to nabweb
  (`installer-paquet.sh`): nabd (root) looks for resources in all the directories of
  `/opt/nabz/donnees`.
- **Writes**: one lock (`App::choreographies`) for any modification; each file written
  alongside, synced, renamed, then the directory synced. An unreadable `usages.json` is never
  rewritten (error shown, log).
- **Limits**: 100 choreographies, 200 tags, JSON body of 256 KiB, titles without invisible
  characters, uid in hexadecimal and `:`.
- The page's draft stays in the browser (`localStorage`). See `docs/en/choregraphies.md`.

### Remembered tags

A tag that cannot be written (locked, read-only, unsupported chip) can be
remembered by the rabbit, by its uid (pynab #419): `/rfid/remember` POST (`uid`, `picture`,
`app`: a name or 255, `data`: the one returned by the application's form, optional `name`: see
"Names" below),
`/rfid/forget` POST (`uid`). The NFC tags page script that offers "Remember on the rabbit" and
"Forget" is a separate block.

- **File**: `<NABWEB_DATA_DIR>/nabtags/etat/tags.json` (crate `nabtags`, which describes its
  contract), read by nabd-rs at each detection. Only `etat` belongs to nabweb.
- **Names**: `name` (optional, 60 characters without control characters) goes to
  `<NABWEB_DATA_DIR>/nabtags/etat/tag-names.json` (`nabtags::Names`), which nabd-rs does not
  read: `tags.json` keeps the format of 1.5. An empty name or a forgotten tag removes the name;
  an unreadable file of names gives a page without names; an invalid one is set aside
  (`tag-names.json.invalide`, in place of an older one) before it is written again. Never logged.
- **Writes**: one lock (`App::remembered_tags`), `write_whole`; an unreadable or
  invalid file is never rewritten; a file that would exceed 64 KiB (which nabd-rs would refuse
  entirely) is not written.
- **Limits**: 200 tags, data of 256 characters without control characters, applications from
  the `nabtags` table.

### MQTT

The MQTT and Home Assistant row (`src/pages/mqtt.rs`, `templates/nabmqttd/settings.html`),
read by nabz (`src/mqtt/`, see `docs/en/mqtt.md`): table `nabmqttd_config` (migration
`0002_mqtt`), one row. Saving notifies nabz (SIGUSR1), which reconnects only if these
settings change.

- The password is never sent back to the page; an empty field keeps it, unless the broker, the
  port, TLS, the authority or the user change (it must then be entered again: never sent to
  another broker); "Forget the password" erases it.
- Checked: the broker (name or address), the port, the authority (PEM, 16 KiB), the user and the
  password (without control characters), the topic (128) and the discovery prefix (64),
  without `+` or `#`; the row warns about a connection without TLS to a broker outside the
  local network. Rebooting through MQTT is refused unless the row allows it.

### Podcasts

The Podcasts row (`src/pages/podcasts.rs`, `templates/nabpodcastd/settings.html`, pynab #22),
read by nabz (`src/podcasts/`, see `docs/en/podcasts.md`): tables `nabpodcastd_config` (one
row: `announce`, the LEDs show an episode not yet listened to) and `nabpodcastd_feed` (one
feed per row, with its latest episode), migration `0004_podcasts`. Form POST `action=add` (`name`,
`url`), `remove` (`id`) or `announce`; each save notifies nabz (SIGUSR1), which checks the
feeds at once.

- Checked: 10 podcasts at most (`MAX_FEEDS`); a name of 1 to 60 characters
  (`nabtags::MAX_PODCAST_NAME`) without control characters, hence on one line (MQTT finds a
  podcast by its name), an `http(s)://` address of 500 characters at most, without spaces or
  control characters; neither the name nor the address already in the list. The limits quoted
  by the messages come from these constants.
- The problem of the last check is written by nabz as a code (column `error`) and translated by
  the row.
- Tags of the `nabpodcastd` application (16): the text written is the podcast's number (its
  number on the row), refused if it is not there.
- The episodes (`<id>.mp3`, `.m4a`, `.aac`, `.ogg` or `.flac`) are in
  `/opt/nabz/donnees/nabpodcastd/sounds/nabpodcastd/episodes`, written by nabz alone (created by
  `installer-paquet.sh`); nabweb-rs does not touch it.

### Radios

The Radio row (`src/pages/radios.rs`, `templates/nabradio/settings.html`, new in 1.10.1, nabz
#5): table `nabradio_station` (`id`, `name`, `url`), migration `0012_radios`, which puts the
radios of the former tags in it. Form POST `action=add` (`name`, `url`) or `remove` (`id`);
POST `/nabradio/play` (`id`): nabweb-rs sends nabd the `message` packet of a radio tag (jingle,
then the stream; refused, 409, while asleep). Read by nabz for `/radio` and the voice command
"radio" (the first of the list).

- Checked: 30 radios at most (`MAX_RADIOS`); a name of 1 to 60 characters without control
  characters nor invisible ones (zero widths, writing direction); an address as a podcast's;
  neither the name nor the address already in the list.
- Tags of the `nabradio` application (12): as with Django, the tag holds `DATA_IN_LOCAL_DB` and
  the rabbit keeps the stream's address under its UID (`nabradio_config.json_data_base`); as
  this address stays under the UID, going back to 1.10.0 still plays the tags. The tag form
  (`nabradio_station`) only writes there the address of a radio of the row, in the same
  statement that checks it still exists (empty: the tag keeps its own, nothing is written);
  each write is merged in the object by PostgreSQL (`jsonb ||`), without reading it back.
  Removing a radio empties its address from the tags that played it, in the same statement.

### Audio books

The Audio books row and the `/nablibrivox/` page (`src/pages/librivox.rs`,
`templates/nablibrivox/`, new in 1.13), read by nabz (`src/librivox/`, see
`docs/en/livres-audio.md`): tables of migration `0015_librivox` — `nablibrivox_config` (one row:
`enabled`, off at first; `stop_after_chapter`, the stop at the end of each chapter;
`languages`, the languages kept, empty for the interface's, rules
shared in `nabweb_settings::librivox`; the state of the copy, written by nabz; `play_book` and
`play_asked_at`, the Listen button), `nablibrivox_book` (the catalogue copied),
`nablibrivox_library` and `nablibrivox_chapter` (the library, its chapters, where each book was
left: `chapter` and `chapter_seconds`, the second in the chapter). nabweb-rs never contacts LibriVox.

- The row: the switch (no action, `enabled`), `action=languages` (`language`, once per language
  kept), then SIGUSR1: nabz starts or resumes the copy; `action=timer` (`stop_after_chapter=true`,
  or nothing when the box is unticked), without a signal.
- The page (GET): `q` (words of the title, the author or the genres, without accents, looked for
  at the start of the words of `words`, folded by nabz), `language`, `genre`, `length` (`short`
  below 3 h, `hours` 3 to 10 h, `long` above 10 h), `page` (20 results a page), `book` (one
  book). The books with the most words in their title first, then by title.
- POST `/nablibrivox/add` (`id`, 100 books at most, in the same statement), `remove`, `restart`
  (the book read again from its first chapter) and `listen` (refused, 409, while the rabbit
  sleeps or is busy; the request is written on the row, nabz takes it within the minute).
- Tags of the `nablibrivox` application (17): the text written is the LibriVox number of a book
  of the library (`nabtags::librivox_book`). The Make a tag button leads to
  `/rfid/?app=nablibrivox&data=<number>`: the tags page gives this book to the tag read.

### Welcome home

The row of Welcome home (`src/pages/presence.rs`, `templates/nabpresenced/settings.html`,
Services page; `presence` in the code, `nabpresenced` for its tables, as pynab's services), read by
nabz (`src/presence/`, see `docs/en/accueil.md`): tables `nabpresenced_config` (one row: `enabled`,
`absence_minutes`, `quiet_start` and `quiet_end` in minutes since midnight, `sleep_when_away`, and
`problem`, written by nabz) and `nabpresenced_phone` (first name, address, greeting; `state`,
`state_at` and `last_seen` written by nabz), from the migration `0005_presence`, with `speak_phrase`
(the box "Say a phrase when greeting"), added by `0009_voices`, and `nabpresenced_phrase`
(`0009_voices`: the phrases of a phone, or for everyone when `phone_id` is NULL, the three offered
among them). The contracts shared with nabz are the crate `nabpresence` (bounds, keys of the
greetings, states and problems, retention) and the crate `nabvoices` (the file of the voice of a
phrase, which nabz makes in advance: the row shows how many are ready). Form POST
`action=settings` (`absence_minutes`, `quiet_start`, `quiet_end`, `sleep_when_away`; never
`enabled`), `switch` (the switch of the row, in a form of its own: `enabled`, `on` or absent;
off, the states are forgotten), `enable` (the button “Turn Welcome home on”), `add` (`name`,
`address`, `greeting`), `greeting` (`id`, `greeting`), `remove` (`id`), `speak` (`id`, `speak`),
`add_phrase` (`phone`, empty for everyone, `text`) or `remove_phrase` (`id`); each save tells nabz
(SIGUSR1). Only `switch`, `enable` and the first phone added to an empty list (in the transaction
of the addition) change `enabled`: a tab left open does not turn off what another one turned on.
After an action, the row says what happened next to the form concerned, in a single element
`data-card-message` (`CardMessage`, `templates/nabpresenced/message.html`). The phrases are
greyed out while the rabbit is not enrolled on a message server.

- Checked: 6 phones at most (`MAX_PHONES`: a round of calls fits in the shortest period; count
  and addition in one transaction, the table locked, on a connection of its own); a first name
  of 1 to 40 characters without control nor invisible character (Unicode category Cf); a strict
  Bluetooth address (`nabpresence::Address`: six hexadecimal pairs, neither all zeros nor all
  ones, kept in upper case, the form the table checks too; when typed, `Address::from_typed` is
  tolerant: 40 characters at most, lower case, separators `:`, `-`, `.` or spaces between two
  pairs, or none, invisible Cf characters of a copy and paste ignored; each refusal says what to
  fix, a control character shown by its code `U+XXXX`); a greeting of the closed list or a saved
  choreography that exists; an absence of 5 to 1440 minutes; times `HH:MM`. Neither the first
  name nor the address already in the list (the address first, with the first name that has it). A
  phrase of 1 to 120 characters, on one line, without invisible characters, with at most 5
  `{prénom}` (the text said stays under the 300 characters of the server with the longest first
  name); 10 phrases at most for each phone and for everyone (counted and added as the phones).
- Privacy: before reading, the row empties what is older than 24 hours
  (`nabpresence::status::PURGE`) and shows nothing older; the welcome turned off, every state is
  forgotten (`FORGET`). It only knows the first name typed: never the Bluetooth name of a phone
  (nabz-bt does not read it).
- The problem of Bluetooth is written by nabz as a key and translated by the row.

### Warren

The row of the Warren (`src/pages/warren.rs`, `templates/nabwarrend/settings.html`, Services page,
Messages category; `warren` in the code, `nabwarrend` for its tables), read by nabz
(`src/warren/`, see `docs/en/garenne.md` and `docs/en/protocole-garenne.md`): tables
`nabwarrend_config` (one record: `enabled`, `name`, `speak_messages`, the pairing asked
`pairing_role`, `pairing_code`, `pairing_expires`, `leave_requested`; written by nabz:
`public_key`, `pairing_state`, the last ears, `relays_connected`, `state_at`, `waiting_clock`),
`nabwarrend_member` (written by nabz), `nabwarrend_human` and `nabwarrend_relay`, migration
`0006_warren`. The contract shared with nabz (eight rabbits at most, eight relays, the address of
a relay) is the module `nabpresence::warren`. Form POST `action=settings`, `propose`, `accept`
(`code`), `cancel`, `leave`, `add_human` (`name`, `key`), `remove_human` (`id`), `add_relay`
(`url`) or `remove_relay` (`id`); each save tells nabz (SIGUSR1).

- The codes: four words drawn by the system's generator from `data/mots-garenne.txt` (French
  BIP-39 list without accents, MIT licence, its notice in the file), ten minutes; a code typed is
  taken whatever its case, its accents and what separates its words.
- Checked: an `npub1…` key (or 64 hexadecimal digits), 16 people at most; a relay address read by
  `nabpresence::warren::RelayUrl` (`wss://`, `ws://` only for a relay of the house), kept in the
  form `Display` writes; 8 relays at most (count and addition in one transaction, the table
  locked); a name of 1 to 40 characters without invisible characters.
- The row shows the print of three words of each key (SHA-256, 33 bits) to check a marriage,
  "Waiting for the network time" while nabz waits for it, and hides "Give a code" when the family
  has eight rabbits.

### nabblockly

nabblockly (block-programming game, separate Erlang application, `/opt/nabz/donnees/nabblockly`,
port 8080) runs under `nabblockly.service`. It is **stopped by default**, including at the
rabbit's boot: nothing in the installation (`install.sh`, `installer-paquet.sh`, `nabz-upgrade`,
`retrait-python.sh`) enables it, and nabz-wifi restarts it after the access point only if it is
enabled (`systemctl is-enabled`). The row (`src/pages/nabblockly.rs`,
`templates/nabblockly/settings.html`):

- reads its state without privilege: `/bin/systemctl show --property=LoadState
  --property=ActiveState --property=UnitFileState nabblockly.service` (`LoadState=not-found`:
  not installed, no button; running: `ActiveState` `active` or `reloading`; started with
  the rabbit: `UnitFileState=enabled`, like nabz-wifi's `is-enabled`; anything else, or no
  answer: unreadable state, no button). A single command rather than `is-active` and
  `is-enabled`: it tells a missing unit apart from a systemctl that does not answer;
- offers **Start** unless it is running and enabled, **Stop** if it is running or
  enabled, **Restart** if it is running; the POST repeats the same check and runs
  nothing else (nothing at all if the unit is missing), then sends the row back, with the
  command's error if it failed. One action at a time (lock in nabweb-rs; the row disables
  its buttons during the action), 45 s at most (nginx gives up at 60 s);
- builds the "Open nabblockly" link in the browser (`http://` + host name of the
  page + `:8080/`): nothing comes from the `Host` header.

Commands, through `sudo -n`, with the exact rules (no wildcard) of `nabweb.sudoers`:

| Button | Command |
|---|---|
| Start | `/bin/systemctl enable --now nabblockly.service` |
| Stop | `/bin/systemctl disable --now nabblockly.service` |
| Restart | `/bin/systemctl restart nabblockly.service` |

`nabweb-rs check` checks them (`sudo -n -l`). The row is on the Connections page.

### Backup

Backup section of the System page (`src/pages/backup.rs`, `templates/system-info.html`):
`POST /system-info/backup` (a classic form: the browser downloads the answer), session and CSRF
token as every change, plus the **password of the interface asked again** in a window
(`<dialog>`, `data-dialog` and `data-download` of `nabz.js`), checked as at the login
(`Auth::check_password`: Argon2id, one second of wait after a wrong password). Then:

- any refusal goes back to the System page (303 to `/system-info/?refus=<code>#backup`), which
  shows a short translated reason in the Backup section (`system::Refusal`): wrong password
  (`backup-password`), another download running (`backup-busy`), lock of the upgrades held
  (`backup-locked`), failure (`backup-failed`), too long (`backup-too-long`);
- one backup at a time (permit of the semaphore `App::backups`, held until nabzctl ends, not only
  the download); nabzctl also takes the lock of the upgrades;
- `sudo -n /opt/nabz/bin/nabzctl backup -` (`commands::BACKUP`, a fixed-argument rule, nothing of
  the request; standard input closed; rule of `nabweb.sudoers`, checked by `nabweb-rs check`);
  sudo runs in a process group of its own;
- nabzctl writes nothing to its standard output before the dump is done: without a first byte
  (refusal, failure), the System page comes back with its reason; the lock held is told by the
  exit code 75 of nabzctl (EX_TEMPFAIL, passed on by sudo); the error output of nabzctl goes to
  the log only (it names paths);
- with a first byte: 200, `Content-Type: application/gzip`, `Content-Disposition: attachment;
  filename="nabz-sauvegarde-YYYYMMDD-HHMM.tar.gz"` (time of the rabbit), `Cache-Control:
  no-store`, `X-Content-Type-Options: nosniff`; the archive goes out in pieces of at most 64 KiB,
  as nabzctl writes it (nothing big in memory). nabweb-rs does not stop for idleness meanwhile;
- a failure while sending (nabzctl failing, or silent for 15 min) cuts the answer (chunked,
  without its end): the browser marks the download failed; nginx passes it on cut (`location =
  /system-info/backup` of `nginx-site.conf`: HTTP/1.1, no buffering, `proxy_read_timeout 20m`);
- a browser that leaves, before or during the sending: nabweb-rs sends SIGTERM to sudo, which
  relays it to nabzctl (sudo keeps the real user nabweb: the kernel allows the signal; in a
  process group of its own, else it would relay nothing); nabzctl stops pg_dump if it runs,
  removes its dump and stops. Still there after `STOP_GRACE` (10 s): SIGKILL, which sudo cannot
  relay (nabzctl then stops at its next write, its output being closed, and leaves its folder in
  `/var/backups`, which the next backup removes).

Why sudo and not a systemd unit of its own: `nabweb.service` has neither `NoNewPrivileges` nor a
system call filter, and the other privileged actions already go through fixed-argument sudo
rules; nabzctl then runs in the control group of `nabweb.service`.

### Third-party applications

The contract is in [docs/en/applications-tierces.md](../../docs/en/applications-tierces.md). On
the side of nabweb-rs:

- `src/applis.rs` reads the manifests of `/opt/nabz/applis/*/manifeste.json` (exact fields,
  bounded lengths; the name is the folder's; a folder or manifest that is a symbolic link is
  refused; an invalid manifest is ignored, with a message in the log);
- one row per installed application, Services page (Games and surprises category) for those
  delivered with nabz, Connections page for those installed from an address
  (`/services/applis/<name>`, `src/pages/applis.rs`, `templates/applis/card.html`): name and
  description in the language of the interface (text, escaped), version, type, state of its
  main unit (the socket of a page, the service unit of a service; read as that of nabblockly,
  `src/units.rs`), Start and Stop (one
  action at a time, lock shared with nabblockly; the buttons are sent with
  the fields of the form by `static/nabweb/nabz/nabz.js`, attribute `data-action`),
  `Open <display name>` link to `/applis/<name>/`;
- Start, Stop and Uninstall go through `sudo -n /usr/local/sbin/nabweb-appli`
  (`Privileged::appli_tool`), the request (`start <name>`, `stop <name>`…) on the standard
  input; rule without argument in `nabweb.sudoers`, checked by `nabweb-rs check`. The script
  (file `nabweb-appli` of this folder) only filters the words (a known action, a valid name,
  nothing more) and runs `nabweb-rs appli-tool` through `systemd-run`; the tool refuses an
  application without manifest or without main unit, a folder or manifest that is a symbolic
  link; on stop, it stops the program even if a disabling fails;
- the applications installed from an address (`src/externes.rs`: format of the publication,
  checks, settings; `src/fetch.rs`: HTTPS download, private addresses refused;
  `src/pages/externes.rs`: the row; `src/appli_tool.rs`: the root tool): in `/opt/nabz-applis`,
  services without a page (a page would be served from the same origin as the interface), their
  service unit written by nabz (`applis::external_unit`), never a socket; their row also shows
  the author, the
  fingerprint of their key and Uninstall; the actions that give rights ask for the password
  again (`Auth::confirm`, 5 minutes per session);
- `/session` answers the `auth_request` of nginx (`nginx-site.conf`), which serves
  `/applis/<name>/` from `/run/nabz-appli-<name>.sock` and answers 303 to `/login` on 401;
  nginx gives it the name of the application (`X-Nabz-Appli`): 403 if it is not delivered with
  nabz;
  nginx does not pass the session cookie to the application, drops its `Set-Cookie`, ignores
  its `X-Accel-*` and adds `frame-ancestors 'none'`. The session cookie has `Path=/`: it covers
  `/applis/`. `test-nginx.sh` tries this site in nginx
  1.18 (Docker).

## Plan

- **Phase 2: all the rows.** Done (see Progress). No row sends a
  `multipart` form.
- **Phase 3: system, NFC tags, upgrade.** Done (see Progress).
- **Phase 4: switchover.** Done (below): nabweb-rs serves the rabbit's interface.
- **Phase 5: without Python.** The schema belongs to nabweb-rs (`nabweb-rs migrate`, "Database
  schema"), the static files and translations are in this directory, the upgrade
  goes through the release archives (`nabz-upgrade`). On an existing rabbit,
  `retrait-python.sh` (`nabz-rs/paquet/`) removes Django, gunicorn and the virtualenv, when
  the user has decided to. Django stays in the repository as the reference for the migrations.

## Switchover (phase 4)

What changes: only the `nabweb.service` unit. The nabweb-rs one (`nabweb.service` in this
directory) is installed in `/etc/systemd/system/`, where it masks Django's
(`/lib/systemd/system/`, installed by pynab's install.sh). nginx, `nabweb.socket`, the user
`nabweb`, the sudo rules, the database and the static files do not change; added to them are
the password-change tool and its sudo rule (above, "Changing the password"),
which going back leaves in place. Django stays installed during the observation period.

**Without a stored password, the interface is closed**: the switchover asks for it first, and
refuses to proceed without it.

1. Build (`./build.sh`) and copy to the rabbit, into `/tmp/nabweb-rs/`, as for nabz
   (`docs/en/dev/deployer-a-la-main.md`, "Deploying"):
   `target/arm-unknown-linux-musleabihf/release/nabweb-rs`, `nabweb-rs/nabweb.service`,
   `nabweb-rs/bascule.sh`, `nabweb-rs/nabweb-password`, `nabweb-rs/nabweb-password.sudoers`. Compare
   the checksums.
2. As root on the rabbit, in `/tmp/nabweb-rs/`:
   ```sh
   ./bascule.sh mot-de-passe   # the user chooses the password (at least 8 characters)
   ./bascule.sh verifier       # nabweb-rs check as nabweb: socket, database, key, password, sudo, nabd
   ./bascule.sh installer      # nabweb-password tool and its sudo rule, nabweb-rs unit, gunicorn stopped; the next request starts nabweb-rs
   ```
3. Observe: log in at `http://<lapin>/`, go through the pages and rows;
   `journalctl -u nabweb -f`. `./bascule.sh etat` says which interface is serving.
4. **Back to Django, in one command**: `./bascule.sh retour` (the unit in `/etc` is
   removed; the binary and the password stay for another switchover).

`nabweb-rs check` can be run on its own: `sudo -u nabweb /opt/nabz/bin/nabweb-rs check`. It
checks the socket `/run/nabweb.sock`, the static files (`NABWEB_STATIC`), the secret
key, the password, PostgreSQL, the pages' sudo rules (`sudo -n -l <commande>`) and nabd (warning
only: the pages are shown without it).

The procedure is dry-run by `test-bascule.sh` (Docker, throwaway tree,
systemctl replaced by `echo`): refusal without a password, setting the password, switchover (with
the password tool and its sudo rule), state, going back, refusal when the check fails.

## Tests

```sh
cd nabz-rs
./build.sh test --workspace --target x86_64-unknown-linux-gnu   # tests without a database
nabweb-rs/test-web.sh                                          # with a database, schema and adoption
nabweb-rs/test-bascule.sh                                      # switchover and back, dry run
nabweb-rs/test-nginx.sh                                        # nginx site of the third-party applications
./test-armv6.sh                                                # ARMv6 binaries under qemu (arm1176)
```

`test-web.sh` (Docker, pinned images) creates three throwaway PostgreSQL servers, 17 (the SD
card image's), 15 and 13 (the Raspbian 11 rabbit's), and loads the reference database
`migrations/reference-pynab.sql` into each (see "Database schema"); it runs on PostgreSQL 17 and
15 the Rust tests marked `#[ignore]` (those that need the database: nabweb-rs's, the cards' on
their migrated database `nabweb_cards`, and nabz's whose name contains `postgres`, see
`nabz-rs/src/testdb.rs`), then runs `nabweb-rs migrate` on
all three (fresh database, then adoption of the reference database). The pages are tested in
Rust (fake nabd, fake `nabz-upgrade`); up to 0.1.1, `parite.py` also compared them with
Django's. The calls to the Internet services (Météo-France, Mastodon, Telegram, message server)
are tested with fake servers. Every ported page adds its lines there.

In development, without systemd:

```sh
NABWEB_SECRET_KEY_FILE=clé NABWEB_PASSWORD_FILE=mdp NABWEB_DATA_DIR=../donnees NABWEB_STATIC=nabweb-rs/static \
  target/x86_64-unknown-linux-gnu/debug/nabweb-rs serve --listen 127.0.0.1:8000
```
