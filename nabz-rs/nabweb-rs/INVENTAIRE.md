# Inventaire de l'interface web Django (nabweb) — spécification du portage en Rust

> Inventaire de l'interface Django telle qu'elle était au moment du portage : spécification
> de nabweb-rs, gardée telle quelle comme histoire. Django n'est plus ni sur le lapin ni dans
> le dépôt (retiré après la 0.1.3) : les fichiers cités (`nabweb/`, `nab*/views.py`,
> `nabcommon/`, `install.sh`, `upgrade.sh`, les tests Django…) se lisent dans la branche
> `python` ou dans l'historique git.

Objet : décrire exactement ce que fait aujourd'hui l'interface web Django du lapin
(`nabweb` et les cartes des services `nab*/`), pour la réécrire en Rust (axum + askama)
sans rien casser. Les références `fichier:ligne` sont relatives à la racine du dépôt.
Django 4.2 (`requirements.txt`), gunicorn 23, PostgreSQL, un seul worker synchrone.

Conventions de ce document :
- « Singleton » : modèle dérivé de `nabcommon/singleton_model.py`. `Config.load()` fait
  `get_or_create(pk=1)` : si la ligne `id=1` n'existe pas, elle est **créée avec les défauts
  Python du modèle** (ce ne sont pas des défauts SQL : le portage doit les insérer
  explicitement). `save()` force `pk=1` puis fait un `UPDATE` de **toutes** les colonnes (ou
  `INSERT` si aucune ligne) ; `save(update_fields=[…])` ne met à jour que ces colonnes.
  `delete()` ne fait rien.
- « Recharge » : `nabcommon.services.signal_daemon(nom)` (`nabcommon/services.py:145`)
  lance `sudo -n /bin/systemctl kill --signal=SIGUSR1 --kill-who=main nabz.service`
  (délai 10 s) ; un échec est seulement journalisé (`logging.warning`), jamais remonté. Le
  nom passé ne sert qu'au journal.
- « Requête nabd » : `services.nabd_request(paquet, délai, idle=False)`
  (`nabcommon/services.py:114`) : connexion TCP `127.0.0.1:10543` (délai de connexion
  0,5 s), lecture facultative du paquet `state` initial (si `idle`, délai 1 s, état exigé
  `idle`), envoi du paquet (une ligne JSON terminée par `\r\n`) avec
  `request_id` = `type` du paquet si absent, puis attente d'un paquet
  `{"type":"response","request_id":<même>}` ; les autres paquets sont ignorés. Erreurs
  (`NabdError`, message en anglais, exposé tel quel au navigateur) :
  `"Communication with Nabd timed out."` (connexion ou état), `"Nabd is not running."`,
  `"Nabd closed the connection."`, `"Expected state packet"`,
  `"Nabaztag is busy (<état>)"`, et `NabdTimeout` :
  `"Communication with Nabd timed out (<type>)."`. La réponse renvoyée est le paquet
  `response` complet (avec `type`, `request_id`, `status`…).
- JSON : `JsonResponse` de Django (`Content-Type: application/json`, séparateurs
  `", "` et `": "`, encodeur `DjangoJSONEncoder` : les `datetime` deviennent des chaînes ISO
  8601 tronquées à la milliseconde, `+00:00` remplacé par `Z`, les dates naïves sans
  fuseau). `services.ok(**x)` → `{"status": "ok", …x}` en 200 ;
  `services.error(code, msg)` → `{"status": "error", "message": msg}` avec le code HTTP.

---

## 1. Middlewares et réglages qui changent le comportement

Source : `nabweb/settings.py`, `nabweb/middleware/locale.py`, `nabweb/gunicorn_conf.py`,
`nabweb/systemd/*`, `nabweb/nginx-site.conf`.

### 1.1 Chaîne des middlewares (`nabweb/settings.py:111`)

Dans l'ordre : `SecurityMiddleware`, `nabweb.middleware.locale.LocaleMiddleware`,
`CommonMiddleware`, `CsrfViewMiddleware`, `XFrameOptionsMiddleware`. **Pas** de
`SessionMiddleware`, `AuthenticationMiddleware` ni `MessageMiddleware` (les applications
`auth`, `sessions`, `messages` sont installées mais inertes ; aucune authentification :
quiconque atteint le port 80 administre le lapin).

