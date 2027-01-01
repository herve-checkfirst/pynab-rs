[English](en/nostr.md) · **Français**

# Nostr dans nabz

Pour qui écrit un service de nabz qui parle Nostr. La [Garenne](garenne.md) en est le premier,
les personnes (leurs commandes, depuis la 1.7) le deuxième, la sonnette des
[Messages](messages.md#la-sonnette) le troisième ; d'autres (notifications) se brancheront sur le
même socle sans rien recopier. Rien ici ne change ce que voit l'utilisateur.

[Retour au sommaire](README.md)

## Le socle Nostr : `nabz-rs/src/nostr_hub/`

Un module du programme `nabz` (pas une crate à part : il se sert des chemins et du runtime de
nabz).

| Fichier | Rôle |
|---|---|
| `mod.rs` | `Hub` : le socle Nostr du lapin, un par processus (créé par `main.rs`) ; `Client` : ce que tient un service. |
| `relay.rs` | Une tâche par relais : WebSocket (tokio-tungstenite sur notre rustls), reconnexion de 2 s à 5 min (± 20 %), ping toutes les 60 s, abandon après 150 s de silence, messages de 80 Kio au plus, tampon de lecture de 16 Kio. Et `publish_once` (`Hub::publish_once`, 1.20) : un événement sur une connexion à part, ouverte puis fermée pour lui, qui attend son `OK` 10 s et ne répond jamais à `AUTH` ; la même poignée de main (`open`) que les liens. |
| `auth.rs` | L'authentification auprès d'un relais qui la demande (NIP-42) : réponse signée par la clé du lapin (donnée au socle par `Hub::set_keys`), quatre défis au plus par connexion ; abonnements et événements remplaçables refusés faute d'elle renvoyés une fois acceptée. |
| `gate.rs` | Le contrôle de tout événement reçu : rejeu, âge, débit par auteur (30 par minute, chaque tentative comptée, même mal signée), signature ; budget de vérifications coûteuses **commun** à tous les services, payé d'un coup avant qu'un événement soit mémorisé ; plafond à part pour les gift wraps, qui ne prennent jamais la moitié du budget gardée aux auteurs attendus ; mémoire bornée. |
| `letters.rs` | Les messages privés des personnes autorisées : NIP-17 (enveloppe, sceau, rumeur) et NIP-04 (Damus) ; date, auteur et « déjà lu » vérifiés avant toute signature, fenêtre de dix minutes, pas d'avant le démarrage, anti-rejeu, six par minute et par personne. Et les réponses du lapin (`write`) : NIP-17 (rumeur 14, sceau 13, enveloppe 1059 d'une clé jetable datée au hasard dans les deux jours passés) ou NIP-04. |
| `identity.rs` | La clé du lapin : `nabwarrend/etat/nostr.key` (chemin de la 1.4.0, gardé), 0600, jamais remplacée, jamais journalisée, sauvegardée par nabzctl ; lue (ou faite) au démarrage de nabz et donnée au socle, Garenne active ou non ; un service la reprend par `Hub::keys`. |
| `profile.rs` | Ce que le lapin dit de lui : profil (kind 0), relais (10002), relais de ses messages (10050) ; jamais un relais de la maison (`ws://`, adresse privée, `.lan`, `.local`…). |

## Le socle et ses clients

- Le socle se connecte aux relais demandés par ses clients (huit au plus, les clients pris dans
  l'ordre de leur rang, `RANKS` dans `mod.rs` : la Garenne d'abord, puis les personnes, puis
  la sonnette du serveur de messages, puis les autres dans l'ordre de leur nom ; un relais
  écarté est signalé dans le journal), et à aucun sans client : un service arrêté retire ses relais.
