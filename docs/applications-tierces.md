[English](en/applications-tierces.md) · **Français**

# Les applications tierces

Une **application tierce** est un programme qui s'ajoute au lapin : une **page** web (le
[Sudoku](sudoku.md) est la première) ou, depuis la 1.2.0, un **service** qui tourne en continu,
avec ou sans page. Elle est **livrée avec nabz**, ou **installée depuis une adresse** dans
l'interface : publiée et signée par son auteur, vérifiée par le lapin ; celle-ci n'est qu'un
**service sans page** (voir [Sécurité](#sécurité) : une page est servie sur la même origine que
l'interface). Elle n'a rien à voir avec
les *applications des tags NFC* (`nabtags`, « application 16 »…) : dans le code et les fichiers,
les applications tierces s'appellent **applis** (`/opt/nabz/applis`, `/applis/<nom>/`,
`nabz-appli-<nom>`).

Elles suivent toutes le même contrat, décrit ici : un manifeste, des unités systemd sans droits,
une page servie par nginx derrière la même connexion que l'interface, une ligne générique sur la
page Services (ou Connexions pour celles installées depuis une adresse). NabBlockly, plus
ancien, n'y est pas encore passé : il garde sa propre ligne (page Connexions) et son port 8080.

[Retour au sommaire](README.md)

- [Vocabulaire](#vocabulaire)
- [Ce que voit l'utilisateur](#ce-que-voit-lutilisateur)
- [Le contrat](#le-contrat)
  - [Les fichiers](#les-fichiers)
  - [Le manifeste](#le-manifeste)
  - [Les unités systemd](#les-unités-systemd)
  - [La page web et nginx](#la-page-web-et-nginx)
  - [Ce que le programme doit faire](#ce-que-le-programme-doit-faire)
  - [La ligne et l'outil sudo](#la-ligne-et-loutil-sudo)
  - [Le lapin : le client nabd](#le-lapin--le-client-nabd)
- [Sécurité](#sécurité)
  - [PostgreSQL : passer en « peer »](#postgresql--passer-en--peer-)
- [Écrire une application](#écrire-une-application)
- [Mon application est-elle conforme ?](#mon-application-est-elle-conforme-)
- [Installer depuis une adresse](#installer-depuis-une-adresse)
- [Publier une application](#publier-une-application)
- [Le modèle de confiance](#le-modèle-de-confiance)
- [Installer une application à la main](#installer-une-application-à-la-main)
- [Mise à jour et retour arrière](#mise-à-jour-et-retour-arrière)

## Vocabulaire

| Terme | Sens |
|---|---|
| application tierce, appli | Un programme ajouté au lapin qui suit ce contrat : une page ou un service. |
| type | Ce qu'est l'application (champ `type` du manifeste) : **page** ou **service**. |
| page | Le type historique (le Sudoku) : une page web, dont le programme ne tourne que quand on s'en sert. |
| service | Le type qui tourne en continu une fois démarré, avec ou sans page web. |
| origine | D'où vient l'application : **livrée avec nabz** (`/opt/nabz/applis`) ou **installée depuis une adresse** (`/opt/nabz-applis`). |
| livrée avec nabz | Dans l'archive de version de nabz (le Sudoku) : posée et mise à jour avec nabz. |
| installée depuis une adresse | Installée par l'utilisateur depuis la page Connexions, à partir de sa publication ; toujours un service sans page ; on dit **externe** dans le code et les fichiers (`externes.rs`, `applis-externes.conf`). |
| publication | Les quatre fichiers qu'un auteur met en ligne : l'archive, `SHA256SUMS`, sa signature, sa clé publique. |
| empreinte | Le résumé de la clé publique de l'auteur, que le lapin montre et retient. |
| `<nom>` | Le nom court de l'application : son dossier, ses unités, l'adresse de sa page. |
| manifeste | `manifeste.json`, ce que la page Services affiche de l'application. |
| socket | L'unité `nabz-appli-<nom>.socket` : le fichier `/run/nabz-appli-<nom>.sock` où nginx envoie les requêtes ; la première requête démarre le programme. |
| unité de service | L'unité `nabz-appli-<nom>.service` : le programme, sans droits. |
| outil `nabweb-appli` | Le petit programme, lancé par sudo, qui démarre, arrête, installe ou désinstalle une application pour la page Services, et active ou désactive SSH pour la page Système. |
| nabd | Le démon qui pilote le lapin ; on lui parle sur `127.0.0.1:10543`, ou, pour un service tiers, sur sa socket Unix `/run/nabd-applis.sock` ([PROTOCOL.md](../PROTOCOL.md)). |

## Ce que voit l'utilisateur

Chaque application installée a sa ligne : sur la page **Services**, rubrique **Jeux et
surprises**, pour celles livrées avec nabz (le Sudoku) ou installées à la main ; sur la page
**Connexions** pour celles installées depuis une adresse. La ligne montre son nom et sa
description dans la langue de l'interface, sa version, son état (**Démarrée** ou
**Arrêtée**, démarre ou non avec le lapin), les boutons **Démarrer** et **Arrêter**, et, quand
elle est démarrée, le lien **`Ouvrir <nom affiché>`** (`http://<lapin>/applis/<nom>/`, dans un
nouvel onglet).

Une application est **arrêtée par défaut**. *Démarrée* veut dire que sa socket écoute : son
programme ne se lance qu'à la première visite de sa page, et s'arrête de lui-même après un moment
sans usage ; il ne prend de la mémoire que pendant qu'on s'en sert. *Arrêter* libère tout, et elle
ne démarre plus avec le lapin.

Un **service** démarré tourne en continu, et démarre avec le lapin ; *Arrêter* l'arrête, et le
lapin fait exactement ce qu'il faisait sans lui. Sa ligne dit « Service », et son lien
**Ouvrir** n'apparaît que s'il a une page.

Une application installée depuis une adresse a en plus sur sa ligne son auteur, la page de son
projet, l'empreinte de la clé de son auteur et un bouton **Désinstaller** (qui demande
confirmation). La dernière ligne de la page **Connexions**, **Installer depuis une adresse**,
sert à en installer : voir [Installer depuis une adresse](#installer-depuis-une-adresse). Une
mise à jour coupée en route (courant) laisse une ligne « pas entièrement installée » : le
redémarrage du lapin remet la version d'avant ; on peut aussi la désinstaller.

Sa page s'ouvre comme l'interface : librement si l'interface n'a pas de mot de passe, sinon
après la connexion (sans session ouverte, on arrive sur la page de connexion).

## Le contrat

### Les fichiers

Pour une application de nom `<nom>` :

| Fichier | Rôle |
|---|---|
| `/opt/nabz/applis/<nom>/manifeste.json` | Le manifeste (ci-dessous). |
| `/opt/nabz/applis/<nom>/nabz-<nom>` | Son programme. |
| `/etc/systemd/system/nabz-appli-<nom>.socket` | Sa socket, `/run/nabz-appli-<nom>.sock` (une page, ou un service avec une page : livrés avec nabz seulement). |
| `/etc/systemd/system/nabz-appli-<nom>.service` | Son programme, sans droits. |

Une application installée depuis une adresse a son dossier ailleurs, et quelques fichiers de plus,
tous écrits par l'outil `nabweb-appli` (en root) :

| Fichier | Rôle |
|---|---|
| `/opt/nabz-applis/<nom>/` | Le contenu de son archive : manifeste, programme, autres fichiers. Hors de `/opt/nabz` : les mises à jour de nabz n'y touchent pas. |
| `/etc/nabz/applis-cles/<nom>.pub` | La clé publique de son auteur, retenue à la première installation. |
| `/etc/nabz/applis-cles/<nom>.oubliee` | L'empreinte de cette clé, gardée à la désinstallation (voir [Le modèle de confiance](#le-modèle-de-confiance)). |
| `/etc/nabz/applis-externes.conf` | Les réglages, au format de `/etc/nabz/upgrade.conf` : `install_from_address=yes\|no` et `private_addresses=yes\|no` (`no` sans le fichier). |
| `/var/lib/nabz/nabweb-appli.log` | Le journal de l'outil (applications et SSH), daté comme celui de `nabz-upgrade`, 64 Kio au plus. |

Ses unités sont **écrites par nabz** à partir de son nom et de son type, jamais prises dans
l'archive (voir [Les unités systemd](#les-unités-systemd)).

Le site nginx, la règle sudo et l'outil `nabweb-appli` sont communs, posés par le paquet de nabz.
Le **nom du dossier est l'identité** de l'application ; ni le dossier ni le manifeste ne peuvent
être des liens symboliques (nabweb-rs et l'outil les refusent tous les deux).

### Le manifeste

Du JSON, comme les autres fichiers que se partagent les programmes Rust (`usages.json`,
`tags.json`) ; les champs sont exactement ceux-ci (un champ inconnu fait refuser le manifeste).
Une page :

```json
{
  "title": {"fr": "Sudoku", "en": "Sudoku"},
  "description": {"fr": "Des grilles sur trois niveaux…", "en": "Grids on three levels…"},
  "version": "1.0.0"
}
```

Un service : celui de l'exemple,
[`nabz-rs/exemples/clignote/manifeste.json`](../nabz-rs/exemples/clignote/manifeste.json), tel
quel (sans `homepage` ni `web`, facultatifs) :

```json
{
  "type": "service",
  "title": {
    "fr": "Clignote",
    "en": "Blink"
  },
  "description": {
    "fr": "Exemple de service : un double appui sur la tête du lapin fait clignoter ses LED en jaune quelques secondes. Il ne prend ni le micro, ni les oreilles, ni les tags.",
    "en": "Example of a service: a double press on the head of the rabbit makes its LEDs blink yellow for a few seconds. It takes neither the microphone, nor the ears, nor the tags."
  },
  "version": "1.0.1",
  "author": "nabz"
}
```

| Champ | Règle |
|---|---|
| `title` | Nom affiché, en français (`fr`) et en anglais (`en`), 1 à 40 caractères chacun, sans caractère de contrôle ni caractère invisible de mise en forme (catégorie Unicode Cf : espaces de largeur nulle, sens du texte…). |
| `description` | Une ou deux phrases, en français et en anglais, 1 à 400 caractères chacune, mêmes caractères interdits (pas de retour à la ligne). Courte de préférence : elle s'affiche aussi dans la ligne de la page Services, où une longue est coupée. |
| `version` | 1 à 20 caractères parmi chiffres, lettres ASCII, `.`, `+`, `-` ; pour une mise à jour depuis une adresse, `MAJEUR.MINEUR.CORRECTIF` (semver) plus récente que l'installée. Pour une application de ce dépôt, celle de sa crate (un test le vérifie). |
| `type` | Facultatif : `"page"` (sans le champ, comme avant la 1.2.0) ou `"service"`. Installée depuis une adresse : `"service"`, obligatoire. |
| `web` | Facultatif, pour un service livré avec nabz seulement : `true` s'il a une page web (sa socket, comme une page). Refusé pour une page, qui en a toujours une, et pour une application installée depuis une adresse. |
| `author` | Facultatif : l'auteur, 1 à 80 caractères, mêmes caractères interdits. |
| `homepage` | Facultatif : l'adresse du projet, `https://…`, 200 caractères au plus, sans espace, guillemet, chevron ni barre oblique inverse. |

Le nom n'y est pas : c'est celui du dossier, `[a-z][a-z0-9-]{0,30}` (une minuscule, puis jusqu'à
30 minuscules, chiffres ou tirets). Le programme non plus : c'est `nabz-<nom>`, nommé par
`ExecStart` du service. Le fichier fait au plus 16 Kio.

Un manifeste invalide est ignoré (journal de nabweb-rs) : l'application n'a pas de ligne. Les
textes sont affichés comme du texte, jamais comme du HTML. Le contrôle est dans
`nabz-rs/nabweb-rs/src/applis.rs`.

### Les unités systemd

Le modèle complet est celui du Sudoku :
[`nabz-rs/applis/sudoku/nabz-appli-sudoku.socket`](../nabz-rs/applis/sudoku/nabz-appli-sudoku.socket)
et
[`nabz-rs/applis/sudoku/nabz-appli-sudoku.service`](../nabz-rs/applis/sudoku/nabz-appli-sudoku.service) ;
partir de ces deux fichiers en remplaçant `sudoku` par `<nom>`.

**La socket** `nabz-appli-<nom>.socket` :

```ini
[Socket]
ListenStream=/run/nabz-appli-<nom>.sock
SocketUser=www-data
SocketGroup=www-data
SocketMode=0600

[Install]
WantedBy=sockets.target
```

Seul nginx (`www-data`) peut s'y connecter ; le programme n'en a pas besoin, il la reçoit déjà
ouverte de systemd (`LISTEN_FDS`, comme nabweb-rs). C'est elle que la ligne active ou désactive.

**Le service** `nabz-appli-<nom>.service`, sans section `[Install]` (c'est la socket qui le
démarre) :

- `Requires=nabz-appli-<nom>.socket` ; `ExecStart=/opt/nabz/applis/<nom>/nabz-<nom> …` ;
- `DynamicUser=yes` : un utilisateur créé par systemd pour lui seul, sans droit sur le reste du
  lapin (pas d'accès à la base, aux réglages, aux sons) ;
- `StateDirectory=nabz-appli-<nom>` : son seul dossier inscriptible, donné par la variable
  `STATE_DIRECTORY` ; avec `DynamicUser`, il est en réalité dans
  `/var/lib/private/nabz-appli-<nom>`, et `/var/lib/nabz-appli-<nom>` est un lien vers lui ;
- un durcissement plus strict que celui de `nabz.service` (voir le modèle) : `NoNewPrivileges`,
  `ProtectSystem=strict`, `PrivateTmp`, `PrivateDevices`, `ProtectKernel*`,
  `ProtectProc=invisible`, `ProcSubset=pid`, `CapabilityBoundingSet=` vide,
  `RestrictAddressFamilies=AF_UNIX AF_INET`, `IPAddressAllow=localhost` et `IPAddressDeny=any`
  (seul nabd, en local, est joignable), `MemoryDenyWriteExecute`,
  `SystemCallFilter=@system-service`, `PrivateUsers`… (tous essayés sur le lapin) ;
- `InaccessiblePaths=-/run/postgresql -/var/run/postgresql` : la socket de PostgreSQL hors de
  portée (le lapin installé avec pynab fait confiance à toute connexion locale, voir
  [PostgreSQL](#postgresql--passer-en--peer-)) ;
- `InaccessiblePaths=-/run/avahi-daemon -/var/run/avahi-daemon` : la socket d'avahi-daemon (mDNS)
  hors de portée, qui donnerait les noms et les adresses du réseau local ;
- `InaccessiblePaths=-/run/dbus -/var/run/dbus` : le bus système D-Bus hors de portée
  (avahi-daemon, NetworkManager… y répondent) ; l'utilisateur dynamique n'en dépend pas ;
- `InaccessiblePaths=-/run/nabz` : le dossier de nabz hors de portée, avec la socket de
  l'adresse des automatisations, réservée à nginx ;
- `TimeoutStopSec=10s` ;
- `Restart=no` : un arrêt pour inactivité est une sortie normale, et un programme qui échoue tout
  de suite n'est pas relancé en boucle ; la socket le relance à la requête suivante.

Le test `applis_du_depot` de nabweb-rs vérifie ces lignes pour les applications du dépôt (la
fonction `check_units` de `src/applis.rs`).

**Un service** n'a qu'une unité de service (et sa socket s'il a une page), avec le même bac à
sable et quelques différences :

- `[Install]` avec `WantedBy=multi-user.target` : démarré, il démarre avec le lapin ;
- `Restart=on-failure`, `RestartSec=10`, et une limite : `StartLimitBurst=5` en
  `StartLimitIntervalSec=300` (au-delà, systemd le laisse arrêté ; la ligne le montre arrêté) ;
- le réseau sortant : Internet en IPv4, mais **ni le lapin lui-même ni le réseau local** :
  `RestrictAddressFamilies=AF_UNIX AF_INET` (pas d'IPv6 : les adresses IPv6 globales du lapin
  et du réseau local ne tiennent dans aucune plage à refuser), `IPAddressDeny=localhost` (la
  boucle locale : SSH, nginx, PostgreSQL en TCP, nabd en TCP…), les plages privées (10/8,
  172.16/12, 192.168/16, 100.64/10, fc00::/7), `link-local` et `multicast` ; nabd est joint par
  sa **socket Unix** `/run/nabd-applis.sock` (voir [Sécurité](#sécurité)) ; pas
  d'`IPAddressAllow=` (une adresse permise l'emporterait) ;
- les noms : `BindReadOnlyPaths=/opt/nabz/share/applis/resolv.conf:/etc/resolv.conf`, le
  `resolv.conf` de nabz (posé par son paquet) à la place de celui du lapin : des **résolveurs
  publics fixes** en IPv4, Quad9 (`9.9.9.9`, `149.112.112.112`) puis Cloudflare (`1.1.1.1`),
  sans domaine de recherche (voir [Sécurité](#sécurité)) ; sans ce fichier, le service ne
  démarre pas ;
- `TasksMax=16` ;
- `Wants=` et `After=network-online.target`, `After=nabd-rs.service` ; avec une page,
  `Requires=` et `After=` sa socket.

**Écrite par nabz** : pour une application installée depuis une adresse, l'outil écrit son unité
de service à partir de son nom seulement (fonction `external_unit` de `src/applis.rs`, vérifiée
par `check_units` avant d'être écrite), **jamais de socket** (pas de page) : l'auteur ne choisit
ni l'utilisateur, ni le bac à sable, ni la commande
(`ExecStart=/opt/nabz-applis/<nom>/nabz-<nom>`, sans argument). Celle du service d'exemple est
dans [`nabz-rs/exemples/clignote/unites/`](../nabz-rs/exemples/clignote/unites/) (un test vérifie
qu'elle est celle que nabz écrit), les plages IPv4 abrégées, sans leurs octets nuls de la fin
(`192.168/16`) : le dépôt public n'accepte pas ces adresses écrites en entier ;
`paquet/test-systemd.sh` les réécrit en entier, les passe à `systemd-analyze verify` et
`systemd-analyze security` (exposition 2,5 au plus, exigée par le test), puis les démarre sous un
vrai systemd 247.

### La page web et nginx

Le site nginx du lapin (`nabz-rs/nabweb-rs/nginx-site.conf`) sert toutes les applications avec
une seule règle :

- `/applis/<nom>/…` va à la socket `/run/nabz-appli-<nom>.sock`, **l'adresse transmise telle
  quelle** : l'application sert ses pages sous `/applis/<nom>/` (des liens relatifs suffisent) ;
- `/applis/<nom>` renvoie vers `/applis/<nom>/` ;
- avant chaque requête, nginx demande à nabweb-rs si elle porte une session et si
  l'application est **livrée avec nabz** (`auth_request` vers la route `/session` de nabweb-rs,
  en GET, avec l'en-tête `X-Nabz-Appli` : le `<nom>` que nginx a lu dans l'adresse normalisée ;
  204, 401 sans session, 403 pour une autre application, installée depuis une adresse
  comprise) ; sur 401, nginx répond **303 vers `/login`** ;
- nginx ajoute l'en-tête `X-Nabz-Locale` : la langue du lapin (`fr_FR`, `en_US`…), donnée par
  nabweb-rs, pour que l'application parle la langue de l'interface sans lire la base ; un
  en-tête du même nom envoyé par le navigateur est remplacé ;
- nginx **ne transmet pas le cookie de session** à l'application, retire ses `Set-Cookie`,
  ignore ses `X-Accel-*` (pas de redirection interne vers une autre page du lapin) et ajoute la
  politique `frame-ancestors 'none'; object-src 'none'; base-uri 'none'` (en plus de celle de
  l'application, s'il y en a une : le navigateur applique les deux) ;
- les réponses passent sans tampon (flux d'événements, SSE) ; une application arrêtée ou absente
  répond 502.

Le cookie de session de nabweb-rs a `Path=/` : il couvre `/applis/`. Il est `SameSite=Strict`.

**Fin de session** : quand la session expire, nginx répond 303 vers `/login` à *toute* requête
de l'application, `fetch` et flux d'événements compris. `fetch` suit la redirection et reçoit la
page de connexion en HTML : la page de l'application doit le détecter (réponse redirigée, de type
`text/html`) et aller sur `/login` ; un flux d'événements, lui, tombe en erreur.

### Ce que le programme doit faire

Une page :

1. Servir sur la **socket reçue de systemd** (`LISTEN_FDS`, descripteur 3), sans en ouvrir
   d'autre.
2. Servir toutes ses pages et son API sous **`/applis/<nom>/`**, avec des adresses relatives, et
   **aucune ressource externe** (pas de CDN : le lapin n'a pas toujours Internet).
3. Parler la langue de **`X-Nabz-Locale`** : français si elle commence par `fr`, anglais sinon ;
   **français sans l'en-tête** (le défaut de nabweb-rs).
4. **Refuser les modifications venues d'ailleurs** : pour toute requête autre que GET, un
   `Origin`, s'il est présent, égal à `http://` ou `https://` suivi de l'en-tête `Host` ; des
   corps en JSON seulement (voir [Sécurité](#sécurité)).
5. **S'arrêter de lui-même** après un temps sans requête (la socket le relancera), en
   **fermant ses flux d'événements** : sinon systemd attendrait leur fin. Un flux ouvert ne doit
   pas compter comme une activité.
6. Garder son état dans **`STATE_DIRECTORY`**, écrit d'un coup (un fichier à côté, puis
   renommé).
7. Rester **léger en mémoire** (quelques dizaines de Mo au plus) : sur le lapin, rien ne plafonne
   la mémoire d'un service (nabz n'en pose aucun, et sur un Pi Zero W le microprogramme coupe ce
   contrôle du noyau, voir [Le temps de démarrage](dev/demarrage.md#1170)) ; tout le lapin a
   environ 400 Mo de libres.
8. Marcher **sans le lapin** : nabd absent ou qui redémarre ne doit pas casser la page.

Un service :

1. **Tourner sans fin**, sans argument ; s'arrêter proprement sur `SIGTERM` (systemd, ligne
   *Arrêter*) en moins de 10 s (`TimeoutStopSec`). Une sortie en erreur le fait redémarrer (cinq
   fois en cinq minutes au plus).
2. **Rester en mode `idle`** et ne s'abonner qu'aux événements dont il a besoin (`mode` avec
   `events`) : ne prendre ni le mode `interactive`, ni le micro, ni les oreilles, ni les tags
   sans que l'utilisateur l'ait voulu (un réglage du service). nabz se sert déjà du clic
   (`click`) et de l'appui long (`click_and_hold`). Le double appui (`double_click`) est libre,
   sauf quand [Quel est ce morceau ?](morceau.md) est activé (1.10.0) : nabz le prend alors pour
   écouter le morceau, et un service qui s'en sert aussi réagit au même appui.
3. Joindre nabd par sa **socket Unix** `/run/nabd-applis.sock` (`nabclient::APPLIS_SOCKET`,
   donnée à `Link::spawn`) : le port TCP 10543 est sur la boucle locale, fermée à un service. Se
   **reconnecter** quand nabd redémarre (`nabclient::Link` le fait).
4. Joindre Internet en **IPv4** seulement. Les noms se résolvent normalement (`getaddrinfo`,
   ou un résolveur qui lit `/etc/resolv.conf`), mais par les résolveurs publics fixes de nabz,
   pas par le serveur DNS du lapin, qui lui est fermé (voir [Sécurité](#sécurité)) : un nom
   connu seulement du réseau local ne se résout pas, et ne serait de toute façon pas joignable.
5. Écrire ses infos comme nabd les lit : `tempo` en **dizaines de millisecondes**, couleurs
   `rrggbb` (voir [PROTOCOL.md](../PROTOCOL.md#paquets-info)) ; les renvoyer à chaque reconnexion
   (nabd retire les infos d'une connexion fermée) ; 64 infos au plus par connexion.
   **Une info est un état durable, pas un signal immédiat** : au repos, nabd montre les infos à
   tour de rôle, 15 s chacune, dans l'ordre où elles sont arrivées, et reprend au début de la
   liste quand l'une d'elles change ; celles de nabz (météo, qualité de l'air, podcasts) sont
   posées au démarrage, celle d'un service passe donc après elles, et une info retirée au bout de
   quelques secondes peut ne jamais être montrée. Pour réagir tout de suite (à un appui, à un
   message reçu), envoyer une **commande** (paquet
   [`command`](../PROTOCOL.md#paquets-command)) avec une chorégraphie : nabd la joue dès qu'il est
   au repos, entre deux infos, puis reprend les infos. La chorégraphie peut être donnée telle
   quelle, en `data:application/x-nabaztag-mtl-choreography;base64,…` (la crate `nabchor`
   l'encode : `Choreography::data_uri`), comme le fait l'exemple
   [`clignote`](../nabz-rs/exemples/clignote/src/main.rs).
6. Garder son état dans **`STATE_DIRECTORY`**, rester léger en mémoire (quelques dizaines de Mo
   au plus : rien ne la plafonne sur le lapin) et tenir dans 16 tâches.
   Ses sons à lui (des messages reçus, une voix) restent sur le lapin : il les dépose dans
   **`$STATE_DIRECTORY/sons/`** et les donne à nabd par `"file:<chemin>"` dans `audio`, sur sa
   socket Unix seulement ; nabd ne lit que ce dossier, celui du service à l'autre bout, sans
   lien symbolique, 16 Mio par fichier au plus ; le service efface ses fichiers quand il veut
   (voir [PROTOCOL.md](../PROTOCOL.md#les-sons-dun-service-tiers)).
7. Avec une page (`"web": true`, livré avec nabz seulement) : tout ce qui est demandé à une page
   ci-dessus, sauf l'arrêt après inactivité.
8. Être un **programme statique** : aucune bibliothèque du système, pas même la libc (musl,
   `arm-unknown-linux-musleabihf`) ; un programme dynamique (qui demande un chargeur,
   `PT_INTERP`) est refusé à l'installation depuis une adresse. ARMv6 ou plus ancien (ARMv5,
   ARMv4T…), avec sa section `.ARM.attributes` (gardée par `strip`). Flottants matériels
   (`armhf`) ou logiciels (`armel`) : un programme statique ne rencontre aucune bibliothèque du
   lapin, les deux marchent. Pas de compilation à la
   volée (`MemoryDenyWriteExecute`) : ni JIT, ni Node.js, ni Java. Un script (Python, shell)
   n'est pas accepté : le programme est un exécutable ELF ARM.

### La ligne et l'outil sudo

Les pages Services (applications livrées avec nabz) et Connexions (applications installées
depuis une adresse) construisent une ligne par application installée (`/services/applis/<nom>` dans
nabweb-rs, gabarit `templates/applis/card.html`). L'état est lu sans privilège sur son **unité
principale** : la socket d'une page, l'unité de service d'un service (`systemctl show`).
Démarrer, arrêter, installer et désinstaller passent par `sudo -n` vers **l'outil
`/usr/local/sbin/nabweb-appli`**, avec une règle sans argument :

```
nabweb ALL=(root) NOPASSWD: /usr/local/sbin/nabweb-appli ""
```

La demande arrive sur l'entrée standard, une ligne `<action> <argument>` : un joker dans sudoers
accepterait des espaces et des arguments en plus. Le script ne fait que **filtrer les mots** :
une action connue, un nom qui suit `[a-z][a-z0-9-]{0,30}`, rien de plus. Il lance ensuite, par
`systemd-run --wait --pipe --collect --quiet`, `nabweb-rs appli-tool <action> <argument>` (le
programme de l'interface, en Rust, à chemins fixes, rien de lu dans l'environnement) dans une
**unité passagère à lui** : hors du groupe de `nabweb.service`, l'outil finit ce qu'il a commencé
même si nabweb-rs s'arrête (mise à jour de nabz, délai dépassé) ; ses sorties peuvent être
fermées sans qu'il meure. (`--wait` et `--pipe` demandent le bus système, D-Bus, là pour
NetworkManager ; sans lui, l'outil est lancé directement.) C'est lui qui vérifie que l'application existe (dossier et manifeste,
ni l'un ni l'autre en lien symbolique, unité principale présente) ; celle livrée avec nabz
(`/opt/nabz/applis/<nom>`) passe avant celle installée depuis une adresse
(`/opt/nabz-applis/<nom>`).

| Action | Ce que fait l'outil |
|---|---|
| `start <nom>` | `systemctl enable --now` de son unité principale. |
| `stop <nom>` | `systemctl disable --now` de sa socket (si elle existe) et, pour un service, de son unité de service, puis `systemctl stop` de son unité de service (même si une désactivation a échoué ; l'échec est rendu). |
| `install <nom>` | Installe ou met à jour une application depuis une adresse ; la publication suit la ligne (voir [Installer depuis une adresse](#installer-depuis-une-adresse)). Une version qui n'est pas plus récente est refusée. |
| `reinstall <nom>` | La même chose, une version égale ou plus ancienne acceptée (case cochée dans l'interface). |
| `uninstall <nom>` | La désinstalle : unités, dossier, état, clé (son empreinte gardée). |
| `ssh on`, `ssh off` | Démarre et active, ou arrête et désactive, le serveur SSH (page Système). |
| `install_from_address yes\|no`, `private_addresses yes\|no` | Les réglages de l'installation depuis une adresse. |

Au démarrage du lapin, `nabz-upgrade-reprise.service` lance `nabweb-rs appli-tool recover-all`
(pas par `nabweb-appli`) : les applications qu'une coupure a laissées à moitié installées, mises
à jour ou désinstallées sont remises en ordre. Tout ce que fait l'outil, et ce qu'il refuse, va à
son journal ; les lignes en montrent la fin, l'événement traduit (installée, mise à jour,
démarrée…), le détail tel que l'outil l'écrit, en anglais (noms, versions, adresses, empreintes,
raisons).

### Le lapin : le client nabd

Une application parle au lapin comme les services : le protocole de nabd
([PROTOCOL.md](../PROTOCOL.md)), du JSON par ligne sur `127.0.0.1:10543`, ou, pour un service
installé depuis une adresse, sur la socket Unix `/run/nabd-applis.sock` que nabd-rs ouvre pour
eux (`nabclient::APPLIS_SOCKET` : une adresse qui commence par `/` est une socket Unix). La crate
`nabz-rs/nabclient` le fait pour elle ; c'est aussi le client de nabz (le code est sorti de nabz,
qui l'emploie tel quel) :

- `Event` : les paquets reçus (`state`, `button_event`, `response`, `rfid_event`,
  `asr_event`…) ;
- `Nabd` et `Reader` : une connexion, qui se termine quand nabd s'en va (nabz laisse alors
  systemd le relancer) ;
- `Link` : une connexion **gardée** pour les applications, rouverte quelques secondes après un
  arrêt ou un redémarrage de nabd, réabonnée à ses événements (`mode` `idle` avec `events`) à
  chaque connexion ; `connected()` dit si le lapin est joignable, `state()` son état (`idle`,
  `asleep`…) ; les paquets envoyés pendant son absence sont perdus (l'application renvoie ce
  qui doit durer, son `info`, à chaque reconnexion).

Une ligne reçue de nabd de plus de 64 Kio ferme la connexion.

**Les infos partent avec leur connexion** : nabd-rs retire les infos (`info_id`) posées par une
connexion quand elle se ferme (celui de pynab les gardait : un service arrêté laissait ses LED
allumées). Un service arrêté ou mort n'affiche donc plus rien ; une application renvoie son info
à chaque connexion (`Link::connected`), comme nabz le fait à son démarrage (météo, qualité de
l'air, podcasts) et le Sudoku à chaque reconnexion.

## Sécurité

- **Une page a la confiance d'un administrateur : seules celles livrées avec nabz en ont une.**
  Une application qui a une page est servie sur **la même origine** que l'interface
  (`http://<lapin>/`) : son JavaScript peut, comme une page de l'interface, lire les pages de
  nabweb-rs (le jeton CSRF, les réglages des services : jeton Telegram, accès Mastodon…) et y
  agir au nom de l'utilisateur connecté, y compris pendant les 5 minutes où le mot de passe
  redonné n'est plus redemandé, et lire le mot de passe que le navigateur remplit de lui-même sur
  une page de connexion qu'elle afficherait. C'est pourquoi **une application installée depuis
  une adresse ne peut être qu'un service, sans page** : nabweb-rs et l'outil refusent un
  manifeste de page ou de service avec `web` (`externes::verify`, donc aussi
  `nabweb-rs verify-appli`), l'outil ne lui écrit jamais de socket, `nabweb-rs` ne la montre pas
  (le manifeste est refusé à la lecture), `recover-all` arrête et retire les unités d'une telle
  application posée autrement, et nginx ne sert `/applis/<nom>/` que pour une application livrée
  avec nabz (`/session` répond 403 pour les autres). Les pages restent réservées à celles que
  livrent les versions signées de nabz (le Sudoku). nginx limite en plus ce qu'une page peut
  faire seule (pas de cookie de session reçu, pas de `Set-Cookie`, pas de redirection interne,
  pas d'affichage dans un cadre). Servir les pages sur un port à part (une autre origine) les
  isolerait ; c'est une évolution possible, pas faite.
- **Droits** : chaque application a son utilisateur (`DynamicUser`), aucun droit d'écriture hors
  de son dossier d'état, aucune capacité ; elle ne voit ni la base (ni sa socket : voir
  [PostgreSQL](#postgresql--passer-en--peer-)), ni `/etc/pynab`, ni les autres applications, ni
  leurs processus.
- **Réseau** : une page (livrée avec nabz) ne joint en IP que le lapin lui-même
  (`IPAddressAllow=localhost`). Un service joint Internet en IPv4, **jamais le lapin lui-même ni
  le réseau local** : la boucle locale (`localhost`), les plages privées, `link-local` et le
  multicast sont refusés par son unité, et IPv6 aussi (`RestrictAddressFamilies`), dont les
  adresses globales, celles du lapin et du réseau local comprises, ne tiennent dans aucune plage
  à refuser. Il n'atteint donc ni SSH (le mot de passe root de DietPi, s'il n'a pas été changé),
  ni nginx, ni nabweb-rs, ni PostgreSQL en TCP. Il joint **nabd** par sa socket Unix
  (`/run/nabd-applis.sock`, ouverte à tout programme du lapin comme le port 10543) : il peut
  piloter le lapin par le protocole (oreilles, LED, sons, mode interactif), écrire un tag NFC,
  changer des réglages que nabd connaît, et **l'éteindre** (paquet `shutdown`). systemd 247 ne
  filtre pas par port : la boucle locale est fermée en entier, et nabd est joint hors IP.
  **Noms** : le serveur DNS du lapin est d'ordinaire la box (réseau local) ou un résolveur local
  (boucle locale), tous deux fermés à un service. Un service résout donc par des **résolveurs
  publics fixes**, en IPv4 : Quad9 (`9.9.9.9`, `149.112.112.112`) puis Cloudflare (`1.1.1.1`),
  dans le `resolv.conf` de nabz (`/opt/nabz/share/applis/resolv.conf`) que son unité monte en
  lecture seule comme `/etc/resolv.conf`. Ses requêtes DNS ne passent **ni par la box ni par un
  filtre local** (AdGuard Home, Pi-hole…) : ce filtre ne les voit ni ne les bloque, et ces
  résolveurs publics voient les noms que le service demande. `/etc/hosts` et
  `/etc/nsswitch.conf` restent ceux du lapin, sans effet sur le reste : `/etc/hosts` ne donne
  d'ordinaire que le lapin lui-même (boucle locale, refusée), et `mdns4_minimal` (Raspbian) ne
  joint pas avahi-daemon, dont la socket est cachée : les noms en `.local` ne se résolvent pas.
- **Accès** : sa socket n'accepte que nginx ; nginx ne transmet que les requêtes porteuses d'une
  session de l'interface. Le port de nabd (127.0.0.1:10543) et sa socket Unix des services tiers
  restent ouverts à tout processus du lapin, comme avant. Tout programme sur cette socket compte
  comme une application tierce, reconnu ou non (1.21) : ni la maison, ni la musique d'un
  téléphone, ni d'autres sons `file:` que ceux du service reconnu.
- **Sons d'un service** : nabd, en root, lit les sons qu'un service dépose dans son dossier
  `sons/` ; il ne lit **rien d'autre** pour lui. Le service est reconnu par la socket (son
  unité, et le propriétaire de son dossier d'état, qu'un numéro de processus réutilisé ne
  trompe pas). Le fichier est ouvert sous ce dossier sans suivre aucun lien (`openat2`), sans
  attendre (un tube ou un périphérique est refusé aussitôt), fichier ordinaire de 16 Mio au plus,
  puis décodé comme les autres sons par le décodeur sans droits. Un lien physique vers un fichier
  du système est impossible : seul son dossier est inscriptible pour le service, sur un montage à
  part. L'unité du service n'est pas relâchée : nabd est hors de son bac à sable.
- **Requêtes d'un autre site** : le cookie de session est `SameSite=Strict` : un autre site ne
  peut pas faire envoyer de requête authentifiée. L'application doit en plus refuser elle-même
  une modification venue d'ailleurs (nginx ne demande à nabweb-rs que la session) : `Origin`,
  s'il est présent, égal à `http://` ou `https://` suivi de l'en-tête `Host` ; corps en JSON
  seulement (un formulaire d'un autre site ne peut pas en envoyer sans pré-vérification CORS, que
  l'application n'accepte pas).
- **Sudo** : une seule règle, sans argument ; le script ne laisse passer que des mots valides,
  l'outil ne peut agir que sur les unités `nabz-appli-*` (et, pour SSH, sur `dropbear.service`,
  `ssh.socket` et `ssh.service`).
- **Applications installées depuis une adresse** : voir [Le modèle de
  confiance](#le-modèle-de-confiance).
- **Page** : aucune ressource externe ; le Sudoku envoie une `Content-Security-Policy` qui
  n'autorise que le lapin (`default-src 'self'`, pas de script en ligne), `X-Frame-Options: DENY`,
  `nosniff`.

### PostgreSQL : passer en « peer »

Un lapin installé avec pynab fait confiance à **toute connexion locale** à PostgreSQL (`local all
all trust` dans `pg_hba.conf`) : n'importe quel programme du lapin peut lire et changer la base
(les réglages de nabz, le mot de passe de Telegram…). Les unités des applications cachent la
socket de PostgreSQL, et leur ferment la boucle locale (PostgreSQL en TCP) ; en plus, l'outil
**refuse d'autoriser l'installation depuis une adresse**, d'installer et de démarrer une
application installée depuis une adresse tant que le `pg_hba.conf` en service (celui que
PostgreSQL donne, `SHOW hba_file`, sinon ceux de `/etc/postgresql/*/main/`) a une ligne active
de méthode `trust`, locale ou en TCP : il le relit à chaque fois (le fichier a pu changer depuis
l'autorisation). Le passage en
« peer » n'est pas fait automatiquement ; la procédure (en root, avec son retour arrière) est
dans [Déployer à la main](dev/deployer-a-la-main.md#postgresql--de--trust--à--peer--sur-un-lapin-existant).
Un lapin neuf (`install.sh`) est déjà en « peer ».

## Écrire une application

En Rust, le plus simple est de partir du Sudoku (`nabz-rs/applis/sudoku`) :

1. une crate de l'espace de travail Cargo dans `nabz-rs/applis/<nom>`, programme `nabz-<nom>`,
   compilée avec le reste ([compilation](compilation.md)) ;
2. un serveur sur la socket de systemd (`listenfd`), toutes ses routes sous `/applis/<nom>/`,
   ses fichiers statiques embarqués dans le programme, la langue lue dans `X-Nabz-Locale` ;
3. le contrôle de l'origine des modifications (voir [Sécurité](#sécurité)) ;
4. son état dans `STATE_DIRECTORY`, écrit d'un coup (fichier à côté, puis renommé) ;
5. l'arrêt après inactivité, flux d'événements fermés ;
6. le lapin par `nabclient::Link` ;
7. `manifeste.json` (à la version de la crate) et ses deux unités dans son dossier ; les tests
   `applis_installees` et `applis_du_depot` de nabweb-rs vérifient qu'ils suivent le contrat ;
8. rien d'autre pour la livrer avec nabz : `nabz-rs/paquet/fabriquer-paquet.sh` prend chaque
   dossier de `nabz-rs/applis` qui a un manifeste.

Une application peut être écrite dans un autre langage, si elle respecte les fichiers, les unités
et les comportements ci-dessus.

## Mon application est-elle conforme ?

Pour une page (et, pour un service, voir la fin de la liste) :

- [ ] Le dossier `/opt/nabz/applis/<nom>` suit `[a-z][a-z0-9-]{0,30}`, n'est pas un lien
      symbolique, et contient `manifeste.json` (pas un lien) et `nabz-<nom>`.
- [ ] Le manifeste a `title`, `description`, `version`, valides, et au besoin les champs
      facultatifs (`type`, `web`, `author`, `homepage`).
- [ ] `nabz-appli-<nom>.socket` : `ListenStream=/run/nabz-appli-<nom>.sock`, `www-data`, `0600`,
      `WantedBy=sockets.target`.
- [ ] `nabz-appli-<nom>.service` : `Requires=` la socket, `DynamicUser=yes`,
      `StateDirectory=nabz-appli-<nom>`, le durcissement du modèle (PostgreSQL caché compris),
      `TimeoutStopSec`, `Restart=no`, pas d'`[Install]`.
- [ ] Tout est servi sous `/applis/<nom>/`, sans ressource externe.
- [ ] Langue tirée de `X-Nabz-Locale`, français par défaut.
- [ ] Les requêtes autres que GET d'une autre origine sont refusées ; corps en JSON.
- [ ] La page détecte la fin de session (303 vers `/login`).
- [ ] Le programme s'arrête seul quand on ne s'en sert plus, flux fermés.
- [ ] Il marche sans nabd, et renvoie son info à chaque connexion.

Pour un service installé depuis une adresse, `nabweb-rs verify-appli` dit si la publication est
acceptée ; restent à vérifier : il reste en `idle` sans prendre ce que l'utilisateur n'a pas
voulu, joint nabd par sa socket Unix et s'y reconnecte, s'arrête en moins de 10 s sur `SIGTERM`,
tient dans 64 Mo, se passe du réseau local, de la boucle locale, d'IPv6 et du DNS du lapin (il
résout par les résolveurs publics de nabz), et marche sous
le bac à sable de l'unité de l'exemple (les essayer telles
quelles sur un lapin de test).

## Installer depuis une adresse

Sur la page **Connexions**, la dernière ligne, **Installer depuis une adresse** :

1. **Interdite par défaut.** Elle explique le risque ; cocher « J'ai compris le risque », donner le
   mot de passe de l'interface, puis **Autoriser l'installation depuis une adresse**. Le réglage
   (`install_from_address`) est écrit par l'outil, en root ; tant qu'il est à `no`, l'interface
   refuse de vérifier ou d'installer (403, dit dans la ligne), et l'outil refuse d'installer. Il est
   refusé tant que PostgreSQL fait confiance à toute connexion locale (voir
   [PostgreSQL](#postgresql--passer-en--peer-)), comme chaque installation et chaque démarrage d'une
   application installée depuis une adresse. Avant d'autoriser : changer le mot de passe root du
   lapin (celui de DietPi par défaut), page Système, section
   [Accès avancé (SSH)](interface-web.md#accès-avancé-ssh) : un service n'atteint pas SSH, mais
   tout autre programme du lapin le peut. Les applications déjà installées restent, et on peut
   toujours les démarrer, les arrêter, les désinstaller. **Interdire l'installation depuis une
   adresse** remet le réglage.
2. Coller l'**adresse de la publication** (`https://…`, le dossier qui contient `SHA256SUMS`, ou
   l'adresse de `SHA256SUMS` lui-même), puis **Vérifier**. Le lapin télécharge `SHA256SUMS`,
   `SHA256SUMS.sig` et `auteur.pub`, vérifie la signature, puis télécharge l'archive et vérifie
   tout (ci-dessous), **sans rien écrire sur la carte SD**. Une vérification à la fois.
3. L'**écran de confirmation** montre le nom, le titre et la description, l'auteur et la page de
   son projet, la version (et celle déjà installée, pour une mise à jour), le type, l'**empreinte
   de la clé** de l'auteur et ce que le lapin en sait (nouvelle clé, clé retenue, ou clé d'une
   application de ce nom désinstallée : la même, ou une autre, avec un avertissement),
   l'adresse, les fichiers qui seront posés (et leur taille) et l'unité que nabz écrira.
   Comparer l'empreinte avec celle que l'auteur publie à part (sa page, un message).
4. **Installer** (le mot de passe, s'il n'a pas été donné depuis 5 minutes ; une case à cocher
   pour une version qui n'est pas plus récente que l'installée) : l'outil vérifie tout de nouveau,
   installe, et l'application apparaît, arrêtée, avec sa ligne (recharger la page) ; une mise à
   jour d'une application qui tournait la relance. La démarrer depuis sa ligne.

**Ce qui est vérifié** (dans nabweb-rs avant l'écran de confirmation, puis de nouveau en root
par l'outil, qui reçoit la publication sur son entrée standard et non un dossier qu'un autre
pourrait modifier entre-temps ; le même code, `externes::admit`) :

- l'adresse : `https://` seulement, redirections comprises (cinq au plus) ; ni utilisateur, ni
  requête, ni fragment ; 500 caractères au plus ; pas de serveur mandataire. **Le lapin ne se laisse
  pas servir de relais vers son réseau** : chaque adresse jointe (écrite telle quelle, ou obtenue
  par un nom résolu ou une redirection, à chaque connexion) doit être publique ; le réseau local
  (adresses privées, partagées, IPv4 dans IPv6, tunnels…) n'est accepté que si **Autoriser les
  adresses du réseau local** est choisi (mot de passe demandé), et le lapin lui-même (boucle locale,
  et les adresses de ses interfaces : celle du réseau local, son IPv6 publique) et le lien local
  (`169.254/16`, `fe80::/10`) jamais. Un échec de connexion ne dit pas pourquoi (refusée, délai…) :
  la page ne sert pas à sonder les ports du réseau ;
- les tailles : `SHA256SUMS`, la signature et la clé 4 Kio chacun, l'archive 16 Mio, son contenu
  32 Mio (lu au fur et à mesure), 256 entrées, 8 niveaux, 100 octets par nom ; une connexion en
  10 s, chaque fichier en 120 s ;
- la **signature** Ed25519 de `SHA256SUMS` par `auteur.pub`, et, si l'application est déjà
  installée, **la même clé** que celle retenue (une autre est refusée) ;
- la somme de l'archive ; son nom, `<nom>-<version>.tar.gz` ;
- l'**archive** (tar gzip, en un ou plusieurs membres) : un seul dossier `<nom>/`, des fichiers
  et dossiers ordinaires seulement (ni lien symbolique ou physique, ni fichier spécial ; les
  en-têtes pax globaux, que `git archive` écrit, sont ignorés), chemins relatifs faits de
  `[A-Za-z0-9._+-]`, sans `..`, `.`, `//`, ni nom commençant par un point, sans doublon ;
- le **nom** : valide, et pas celui d'une application livrée avec nabz (le Sudoku…) ;
- le **manifeste** : les règles ci-dessus, un **service sans page** (`"type": "service"`, sans
  `web` : une page est refusée, voir [Sécurité](#sécurité)), et la version du nom de l'archive ;
  pour une mise à jour, une version plus récente (sauf case cochée) ;
- le **programme** `nabz-<nom>` : un exécutable ELF 32 bits petit-boutiste, ARM, EABI 5,
  flottants matériels ou logiciels, **statique** (pas de `PT_INTERP`), dont la section
  `.ARM.attributes` dit ARMv6 au plus (pas ARMv6T2, ARMv7, Cortex-M…) ; sans cette section,
  refusé ;
- l'unité écrite par nabz, contrôlée par `check_units` avant d'être posée.

**L'installation** est faite par l'outil, sous un verrou (`/opt/nabz-applis/.verrou`, que
`nabz-upgrade` tient aussi pendant une mise à jour de nabz), une à la fois : le contenu est écrit
à côté, la clé retenue, l'ancienne version (pour une mise à jour) arrêtée **sans être
désactivée** et écartée, la nouvelle mise à sa place par un renommage, puis les unités écrites.
Si une étape échoue, la version d'avant revient et est relancée si elle tournait. Coupée en route
(courant, signal), l'installation ne laisse rien de bancal : à la prochaine action de l'outil sur
ce nom, ou au prochain démarrage du lapin (`recover-all`), l'application est entièrement là
(l'ancienne ou la nouvelle version), ou pas du tout. Le détail des étapes est dans
`src/appli_tool.rs` ; ses tests coupent l'installation à chacune.

**Désinstaller** (sa ligne, deux fois) : arrêtée et désactivée, son dossier écarté, unités
retirées, son état (`/var/lib/private/nabz-appli-<nom>` et son lien), sa clé (son empreinte
gardée dans `<nom>.oubliee`) : plus rien d'elle. Une désinstallation coupée est finie par la
prochaine action ou le prochain démarrage. Tout est noté au journal
`/var/lib/nabz/nabweb-appli.log`, dont la ligne montre la fin.

## Publier une application

Ce que fait un auteur, par exemple pour un service qui relie le lapin à un serveur à lui :

1. **Écrire le programme** comme dit plus haut ([Ce que le programme doit
   faire](#ce-que-le-programme-doit-faire)), le plus simplement en Rust avec `nabclient` : le
   service d'exemple [`nabz-rs/exemples/clignote`](../nabz-rs/exemples/clignote/src/main.rs) (une
   centaine de lignes) reste en `idle`, s'abonne au bouton, et, à un double appui sur la tête
   quand le lapin est au repos, envoie une commande dont la chorégraphie fait clignoter ses LED
   en jaune pendant 3 s (sans son, sans info). Dans un autre langage : n'importe quel programme ELF ARMv6 qui parle
   le [protocole de nabd](../PROTOCOL.md).
2. **Le compiler pour ARMv6** (Pi Zero W) : `arm-unknown-linux-musleabihf`, statique (le lapin
   refuse un programme dynamique). Dans ce dépôt, `nabz-rs/build.sh` le fait pour tout l'espace
   de travail ; `test-armv6.sh` vérifie sous qemu (processeur arm1176) qu'aucune instruction
   ARMv7 n'y est.
3. **Le dossier** `<nom>/` : `manifeste.json` (avec `"type": "service"`, sans `web` : une
   application installée depuis une adresse n'a pas de page ; `author`, `homepage`) et le
   programme `nabz-<nom>` ; d'autres fichiers s'il en faut (lus, jamais écrits : le programme
   n'écrit que dans `STATE_DIRECTORY`).
4. **Une clé** Ed25519, une fois pour toutes, gardée précieusement (une mise à jour signée par une
   autre clé est refusée par les lapins qui ont la première) :
   `openssl genpkey -algorithm ed25519 -out ~/.config/nabz/cle-appli.pem`.
5. **Signer** : [`nabz-rs/exemples/publier-appli.sh`](../nabz-rs/exemples/publier-appli.sh)
   `<dossier> <sortie>` (la clé : `NABZ_CLE_APPLI`, par défaut celle ci-dessus) fait l'archive
   `<nom>-<version>.tar.gz` (reproductible : ordre, root, date fixe ; il refuse un manifeste
   qui n'est pas celui d'un service sans page), `SHA256SUMS`, sa signature
   `SHA256SUMS.sig` (`openssl pkeyutl -sign -rawin`, OpenSSL 3) et `auteur.pub`, vérifie la
   signature et affiche l'empreinte de la clé.
6. **Vérifier comme le lapin** : `nabweb-rs verify-appli <sortie>` (le programme de l'interface,
   compilé pour le PC) refait toutes les vérifications du lapin et affiche ce qui serait posé,
   unité comprise.
7. **Publier** les quatre fichiers ensemble sous une adresse `https://` : une version (release)
   GitHub ou Forgejo convient (ses fichiers sont sous `…/releases/download/<étiquette>/`, que
   l'utilisateur colle), comme un simple dossier d'un serveur web. Publier **l'empreinte** à
   part, sur la page du projet, pour que l'utilisateur la compare.
8. **Mettre à jour** : une version plus récente dans le manifeste (`MAJEUR.MINEUR.CORRECTIF`), la
   même clé, une nouvelle adresse (ou la même) ; l'utilisateur la colle et confirme ; le lapin
   vérifie que la clé est la même.

## Le modèle de confiance

- **Confiance à la première utilisation** : la première installation retient la clé de l'auteur
  (son empreinte est montrée avant) ; ensuite, seule une publication signée par cette clé peut
  mettre l'application à jour, et seulement vers une version plus récente (sauf demande
  expresse : pas de retour forcé à une version vulnérable). Changer de clé demande de désinstaller
  (ce qui oublie la clé et efface l'état) puis d'installer de nouveau, en connaissance de cause.
- **La pierre tombale** : à la désinstallation, l'empreinte de la clé est gardée ; une nouvelle
  installation du même nom avec une **autre clé** est montrée avec un avertissement appuyé
  (peut-être pas le même auteur), et notée au journal.
- **Ce que prouve la signature** : que l'archive vient de celui qui détient la clé, et n'a pas
  été changée en route (par le serveur, un miroir, le réseau). Pas que l'application est sans
  danger : on n'installe que ce qui vient de quelqu'un de confiance.
- **Ce que peut l'application** : son programme tourne sous un utilisateur créé pour lui
  (`DynamicUser`), sans capacité, sans droit d'écriture hors de son dossier d'état, sans voir la
  base (ni sa socket), les réglages (`/etc/pynab`), les autres applications ni leurs processus, sans
  joindre le réseau local ni les autres ports du lapin. Mais il peut piloter le lapin par nabd
  (oreilles, LED, sons, mode interactif, tags NFC, l'éteindre) et joindre Internet. Il n'a **pas de
  page** : il n'est jamais servi dans l'interface (voir [Sécurité](#sécurité)).
- **Ce que l'auteur ne choisit pas** : son nom ne remplace jamais une application de nabz ; son
  unité est écrite par nabz (utilisateur, bac à sable, commande), sans socket ; rien de l'archive
  n'est exécuté pendant l'installation, ni posé hors de `/opt/nabz-applis/<nom>/`.
- **Interdite par défaut**, autorisée avec un avertissement et le mot de passe ; les adresses du
  réseau local sont refusées par défaut, celles du lapin toujours.
- **nabweb-rs reste sans droits** : il télécharge et vérifie, mais c'est l'outil, en root, dans
  une unité à lui, qui vérifie de nouveau et écrit, à partir de la publication reçue sur son
  entrée standard.

## Installer une application à la main

Sans passer par l'interface, en root sur le lapin, pour une page `<nom>` dont on a le programme
(compilé pour ARMv6), le manifeste et les deux unités :

```sh
install -d -m 755 /opt/nabz/applis/<nom>
install -m 644 manifeste.json /opt/nabz/applis/<nom>/
install -m 755 nabz-<nom> /opt/nabz/applis/<nom>/
install -m 644 nabz-appli-<nom>.socket nabz-appli-<nom>.service /etc/systemd/system/
systemctl daemon-reload
```

Tout appartient à root, rien n'est modifiable par d'autres. La ligne apparaît aussitôt sur la page
Services (rubrique **Jeux et surprises**), application arrêtée. Pour la retirer : l'arrêter
depuis sa ligne, puis supprimer ces
fichiers et `systemctl daemon-reload` ; son état reste dans `/var/lib/private/nabz-appli-<nom>`.

Pour un **service**, une seule unité : partir de celle de l'exemple
([`nabz-rs/exemples/clignote/unites/`](../nabz-rs/exemples/clignote/unites/), plages IPv4 à
réécrire avec leurs quatre octets), ou de celle qu'affiche `nabweb-rs verify-appli` pour sa
publication, avec `/opt/nabz/applis/<nom>/nabz-<nom>` dans `ExecStart`, puis
`install -m 644 nabz-appli-<nom>.service /etc/systemd/system/` et `systemctl daemon-reload`. Il
se démarre depuis sa ligne.

Avant d'installer : lire les unités (elles décident des droits du programme) et ne prendre un
programme que d'une source de confiance (voir le [modèle de confiance](#le-modèle-de-confiance)).

## Mise à jour et retour arrière

Les applications livrées avec nabz (le Sudoku) font partie de l'archive de version : leur dossier
et leurs unités sont posés par `installer-paquet.sh`, sans rien activer ni démarrer. À la fin
d'une mise à jour, le programme de celles qui tournent est relancé sur sa nouvelle version
(`systemctl try-restart`). Avant un retour arrière, leur programme est arrêté ; leur socket reste
telle quelle et relance, à la requête suivante, le programme remis en place. Si la version
d'avant n'avait pas l'application, ses fichiers sont retirés ; une socket qu'on avait démarrée
écoute alors jusqu'au prochain redémarrage du lapin (en vain : 502).

Les applications installées à la main ne sont pas touchées par les mises à jour, sauf la relance
de leur programme s'il tourne (et son arrêt avant un retour arrière).

Les applications installées depuis une adresse (`/opt/nabz-applis`) ne dépendent pas de la
version de nabz : une mise à jour ou un retour arrière de nabz ne les relance ni ne les retire.
Trois exceptions :

- pendant une mise à jour, `nabz-upgrade` tient le verrou de l'outil : une installation en cours
  finit avant, aucune ne commence pendant ;
- une version de nabz qui livre une application du **même nom** qu'une application installée
  depuis une adresse est refusée par `installer-paquet.sh`, sans rien changer : désinstaller
  l'application (page Services), puis relancer la mise à jour ;
- un retour arrière vers une version **d'avant la 1.2.0**, qui ne les connaît pas (ni ligne ni
  outil pour les arrêter), les **arrête et les désactive** ; elles restent installées, et la
  page Services de la 1.2.0 les redémarre après une nouvelle mise à jour.