| Middleware | Effet observable |
|---|---|
| `SecurityMiddleware` (défauts Django 4.2) | En-têtes ajoutés à chaque réponse : `X-Content-Type-Options: nosniff`, `Referrer-Policy: same-origin`, `Cross-Origin-Opener-Policy: same-origin`. Pas de HSTS ni de redirection HTTPS. |
| `LocaleMiddleware` maison (`nabweb/middleware/locale.py:10`) | À **chaque requête** : `Config.load()` de `nabd` (lecture de `nabd_config`, **création** de la ligne avec `locale='fr_FR'` si absente), `translation.activate(to_language(locale))` (`fr_FR` → `fr-fr`), `request.LANGUAGE_CODE = get_language()`. Le navigateur (`Accept-Language`) est ignoré. En sortie (`:16`) : `Vary: Accept-Language` ajouté, `Content-Language: <langue active>` (ex. `fr-fr`) si absent. Une locale inconnue est activée sans erreur (repli sur l'anglais des msgid). |
| `CommonMiddleware` | `APPEND_SLASH=True` (défaut) : une URL sans barre finale qui ne correspond à rien mais correspondrait avec `/` est redirigée en **301** vers la version avec `/` (ex. `GET /rfid` → `/rfid/`, `GET /services` → `/services/`). Pour un POST, même redirection 301 (DEBUG faux), le corps est perdu. Pas d'ajout de barre pour les routes sans barre (`/nab8balld/settings/` → 404). Ajoute `Content-Length` aux réponses non diffusées. |
| `CsrfViewMiddleware` | Méthodes non sûres (POST, PUT, PATCH, DELETE) vérifiées, sauf vues exemptées (aucune). Cookie `csrftoken` (secret de 32 caractères, `Path=/`, durée 1 an, pas `HttpOnly`, **sans attribut SameSite** : `CSRF_COOKIE_SAMESITE=None`, `settings.py:82`) posé quand un gabarit utilise `{% csrf_token %}`/`{{ csrf_token }}`. Jeton accepté dans le champ de formulaire `csrfmiddlewaretoken` (POST urlencodé/multipart) ou l'en-tête `X-CSRFToken` ; valeur masquée de 64 caractères (ou le secret brut de 32). Contrôle `Origin` : si l'en-tête est présent, il doit valoir `http://<Host>` (nginx transmet `Host`). Contrôle `Referer` seulement en HTTPS (jamais ici). Échec → **403** HTML « CSRF verification failed » (raisons : cookie absent, jeton absent/incorrect, origine refusée). GET, HEAD, OPTIONS, TRACE non vérifiés. |
| `XFrameOptionsMiddleware` | `X-Frame-Options: DENY` (défaut Django ≥ 3.0). |

### 1.2 Réglages

| Réglage | Valeur / effet |
|---|---|
| `SECRET_KEY` (`settings.py:42`) | Lu dans `/etc/pynab/secret_key` (ou `$NABWEB_SECRET_KEY_FILE`) ; vide si illisible. Sert au CSRF (masquage). |
| `DEBUG` | `NABWEB_DEBUG=1` seulement. En production : pages d'erreur génériques (`<h1>Server Error (500)</h1>`, `Not Found` 404, `Bad Request (400)`), et **pas** de service des fichiers statiques par Django. |
| `ALLOWED_HOSTS` (`settings.py:70`) | `localhost`, `127.0.0.1`, `[::1]`, `socket.gethostname()`, `.local` (tout sous-domaine de `local`, ex. `nabaztag.local`), les adresses de `hostname -I` **au démarrage du processus** (IPv6 entre crochets), et `$NABWEB_ALLOWED_HOSTS` (séparées par des virgules). En-tête `Host` hors liste → **400** (`DisallowedHost`). |
| `LANGUAGES` (`settings.py:197`) | `fr-fr` French, `de-de` German, `en-us` U.S. English, `en-gb` British English, `it-it` Italian, `es-es` Spanish, `ja-jp` Japanese, `pt-br` Brazilian Portuguese (noms traduits, `gettext_lazy`). Les locales proposées sur l'accueil en découlent (`to_locale`). |
| `LANGUAGE_CODE` | `en-us`. |
| `TIME_ZONE` / `USE_TZ` | `UTC` / `True` : les `datetime` conscientes sont **affichées en UTC** par le filtre `date` (sauf conversion explicite, cf. anniversaires). Django fixe aussi `TZ=UTC` pour le processus : `datetime.now()` naïf = UTC. |
| `USE_I18N`, `USE_L10N` | `True` : noms de mois/jours localisés par le filtre `date` et `timesince` (catalogue de Django lui-même). |
| Traductions | Seule la langue `fr_FR` a des catalogues (`<app>/locale/fr_FR/LC_MESSAGES/django.po` pour nabweb et chaque application ; `.mo` produits par `compilemessages` à l'installation, `install.sh:325`). Django **fusionne** tous les catalogues en un seul par langue : un msgid traduit dans une application l'est partout (ex. `{% trans service.name %}` sur la page NFC trouve « Radio » dans `nabradio`). Priorité : applications listées les premières dans `INSTALLED_APPS`, puis catalogue de Django. Autres langues : msgid anglais (sauf textes de Django : dates, `timesince`). |
| `CACHES` | Non défini → `LocMemCache` **en mémoire du processus** (utilisé par la page Mise à jour). Perdu à chaque arrêt du processus. |
| `STATIC_URL` | `/static/`. nginx sert `/static/nabweb/` et `/static/nabbookd/` depuis le disque ; `staticfiles_urlpatterns()` (`nabweb/urls.py:109`) n'ajoute des routes qu'en DEBUG. |
| `TEMPLATES` | `APP_DIRS=True`, processeurs de contexte `debug`, `request` (variable `request` dans tous les gabarits rendus avec `render`), `auth` (`user`, `perms`), `messages`. |
| Base | PostgreSQL `pynab`/`pynab` (surchargé par `PGDATABASE`, `PGUSER`, `PGPASSWORD`, `PGHOST`, `PGPORT`). `DEFAULT_AUTO_FIELD = AutoField` (clé `integer`), sauf `nabradio_config` et `nabwebhook_config` (`bigint`). |

### 1.3 Processus et déploiement

- `nabweb.socket` (`ListenStream=/run/nabweb.sock`) démarre `nabweb.service` à la première
  connexion (activation par socket, `Type=notify`, utilisateur `nabweb`,
  `WorkingDirectory=/opt/pynab`, `NABWEB_IDLE_EXIT_S=900`).
- gunicorn : `workers = 1`, travailleur synchrone par défaut, `timeout = 60` s
  (`nabweb/gunicorn_conf.py`). **Toutes les requêtes sont sérialisées** : une lecture NFC
  (30 s), un `git fetch` (jusqu'à 60 s par commande) ou un appel météo bloquent tout le
  reste. Un fil surveille l'inactivité : après 900 s sans requête, SIGTERM à l'arbitre ;
  systemd garde la socket.
- nginx (`nabweb/nginx-site.conf`) : écoute 80 (IPv4/IPv6), `client_max_body_size 4G`,
  sert `/static/nabweb/` (racine `/opt/pynab/nabweb`) et `/static/nabbookd/` (racine
  `/opt/pynab/nabbookd`), relaie le reste vers la socket avec `X-Forwarded-For`
  (`$proxy_add_x_forwarded_for`), `X-Forwarded-Proto`, `X-Forwarded-Port`,
  `Host: $http_host`, `proxy_redirect off`.
- `nabweb/sudoers` → `/etc/sudoers.d/nabweb` (chemins `/opt/pynab` réécrits par
  `install.sh:389`). Règles exactes (sudo compare la commande littéralement) :
  - `/bin/systemctl kill --signal=SIGUSR1 --kill-who=main nabz.service` (root) ;
  - `/bin/systemctl start --no-block nabweb-upgrade.service` (root) ;
  - `/usr/local/sbin/nabz-volume ""` (sans argument), `… [0-9]`, `… [1-9][0-9]`,
    `… 100` (root) ;
  - `/usr/local/sbin/nabweb-timezone ""` (sans argument ; fuseau sur l'entrée standard) ;
  - ajoutées par `install.sh:392`, une par dépôt présent :
    `nabweb ALL=(<propriétaire du dépôt>) NOPASSWD: /usr/bin/git -C <dépôt> fetch -t -f`.
- `nabweb/sbin/nabweb-timezone` : lit une ligne, refuse `''`, `/…`, `..`, tout caractère
  hors `[A-Za-z0-9_+/-]` (code 2), exige `/usr/share/zoneinfo/<fuseau>`, puis
  `ln -fs /usr/share/zoneinfo/<fuseau> /etc/localtime` et écrit `/etc/timezone`.
- `nabweb-upgrade.service` : `oneshot`, utilisateur propriétaire de l'installation,
  `flock -n /tmp/pynab.upgrade /bin/bash /opt/pynab/upgrade.sh`. `upgrade.sh` écrit son
  étape dans `/tmp/pynab.upgrade` (ex. `Updating Pynab - 1/12`) et le supprime à la fin.

---

## 2. Routes

### 2.1 Règles communes

- Vues fondées sur `django.views.generic.View`/`TemplateView`. Une méthode HTTP sans
  gestionnaire → **405** (`HttpResponseNotAllowed`, corps vide, en-tête `Allow` listant
  les méthodes définies). `HEAD` est servi par `get` quand `get` existe (avec ses effets
  de bord). `OPTIONS` → 200, corps vide, `Allow`. `TemplateView` fournit `get` (rendu du
  gabarit avec le contexte `view` + `get_context_data`).
- Un champ obligatoire absent lu par `request.POST["x"]` (`MultiValueDictKeyError`), une
  conversion `int()` ratée ou une exception non prévue → **500** (page HTML générique).
- Les applications à `NABAZTAG_SERVICE_PRIORITY` sont montées sous `/<app>/` dans l'ordre
  de `INSTALLED_APPS` (`nabweb/urls.py:112`) : `nab8balld`, `nabbookd`, `nabclockd`,
  `nabmastodond`, `nabsurprised`, `nabtaichid`, `nabweatherd`, `nabairqualityd`,
  `nabiftttd`, `nabradio`, `nabwebhook`, `nabbirthdayd`, `nabmessagesd`, `nabtelegramd`.

Métadonnées des applications (`nab*/__init__.py`) :

| Application | Priorité | Page | `NABAZTAG_RFID_APPLICATION_NAME` |
|---|---|---|---|
| nabclockd | 1 | services | Clock |
| nabmastodond | 1 | **home** | — |
| nabweatherd | 2 | services | Weather |
| nabtaichid | 3 | services | Tai Chi |
| nabairqualityd | 4 | services | Air quality |
| nabsurprised | 5 | services | Surprise |
| nab8balld | 6 | services | Magic 8 Ball |
| nabbookd | 10 | services | Interactive books |
| nabiftttd | 10 | services | If This Then That |
| nabradio | 10 | services | Radio |
| nabwebhook | 10 | services | Webhook |
| nabbirthdayd | 11 | services | — |
| nabmessagesd | 12 | services | — |
| nabtelegramd | 13 | services | — |

Tri des cartes : priorité croissante, tri stable (égalités dans l'ordre de
`INSTALLED_APPS`). Ordre résultant de la page Services : nabclockd, nabweatherd,
nabtaichid, nabairqualityd, nabsurprised, nab8balld, nabbookd, nabiftttd, **nabradio**,
**nabwebhook**, nabbirthdayd, nabmessagesd, nabtelegramd (nabradio et nabwebhook n'ont pas
de route `settings` : cf. pièges). Applications NFC (page NFC) : triées par nom anglais
(Air quality, Clock, If This Then That, Interactive books, Magic 8 Ball, Radio, Surprise,
Tai Chi, Weather, Webhook).

### 2.2 Tableau récapitulatif (46 routes, plus `/static/` en DEBUG)

| # | Chemin | Méthodes | Réponse | Vue |
|---|---|---|---|---|
| 1 | `/` | GET, POST | HTML `nabweb/index.html` | `NabWebView` (`nabweb/views.py:109`) |
| 2 | `/nabz/volume` | GET, POST | JSON | `NabzVolumeView` (`nabweb/nabz.py:149`) |
| 3 | `/nabz/sounds` | GET | JSON | `NabzSoundsView` (`nabweb/nabz.py:189`) |
| 4 | `/nabz/sounds/play` | POST | JSON | `NabzPlayView` (`nabweb/nabz.py:201`) |
| 5 | `/nabz/shutdown` | GET | JSON | `NabzShutdownView` (`nabweb/nabz.py:243`) |
| 6 | `/services/` | GET | HTML | `NabWebServicesView` (`views.py:145`) |
| 7 | `/rfid/` | GET | HTML | `NabWebRfidView` (`views.py:155`) |
| 8 | `/rfid/read` | POST | JSON | `NabWebRfidReadView` (`views.py:186`) |
| 9 | `/rfid/write` | POST | JSON | `NabWebRfidWriteView` (`views.py:241`) |
| 10 | `/system-info/test/<test>` | POST | JSON | `NabWebHardwareTestView` (`views.py:349`) |
| 11 | `/system-info/` | GET | HTML | `NabWebSytemInfoView` (`views.py:283`) |
| 12 | `/system-info/shutdown/<mode>` | POST | JSON | `NabWebShutdownView` (`views.py:637`) |
| 13 | `/upgrade/` | GET | HTML | `NabWebUpgradeView` (`views.py:516`) |
| 14 | `/upgrade/info/<repository>` | GET | HTML partiel | `NabWebUpgradeRepositoryInfoView` (`views.py:547`) |
| 15 | `/upgrade/status` | GET | JSON | `NabWebUpgradeStatusView` (`views.py:571`) |
| 16 | `/upgrade/now` | GET, POST | JSON | `NabWebUpgradeNowView` (`views.py:577`) |
| 17 | `/upgrade/checknow` | POST | JSON | `NabWebUpgradeCheckNowView` (`views.py:564`) |
| 18 | `/help/` | GET | HTML `nabweb/help.html` | `TemplateView` |
| 19 | `/help/weather` | GET | HTML `nabweatherd/animations_help.html` | `TemplateView` |
| 20 | `/help/airquality` | GET | HTML `nabairqualityd/animations_help.html` | `TemplateView` |
| 21 | `/nab8balld/settings` | GET, POST | HTML partiel | `nab8balld/views.py:11` |
| 22 | `/nab8balld/rfid-data` | GET, POST | HTML partiel / JSON | `nab8balld/views.py:29` |
| 23 | `/nabbookd/settings` | GET, POST | HTML partiel | `nabbookd/views.py:15` |
| 24 | `/nabbookd/rfid-data` | GET, POST | HTML partiel / JSON | `nabbookd/views.py:22` |
| 25 | `/nabclockd/settings` | GET, POST | HTML partiel | `nabclockd/views.py:19` |
| 26 | `/nabclockd/rfid-data` | GET, POST | HTML partiel / JSON | `nabclockd/views.py:107` |
| 27 | `/nabmastodond/settings` | GET | HTML partiel | `nabmastodond/views.py:36` |
| 28 | `/nabmastodond/connect` | POST, DELETE | JSON / HTML partiel | `nabmastodond/views.py:45` |
| 29 | `/nabmastodond/oauthcb` | GET | 302 | `nabmastodond/views.py:168` |
| 30 | `/nabmastodond/login` | GET | JSON | `nabmastodond/views.py:107` |
| 31 | `/nabmastodond/wedding` | PUT, POST, DELETE | HTML partiel | `nabmastodond/views.py:190` |
| 32 | `/nabsurprised/settings` | GET, POST, PUT | HTML partiel / JSON | `nabsurprised/views.py:13` |
| 33 | `/nabsurprised/rfid-data` | GET, POST | HTML partiel / JSON | `nabsurprised/views.py:38` |
| 34 | `/nabtaichid/settings` | GET, POST, PUT | HTML partiel / JSON | `nabtaichid/views.py:12` |
| 35 | `/nabtaichid/rfid-data` | GET, POST | HTML partiel / JSON | `nabtaichid/views.py:37` |
| 36 | `/nabweatherd/settings` | GET (dont `?q=`), POST, PUT | HTML partiel / JSON | `nabweatherd/views.py:15` |
| 37 | `/nabweatherd/rfid-data` | GET, POST | HTML partiel / JSON | `nabweatherd/views.py:100` |
| 38 | `/nabairqualityd/settings` | GET, POST, PUT | HTML partiel / JSON | `nabairqualityd/views.py:12` |
| 39 | `/nabairqualityd/rfid-data` | GET, POST | HTML partiel / JSON | `nabairqualityd/views.py:53` |
| 40 | `/nabiftttd/settings` | GET, POST | HTML partiel | `nabiftttd/views.py:9` |
| 41 | `/nabiftttd/rfid-data` | GET, POST | HTML partiel / JSON | `nabiftttd/views.py:29` |
| 42 | `/nabradio/rfid-data` | GET, POST | HTML partiel / JSON | `nabradio/views.py:8` |
| 43 | `/nabwebhook/rfid-data` | GET, POST | HTML partiel / JSON | `nabwebhook/views.py:8` |
| 44 | `/nabbirthdayd/settings` | GET, POST, PUT | HTML partiel / JSON | `nabbirthdayd/views.py:50` |
| 45 | `/nabmessagesd/settings` | GET, POST, PUT | HTML partiel / JSON | `nabmessagesd/views.py:21` |
| 46 | `/nabtelegramd/settings` | GET, POST | HTML partiel | `nabtelegramd/views.py:13` |
| 47 | `/static/<chemin>` | GET | fichier | seulement en DEBUG (sinon nginx) |

(La ligne 47 n'existe qu'en DEBUG : 46 routes en production.) Toutes les routes
« méthodes » non listées → 405.

### 2.3 Pages de nabweb

#### `/` — accueil (`NabWebView`, `nabweb/views.py:109`)

- **GET** : contexte `current_locale` (= `nabd_config.locale`), `locales` = liste de
  triplets `(locale, nom traduit, sélectionnée)` pour chaque entrée de `LANGUAGES`
  (`to_locale('fr-fr')` = `fr_FR`, sélectionnée si égale à `nabd_config.locale`),
  `services` = applications de page `home` triées (aujourd'hui `["nabmastodond"]`). Rend
  `nabweb/index.html`. Lit `nabd_config` (deux fois `Config.load()`, plus celui du
  middleware).
- **POST** (formulaire classique, pas d'AJAX, `application/x-www-form-urlencoded`) :
  champs `csrfmiddlewaretoken`, `locale`. Si `locale` présent : `nabd_config.locale` ←
  valeur **non validée**, `save()` (UPDATE `locale`), puis paquet nabd
  `{"type":"config-update","service":"nabd","slot":"locale","request_id":"config-update"}`
  (délai 2 s, toute erreur ignorée ; nabd-rs relit la locale en base, pulse la LED du bas
  en cyan et répond `ok`). Activation immédiate de la nouvelle langue pour le rendu. Rend
  la même page (200, pas de redirection). Sans `locale` : simple rendu.

#### `/services/` (`NabWebServicesView`, `views.py:145`)

GET : contexte `current_locale`, `locales`, `services` (applications de page `services`,
triées, cf. 2.1). Rend `nabweb/services/index.html`. Les cartes sont chargées ensuite en
AJAX (`GET /<app>/settings`).

#### `/rfid/` (`NabWebRfidView`, `views.py:155`)

GET : contexte de base + `rfid_support` + `rfid_services`.
- Requête nabd `{"type":"gestalt","request_id":"gestalt"}`, délai 1 s, sans exigence
  d'état. Succès : `rfid_support = {"status":"ok","available": réponse["hardware"]["rfid"]}`.
  Échec : `rfid_support = {"status":"error","message": <message NabdError>}`.
- `rfid_services` = `[{"app": "<nom d'app>", "name": "<NABAZTAG_RFID_APPLICATION_NAME>"}]`
  trié par `name`.
- Rend `nabweb/rfid/index.html`.

#### `POST /rfid/read` (`NabWebRfidReadView`, `views.py:186`)

Aucun paramètre (corps vide ; jeton CSRF en en-tête). Séquence sur **une** connexion
nabd (`views.py:196`) :
1. lire le paquet `state` initial (1 s) : il doit être `idle`, sinon erreur
   `Nabaztag is busy (asleep|interactive|playing)` ;
2. échange `{"type":"mode","mode":"interactive","events":["rfid/*"],"request_id":"mode"}`
   (attente de la réponse 1 s) ;
3. envoi sans attente de réponse de
   `{"type":"command","sequence":[{"choreography":"data:application/x-nabaztag-mtl-choreography;base64,AAcE/wAAAAA="}]}`
   (nez rouge ; octets `0,7,4,255,0,0,0,0`) ;
4. attente (30 s au plus) du premier paquet `type == "rfid_event"` dont
   `event != "removed"`.
La fermeture de la connexion fait sortir nabd du mode interactif.

Réponses (toujours **200**) :
- `{"status":"ok","event": <paquet rfid_event complet>}` ; le paquet de nabd-rs contient
  `type`, `tech`, `uid`, `event` (`detected`), `time`, `support`
  (`formatted|foreign-data|locked|empty|unknown`), `locked: true` si lecture seule,
  `picture` (si le tag porte des données), `tag_info` (objet), et si l'application n'est
  pas 255 : `app` (nom, ex. `nabclockd`, ou numéro en texte si inconnu) et `data` (texte
  UTF-8 avec remplacement, jusqu'au premier octet `0xFF`) ;
- `{"status":"timeout","message":"No RFID tag was detected."}` ;
- `{"status":"error","message":"<message NabdError>"}`.
Un paquet non-JSON de nabd → 500.

#### `POST /rfid/write` (`NabWebRfidWriteView`, `views.py:241`)

Corps urlencodé : `tech`, `uid`, `picture`, `app` obligatoires, `data` facultatif
(défaut `""`), `csrfmiddlewaretoken` absent (jeton en en-tête).
- Un des quatre absent → **400** `{"status":"error","message":"Missing arguments."}`.
- `picture` non entier → **400** `{"status":"error","message":"picture: a number"}`.
- Paquet nabd (exige l'état `idle`, délai 30 s) :
  `{"type":"rfid_write","tech":…,"uid":…,"picture":<int>,"app":"<texte>","data":"<texte>","request_id":"rfid_write"}`.
  `app` est le nom d'application (`nabclockd`…) ou `"255"` (aucune) ; nabd-rs accepte
  un nom connu, un nombre en texte, ou à défaut 255. `data` de plus de 32 octets → nabd
  répond `error`/`MalformedPacket`. nabd-rs a son propre délai d'écriture (20 s par
  défaut) et répond alors `{"status":"timeout","message":"NFC write timed out (NFC tag not found?)"}`.
- Réponses (200) :
  - `{"status": <status de nabd>, "rfid": {"tech","uid","picture" (texte d'origine),"app","data"}}`
    plus `"message"` si nabd en donne un. `status` vaut `ok`, `error` ou `timeout` ;
  - délai de 30 s dépassé côté web : `{"status":"timeout","message":"No RFID tag was detected."}` ;
  - autre `NabdError` (dont « busy ») : `{"status":"error","message":…}`.

#### `/system-info/` (`NabWebSytemInfoView`, `views.py:283`)

GET : contexte de base + :
- `gestalt` : `{"status":"ok","result": <réponse gestalt complète>}` ou
  `{"status":"error","message":…}` (délai 1 s). Réponse de nabd-rs :
  `{"type":"response","request_id":"gestalt","state","connections","uptime" (s),"hardware":{"model","sound_card","sound_input","rfid","left_ear_status","right_ear_status"}}`
  (`*_ear_status` : `broken`, `ok (position unknown)`, `ok (position=N)`).
- `os` (`views.py:287`) : `variant` (`DietPi` si `/boot/dietpi` est un dossier,
  `Raspberry Pi` si `/etc/rpi-issue` existe, sinon `""`) ; `version` =
  `<PRETTY_NAME de la 1re ligne de /etc/os-release, sinon "(Unknown)"> - Kernel <uname -r> <#N extrait de uname -v> <uname -m>` ;
  `hostname` (`hostname`), `address` (`hostname -I`), `network` (`iwgetid -r`),
  `uptime` (entier, 1er champ de `/proc/uptime`, 0 si absent), `ssh` (`systemctl
  is-active dropbear`, si `inactive` alors `systemctl is-active ssh` ; `sshwarn` si
  `active` et `/run/sshwarn` existe). Commandes lancées par `os.popen` (shell, sans
  délai, sortie sans retour à la ligne final).
- `pi` : `{"model": <1re ligne de /proc/device-tree/model, sinon platform.platform()>}`.
Rend `nabweb/system-info/index.html`.

#### `POST /system-info/test/<test>` (`views.py:349`)

`<test>` ∈ {`ears`, `leds`}, sinon **400** `{"status":"error","message":"test: ears or leds"}`.
Paquet `{"type":"test","test":<test>,"request_id":"test"}`, délai 30 s, sans exigence
d'état (nabd-rs le met en file tant que le lapin n'est pas libre). Réponses (200) :
`{"status":"ok","result": <réponse>}` (le `result.status` de nabd vaut `ok` ou
`failure` : un test raté reste `"status":"ok"`) ou `{"status":"error","message":…}`.

#### `POST /system-info/shutdown/<mode>` (`views.py:637`)

`<mode>` ∈ {`shutdown`, `reboot`}, sinon **400** `{"status":"error","message":"mode: shutdown or reboot"}`.
Paquet `{"type":"shutdown","mode":<mode>,"request_id":"shutdown"}`, délai 30 s (nabd-rs
répond `ok` tout de suite puis arrête/redémarre la machine). Réponses (200) :
`{"status":"ok","result": <réponse>}` ou `{"status":"error","message":…}`.

#### Page Mise à jour : `GitInfo` (`views.py:366`)

Dépôts (clé → chemin relatif à la racine d'installation, nom affiché) :
`pynab` → `.` (Pynab), `sound_driver` → `../wm8960` (Tagtagtag sound card driver),
`ears_driver` → `../tagtagtag-ears/` (Ears driver), `rfid_driver` → `../cr14/` (RFID
reader driver), `nfc_driver` → `../st25r391x/` (NFC card driver), `nabblockly` →
`nabblockly` (NabBlockly), `pynab_cli` → `../pynab_cli/` (Pynab CLI).

Racine (`get_root_dir`, `views.py:390`) : valeur de `WorkingDirectory=` lue dans
`/lib/systemd/system/nabweb.service`, sinon dossier parent du code. Chemin normalisé
(`os.path.normpath`) car les règles sudo le nomment exactement.

`get_repository_info(repo, cached=False, force=False)` (`views.py:406`) : cache
`git/info/<repo>` (LocMem, en mémoire du processus). Sans `force`, valeur en cache
renvoyée si présente ; avec `cached=True` et rien en cache → `None` ; sinon calcul puis
mise en cache **600 s** si erreur, **86 400 s** si `ok`. Clé de dépôt inconnue →
`KeyError` → 500.

Calcul (`do_get_repository_info`, `views.py:428`), commandes avec délai 60 s chacune :
1. propriétaire du dossier (`stat` + `pwd`) ; dossier absent ou uid inconnu →
   `{"status":"error","message":"Repository directory not found.","info_date","name"}` ;
2. `git -C <d> rev-parse HEAD` ; vide → `{"status":"error","message":"Cannot get HEAD - not a git repository?","info_date","name"}` ;
3. `head`, `branch` (`rev-parse --abbrev-ref HEAD`), `upstream_branch`
   (`rev-parse --abbrev-ref @{upstream}`, `""` si branche locale), `url`
   (`remote get-url <1re partie de upstream_branch>`), `git status -s` (résultat
   ignoré), `local_changes` = `diff-index --quiet HEAD --` ≠ 0 ;
4. `sudo -n -u <propriétaire> git -C <d> fetch -t -f` (accès réseau au dépôt distant) ;
5. si le fetch a réussi : `commits_count` = `rev-list --count HEAD..<upstream>` ;
   `local_commits_count` = `rev-list --count <upstream>..HEAD` ; si `commits_count` vide :
   `status: "error"`, `message: "Cannot get number of commits from upstream. Not connected to the internet?"`
   (sans les deux compteurs), sinon `status: "ok"` et les deux compteurs en entiers ;
6. `tag` = `describe --long --tags --always`, `info_date` = `datetime.now()` (naïf, UTC),
   `name`.

Forme complète (succès) : `{"head","branch","upstream_branch","url","local_changes":bool,"status":"ok","commits_count":int,"local_commits_count":int,"tag","info_date","name"}`.

`updatable` = `commits_count > 0` et `local_commits_count == 0` pour `pynab`.

#### `/upgrade/` (`NabWebUpgradeView`, `views.py:516`)

GET : calcule `pynab` (sans `cached` : `git fetch` synchrone si le cache est vide), puis
pour chaque dépôt la valeur **en cache seulement** ; contexte : une variable par dépôt
présent en cache (`pynab`, `sound_driver`, …), `partial` (au moins un absent),
`updatable`, `last_check` (plus ancienne `info_date` des dépôts en cache), plus le contexte
de base. Rend `nabweb/upgrade/index.html`.

#### `GET /upgrade/info/<repository>` (`views.py:547`)

Calcule (ou prend en cache) l'info du dépôt, `updatable` d'après `pynab` en cache
(`False` si absent). Rend le fragment `nabweb/upgrade/_repository.html` avec
`{"repo": info, "updatable": bool}`. Dépôt inconnu → 500.

#### `GET /upgrade/status` (`views.py:571`)

`JsonResponse(info de pynab)` (calcul synchrone si pas en cache). Formes : celle de
`GitInfo` ci-dessus (succès ou erreurs) ; `info_date` sérialisé en ISO naïf (ex.
`"2026-11-29T10:12:03.123"`). Appelé par **chaque page** (`_base.html`).

#### `POST /upgrade/checknow` (`views.py:564`)

Recalcule les sept dépôts (`force=True`, sept `git fetch` à la suite, jusqu'à plusieurs
minutes avec un seul worker) ; répond toujours `{"status":"ok"}`.

#### `/upgrade/now` (`views.py:577`)

- `upgrading()` : `systemctl show --property=ActiveState --value nabweb-upgrade.service`
  ∈ {`activating`, `active`, `deactivating`}.
- **GET** : pas de mise à jour en cours → `{"status":"done"}` ; sinon
  `{"status":"ok","message": <contenu de /tmp/pynab.upgrade sans espaces de bord, "" si illisible>}`.
- **POST** : en cours → `{"status":"ok"}` ; sinon
  `sudo -n /bin/systemctl start --no-block nabweb-upgrade.service` (délai 60 s) ; échec →
  **500** `{"status":"error","message": <200 derniers caractères de stderr, ou texte de l'exception>}` ;
  succès → `{"status":"ok"}`.

#### `/help/`, `/help/weather`, `/help/airquality`

`TemplateView` sans contexte propre (contexte : `view`, `request`…) : `nabweb/help.html`,
`nabweatherd/animations_help.html`, `nabairqualityd/animations_help.html`. GET seulement.

### 2.4 Outils du thème nabz (`nabweb/nabz.py`)

Constantes : `VOLUME_TOOL=/usr/local/sbin/nabz-volume`, extensions `.mp3 .wav .ogg`,
`SOUND_PATH = ^[A-Za-z0-9_][A-Za-z0-9_./-]{0,200}$` et pas de segment `..`
(`valid_sound_path`, `nabz.py:56`), `LOCALE_DIR = ^[a-z][a-z]_[A-Z][A-Z]/`,
`PLAY_EXPIRATION` 2 min, `PLAY_WAIT_S` 2 s, délai des sous-processus 10 s.

| Route | Entrée | Traitement | Réponses |
|---|---|---|---|
| `GET /nabz/volume` | — | `sudo -n /usr/local/sbin/nabz-volume` ; sortie analysée par `parse_volume` (`^\s*\d{1,3}\s*$`, ≤ 100) | 200 `{"status":"ok","volume":N}` ; 503 `{"status":"error","message":"volume unavailable"}` (outil absent, bloqué, code ≠ 0, sortie invalide) |
| `POST /nabz/volume` | JSON `{"volume": N}` ; N doit être un **entier JSON** (pas booléen, pas flottant) dans 0..100 ; corps non JSON ou non objet = `{}` | `sudo -n /usr/local/sbin/nabz-volume <N>` (conservé après redémarrage par tagtagtag-mixerd) | 200 `{"status":"ok","volume":N}` (valeur relue) ; 400 `{"status":"error","message":"volume: 0-100"}` ; 503 `volume unavailable` |
| `GET /nabz/sounds` | sans `folder` | `all_folders()` : parcours de `<BASE_DIR>/*/sounds/**` (fichiers aux extensions sonores), ressources en langue du lapin (`<locale>/` retiré) ou communes (chemin ne commençant pas par `xx_YY/`), regroupées par dossier ; **cache mémoire 600 s par locale** (`nabz.py:111`) | 200 `{"status":"ok","folders":[{"folder":"nabsurprised","count":12},…]}` trié par dossier |
| `GET /nabz/sounds?folder=F` | `folder` | `F` valide ; liste des fichiers directs de `sounds/<locale>/F` et `sounds/F` de chaque application (pas de cache) | 200 `{"status":"ok","sounds":["F/a.mp3",…]}` (trié) ; 400 `{"status":"error","message":"invalid folder"}` (dont `folder=` vide) |
| `POST /nabz/sounds/play` | JSON `{"sound":"app/…/x.mp3"}` ou `{"folder":"F"}` (`folder` prioritaire) | son au hasard du dossier, ou son vérifié présent dans son dossier ; paquet `{"type":"command","sequence":[{"audio":[son]}],"expiration":"<maintenant UTC + 2 min, ISO avec +00:00>","request_id":"command"}`, attente 2 s (nabd répond en fin de lecture : un dépassement vaut succès) | 200 `{"status":"ok","sound":"…"}` ; 400 `{"status":"error","message":"invalid or empty folder"}` ou `"unknown sound"` ; 502 `{"status":"error","message":<erreur nabd ou message de la réponse, défaut "nabd">}` si nabd injoignable ou réponse ≠ `ok` (`canceled`, `expired`…) |
| `GET /nabz/shutdown?mode=shutdown|reboot` | `mode` (défaut `shutdown`) | refusé si l'adresse cliente (dernière valeur de `X-Forwarded-For`, sinon `REMOTE_ADDR`) ∉ {`127.0.0.1`, `::1`} ; puis même paquet `shutdown` que la page Système (30 s) | 200 `{"status":"ok","mode":"…"}` ; 403 `{"status":"error","message":"only the rabbit itself (NFC tag)"}` ; 400 `mode: shutdown or reboot` ; 502 `{"status":"error","message":…}` |

`/nabz/shutdown` est le webhook d'un tag NFC (application Webhook,
`http://127.0.0.1/nabz/shutdown?mode=shutdown`) : GET sans jeton CSRF, effet de bord
**aussi sur HEAD**.

### 2.5 Cartes des services

Sauf mention contraire, chaque carte `settings` est un fragment HTML (pas de gabarit
parent) inséré par le JavaScript, et chaque `rfid-data` :
- **GET** `?data=<texte lu sur le tag>&uid=<UID>` → fragment HTML de formulaire ;
- **POST** (urlencodé, champs du formulaire de la carte) → `{"data": "<texte à écrire>"}`
  (200). Le texte est `bytes.decode("utf8")` des octets sérialisés (octets bruts sous
  forme de caractères, ex. `"\u0001"`).

#### nab8balld — Magic 8 Ball

- Table `nab8balld_config` (singleton) : `enabled boolean` défaut `true`.
- `GET /nab8balld/settings` : contexte `config`. `POST` : `enabled` **obligatoire** (sinon
  500), `enabled = (valeur == "true")`, `save()`, recharge, rendu de la carte.
- `rfid-data` (`nab8balld/rfid_data.py`) : 1 octet de langue. Codes :
  0 `default`, 1 `fr_FR`, 2 `de_DE`, 3 `en_US`, 4 `en_GB`, 5 `it_IT`, 6 `es_ES`, 7 `ja_JP`,
  8 `pt_BR`. GET : `lang` = décodage de `data` (défaut `default` ; octet inconnu →
  `default`). POST : champ `lang` (défaut `default` ; code inconnu → 0) → `{"data": chr(code)}`.

#### nabbookd — Livres interactifs (pas de modèle)

- `GET /nabbookd/settings` : carte statique. `POST` : même rendu, sans effet.
- `rfid-data` (`nabbookd/rfid_data.py`) : texte `<voix>/<ISBN>`. GET : si `data` se
  décode en `voix/isbn` valide (deux segments ; voix non vide, sans `/`, ne commençant
  pas par `.` ; ISBN `^[0-9]{10}([0-9]{3})?$`), contexte `book`, `voice` ; toujours
  `books` = liste lue sur disque (`nabbookd/views.py:26`) :
  `<app>/sounds/nabbookd/books/<isbn>/` → `{"isbn", "title" (title.txt si présent), "voices": [{"id": <sous-dossier>, "description" (description.txt si présent)}]}`
  (dossier absent → 500). POST : `book` (défaut `9782070548064`), `voice` (défaut
  `default`) → `{"data": "voix/isbn"}` ou `{"data": ""}` si invalide.

#### nabclockd — Horloge

- Table `nabclockd_config` (singleton), toutes `integer`/`boolean` non nulles sauf
  mention : `wakeup_hour` 7, `wakeup_min` 0, `sleep_hour` 22, `sleep_min` 0 ; pour chaque
  jour `monday…sunday` : `wakeup_hour_<j>` 7, `wakeup_min_<j>` 0, `sleep_hour_<j>` 22,
  `sleep_min_<j>` 0 ; `chime_hour` true, `play_wakeup_sleep_sounds` true,
  `settings_per_day` false, `sleep_wakeup_override` boolean **nullable** défaut NULL
  (écrit par le démon).
- `GET /nabclockd/settings` : contexte `config`, `timezones` = `pytz.common_timezones`
  (≈ 430 noms), `current_timezone` = contenu de **`/etc/timezone`** (absent → 500).
- `POST` (tous champs facultatifs) : `chime_hour`, `settings_per_day`,
  `play_wakeup_sleep_sounds` (`== "true"`), `wakeup_time`, `sleep_time`,
  `wakeup_time_<jour>`, `sleep_time_<jour>` au format `H:M` (`split(":")` puis `int` ;
  autre format → 500 ; **aucune borne vérifiée**), `timezone` : si dans
  `common_timezones` et différent de `/etc/timezone`, `sudo -n /usr/local/sbin/nabweb-timezone`
  avec `<fuseau>\n` sur l'entrée standard (délai 10 s ; échec seulement journalisé).
  Puis `save()` complet, recharge, rendu de la carte.
- `rfid-data` : 1 octet, 0 `sleep`, 1 `wakeup` (défaut et inconnu → `sleep`). GET
  contexte `type` ; POST champ `type`.

#### nabmastodond — Mastodon (carte de l'accueil)

- Table `nabmastodond_config` (singleton) : `instance text NOT NULL` (défaut implicite
  `""`), `client_id`, `client_secret`, `redirect_uri`, `access_token`, `username`,
  `display_name`, `avatar`, `spouse_handle`, `spouse_pairing_state` (`text NULL`),
  `spouse_pairing_date timestamptz NULL`, `spouse_left_ear_position integer NULL`,
  `spouse_right_ear_position integer NULL`, `last_processed_status_id bigint NULL`,
  `last_processed_status_date timestamptz NULL`. Tous NULL par défaut.
- `reset_access_token` (`views.py:21`) : met à NULL `access_token`, `username`,
  `display_name`, `avatar`, `spouse_*` (5 colonnes), `last_processed_status_*` (2) et
  `save()`.
- Appels réseau : bibliothèque Mastodon.py 1.5.1, base `https://<instance>` (à vérifier
  dans la bibliothèque : le constructeur `Mastodon(...)` interroge `/api/v1/instance`
  pour la version ; `create_app` → `POST /api/v1/apps` avec `client_name=nabmastodond`,
  `redirect_uris`, portées par défaut `read write follow push` ; `auth_request_url` est
  calculé localement (`/oauth/authorize?...`) ; `log_in` → `POST /oauth/token`
  (`authorization_code`) ; `account_verify_credentials` →
  `GET /api/v1/accounts/verify_credentials` ; `status_post` → `POST /api/v1/statuses`
  `visibility=direct`).
- `GET /nabmastodond/settings` : contexte `config` (+ `view`, `request`).
- `POST /nabmastodond/connect` : champs `location` (URL de la page courante, posée par le
  JS) et `instance`, obligatoires (500 sinon). `redirect_uri` =
  `<scheme>://<netloc de location>/nabmastodond/oauthcb`. Si `instance` ou `redirect_uri`
  changent : `client_id`, `client_secret`, `redirect_uri` ← NULL, `instance` ← valeur. Si
  `client_secret` NULL : `create_app`, enregistre `client_id`, `client_secret`,
  `redirect_uri`, puis `reset_access_token` (donc `save()`). Réponse 200
  `{"status":"ok","request_url":"https://<instance>/oauth/authorize?..."}`. Une
  `MastodonError` à `create_app` doit répondre 500 JSON mais **lève en fait `TypeError` →
  500 HTML** (cf. pièges). Sans recharge.
- `DELETE /nabmastodond/connect` : `reset_access_token`, recharge, rend la carte avec
  `{"config": config}`.
- `GET /nabmastodond/oauthcb?code=…` : si `code` : `log_in(code, redirect_uri)` →
  `access_token`, `last_processed_status_date = now()` (UTC), `save()`, recharge. Toujours
  **302 → `/`**. Exception Mastodon → 500.
- `GET /nabmastodond/login` : si `access_token` : `account_verify_credentials()`, met à
  jour `username`, `display_name`, `avatar` s'ils diffèrent (`save()` alors) → 200
  `{"status":"ok","result":"updated"}` ou `{"status":"ok","result":"not_modified"}`.
  Prévus mais cassés (cf. pièges) : 401 `{"status":"error","result":"unauthorized","message":…}`
  (après `reset_access_token`, `save()`, recharge), 500
  `{"status":"error","message":…}`, 404 `{"status":"error","result":"not_found"}` ; en
  pratique ces trois cas donnent **500 HTML** (les effets de bord du 401 ont lieu).
- `/nabmastodond/wedding` (protocole `nabmastodond/pairing.py`) : messages directs
  `"@<cible> <texte>"`, textes :
  `proposal` « Would you accept to be my spouse? (NabPairing Proposal - https://github.com/nabaztag2018/pynab) »,
  `acceptation` « Oh yes, I do accept to be your spouse (NabPairing Acceptation - …) »,
  `rejection` « Sorry, I cannot be your spouse right now (NabPairing Rejection - …) »,
  `divorce` « I think we should split. Can we skip the lawyers? (NabPairing Divorce - …) ».
  - **PUT** corps JSON `{"spouse":"nom[@instance]"}` : si `spouse_pairing_state` NULL :
    `@instance` ajouté si absent, envoi `proposal`, `spouse_pairing_date` = date du
    statut, `state = "proposed"`, `spouse_handle`, `save()`, recharge. Rend la carte.
  - **POST** urlencodé `accept` (`"true"`/autre), `spouse` (obligatoires) : si
    `state == "waiting_approval"` et `spouse_handle == spouse` : accepte (`acceptation`,
    `state = "married"`, date du statut) ou refuse (`rejection`, `spouse_*` à NULL) ;
    `save()`, recharge. Rend la carte.
  - **DELETE** corps JSON `{"spouse":…}` : si `state` ∈ {`married`, `proposed`} et même
    `spouse_handle` : envoi `divorce`, `spouse_pairing_date/state/handle` ← NULL,
    `save()`, recharge. Rend la carte.
  - Corps JSON invalide, clé absente, erreur Mastodon → 500.

#### nabsurprised — Surprise

- Table `nabsurprised_config` : `surprise_frequency integer` 30, `next_surprise timestamptz NULL`.
- GET : `config`. POST : `surprise_frequency` obligatoire, `int()` (500 sinon), `save()`,
  recharge, carte. **PUT** (corps vide) : `next_surprise = now()` UTC, `save()`, recharge,
  `{"status":"ok"}`.
- `rfid-data` : 2 octets `[langue, thème]` ; langues comme nab8balld ; thèmes 0
  `surprise`, 1 `carrot`, 2 `birthday`, 3 `autopromo`, 4 `02-14`. Décodage seulement si
  ≥ 2 octets (sinon défauts `default`/`surprise`). GET contexte `lang`, `type` ; POST
  champs `lang`, `type`.

#### nabtaichid — Tai-chi

- Table `nabtaichid_config` : `taichi_frequency integer` 30, `next_taichi timestamptz NULL`.
- GET/POST (`taichi_frequency` obligatoire, `int()`) / PUT (`next_taichi = now()`) :
  comme nabsurprised.
- `rfid-data` : GET → fragment constant `<input type="hidden" name="appdata" value="">`
  (sans contexte) ; POST → `{"data": ""}`.

#### nabweatherd — Météo

- Table `nabweatherd_config` : `location jsonb NULL` défaut
  `{"insee":"75056","name":"Paris 14","lat":48.8331,"lon":2.3264,"country":"FR","admin":"Île-de-France","admin2":"75","postCode":"75014"}`,
  `location_user_friendly text NULL` défaut `"Paris 14 - Île-de-France (75) - FR"`,
  `unit integer` 1, `next_performance_date timestamptz NULL`,
  `next_performance_type text NULL`, `weather_animation_type text NULL`
  `"weather_and_rain"`, `weather_frequency integer` 0,
  `next_performance_weather_vocal_date timestamptz NULL`,
  `next_performance_weather_vocal_flag integer` 0, `weather_playtime_hour integer` 7,
  `weather_playtime_min integer` 0.
- Table `nabweatherd_scheduledmessage` (`id`, `hour integer`, `minute integer`,
  `type text`) : **lue** à chaque rendu (`scheduled_messages`) mais inutilisée par le
  gabarit.
- `GET /nabweatherd/settings` : contexte `config`, `scheduled_messages`,
  `celsius_available` (toujours vrai), `farenheit_available` (faux si
  `request.LANGUAGE_CODE == "fr-fr"`). Avec `?q=<texte>` : appel externe
  `MeteoFranceClient().search_places(q)` (meteofrance-api 1.4.0 ; à vérifier :
  `GET https://webservice.meteofrance.com/places?q=…&token=<jeton public de la bibliothèque>`),
  puis réponse **JSON liste** (200, `safe=False`) :
  `[{"value": "<repr Python de raw_data, apostrophes de name/admin remplacées par des espaces>", "text": "<str(Place)>"}]`
  (`str(Place)` : forme `"Paris 14 - Île-de-France (75) - FR"` ; à vérifier pour les
  lieux hors de France). Erreur réseau → 500.
- `POST` (champs facultatifs) : `location` non vide → `replace("None", "''")` puis
  `replace("'", '"')`, `json.loads` (échec → 500), `location` = objet,
  `location_user_friendly = str(Place(objet))` ; `unit` → `int()` ; `weather_animation_type`
  (texte non validé) ; `weather_frequency` (texte affecté à un entier : non numérique →
  500). `save()`, recharge, carte.
- `PUT` corps urlencodé `type=today|tomorrow` (obligatoire, non validé) :
  `next_performance_date = now()`, `next_performance_type = type`, `save()`, recharge,
  `{"status":"ok"}`.
- `rfid-data` : 1 octet, 2 → `tomorrow`, sinon `today` ; POST : `tomorrow` → `\x02`,
  autre → `\x01`.

#### nabairqualityd — Qualité de l'air

- Table `nabairqualityd_config` : `localisation jsonb NULL` (pas de défaut),
  `index_airquality text NULL` `"aqi"`, `visual_airquality text NULL` `"always"`,
  `next_performance_date timestamptz NULL`, `next_performance_type text NULL`.
- GET : `config`, `weather_city` = `nabweatherd_config.location["name"]` (lit et au besoin
  **crée** le singleton météo). POST : `index_airquality`, `visual_airquality` (non
  validés), `save()`, recharge, carte. PUT : `next_performance_date = now()`,
  `next_performance_type = "today"`, `save()`, recharge, `{"status":"ok"}`.
- `rfid-data` : GET → texte d'explication (pas de champ) ; POST → `{"data":"NO_DATA"}`.

#### nabiftttd — IFTTT

- Table `nabiftttd_config` (sans `Meta`, table `nabiftttd_config`) : `ifttt_key text NULL`
  `""`, `json_data_base text NULL` `""` (dictionnaire JSON `{uid: nom d'événement}`).
- GET : `config`. POST : `ifttt_key` si présent, `save()` (pas de recharge : nabz lit la
  clé à chaque tag), carte.
- `rfid-data` GET `?uid=` : `event_name` = `json_data_base[uid]` (ou `""` ; JSON invalide
  ou vide → `""`), contexte `event_name`, `ifttt_uid`. POST : `ifttt_uid`, `event_name`
  (espaces → `_` ; absent → `uid`) ; écrit `json_data_base[uid] = event_name` (`save()`
  complet) → `{"data":"DATA_IN_LOCAL_DB"}`. `ifttt_uid` absent → `UnboundLocalError` → 500.

#### nabradio — Radio (pas de carte `settings`)

- Table `nabradio_config` (`id bigint`) : `streaming_url text NULL` `""` (inutilisé ici),
  `json_data_base text NULL` `""` (`{uid: URL}`).
- `rfid-data` GET `?uid=` : `streaming_url`, `radio_uid`. POST : `radio_uid` (défaut `""`),
  `streaming_url` (défaut : l'uid) → `json_data_base[uid] = url`, `save()` →
  `{"data":"DATA_IN_LOCAL_DB"}`.

#### nabwebhook — Webhook (pas de carte `settings`)

- Table `nabwebhook_config` (`id bigint`) : `webhook_url text NULL` `""` (inutilisé),
  `json_data_base text NULL` `""` (`{uid: URL}`).
- `rfid-data` : comme nabradio avec `webhook_uid`, `webhook_url`.

#### nabbirthdayd — Anniversaires

- Table `nabbirthdayd_config` : `times varchar(64)` `"09:00"`,
  `next_performance timestamptz NULL`, `next_names jsonb NULL` (liste de prénoms).
- Table `nabbirthdayd_birthday` (ordre `month, day, name`) : `name varchar(60)`,
  `month integer`, `day integer`, `year integer NULL`, `wish varchar(200)` `""`,
  `voice_request integer NULL`, `voice_request_text varchar(300)` `""`,
  `voice_error varchar(300)` `""`, `voice_failed_at timestamptz NULL`.
- GET (`views.py:53`) : lit `nabbirthdayd_config`, `nabbirthdayd_birthday`,
  `nabmessagesd_config` (`enrolled` = `server_url` et `token` non vides ; crée le
  singleton au besoin), le fuseau du lapin (`/etc/timezone` via `dateutil`, sinon fuseau
  local), l'existence des fichiers
  `nabbirthdayd/sounds/nabbirthdayd/voices/<sha256(texte)[:16]>.mp3`. Contexte :
  `config`, `times` (= `", ".join(parse_times(config.times))` ; valeur invalide en base →
  500), `birthdays` (liste de dicts `id, name, wish, wish_text, voice, voice_error, year,
  date (date en 2000), days (jours avant la fête, 29 février fêté le 28 les années non
  bissextiles), age (âge à la prochaine fête ou None)`, triée par `(days, name.lower())`),
  `presets` (3 couples `("09:00", "Once (9 am)")`, `("09:00, 13:00, 19:00", "Three times (9 am, 1 pm, 7 pm)")`,
  `("08:00, 19:30", "Morning and evening (8 am, 7:30 pm)")`), `max_times` 8,
  `name_max_length` 60, `wish_max_length` 200, `default_wish` « Joyeux anniversaire
  {prénom} ! », `placeholder` « {prénom} », `voice_enrolled`, et si `next_performance` :
  `next_performance` (convertie dans le fuseau du lapin puis **naïve**), `next_names`
  (joints par `", "`).
  `voice` (`nabbirthdayd/voice.py:78`) : `ready` (fichier présent), `off` (non inscrit),
  `failed` (même texte refusé il y a moins d'un jour), `preparing`.
- POST, champ `action` :
  - `save` : `name` (rogné, 1..60), `date` (ISO `AAAA-MM-JJ`), `unknown_year` (non vide =
    vrai), `wish_kind` (`custom` → `wish` rogné 1..200), texte final (`wish` ou défaut,
    `{prénom}` remplacé) ≤ 300 ; date future refusée si l'année est connue. `id` non vide :
    modification (`save(update_fields=[name, month, day, year, wish])`), id invalide ou
    inconnu → erreur « Invalid value » ; sinon `INSERT`.
  - `delete` : `id` entier → `DELETE`.
  - `times` : `parse_times` (séparateurs `,` ou `;`, formats `9:00`, `09:00`, `9h`,
    `9h30`, `21H05`, heures < 24, minutes < 60, dédoublonnés et triés, 1 à 8) →
    `times = ", ".join(...)`, `save(update_fields=["times"])`.
  - autre : erreur « Unknown action ».
  Erreurs de validation : pas d'écriture, pas de recharge, carte rendue avec `error`
  (message traduit) en **200** ; succès : recharge puis carte avec `error = None`.
- PUT : `next_performance = now()` UTC à la seconde, `next_names` = prénoms du prochain
  anniversaire (tous ceux à égalité) ou `[_("test")]`,
  `save(update_fields=["next_performance","next_names"])`, recharge, `{"status":"ok"}`.

#### nabmessagesd — Messages (serveur de messages)

- Table `nabmessagesd_config` : `server_url varchar(200)` `""`, `token varchar(100)` `""`
  (jamais affiché), `rabbit_name varchar(60)` `""`, `rabbit_id integer NULL`,
  `poll_minutes integer` 5, `next_poll timestamptz NULL`, `last_poll timestamptz NULL`,
  `last_error varchar(300)` `""`.
- Table `nabmessagesd_received` (ordre `-received_at`) : `message_id integer`,
  `text varchar(500)`, `sender varchar(60)` `""`, `received_at timestamptz`
  (`auto_now_add`). Lue : 10 dernières.
- Client HTTP (`nabmessagesd/client.py`), délai 20 s, **sans suivre les redirections**,
  code ≥ 300 → erreur `"HTTP <code>: <detail>"` (`detail` FastAPI : texte ou liste de
  `msg`, 200 caractères), injoignable → `"server unreachable: <erreur>"`, JSON inattendu →
  `"unexpected answer…"` :
  - `POST <serveur>/api/v1/enrolement` `{"code","nom"}` → `{"lapin_id","nom","jeton"}` ;
  - `GET <serveur>/api/v1/lapins` (Bearer) → `{"lapins":[{"id","nom"}]}` ;
  - `POST <serveur>/api/v1/messages` (Bearer) `{"texte","lapins":[id]|null}` → `{"id"}`.
- GET : contexte `config`, `received`, `message_max_length` 300,
  `rabbit_name_max_length` 60, `poll_minutes_min` 1, `poll_minutes_max` 1440,
  `all_rabbits` `"all"`, `code_min_length` 16 ; si inscrit : **appel réseau
  `list_rabbits` à chaque rendu** → `rabbits` (liste `id`, `name`) ou `rabbits_error`.
- POST, champ `action` :
  - `enrol` : `server_url` normalisé (`https://hôte[:port]`, `http` seulement pour
    `localhost`, `*.local`, `*.lan`, `*.vpn` ou IP privée, sans chemin ni requête) ;
    `rabbit_name` rogné 1..60 ; `code` rogné ≥ 16 caractères ; appel `enrol` ; écrit
    `server_url`, `token`, `rabbit_name`, `rabbit_id`, `next_poll = NULL`,
    `last_error = ""` (`save()` complet).
  - `forget` : `token = ""`, `next_poll = NULL`, `save()` (`server_url` conservé).
  - `interval` : `poll_minutes` entier 1..1440, `next_poll = NULL`, `save()`.
  - `send` : `text` rogné 1..300, `recipient` = `all` ou entier ; appel `send_message` ;
    renvoie la notice « Message sent. It will be said in a few minutes, once its voice is
    ready and the rabbit has checked its messages. ».
  - autre : « Unknown action ».
  Comme les anniversaires : erreur → carte avec `error` (200), succès → recharge (y
  compris après `send`) et carte avec `notice` (seulement pour `send`).
- PUT : `next_poll = now()`, `save()` complet, recharge, `{"status":"ok"}`.

#### nabtelegramd — Telegram

- Table `nabtelegramd_config` : `token varchar(100)` `""`, `bot_username varchar(64)` `""`,
  `pairing_code varchar(9)` `""`, `pairing_expires timestamptz NULL`,
  `update_offset bigint NULL`.
- Table `nabtelegramd_account` (ordre `paired_at`) : `chat_id bigint UNIQUE`,
  `name varchar(100)`, `paired_at timestamptz` (`auto_now_add`).
- GET : `config`, `accounts`, `pairing_minutes` 15 ; si `pairing_code` non vide et
  `now < pairing_expires` : `pairing_code`, `pairing_link` =
  `https://t.me/<bot_username>?start=<code sans tiret>`.
- POST, champ `action` :
  - `token` : rogné, `^\d{5,12}:[A-Za-z0-9_-]{30,50}$`, puis appel externe
    `POST https://api.telegram.org/bot<token>/getMe` (JSON `{}`, délai 15 s ; erreurs sans
    l'URL) ; écrit `token`, `bot_username` (≤ 64), `update_offset = NULL` (`save()` complet).
  - `pair` : code de 8 caractères de `ABCDEFGHJKMNPQRSTUVWXYZ23456789` au format
    `XXXX-XXXX` (`secrets`), `pairing_expires = now() + 15 min`,
    `save(update_fields=["pairing_code","pairing_expires"])`.
  - `remove` : `id` entier → `DELETE` du compte.
  - `forget` : `DELETE` de tous les comptes, `token = ""`, `bot_username = ""`,
    `pairing_code = ""`, `update_offset = NULL`, `save()`.
  - autre : « Unknown action ».
  Erreur → carte avec `error` ; succès → recharge puis carte.

---

## 3. Gabarits

Bibliothèques chargées par les gabarits : `i18n` (`trans`, `blocktrans`), `static`
(`static`), `nabz_static` (maison), `duration_filter` (maison), `mastodon_tags` (maison,
`to_profile_url`). Filtres Django utilisés : `divisibleby`, `date`, `timesince`, `yesno`,
`escapejs`. Rappels de sémantique Django à reproduire :
- `{% trans "littéral" %}` : le texte traduit est **sûr** (non échappé, il contient
  souvent du HTML) ; `{% trans variable %}` est échappé.
- `{% blocktrans %}` : msgid où `{{ x }}` devient `%(x)s` ; les variables substituées
  sont **échappées**, le texte traduit ne l'est pas. `count` → pluriel (`msgid_plural`).
- `{% trans "…" context "…" %}` → `msgctxt`.
- `{% trans "…" as var %}` : stocke la traduction.
- Variables absentes : chaîne vide ; comparaisons avec une variable absente : fausses.

### 3.1 Gabarits de nabweb

| Fichier | Parent | Blocs | Inclusions | Variables | Balises / filtres |
|---|---|---|---|---|---|
| `nabweb/templates/nabweb/_base.html` | — | `subtitle`, `content` | — | `request.path`, `csrf_token` | `static`, `nabz_static`, `trans`, `url 'nabweb.upgrade.status'` |
| `nabweb/_help.html` | — | `subtitle`, `content` | — | `request.path` | `static`, `trans` |
| `nabweb/help.html` | `_help.html` | `subtitle`, `content` | — | — | `trans`, `blocktrans` |
| `nabweb/index.html` | `_base.html` | `subtitle`, `content` | — | `locales`, `services`, `forloop.counter`, `forloop.last` | `trans`, `csrf_token`, `divisibleby` |
| `nabweb/services/index.html` | `_base.html` | `subtitle`, `content` | — | `services`, `forloop.counter0`, `forloop.last` | `trans`, `divisibleby` |
| `nabweb/rfid/index.html` | `_base.html` | `subtitle`, `content` | — | `rfid_support.status/.message/.available`, `rfid_services` (`.app`, `.name`), `csrf_token` | `trans`, `trans service.name` (variable), `blocktrans`, `url 'rfid.read'`, `url 'rfid.write'` ; charge `duration_filter` sans l'utiliser |
| `nabweb/system-info/index.html` | `_base.html` | `subtitle`, `content` | — | `os.*`, `gestalt.status/.message/.result.state/.uptime/.connections/.hardware.*`, `pi.model`, `csrf_token` | `trans`, `blocktrans with variant=os.variant`, `duration`, `url 'nabweb.shutdown' mode=…`, `url 'nabweb.test' test=…` |
| `nabweb/upgrade/index.html` | `_base.html` | `subtitle`, `content` | `_repository.html with repo=<dépôt>` (×7 ou `div.async-repository-info`) | `pynab.upstream_branch`, une variable par dépôt, `partial`, `updatable`, `last_check`, `csrf_token` | `trans`, `blocktrans`, `blocktrans with last_check_since=last_check\|timesince`, `url 'nabweb.upgrade.info' repository='REPOSITORY'`, `url 'nabweb.upgrade.checknow'`, `url 'nabweb.upgrade.now'` |
| `nabweb/upgrade/_repository.html` | — (fragment) | — | — | `repo.local_changes/.commits_count/.url/.name/.branch/.tag/.local_commits_count/.status/.message`, `updatable` | `trans` |

Détails :
- `_base.html` : `<html lang="fr">` fixe ; titre `Nabaztag configuration :: <subtitle>` ;
  CSS/JS locaux (`bootstrap.min.css`, `bootstrap-button-toggle.less` + `less.min.js`,
  `bootstrap4-clockpicker`, `nabweb.css`, jQuery 3.3.1, popper, bootstrap, growl) ;
  **script externe** `https://cdn.jsdelivr.net/gh/xcash/bootstrap-autocomplete@v2.3.7/dist/latest/bootstrap-autocomplete.min.js` ;
  `<meta name="csrf-token" content="{{ csrf_token }}">` ; `nabz.css`, `nabz-psyche.css`,
  `nabz.js` (synchrone), `nabz-outils.js` (`defer`) via `nabz_static`. Barre de
  navigation : Home `/`, Services `/services/`, NFC `/rfid/`, System Information
  `/system-info/`, Upgrade `/upgrade/` (badge `span.badge.badge-info`), Help `/help/`
  (`target=_blank`) ; lien actif : `href="#"`, classe `active`, `<span class="sr-only">(current)</span>`.
  Modale `.upgrade-modal` (« Upgrading », « Please wait while upgrading pynab... »).
- `index.html` : jumbotron (textes HTML traduits ; lien NabBlockly
  `onclick='javascript:event.target.port=8080'`), carte `#language-settings` (formulaire
  `POST /`, `select[name=locale]#localeSel`, boutons Save/Reset désactivés jusqu'au
  changement), puis une `div.settings.col-md-6.mb-3[data-url="/<app>/settings"]` par
  service de l'accueil (rangées ouvertes si `forloop.counter` pair, fermées si impair ou
  dernier : balisage déséquilibré, à reproduire tel quel ou à simplifier).
- `services/index.html` : même grille avec `forloop.counter0` (rangée de deux cartes).
- `rfid/index.html` : modale `#foreignDataWarningModal` ; alertes `.read-error`,
  `.read-timeout`, `.write-error`, `.write-timeout`, `.write-ok` ; formulaire
  `.configure-form` (`tech` `#staticTech`, `uid` `#staticUID` en lecture seule,
  `#staticStatus` sans nom, `select#rfidPicture[name=picture]` valeurs 30–33, 255, 1–26
  avec séparateurs désactivés, image `/static/nabweb/ztamps/<n>.jpg`,
  `select#rfidApplication[name=app]` : `255` « None » + une option par application,
  `input[type=hidden][name=data]`) ; formulaire `.rfid-data-form` contenant une
  `div.rfid-application-data[data-application=<app>][data-url="/<app>/rfid-data"]` par
  application. Script inline seulement si `rfid_support.available`.
- `system-info/index.html` : cartes OS (titre lié selon `variant`), « Nabd daemon »,
  « Hardware » (Computer, Hat card, Sound card, Sound input, Left/Right ear, RFID or NFC),
  boutons de test `data-test-url`, boutons Reboot/Shutdown `data-shutdown-url` avec
  modales de confirmation `#confirm-reboot`, `#confirm-shutdown`.
- `upgrade/index.html` : modales `#upgradeModal` et
  `#upgradeLocalChangesWarningModal` ; message selon `pynab.upstream_branch`
  (`origin/release`, `""`, autre) ; balise `</dl>` orpheline et `</div>` en trop (HTML
  invalide sans effet visible) ; bouton « Upgrade now » `disabled` si `partial` ou non
  `updatable` ; blocs JS conditionnels `{% if partial %}` et `{% if updatable %}`.
- `_repository.html` : `div.repository-info[data-local-changes="yes"]` si
  `local_changes` ; badge : `commits_count` > 0 (primaire si `updatable`), « Up to date »
  si = 0, `!` sinon (absent) ; lien `repo.url`, `Branch:`, `Version:`, messages de
  modifications locales, `repo.message` si erreur.

msgids notables (nabweb) : `"%(variant)s OS"`, `"%(last_check_since)s ago"`, longs
`blocktrans` HTML de `help.html`, `rfid/index.html`, `upgrade/index.html` ; chaînes
traduites dans le JS : « Supported (but read-only) », « Supported », « Supported (but with
unknown data) », « Locked (cannot be used) », « Unsupported PICC (file a GitHub issue with
UID to see if support can be added) », « Unknown response: », « An unknown server error
occurred », « Unknown server error ». Libellés anglais non traduits : « Technology »,
« UID », textes du JS de mise à jour (« Waiting for web server to restart », « Upgrade
complete, reloading page », « Unknown response from server », « Web server is
restarting », « Internal server error »).

### 3.2 Gabarits des applications (fragments, sans parent)

| Fichier | Racine | Variables | Balises / filtres, msgids notables |
|---|---|---|---|
| `nab8balld/settings.html` | `div.card#nab8balld-settings` > `form[action=/nab8balld/settings]` | `config.enabled` | `csrf_token`, bouton bascule `#enableBtn` + `input[type=hidden][name=enabled]` ; blocktrans « , then click and hold the button, say <q>Tell me rabbit</q>… » |
| `nab8balld/rfid-data.html` | `.form-group` | `lang` | `select[name=lang]#8ballLanguage` (default, fr_FR, de_DE, en_US, en_GB, es_ES ; it/ja/pt en commentaire) |
| `nabbookd/settings.html` | `div.card#nabbookd-settings` (pas de formulaire) | — | `trans` HTML |
| `nabbookd/rfid-data.html` | `.row` + script | `books`, `book`, `voice` | `static "nabbookd/books/unknown.jpg"`, `static "nabbookd/books/"` ; `select#bookSel[name=book]`, un `select.voice-sel[data-book]` par livre ; « Untitled » |
| `nabclockd/settings.html` | `div.card#nabclockd-settings` > `form[action=/nabclockd/settings]` | `config.*` (toutes les heures, sur 2 chiffres via `{% if x < 10 %}0{% endif %}`), `timezones`, `current_timezone` | `csrf_token` ; bascules `#chimeHoursBtn`, `#distinctTimesBtn`, `#playSoundsBtn` + champs cachés `chime_hour`, `settings_per_day`, `play_wakeup_sleep_sounds` ; `wakeup_time`, `sleep_time`, `wakeup_time_<jour>`, `sleep_time_<jour>` (`.clockpicker`) ; `select[name=timezone]` ; msgids « Monday - Wake up / Sleep »… |
| `nabclockd/rfid-data.html` | texte + `.form-group` | `type` | `select[name=type]#clockType` (sleep, wakeup) |
| `nabmastodond/settings.html` | `div.card#nabmastodond-settings` | `config.*`, `request.get_full_path` | `load mastodon_tags`, filtre `to_profile_url`, `url 'nabmastodond.wedding'`, `url 'nabmastodond.login'`, `url 'nabmastodond.connect'`, `csrf_token` (plusieurs), `trans "Connect" context "button"`, `trans "Disconnect" context "button"`, `blocktrans with spouse_handle=… profile_url=config.spouse_handle\|to_profile_url` (4 msgids : « Really cancel proposal to <a href=\"%(profile_url)s\" target=\"_blank\">%(spouse_handle)s</a>? », « You sent a proposal… », « You received a proposal from… », « Really divorce from… », « This Nabaztag is married to… ») ; états : sans jeton (formulaire `form[action=/nabmastodond/connect]` : `location` caché, `instance`) ; jeton sans `username` (« Fetching account data... ») ; jeton + `username` : avatar, profil, puis selon `spouse_pairing_state` : NULL (`form.propose-form`, `input[name=spouse][pattern="@?[^@]+@[^@]+"]`), `proposed`, `waiting_approval`, `married` ; pied : bouton Disconnect + modale |
| `nabsurprised/settings.html` | `div.card#nabsurprised-settings` > `form` | `config.surprise_frequency` | `select[name=surprise_frequency]` 30/50/125/250/0 avec `trans … context "Surprise frequency"` (Rarely, Sometimes, Often, Very often, Never) ; bouton `.now-button` |
| `nabsurprised/rfid-data.html` | 2 `.form-group` | `lang`, `type` | `select[name=lang]` (9 valeurs), `select[name=type]` (surprise, carrot, birthday, autopromo, 02-14) |
| `nabtaichid/settings.html` | `div.card#nabtaichid-settings` > `form` | `config.taichi_frequency` | `select[name=taichi_frequency]` 50/125/250/0, `context "Tai chi frequency"` ; `.now-button` |
| `nabtaichid/rfid-data.html` | `input[type=hidden][name=appdata]` | — | — |
| `nabweatherd/settings.html` | `div.card#nabweatherd-settings` > `form` | `config.*`, `celsius_available`, `farenheit_available` | `input#weatherLocationInput[name=location_user_friendly]` **désactivé**, `select.basicAutoSelect#weatherLocationSearch[name=location][data-url=/nabweatherd/settings]`, `select[name=unit]` (1, 2, -273 désactivé), `select[name=weather_animation_type]` (weather_only, rain_only, weather_and_rain, nothing), `select[name=weather_frequency]` (1, 2, 3, 0), boutons `.now-button[data-forecast-day=today|tomorrow]` |
| `nabweatherd/rfid-data.html` | `.form-group` | `type` | radios `name=type` today/tomorrow |
| `nabweatherd/animations_help.html` | `nabweb/_help.html` (blocs `subtitle`, `content`) | — | `static` (gif) |
| `nabairqualityd/settings.html` | `div.card#settings` (id générique) > `form` | `config.localisation` (affiche le dict brut), `config.index_airquality`, `config.visual_airquality`, `weather_city` | `blocktrans with city=weather_city` « Closest station to %(city)s. To change it, change the city in the Weather card. » ; selects `index_airquality` (aqi, pm25), `visual_airquality` (always, alert, nothing) ; `.now-button` |
| `nabairqualityd/rfid-data.html` | texte | — | `load static` inutile ; `<p>` non fermé |
| `nabairqualityd/animations_help.html` | `nabweb/_help.html` | — | `static` |
| `nabiftttd/settings.html` | `div.card#nabiftttd-settings` > `form` (balisage déséquilibré : `div.card-footer` non fermée, script **après** la carte) | `config.ifttt_key` | `input[name=ifttt_key]` |
| `nabiftttd/rfid-data.html` | texte + `.form-group` | `event_name`, `ifttt_uid` | `input[name=event_name]`, `input[type=hidden][name=ifttt_uid]` |
| `nabradio/rfid-data.html` | commentaire `<!-- {% trans "Radio" %} -->` (sert à extraire le msgid) + `.form-group` | `streaming_url`, `radio_uid` | `input[name=streaming_url]`, `input[type=hidden][name=radio_uid]` |
| `nabwebhook/rfid-data.html` | idem | `webhook_url`, `webhook_uid` | `input[name=webhook_url]`, `input[type=hidden][name=webhook_uid]` |
| `nabbirthdayd/settings.html` | `div.card#nabbirthdayd-settings` > `form` | `error`, `voice_enrolled`, `birthdays` (`id, name, days, date, age, year, wish, wish_text, voice, voice_error`), `name_max_length`, `wish_max_length`, `default_wish`, `placeholder`, `times`, `max_times`, `presets`, `next_performance`, `next_names` | `blocktrans count age=b.age` → msgid `"%(age)s year"` / pluriel `"%(age)s years"` ; `blocktrans with days=b.days` « in %(days)s days » ; `date:"j F"`, `date:"m-d"`, `date:"l j F, H:i"` (noms localisés) ; `yesno:",1"` ; `trans … as confirm_text/delete_text/save_text` + `escapejs` ; `blocktrans with wish=…` « Default: <em>%(wish)s</em> », `with placeholder=…` (2 msgids), `with max=max_times`, `with when=… names=…` « Next song: %(when)s (%(names)s). » ; emoji 🎂/🎁/🔊 dans le HTML |
| `nabmessagesd/settings.html` | `div.card#nabmessagesd-settings` > `form` | `error`, `notice`, `config.*` (`enrolled`, `rabbit_name`, `server_url`, `last_poll`, `last_error`, `poll_minutes`, `rabbit_id`), `rabbits`, `rabbits_error`, `received`, constantes | `blocktrans with name=… server=…` « Enrolled as <strong>%(name)s</strong> on %(server)s. », `with when=config.last_poll\|date:"j F, H:i"`, `with error=rabbits_error`, `with sender=message.sender` « from %(sender)s » ; `yesno:"true,false"` injecté dans le JS ; `trans "Confirm?" as confirm_text` |
| `nabtelegramd/settings.html` | `div.card#nabtelegramd-settings` > `form` | `error`, `config.token`, `config.bot_username`, `accounts` (`name`, `paired_at`, `id`), `pairing_code`, `pairing_link`, `pairing_minutes` | `blocktrans with name=config.bot_username` (2 msgids, le second utilise aussi `{{ pairing_link }}` du contexte), `with minutes=pairing_minutes` ; `date:"j F Y"` |

Pièges de rendu à reproduire : `date` sur une valeur consciente l'affiche en **UTC**
(`last_poll`, `received_at`, `paired_at`) ; les anniversaires passent une date naïve déjà
convertie.

---

## 4. Balises et filtres maison

### 4.1 `nabz_static` (`nabweb/templatetags/nabz_static.py:11`)

Balise simple `{% nabz_static "chemin" %}` → `"/static/<chemin>?v=<N>"` où `N` est
`int(mtime)` du fichier trouvé par les *finders* de fichiers statiques (dossiers
`<app>/static/`), ou `0` si introuvable. Utilisée pour `nabweb/nabz/nabz.css`,
`nabz-psyche.css`, `nabz.js`, `nabz-outils.js`.

### 4.2 `duration` (`nabweb/templatetags/duration_filter.py:8`)

`h = int(s / 3600)`, `m = int((s % 3600) / 60)` ; renvoie (msgids traduits par `gettext`,
`{}` remplacé par `format`) :

| Cas | msgid |
|---|---|
| h = 0, m = 0 | `less than one minute` |
| h = 0, m = 1 | `1 minute` |
| h = 0, m > 1 | `{} minutes` |
| h = 1, m = 0 | `1 hour` |
| h = 1, m = 1 | `1 hour and 1 minute` |
| h = 1, m > 1 | `1 hour and {} minutes` |
| h > 1, m = 0 | `{} hours` |
| h > 1, m = 1 | `{} hours and 1 minute` |
| sinon | `{} hours and {} minutes` |

Les jours ne sont pas séparés (ex. `50 hours and 3 minutes`). Une valeur non numérique
lèverait une exception (500).

### 4.3 `to_profile_url` (`nabmastodond/templatetags/mastodon_tags.py:9`)

Convertit en texte ; `nom@instance` ou `@nom@instance` → `https://<instance>/@<nom>` ;
toute autre forme lève `ValueError` → **500** pour toute la carte.

---

## 5. Appels JavaScript vers le serveur

Jeton CSRF : quatre façons coexistent : (a) champ `csrfmiddlewaretoken` sérialisé avec le
formulaire de la carte (`form.serialize()`), (b) champ ajouté à la main
(`data.csrfmiddlewaretoken = csrf`), (c) en-tête `X-CSRFToken` lu dans
`input[name="csrfmiddlewaretoken"]` de la carte, (d) en-tête `X-CSRFToken` = `{{ csrf_token }}`
injecté dans le script, ou lu dans `<meta name="csrf-token">` (nabz-outils). Le cookie
`csrftoken` doit exister (posé par la page qui a rendu le jeton). jQuery envoie
`X-Requested-With: XMLHttpRequest` (ignoré par le serveur).

**Contrats JSON** (formes lues par le JS, à conserver exactement) — repérés par
« contrat » ci-dessous.

### 5.1 `_base.html` (toutes les pages)

- `GET {% url 'nabweb.upgrade.status' %}` = `/upgrade/status`, `contentType: application/json`
  sans corps. **Contrat** : lit `status` ; si `"ok"` et `commits_count > 0` → texte du badge
  `a.upgrade-link span.badge` ; sinon badge `!`, classe `badge-danger`, `title = message`.
  Échec HTTP → badge `!` avec « Unknown server error ».

### 5.2 `index.html` et `services/index.html`

- Pour chaque `div.settings` : `$.get(data-url)` (`/<app>/settings`) ; succès → `html(data)`
  dans la div ; échec (404 pour nabradio/nabwebhook) → div laissée vide.
- Formulaire de langue : soumission HTML classique `POST /` (pas d'AJAX).

### 5.3 `rfid/index.html`

- Bouton « Configure tag » : `POST {% url 'rfid.read' %}`, en-tête `X-CSRFToken: {{ csrf_token }}`,
  `dataType: json`, sans corps. **Contrat** : `status` ∈ `timeout` (état
  « non détecté »), `error` (`message` affiché dans `.read-error`), `ok` (`event` lu :
  `uid`, `tech`, `support`, `locked`, `picture`, `app`, `data`) ; autre → « Unknown
  response: <status> » ; échec HTTP → « An unknown server error occurred ».
  `setupForm` : `support == formatted` (lecture seule si `locked`), `empty`,
  `foreign-data` (alerte de confirmation avant écriture), `locked`, `unknown` ; si
  `picture` (non nul) existe dans la liste → sélectionnée, sinon 255 ; si `app` →
  `#rfidApplication` ← `app` et chargement du formulaire de l'application.
- Chargement du formulaire d'application : `GET <data-url>?data=<encodeURIComponent(data)>&uid=<encodeURIComponent(#staticUID)>`
  (au changement d'application, `data` vide) → HTML inséré dans
  `div.rfid-application-data[data-application=<app>]`.
- Bouton « Write tag » (après confirmation éventuelle) :
  1. si une div d'application correspond : `POST <data-url>` (`/<app>/rfid-data`),
     `X-CSRFToken`, corps = `$(".rfid-data-form").serialize()` (champs du fragment de
     l'application). **Contrat** : lit `result.data` → champ caché `data`. Échec HTTP →
     « An unknown server error occurred ». Sinon (`255`) `data` = `""` ;
  2. `POST {% url 'rfid.write' %}`, `X-CSRFToken`, corps =
     `$(".configure-form").serialize()` = `tech, uid, picture, app, data`. **Contrat** :
     `status` ∈ `timeout`, `error` (`message`), `ok` ; autre → « Unknown response: » ;
     échec HTTP (dont les 400) → message générique.
- Script du fragment nabbookd (`nabbookd/rfid-data.html`) : au changement de livre, image
  `/static/nabbookd/books/<isbn>.jpg`, n'active (`id=voiceSel`, `name=voice`) que le
  `select.voice-sel` du livre choisi.

### 5.4 `system-info/index.html`

- Boutons de test : `POST data-test-url` (`/system-info/test/leds|ears`), `X-CSRFToken`,
  `dataType: json`. Réponse ignorée (seul l'indicateur d'attente change).
- Confirmation Reboot/Shutdown : `POST data-shutdown-url`
  (`/system-info/shutdown/reboot|shutdown`), `X-CSRFToken`. Réponse ignorée ; message
  « Reboot/Shutdown is in progress! » affiché avant l'envoi.

### 5.5 `upgrade/index.html`

- Si `partial` : pour chaque `div.async-repository-info[data-repository]` :
  `GET /upgrade/info/<repo>` → `replaceWith(html)` ; quand il n'en reste plus, bouton
  « Check now » réactivé (et « Upgrade now » si `updatable` au rendu). Échec : rien.
- « Check now » : `POST /upgrade/checknow`, `X-CSRFToken`, `contentType: application/json`
  sans corps ; succès ou échec → rechargement de la page.
- « Upgrade now » (script présent seulement si `updatable`) : confirmation si un
  `.repository-info[data-local-changes='yes']` existe ; modale `#upgradeModal` ;
  `POST /upgrade/now` (`X-CSRFToken`). **Contrat** : `status == "ok"` → suivi après 1 s ;
  `status == "error"` → `message` affiché puis suivi après 1 s ; autre → suivi après 5 s ;
  échec HTTP (dont le 500 d'échec de sudo) → « Internal server error », suivi après 5 s.
- Suivi : `GET /upgrade/now` en boucle. **Contrat** : `status == "done"` → si une étape
  `ok` a déjà été vue, attente de 15 s (« Waiting for web server to restart ») puis
  nouvelle requête, sinon rechargement après 1 s ; `status == "ok"` → `message` analysé
  par `/(.+) - ([0-9]+)\/([0-9]+|\?)/` (texte + barre de progression `n/total` ou
  indéterminée `?`), nouvelle requête après 1 s ; autre → 5 s ; échec HTTP (serveur qui
  redémarre) → « Web server is restarting », 5 s.

### 5.6 Cartes des services (scripts inline des fragments)

Schéma commun (« carte à formulaire ») : bouton Save : `POST action` du formulaire avec
`form.serialize()` (inclut `csrfmiddlewaretoken`) ; réponse HTML → `$("#<id carte>").replaceWith(data)`.
Bouton Reset : `GET action` → `replaceWith`. Boutons bascule : la valeur `true/false` de
`button.btn-toggle.active` est recopiée dans le champ caché avant la sérialisation.

| Carte | Requêtes |
|---|---|
| nab8balld | Save (POST `enabled`, `csrfmiddlewaretoken`), Reset (GET). |
| nabclockd | Save (POST de tous les champs : bascules, heures, `timezone`), Reset. Bascule « par jour » affiche/masque les heures. `.clockpicker()`. |
| nabsurprised / nabtaichid | Save, Reset ; `.now-button` : `PUT /nab…/settings`, en-tête `X-CSRFToken` (champ de la carte), sans corps ; réponse ignorée. |
| nabweatherd | `.basicAutoSelect.autoComplete()` (bibliothèque externe) : requêtes `GET /nabweatherd/settings?q=<texte saisi>` ; **contrat** : tableau `[{value, text}]` ; l'élément choisi fournit le champ `location` (= `value`, repr Python) — fonctionnement interne de la bibliothèque (champ caché, longueur minimale de saisie) **à vérifier**. Save (POST `location`, `unit`, `weather_animation_type`, `weather_frequency` ; `location_user_friendly` désactivé n'est pas envoyé) ; erreur : attend 406 + `responseJSON.status == 'unknownLocationError'` + `message` (jamais produit par le serveur) sinon bandeau « Unknown server error ». `.now-button` : `PUT` urlencodé `type=today|tomorrow`, `X-CSRFToken`. |
| nabairqualityd | Save (sélecteur `#settings form`), erreur → bandeau ; `.now-button` : `PUT` corps vide, `X-CSRFToken`. |
| nabiftttd | Save (POST `ifttt_key`), Reset. |
| nabbookd | aucun script dans la carte. |
| nabmastodond | Connexion : `location` ← `window.document.location` puis `POST /nabmastodond/connect` (`instance`, `location`, `csrfmiddlewaretoken`) ; **contrat** : `status == "ok"` → `document.location = request_url`. Proposition : `PUT /nabmastodond/wedding`, `contentType: application/json`, corps `{"spouse": …}`, `X-CSRFToken` (premier `input[name=csrfmiddlewaretoken]` de la page) → `replaceWith(html)`. Annulation / divorce : `DELETE /nabmastodond/wedding` JSON `{"spouse": "<spouse_handle>"}` → `replaceWith` après fermeture de la modale. Réponse à une demande : `POST /nabmastodond/wedding` urlencodé `accept=true|false`, `spouse` (jeton en en-tête). Déconnexion : `DELETE /nabmastodond/connect` (en-tête) → `replaceWith`. Si jeton présent : `GET /nabmastodond/login` ; **contrat** : `status == "ok" && result == "updated"` → `GET {{ request.get_full_path }}` et `replaceWith`. Les gestionnaires d'erreur lisent `data.status`/`data.result`/`data.message` sur l'objet jqXHR (jamais égaux aux valeurs attendues) : message générique affiché. |
| nabbirthdayd | `send(data)` : `POST /nabbirthdayd/settings` urlencodé avec `csrfmiddlewaretoken` ajouté ; `action=save` (`id`, `name`, `date`, `unknown_year` `'1'`/`''`, `wish_kind`, `wish`), `action=delete` (`id`, après double clic de confirmation en 3 s), `action=times` (`times`) ; Entrée dans le formulaire : `save` si le focus est sur `name`, `date`, `unknown_year` ou `wish_kind`, sinon `times`. Réponse HTML → `card.replaceWith`. Échec → `.ajax-error`. Annuler/Reset : `GET`. « Sing now! » : `PUT` (en-tête `X-CSRFToken`), réponse ignorée. |
| nabmessagesd | `send(data)` comme ci-dessus : `action=send` (`recipient`, `text`), `interval` (`poll_minutes`), `enrol` (`server_url`, `code`, `rabbit_name`), `forget` (double clic). « Check now » : `PUT` (en-tête). Compteur de caractères local. |
| nabtelegramd | `send(data)` : `action=token` (`token`), `pair`, `remove` (`id`, double clic), `forget` (double clic). |

### 5.7 `nabweb/static/nabweb/nabz/nabz.js`

Aucune requête serveur (thème Auto/Jour/Nuit/Psyché mémorisé dans `localStorage`
`nabz-theme` ou `#nabz=…` dans l'URL ; décor SVG). Charge à la demande la feuille
`/static/nabweb/nabz/polices/polices.css`. Dépend des sélecteurs `header.navbar
.navbar-collapse`, `.navbar-right`, `.navbar-brand`, `.jumbotron`.

### 5.8 `nabweb/static/nabweb/nabz/nabz-outils.js`

`appel(méthode, chemin, corps)` : `fetch('/nabz' + chemin)`, `credentials: same-origin`,
en-tête `X-CSRFToken` (toujours, depuis `<meta name="csrf-token">`), `Content-Type:
application/json` et `JSON.stringify(corps)` s'il y a un corps. Réponse : JSON (ou `{}`) ;
si HTTP non 2xx → erreur avec **`message`** du JSON (sinon `HTTP <code>`).

| Appel | Contrat lu |
|---|---|
| `GET /nabz/volume` (au chargement de l'accueil) | `volume` (entier) |
| `POST /nabz/volume` `{"volume": parseInt(curseur)}` (450 ms après le dernier mouvement) | `volume` |
| `POST /nabz/sounds/play` `{"folder":"nabsurprised"}` (bouton Tester) | succès seulement |
| `GET /nabz/sounds` | `folders` : tableau de `{folder, count}` |
| `GET /nabz/sounds?folder=<encodé>` | `sounds` : tableau de chaînes (300 premiers affichés) |
| `POST /nabz/sounds/play` `{"sound": s}` ou `{"folder": f}` | `sound` |
| erreurs de tous les appels | `message` |

Insertion : sur `/` (chemin sans barre finale), rangée `.row.nabz-outils` (cartes Volume et
Sons du lapin) après la première `.row` de `.container-fluid` ; sur `/rfid`, carte
« Éteindre le lapin avec un tag » (URL `http://127.0.0.1/nabz/shutdown?mode=shutdown`,
bouton Copier via `navigator.clipboard`) en tête du conteneur. Textes en français non
traduits.

---

## 6. Particularités et pièges

### Erreurs 500 et réponses inattendues
1. **Réponses d'erreur Mastodon cassées** : `HttpResponse("Unknown error", content=…, mimetype=…)`
   (`nabmastodond/views.py:80`, `:144`, `:153`, `:160`) passe `content` deux fois et
   `mimetype` n'existe plus : `TypeError` → **500 HTML**. Touche `create_app` en échec,
   `login` (401, 500 et **404 quand il n'y a pas de jeton**). Pour le 401, la remise à
   zéro du jeton, `save()` et la recharge ont lieu **avant** l'erreur. Décider : corriger
   (renvoyer le JSON prévu) — le JS ne sait de toute façon pas lire ces corps.
2. `request.POST["x"]` sans valeur par défaut → 500 : `nab8balld` (`enabled`),
   `nabsurprised` (`surprise_frequency`), `nabtaichid` (`taichi_frequency`),
   `nabmastodond` connect (`location`, `instance`) et wedding POST (`accept`, `spouse`),
   `nabweatherd` PUT (`type`).
3. Conversions non protégées : `int()` des fréquences, de `unit` ; `parse_time` de
   l'horloge (`"7"`, `"07h00"` → 500) ; `weather_frequency` non numérique → 500 au
   `save()` ; `json.loads` du `location` météo ; JSON des corps Mastodon.
4. `nabiftttd` `rfid-data` POST sans `ifttt_uid` → `UnboundLocalError` (`nabiftttd/views.py:47`).
5. Fichiers attendus : `/etc/timezone` (horloge : 500 si absent) ; dossier des livres de
   nabbookd ; `GitInfo` avec un dépôt inconnu (`KeyError`).
6. `to_profile_url` lève sur un `spouse_handle` mal formé → toute la carte Mastodon en 500.
7. `nabd` qui envoie une ligne non JSON → `json.loads` non intercepté → 500.

### Validation absente ou faible
8. Locale de l'accueil non validée (n'importe quelle chaîne écrite dans `nabd_config`).
9. Heures de l'horloge non bornées (`25:99` accepté : les validateurs Django ne sont pas
   exécutés par `save()`). `weather_animation_type`, `index_airquality`,
   `visual_airquality`, type de prévision PUT : textes libres.
10. `nabbookd.rfid_data.serialize` : `isbn.replace("-", "")` sans affectation (les tirets
    ne sont jamais retirés ; un ISBN avec tirets est refusé → `data` vide).
11. Location météo : la valeur échangée est le **repr Python** d'un dict, reconvertie par
    remplacements textuels (`None` → `''`, `'` → `"`) : une valeur contenant `None`,
    `True`, une apostrophe restante ou un guillemet casse le JSON. Le portage peut
    remplacer `value` par du vrai JSON **à condition** de garder le format `{value, text}`
    et que la valeur reste opaque pour la bibliothèque d'autocomplétion.

### Écritures complètes et concurrence
12. `save()` sans `update_fields` réécrit **toutes** les colonnes du singleton avec les
    valeurs lues au début de la requête : risque d'écraser une écriture concurrente du
    démon (ex. `nabclockd.sleep_wakeup_override`, `nabweatherd.next_performance_*`,
    `nabmessagesd.last_poll`/`last_error`, `nabtelegramd.update_offset` lors de
    `set_token`/`forget` — voulu dans ce cas). Seuls `nabbirthdayd` (birthday, times,
    PUT) et `nabtelegramd` (`pair`) utilisent `update_fields`. Le portage peut n'écrire
    que les colonnes modifiées (comportement plus sûr).
13. `Config.load()` crée les lignes manquantes avec les défauts Python, y compris dans
    des vues d'autres cartes (`nabairqualityd` crée le singleton météo, `nabbirthdayd`
    celui des messages, le middleware celui de `nabd`). Les défauts doivent être
    reproduits à l'identique (dont le `location` JSON de la météo).

### Caches et état en mémoire
14. Cache Git (`LocMemCache`) : 600 s (erreur) / 86 400 s (succès), perdu à chaque arrêt
    de gunicorn (inactivité de 15 min) → la première page servie après un redémarrage
    lance un `git fetch` synchrone (badge de `_base.html`).
15. Cache des dossiers de sons : 600 s par locale (`nabweb/nabz.py:111`), en mémoire.
16. `ALLOWED_HOSTS` figé au démarrage (adresses IP de ce moment).

### Méthodes et protocole HTTP
17. HEAD exécute les GET : `HEAD /nabz/shutdown` depuis 127.0.0.1 **éteint le lapin** ;
    HEAD sur `/upgrade/status` lance un `git fetch`.
18. `nabradio` et `nabwebhook` apparaissent sur la page Services mais n'ont pas de route
    `settings` : deux `GET` en 404, deux colonnes vides.
19. Après `PUT/POST/DELETE /nabmastodond/wedding`, la carte rendue contient
    `request.get_full_path` = `/nabmastodond/wedding` : si `login` répond `updated`, le JS
    fait `GET /nabmastodond/wedding` → **405** (silencieux). Idem après
    `DELETE /nabmastodond/connect` (sans effet : plus de jeton). Le portage peut figer
    l'URL `/nabmastodond/settings`.
20. `oauthcb` redirige toujours vers `/` (302), même sans `code`.
21. Codes HTTP hétérogènes : les vues anciennes répondent 200 avec `status: error|timeout`
    (rfid, test, shutdown, upgrade) ; les nouvelles (`nabz/*`, erreurs de validation de
    `rfid/write`, `upgrade/now` POST) utilisent 400/403/500/502/503. Le JS de `rfid/write`
    traite tout non-2xx comme « erreur inconnue » : garder les 200 là où le JS lit `status`.
22. `rfid/write` renvoie `picture` en texte dans `rfid` (valeur postée), le paquet nabd
    en entier.
23. Test matériel : `"status":"ok"` même si nabd répond `failure` (le JS ignore la
    réponse).
24. `upgrade/checknow` répond toujours `ok`, après jusqu'à 7 × (fetch + rev-list) en série.
25. Le JS météo attend un 406 `unknownLocationError` que le serveur ne produit jamais.

### nabd et matériel
26. `rfid/read` et `rfid/write` exigent l'état `idle` : lapin endormi → `Nabaztag is busy
    (asleep)` (alors que nabd-rs saurait écrire un tag lapin endormi).
27. Délais : web 30 s pour lire/écrire/tester/éteindre, nabd-rs 20 s par défaut pour
    écrire (réponse `timeout` de nabd avant celle du web). Gestalt : 1 s.
28. `data` d'un tag ≤ 32 octets (UTF-8) côté nabd ; lecture jusqu'au premier `0xFF`,
    UTF-8 avec remplacement. Les applications à base locale (IFTTT, radio, webhook) écrivent
    `DATA_IN_LOCAL_DB` et indexent leurs données par **UID** dans `json_data_base` (pas
    de nettoyage, pas de verrou : deux écritures simultanées peuvent se perdre).
29. `nabairqualityd` a deux numéros d'application côté nabd-rs (2 et 11) ; le nom est
    traduit en 2. `rfid-data` POST de qualité de l'air écrit `NO_DATA`.
30. `/proc/device-tree/model` se termine par un octet NUL, affiché tel quel.

### Un seul worker
31. Toutes les requêtes sont sérialisées : la page Services déclenche 13 requêtes de
    cartes l'une après l'autre ; la carte Messages appelle le serveur de messages (jusqu'à 20 s)
    à chaque rendu ; la recherche météo appelle Météo-France ; `rfid/read` bloque 30 s.
    Avec axum (asynchrone), ces blocages disparaissent, mais l'ordre des effets ne doit pas
    en dépendre (ex. deux lectures NFC simultanées : nabd n'accepte qu'un service
    interactif).

### Traductions et affichage
32. Catalogue unique fusionné : reproduire la recherche d'un msgid dans tous les `.po`
    (et `msgctxt`, pluriels). Prévoir les traductions de Django pour `date` (« janvier »,
    « lundi »…) et `timesince` (« 2 minutes », espaces insécables `\xa0`).
33. Dates conscientes affichées en UTC (messages, Telegram) ; anniversaires en heure du
    lapin.
34. `{% trans service.name %}` sur la page NFC traduit une variable : le portage a besoin
    d'une fonction de traduction à l'exécution, pas seulement à la compilation.
35. Ressource externe : `bootstrap-autocomplete` chargé depuis `cdn.jsdelivr.net` (la
    recherche météo ne marche pas sans Internet côté navigateur) ; à embarquer localement.
36. Sécurité : aucune authentification ; jeton CSRF seul rempart contre les requêtes
    d'autres sites ; `X-Frame-Options: DENY` à conserver ; `/nabz/shutdown` repose sur
    `X-Forwarded-For` (fiable seulement derrière le nginx local, qui ajoute l'adresse
    réelle en dernier).

---

## 7. Ordre de portage suggéré

Difficulté : F (facile), M (moyenne), D (difficile).

### Phase 1 (socle, préalable)

| Élément | Difficulté | Notes |
|---|---|---|
| Accès PostgreSQL, singletons `load()` (insertion des défauts Python) et `save` partiel | M | Une fonction générique par table ; défauts du § 2.5. |
| Middleware langue (`nabd_config.locale`, `Content-Language`, `Vary`) et catalogues `.po` fusionnés (msgctxt, pluriels) + traductions Django des dates | M | Fonction `trans()` à l'exécution (cf. piège 34). |
| CSRF (cookie `csrftoken`, champ `csrfmiddlewaretoken`, en-tête `X-CSRFToken`, contrôle `Origin`, 403) | M | Compatible avec les jetons masqués ou simplifié (jeton = secret), tant que les quatre façons d'envoyer le jeton marchent. |
| En-têtes de sécurité, `APPEND_SLASH` (301), 405 avec `Allow`, contrôle `Host` | F | |
| Client nabd (connexion, `state`, `request_id`, délais, messages d'erreur exacts) et `signal_daemon` (sudo) | M | Les messages d'erreur sont affichés tels quels. |
| `_base.html`, `nabz_static` (mtime), `/upgrade/status` minimal | M | Le badge appelle `/upgrade/status` sur chaque page. |
| Accueil (`/` GET/POST langue), `/services/`, `/help/*` | F | |
| Outils nabz (`/nabz/volume`, `/nabz/sounds`, `/nabz/sounds/play`, `/nabz/shutdown`) | M | Cache 600 s, validation des chemins, garde locale de `/nabz/shutdown` (refuser HEAD). |

### Phase 2 : toutes les cartes

| Élément | Difficulté | Notes |
|---|---|---|
| nab8balld (settings + rfid-data) | F | |
| nabtaichid, nabsurprised (settings GET/POST/PUT + rfid-data) | F | |
| nabairqualityd (settings + rfid-data) | F | Lit le singleton météo. |
| nabclockd (settings + rfid-data) | M | 36 champs, `/etc/timezone`, `nabweb-timezone` par sudo + stdin, liste `common_timezones`. |
| nabweatherd (settings + `?q=` Météo-France + rfid-data) | D | API externe et jeton de la bibliothèque, format `value` (repr Python) et autocomplétion à préserver ou refondre. |
| nabiftttd, nabradio, nabwebhook (rfid-data à base locale), nabiftttd settings | F | `json_data_base` par UID. |
| nabbookd (settings + rfid-data, lecture des livres sur disque) | F | |
| nabbirthdayd | M | Validation, fuseau du lapin, état des voix (fichiers), pluriels, dates localisées. |
| nabmessagesd | M | Client HTTP du serveur de messages (sans redirections, messages d'erreur), appel à chaque rendu. |
| nabtelegramd | F | `getMe`, code d'appairage. |
| nabmastodond | D | OAuth (create_app, authorize, token), vérification du compte, appariement par messages directs, quatre états de la carte ; corriger les réponses d'erreur. |

### Phase 3 : système, tags NFC, mise à jour

| Élément | Difficulté | Notes |
|---|---|---|
| `/system-info/` (OS, gestalt, matériel), tests et arrêt/redémarrage | M | Commandes système (`hostname`, `iwgetid`, `systemctl`), fichiers `/proc`, `/etc/os-release`. |
| `/rfid/` + `/rfid/read` + `/rfid/write` | D | Mode interactif nabd, chorégraphie du nez, attente d'événement, contrats JSON exacts du JS, enchaînement avec les `rfid-data` des applications. |
| `/upgrade/` + `info` + `checknow` + `now` (GET/POST) + cache Git | D | `git` par sudo sous le propriétaire du dépôt, cache 600/86 400 s, démarrage de l'unité systemd, lecture de `/tmp/pynab.upgrade`, rendu partiel `_repository.html`, `timesince` localisé. |