- Chaque relais ne reçoit que les abonnements et publications des clients qui l'ont demandé,
  **toujours dans cet ordre** : abonnements, publications, événements remplaçables (une
  publication qui attend une réponse part après l'abonnement à cette réponse).
- Un abonnement porte l'id `<client>:<id>`. Un événement n'est donné qu'au client de cet
  abonnement, si cet abonnement a été envoyé à ce relais, si l'événement correspond à son filtre
  et si le client le prend (son `Admit` : les kinds, tailles et auteurs qu'il lit, vérifiés à
  l'arrivée, avant la file d'attente de 32 messages). Le client reçoit `Incoming::Ready(id)` (sans
  préfixe) à la fin des événements stockés d'un abonnement.
- Un client lent ne retient pas le relais : file pleine, l'événement est perdu et compté
  (`Client::take_lost`) ; `Client::ask_again` redemande alors les événements stockés.
- Un client du même nom (service relancé) remplace l'ancien : l'ancien ne peut plus rien changer,
  et son abandon n'efface pas le nouveau.
- Le contrôle (`Gate`) et la boîte des messages (`Inbox`) sont à chaque service, purs et testés
  sans réseau ; seul le budget de vérifications est partagé (`hub.budget()`, donné à
  `Gate::new`).

## Trois services sur le socle

| Client | Service | Ce qu'il lit | Ce qu'il publie |
|---|---|---|---|
| `warren` | `src/warren/` : la Garenne, lapin à lapin | les kinds 10934, 20934, 20935 de la famille ; depuis la 1.17, les livrets de famille (10935) de la famille et des lapereaux partis, les rendez-vous des béguins (20934) | son état, ses oreilles, son livret ; le profil et les listes de relais (kinds 0, 10002, 10050) |
| `people` | `src/people/` : les personnes autorisées | les messages privés (1059 de n'importe qui, 4 des personnes) et la liste 10050 des personnes | les réponses (`letters::write`) |
| `doorbell` | `src/messages/doorbell.rs` : la sonnette du serveur de messages | le kind 20936 du serveur | rien |

Les deux premiers tournent tant que la ligne Garenne est active (le second seulement si une personne
est autorisée), avec la même clé et les relais de la ligne ; `people` y ajoute deux relais au plus
de chaque personne (`wss://`, pas de relais de la maison), appris de sa liste 10050 et gardés en
mémoire. Une réponse part seulement vers les relais de sa destinataire (`Client::publish_on`,
`Postbox::relays_for`), ou, si aucun n'est connecté, vers ceux de la ligne Garenne : les relais des
autres personnes ne la voient jamais. Le troisième, `doorbell`, tourne dès que le lapin est inscrit
sur un serveur de messages qui a une sonnette, Garenne active ou non (voir plus bas).

Les commandes elles-mêmes sont à part du canal, dans `src/commands/` (analyse, aide, exécution,
conversations en mémoire), communes à Telegram et à Nostr. `people` passe chaque lettre ouverte à
son `Desk` et chiffre la réponse ; il envoie `/oreilles`, `/pense`, `/fairedanser` et `/partager`
(1.16) à la Garenne par un canal (`warren::Asks`, `main.rs`), qui bouge les oreilles comme à la main
ou envoie le cadeau à la famille (kind 20934) ; `Asks` retient aussi l'heure du dernier cadeau à
chaque membre, pour dire d'attendre une minute plutôt que de l'envoyer pour rien. Le bouton
« Partager avec la famille » de la page Tags NFC passe par la base
(`nabwarrend_config.share_request`) et SIGUSR1, comme « Quitter la famille » ; ce que les autres
lapins partagent est gardé dans `nabwarrend_offer` pour la page (`src/warren/share.rs`). Depuis la
1.15, `people` écrit aussi de lui-même les alertes (`people::alerts`, levées par
`services::supervise`, le climat et la recherche d'une nouvelle version), envoyées comme des
réponses aux personnes qui les reçoivent, une fois chacune, gardées une heure au plus quand aucun
relais n'est connecté. L'aide à distance (`commands/remote.rs`) passe par un fichier d'un mot, lu
par une unité systemd de root (`nabz-aide-distance.path`) : nabz ne gagne aucun droit. Pour
`/journal` (1.19), root répond par un fichier que nabz relit dans une tâche à part :
`commands/journal.rs` le met en forme et masque les adresses, e-mails, réseaux Wi-Fi (ceux que
NetworkManager connaît, lus sur le bus système) et jetons, et le texte revient au service qui l'a
demandé (`people`, ou le bot Telegram) par un canal (`commands::world::Later`), sans retenir les
autres messages ; un seul `/journal` à la fois pour les deux (`commands::world::JournalTurn`, fait
une fois au démarrage de nabz : la ligne éteinte puis rallumée le garde). Le socle lui-même n'a pas
changé. La Garenne n'ouvre plus aucun message privé. La météo d'ailleurs (`/meteo Moscou dimanche`,
`src/weather_query/`) est une pour le lapin, partagée par Telegram et Nostr
(`commands::world::Common`) : les mêmes lieux gardés, la même limite de 10 demandes par heure à
Météo-France. Les textes dits (texte libre d'une personne, météo dite, MQTT) passent tous par un
seul `messages::Speaker`, une file de quatre (voir [Les
messages](messages.md#les-textes-dits-sur-demande)).

Pour un autre service : un nom de client dans `RANKS`, un `Admit` étroit, son propre `Gate`
(ou une `Postbox`, `src/people/postbox.rs`, s'il lit les messages des personnes), le budget du
socle (`hub.budget()`). Le test `two_services_share_one_connection` (`nostr_hub/tests.rs`) met
deux clients sur un faux relais ; `answer_published_on_the_relays_of_the_person`
(`people/tests.rs`) suit une réponse jusqu'aux relais d'une personne.

### La sonnette du serveur de messages : le client `doorbell`

Le service Messages (`nabz-rs/src/messages/doorbell.rs`, voir
[Les messages](messages.md#la-sonnette)) tient le client `doorbell` (rang 3), seulement quand le
lapin est inscrit sur un serveur qui a une sonnette :

- au démarrage puis toutes les 24 h (toutes les heures après un échec), `PUT /api/v1/nostr`
  `{"cle": "<clé publique du lapin>"}` avec le jeton du lapin ; la réponse
  `{"cle": "<clé du serveur>", "relais": ["wss://…"]}` donne les relais (les deux premiers
  valides, mêmes règles que ceux de la Garenne : `ws://` seulement à la maison). 404 ou 405 : un
  serveur sans sonnette, rien d'autre que la relève régulière, sans erreur ;
- un abonnement `doorbell:rings`, `{"kinds": [20936], "authors": [clé du serveur], "#p": [clé du
  lapin]}` (kind éphémère : rien n'est gardé par les relais) ; l'`Admit` ne prend que les
  événements vides de la clé du serveur adressés au seul lapin (une seule étiquette `p`, la
  sienne : un relais peut envoyer n'importe quoi), puis le `Gate` vérifie l'âge (deux minutes au
  plus), le rejeu et la signature. La clé du serveur est publique : de faux coups de sonnette à
  son nom (bien formés, mal signés) comptent dans son débit de 30 par minute, et ne prennent donc
  pas plus au budget commun ; au pire, la sonnette se tait le reste de la minute et la relève
  régulière prend le relais ;
- si le client est remplacé (un autre du même nom dans le socle), la sonnette est redemandée une
  heure après, pas au renouvellement du lendemain ;
- un coup de sonnette accepté réveille la relève des messages (au plus une toutes les 5 s) et le
  texte du `messages::Speaker` qui attend sa voix, jamais rien d'autre : tout ce qui suit
  passe par le serveur de messages, avec le jeton du lapin.

Le serveur de messages signe ces événements avec `nabz-voix/src/nabz_voix/nostr.py` ; un
événement de ce code (`nabz-voix/tests/vecteur-sonnette.json`) est relu et vérifié par la crate
`nostr` (test `ring_of_the_python_server_is_verified`).

## Ce qui ne change pas

Les messages entre lapins (kinds 10934, 20934, 20935, enveloppe NIP-44, code de mariage) sont ceux
de la 1.4.0. La 1.17 n'y ajoute que des champs facultatifs, des messages qu'un lapin 1.16 ignore
et le livret de famille (10935), qu'il ne lit pas.

Des vecteurs écrits par la 1.4.0 (`src/warren/vecteurs-1.4.0.json`) et par la 1.17.0
(`src/warren/vecteurs-1.17.0.json` : `join`/`knock`/`welcome`/`crush`/`no`, livret, `meadow`,
`adieu`) sont relus et comparés à ce qu'écrit le code courant (`src/warren/vectors.rs`). Le détail
est dans [Le protocole de la Garenne](protocole-garenne.md).
