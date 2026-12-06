[English](en/applications-tierces.md) · **Français**

# Les applications tierces

Une **application tierce** est un programme qui s'ajoute au lapin avec sa propre page web : le
[Sudoku](sudoku.md) est la première. Elle n'a rien à voir avec les *applications des tags NFC*
(`nabtags`, « application 16 »…) : dans le code et les fichiers, les applications tierces
s'appellent **applis** (`/opt/nabz/applis`, `/applis/<nom>/`, `nabz-appli-<nom>`).

Elles suivent toutes le même contrat, décrit ici : un manifeste, des unités systemd sans droits,
une page servie par nginx derrière le mot de passe de l'interface, une carte générique sur la
page Services. NabBlockly, plus ancien, n'y est pas encore passé : il garde sa carte et son
port 8080.

[Retour au sommaire](README.md)

- [Vocabulaire](#vocabulaire)
- [Ce que voit l'utilisateur](#ce-que-voit-lutilisateur)
- [Le contrat](#le-contrat)
  - [Les fichiers](#les-fichiers)
  - [Le manifeste](#le-manifeste)
  - [Les unités systemd](#les-unités-systemd)
  - [La page web et nginx](#la-page-web-et-nginx)
  - [Ce que le programme doit faire](#ce-que-le-programme-doit-faire)
  - [La carte et l'outil sudo](#la-carte-et-loutil-sudo)
  - [Le lapin : le client nabd](#le-lapin--le-client-nabd)
- [Sécurité](#sécurité)
- [Écrire une application](#écrire-une-application)
- [Mon application est-elle conforme ?](#mon-application-est-elle-conforme-)
- [Installer une application venue d'ailleurs](#installer-une-application-venue-dailleurs)
- [Mise à jour et retour arrière](#mise-à-jour-et-retour-arrière)

## Vocabulaire

| Terme | Sens |
|---|---|
| application tierce, appli | Un programme ajouté au lapin, avec sa page web, qui suit ce contrat. |
| `<nom>` | Le nom court de l'application : son dossier, ses unités, l'adresse de sa page. |
| manifeste | `manifeste.json`, ce que la page Services affiche de l'application. |
| socket | L'unité `nabz-appli-<nom>.socket` : le fichier `/run/nabz-appli-<nom>.sock` où nginx envoie les requêtes ; la première requête démarre le programme. |
| service | L'unité `nabz-appli-<nom>.service` : le programme, sans droits. |
| outil `nabweb-appli` | Le petit programme, lancé par sudo, qui démarre ou arrête une application pour la page Services. |
| nabd | Le démon qui pilote le lapin ; on lui parle sur `127.0.0.1:10543` ([PROTOCOL.md](../PROTOCOL.md)). |

## Ce que voit l'utilisateur

Sur la page **Services**, après les services du lapin, une carte par application installée :
son nom et sa description dans la langue de l'interface, sa version, son état (**Démarrée** ou
**Arrêtée**, démarre ou non avec le lapin), les boutons **Démarrer** et **Arrêter**, et, quand
elle est démarrée, le lien **Ouvrir <nom affiché>** (`http://<lapin>/applis/<nom>/`, dans un
nouvel onglet).

Une application est **arrêtée par défaut**. *Démarrée* veut dire que sa socket écoute : son
programme ne se lance qu'à la première visite de sa page, et s'arrête de lui-même après un moment
sans usage ; il ne prend de la mémoire que pendant qu'on s'en sert. *Arrêter* libère tout, et elle
ne démarre plus avec le lapin.

Sa page demande le même mot de passe que l'interface : sans session ouverte, on arrive sur la
page de connexion.

## Le contrat

### Les fichiers

Pour une application de nom `<nom>` :

| Fichier | Rôle |
|---|---|
| `/opt/nabz/applis/<nom>/manifeste.json` | Le manifeste (ci-dessous). |
| `/opt/nabz/applis/<nom>/nabz-<nom>` | Son programme. |
| `/etc/systemd/system/nabz-appli-<nom>.socket` | Sa socket, `/run/nabz-appli-<nom>.sock`. |
| `/etc/systemd/system/nabz-appli-<nom>.service` | Son programme, sans droits. |

Le site nginx, la règle sudo et l'outil `nabweb-appli` sont communs, posés par le paquet de nabz.
Le **nom du dossier est l'identité** de l'application ; ni le dossier ni le manifeste ne peuvent
être des liens symboliques (nabweb-rs et l'outil les refusent tous les deux).

### Le manifeste

Du JSON, comme les autres fichiers que se partagent les programmes Rust (`usages.json`,
`tags.json`) ; les champs sont exactement ceux-ci (un champ inconnu fait refuser le manifeste) :

```json
{
  "title": {"fr": "Sudoku", "en": "Sudoku"},
  "description": {"fr": "Des grilles à solution unique…", "en": "Grids with a single solution…"},
  "version": "1.0.0"
}
```

| Champ | Règle |
|---|---|
| `title` | Nom affiché, en français (`fr`) et en anglais (`en`), 1 à 40 caractères chacun, sans caractère de contrôle. |
| `description` | Une ou deux phrases, en français et en anglais, 1 à 400 caractères chacune, sans caractère de contrôle (pas de retour à la ligne). |
| `version` | 1 à 20 caractères parmi chiffres, lettres ASCII, `.`, `+`, `-`. Pour une application de ce dépôt, celle de sa crate (un test le vérifie). |

Le nom n'y est pas : c'est celui du dossier, `[a-z][a-z0-9-]{0,30}` (une minuscule, puis jusqu'à
30 minuscules, chiffres ou tirets). Le programme non plus : c'est `nabz-<nom>`, nommé par
`ExecStart` du service. Le fichier fait au plus 16 Kio.

Un manifeste invalide est ignoré (journal de nabweb-rs) : l'application n'a pas de carte. Les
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
ouverte de systemd (`LISTEN_FDS`, comme nabweb-rs). C'est elle que la carte active ou désactive.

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
  (seul nabd, en local, est joignable), `MemoryDenyWriteExecute`, `SystemCallFilter=@system-service`,
  `PrivateUsers`… (tous essayés sur le lapin) ;
- un plafond `MemoryMax` ;
- `Restart=on-failure` : un arrêt pour inactivité est une sortie normale.

Le test `applis_du_depot` de nabweb-rs vérifie ces lignes pour les applications du dépôt.

### La page web et nginx

Le site nginx du lapin (`nabz-rs/nabweb-rs/nginx-site.conf`) sert toutes les applications avec
une seule règle :

- `/applis/<nom>/…` va à la socket `/run/nabz-appli-<nom>.sock`, **l'adresse transmise telle
  quelle** : l'application sert ses pages sous `/applis/<nom>/` (des liens relatifs suffisent) ;
- `/applis/<nom>` renvoie vers `/applis/<nom>/` ;
- avant chaque requête, nginx demande à nabweb-rs si elle porte une session (`auth_request`
  vers la route `/session` de nabweb-rs, en GET : 204 ou 401) ; sur 401, nginx répond **303 vers
  `/login`** ;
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
7. Tenir dans son **`MemoryMax`** (32 Mo pour le Sudoku).
8. Marcher **sans le lapin** : nabd absent ou qui redémarre ne doit pas casser la page.

### La carte et l'outil sudo

La page Services construit une carte par application installée (`/services/applis/<nom>` dans
nabweb-rs, gabarit `templates/applis/card.html`). L'état est lu sans privilège
(`systemctl show nabz-appli-<nom>.socket`). Démarrer et arrêter passent par `sudo -n` vers
**l'outil `/usr/local/sbin/nabweb-appli`**, avec une règle sans argument :

```
nabweb ALL=(root) NOPASSWD: /usr/local/sbin/nabweb-appli ""
```

La demande arrive sur l'entrée standard, une ligne `start <nom>` ou `stop <nom>` : un joker dans
sudoers accepterait des espaces et des arguments en plus. L'outil refuse tout autre action, un
nom qui ne suit pas `[a-z][a-z0-9-]{0,30}`, un mot de plus, un dossier ou un manifeste en lien
symbolique, et une application dont le manifeste ou la socket n'existe pas ; puis :

| Action | Commandes |
|---|---|
| `start` | `systemctl enable --now nabz-appli-<nom>.socket` |
| `stop` | `systemctl disable --now nabz-appli-<nom>.socket`, puis `systemctl stop nabz-appli-<nom>.service` (même si la première a échoué ; l'échec est rendu) |

### Le lapin : le client nabd

Une application parle au lapin comme les services : le protocole de nabd
([PROTOCOL.md](../PROTOCOL.md)), du JSON par ligne sur `127.0.0.1:10543`. La crate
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

**Les infos restent** : nabd garde une info (`info_id`) même après la fermeture de la connexion
qui l'a posée, comme celui de pynab (nabz compte dessus : ses infos de météo ou de qualité de
l'air restent affichées pendant qu'il redémarre). Une application retire donc la sienne avant de
s'arrêter (paquet `info` sans `animation`) ; si elle meurt sans le faire, systemd la relance
(`Restart=on-failure`) et elle repose ou retire son info à la reconnexion.

## Sécurité

- **Modèle de confiance** : une application installée est servie sur **la même origine** que
  l'interface (`http://<lapin>/`). Côté web, elle a donc la confiance d'un administrateur : sa
  page pourrait, comme une page de l'interface, envoyer des requêtes à nabweb-rs au nom de
  l'utilisateur connecté. nginx limite ce qu'elle peut faire seule (pas de cookie de session
  reçu, pas de `Set-Cookie`, pas de redirection interne, pas d'affichage dans un cadre), mais
  on n'installe qu'une application de confiance. Servir les applications sur un port à part (une
  autre origine) les isolerait ; c'est une évolution possible, pas faite.
- **Droits** : chaque application a son utilisateur (`DynamicUser`), aucun droit d'écriture hors
  de son dossier d'état, aucune capacité, et ne joint en IP que le lapin lui-même. Elle ne voit
  ni la base, ni `/etc/pynab`, ni les autres applications, ni leurs processus.
- **Accès** : sa socket n'accepte que nginx ; nginx ne transmet que les requêtes porteuses d'une
  session de l'interface. Le port de nabd (127.0.0.1:10543) reste ouvert à tout processus du
  lapin, comme avant.
- **Requêtes d'un autre site** : le cookie de session est `SameSite=Strict` : un autre site ne
  peut pas faire envoyer de requête authentifiée. L'application doit en plus refuser elle-même
  une modification venue d'ailleurs (nginx ne demande à nabweb-rs que la session) : `Origin`,
  s'il est présent, égal à `http://` ou `https://` suivi de l'en-tête `Host` ; corps en JSON
  seulement (un formulaire d'un autre site ne peut pas en envoyer sans pré-vérification CORS, que
  l'application n'accepte pas). Elle ne connaît pas le jeton CSRF de nabweb-rs.
- **Sudo** : une seule règle, sans argument ; l'outil valide le nom contre les applications
  installées, et ne peut agir que sur les unités `nabz-appli-*`.
- **Page** : aucune ressource externe ; le Sudoku envoie une `Content-Security-Policy` qui
  n'autorise que le lapin (`default-src 'self'`, pas de script en ligne), `X-Frame-Options: DENY`,
  `nosniff`.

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

- [ ] Le dossier `/opt/nabz/applis/<nom>` suit `[a-z][a-z0-9-]{0,30}`, n'est pas un lien
      symbolique, et contient `manifeste.json` (pas un lien) et `nabz-<nom>`.
- [ ] Le manifeste n'a que `title`, `description`, `version`, valides.
- [ ] `nabz-appli-<nom>.socket` : `ListenStream=/run/nabz-appli-<nom>.sock`, `www-data`, `0600`,
      `WantedBy=sockets.target`.
- [ ] `nabz-appli-<nom>.service` : `Requires=` la socket, `DynamicUser=yes`,
      `StateDirectory=nabz-appli-<nom>`, le durcissement du modèle, `MemoryMax`, pas
      d'`[Install]`.
- [ ] Tout est servi sous `/applis/<nom>/`, sans ressource externe.
- [ ] Langue tirée de `X-Nabz-Locale`, français par défaut.
- [ ] Les requêtes autres que GET d'une autre origine sont refusées ; corps en JSON.
- [ ] La page détecte la fin de session (303 vers `/login`).
- [ ] Le programme s'arrête seul quand on ne s'en sert plus, flux fermés.
- [ ] Il marche sans nabd, et retire son info avant de s'arrêter.

## Installer une application venue d'ailleurs

Il n'y a pas encore d'installateur d'applications téléchargées. À la main, en root sur le lapin,
pour une application `<nom>` dont on a le programme (compilé pour ARMv6), le manifeste et les
deux unités :

```sh
install -d -m 755 /opt/nabz/applis/<nom>
install -m 644 manifeste.json /opt/nabz/applis/<nom>/
install -m 755 nabz-<nom> /opt/nabz/applis/<nom>/
install -m 644 nabz-appli-<nom>.socket nabz-appli-<nom>.service /etc/systemd/system/
systemctl daemon-reload
```

Tout appartient à root, rien n'est modifiable par d'autres. La carte apparaît aussitôt sur la page
Services, application arrêtée. Pour la retirer : l'arrêter depuis sa carte, puis supprimer ces
fichiers et `systemctl daemon-reload` ; son état reste dans `/var/lib/private/nabz-appli-<nom>`.

Avant d'installer : lire les deux unités (elles décident des droits du programme) et ne prendre
un programme que d'une source de confiance (voir le [modèle de confiance](#sécurité)).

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
