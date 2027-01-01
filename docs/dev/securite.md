[English](../en/dev/securite.md) · **Français**

# Modèle de sécurité

Ce que nabz protège, comment, et ce qu'il laisse ouvert exprès. La règle : les fonctions de
base marchent sans rien régler (« ma mère sait le faire »), la sécurité en plus se choisit
après coup, mais **rien n'est ouvert par défaut qui donnerait le lapin à un inconnu**. Pour
signaler une faille, voir [Contribuer](../../CONTRIBUTING.md#signaler-une-faille).

[Retour au sommaire](README.md)

## L'interface web

### Ouverte par défaut, mot de passe facultatif

L'interface répond sans mot de passe sur le réseau de la maison, comme avec pynab : un lapin
neuf se règle depuis un navigateur, sans compte à créer ni mot de passe à retenir. Un mot de
passe se choisit ensuite sur la page Système ([docs/interface-web.md](../interface-web.md#le-mot-de-passe)) :

- il est gardé en empreinte Argon2id (`/etc/pynab/nabweb-password`), jamais en clair, jamais sur
  une ligne de commande ni dans un journal ; l'outil root `nabweb-password` l'écrit, l'empreinte
  arrivant sur son entrée standard ;
- les actions qui donnent des droits sur le lapin (accès SSH, installation depuis une adresse)
  le redemandent ;
- le cookie de session est signé par la clé de `/etc/pynab/secret_key`, générée sur chaque
  lapin (`nabz-cle-secrete`), et marqué `SameSite=Strict`.

Pourquoi ouverte : le réseau de la maison est la frontière, comme pour la box ou l'imprimante.
Ce qui pourrait sortir le lapin de cette frontière est refusé par défaut, même sans mot de
passe : les deux contrôles suivants, SSH, l'installation depuis une adresse.

### Le contrôle de Host (rebinding DNS)

Un site de l'Internet peut faire pointer un de ses noms vers l'adresse du lapin, puis lire
l'interface depuis le navigateur d'une personne de la maison. nabweb-rs refuse donc toute
requête dont l'en-tête `Host` n'est pas le lapin : une adresse IP, `localhost`, son nom seul ou
suivi d'un suffixe que seul le réseau local résout (`.local`, `.lan`, `.home`, `.home.arpa`,
`.internal`, `.localdomain`), avec ou sans port (`host_allowed`,
`nabz-rs/nabweb-rs/src/app.rs`). Sinon : « Adresse inconnue » (400).

### Le contrôle d'Origin

Une requête qui change quelque chose (tout sauf GET, HEAD, OPTIONS, TRACE) doit venir d'une
page du lapin : si le navigateur envoie `Origin`, il doit valoir `http://` ou `https://` suivi
du `Host` (`same_origin`). Elle porte aussi le jeton CSRF de la session (`csrfmiddlewaretoken`,
comme sous Django). Sinon : 403.

### Derrière un proxy

Pour servir l'interface sous un autre nom (`lapin.maison`), le proxy présente le lapin sous son
adresse IP et traduit l'origine des pages vers cette adresse, et seulement celle-là : voir
[docs/interface-web.md, « Derrière un proxy »](../interface-web.md#derrière-un-proxy). Ne jamais
remplacer l'origine par une valeur fixe : une page d'un autre site passerait le contrôle.

### En-têtes

Chaque réponse porte `X-Frame-Options: DENY`, `X-Content-Type-Options: nosniff`,
`Referrer-Policy: same-origin` et `Cross-Origin-Opener-Policy: same-origin` (`guard`, même
fichier).

## Les adresses que le lapin va chercher

Une adresse donnée par un tiers (l'annuaire des radios, un lapin de la Garenne, un podcast, une
application) ne doit mener ni au lapin lui-même ni au réseau de la maison : sinon, un site de
l'Internet ferait faire au lapin des requêtes vers la box ou l'imprimante. Il n'y a qu'une règle,
dans `nabz-rs/nabweb-settings/src/address.rs` : `allowed` (jamais le lapin, le réseau local seulement
si on le permet), `is_house_host` (l'adresse dit-elle la maison ?). Elle est appliquée à chaque nom
résolu et à chaque redirection, pas seulement à l'adresse écrite : nabz et nabweb-rs par
`GuardedResolver` (`nabhttp`), nabd-rs (1.19) en résolvant lui-même le nom et en lançant `curl`
sur les adresses vérifiées seulement (`--resolve`), sans le laisser suivre les redirections
(`nabz-rs/nabd-rs/src/hw/fetch.rs`). curl y tourne en nobody, sans fichier de configuration
(`-q`), avec un environnement vidé (sauf `PATH` et l'emplacement des certificats) ; il reçoit
l'adresse sur son entrée standard (`--config -`), jamais sur sa ligne de commande, que tout
processus lit dans `/proc` : l'utilisateur et le mot de passe qu'une adresse peut porter restent
secrets.

Pour une radio, l'adresse est vérifiée deux fois : quand elle est ajoutée (nabweb-rs l'essaie) et
chaque fois que le lapin la joue (nabd-rs). Un nom de l'Internet qui pointerait plus tard vers la
maison (rebinding DNS) n'y mène donc pas. Une radio tapée par son propriétaire peut être sur le
réseau de la maison si son adresse le dit (une adresse IP locale, un nom `.local`, `.lan`…) ; un
nom de l'Internet mène à l'Internet seulement, même tapé par lui. La même règle vaut pour tout son
que nabd-rs lit à une adresse (les livres audio, les sons de pynab_cli) : un son de la maison reste
lu par son adresse IP ou son nom local ; les sons des fichiers (`file:`, les épisodes des podcasts
déjà téléchargés) ne passent pas par le réseau. Un son demandé par une application tierce (sur
son socket Unix) ne mène jamais à la maison, même avec une adresse de la maison
(`Reach::Internet`) : sinon, l'application, dont le réseau local est fermé par systemd, ferait
faire au lapin ses requêtes vers la maison. Depuis la 1.21, c'est la socket qui le dit
(`resources::Provenance`) : tout programme sur la socket des services tiers compte comme une
application tierce, qu'il soit reconnu comme un service tiers ou non ; seul le port TCP de nabd,
que l'unité d'une application ferme, compte comme nabz.

## Sans root, autant que possible

| Programme | Utilisateur | Bornes |
|---|---|---|
| nabz | `nabz` | Système en lecture seule sauf ses dossiers (`ProtectSystem=strict`, `ReadWritePaths`), pas de nouveaux privilèges, pas de périphériques, 64 Mio au plus (`nabz.service`). |
| nabweb-rs | `nabweb` | Sa socket n'accepte que nginx et le groupe nabweb ; ses actions privilégiées passent par sudo (ci-dessous). |
| nabz-bt | dynamique | La seule capacité `CAP_NET_RAW`, ni IP, ni PostgreSQL, ni D-Bus, 16 Mio (`nabz-bt.service`). |
| NabBlockly | `nabz` | Sa distribution Erlang n'écoute que sur 127.0.0.1 (sous pynab : ouverte au réseau, cookie public). |
| applications tierces | dynamique | Ni capacité, ni base, ni réseau local, ni boucle locale ([applications tierces](../applications-tierces.md#sécurité)). |
| enfants de nabd-rs | `nobody` | Le décodage des sons et `curl` : un fichier forgé n'atteint pas root. |

En root : nabd-rs (le matériel), nabz-wifi (le réseau), nabz-upgrade et nabzctl (les fichiers
système), et les outils sudo. Voir [Architecture](architecture.md#qui-tourne-en-root).

## Sudo, les actions privilégiées

nabweb-rs ne devient jamais root. Chaque action privilégiée est une règle de
`nabz-rs/nabweb-rs/*.sudoers`, vérifiée par `visudo -c` avant d'être posée :

- des **commandes exactes**, sans joker : `systemctl kill --signal=SIGUSR1 --kill-who=main
  nabz.service`, `systemctl start --no-block nabweb-upgrade.service`, `nabzctl backup -`… ;
- les outils qui prennent une valeur (fuseau horaire, mot de passe, applications, SSH) la
  lisent sur leur **entrée standard** et la vérifient eux-mêmes ; la règle n'accepte aucun
  argument (`""`) ou une liste fermée (`nabz-volume 0` à `100`) ;
- `env_reset` et un `secure_path` fixe : ni l'environnement ni le `PATH` de nabweb ne passent ;
- la règle du volume n'est posée que si `/usr/local/sbin/nabz-volume` appartient à root et
  n'est modifiable que par root, dossier compris.

## SSH coupé par défaut

Sur l'image, le serveur SSH (Dropbear) est désactivé (`nabz-rs/image/finir-image.sh`). On
l'active sur la page Système, section « Accès avancé (SSH) », après avoir choisi un mot de
passe pour root et dietpi (celui de l'image de DietPi est connu de tous) ou ajouté une clé
publique ([docs/interface-web.md](../interface-web.md#accès-avancé-ssh)). Le port de nabd n'est
jamais ouvert au réseau : `nabzctl --host` passe par `ssh -W`.

## La base de données

Un lapin neuf (`install.sh`, l'image) règle PostgreSQL en « peer » : seuls les utilisateurs
système `nabz`, `nabweb` et root entrent dans le rôle `pynab`, par la socket locale. Un lapin
passé de pynab reste en « trust » (toute connexion locale) tant qu'on ne le change pas à la main
([Déployer à la main](deployer-a-la-main.md#postgresql--de--trust--à--peer--sur-un-lapin-existant)) ;
l'installation d'une application depuis une adresse est alors refusée.

## Les versions signées

Chaque version publiée porte `SHA256SUMS.sig`, la signature **Ed25519** de son `SHA256SUMS`,
faite hors de la CI sur le PC de celui qui publie (la clé privée ne le quitte pas).
`nabz-upgrade` la vérifie avec le `nabweb-rs` et la clé publique **déjà installés**, avant toute
extraction, puis les sommes de l'archive et de son contenu ; il refuse une archive qui contient
un lien, un chemin absolu ou `..`. Une mise à jour qui ne tient pas revient d'elle-même à la
version d'avant. Le détail : [Publier une version](publier.md#signature-des-versions).

## Les applications tierces signées

Une application installée depuis une adresse est une publication signée (Ed25519) par son
auteur : la première installation retient sa clé (confiance à la première utilisation), les
suivantes doivent être signées par la même. L'installation depuis une adresse est **interdite
par défaut** ; l'autoriser demande le mot de passe et montre un avertissement. Une telle
application n'est qu'un service, sans page : servie sur la même origine que l'interface, une page
pourrait lire l'interface. Le détail : [le modèle de
confiance](../applications-tierces.md#le-modèle-de-confiance).

## Le compte des lapins (1.20)

Seulement après un oui du propriétaire (table `nabz_census`, `NULL` tant qu'il n'a pas répondu :
rien ne part), une fois par jour, nabz envoie un événement public (kind 10937) aux deux premiers
relais publics de `nabwarrend_relay` (`src/census.rs`, voir [Ce que le lapin
envoie](../envois.md)) :

- **une connexion à part** (`Hub::publish_once`), ouverte pour cet événement puis fermée : jamais
  celle de la Garenne, aucun abonnement, et jamais de réponse à `AUTH` (NIP-42) : la clé du lapin
  ne s'y montre pas, même si le relais la demande ;
- **aucune reprise de session TLS** : sa configuration TLS est une copie de celle des liens, avec
  `Resumption::disabled()` (ni ticket ni identifiant de session rendu), sinon le relais
  relierait l'envoi aux connexions de la Garenne ou à l'envoi de la veille ;
- **une clé du jour**, HMAC-SHA256 (clé : le secret de `nostr.key` ; message : `nabz census v1 `
  suivi de la date UTC, AAAA-MM-JJ), sa graine écrite directement dans un tampon effacé après
  usage (`Zeroizing`) ; les copies internes de `hmac` et de la clé secp256k1 ne le sont pas,
  comme pour la clé du lapin elle-même. Sans `nostr.key`, elle ne se relie ni au lapin ni à la
  veille ;
- **ce que voit le relais** : l'adresse IP de la box et l'heure, de quoi relier les jours d'une
  box à l'adresse stable, et rapprocher le compte de la Garenne s'il sert aussi celle-ci ;
- **la remise du lapin** (`/system-info/hand-over`) efface la réponse : le nouveau propriétaire
  n'hérite pas du oui de l'ancien ;
- **de faux comptes** sont possibles, gratuits (le code est public) : le chiffre est un ordre de
  grandeur ;
- un relais hostile peut seulement refuser, mentir sur son `OK` ou envoyer des messages bornés
  (`MAX_MESSAGE`) ; rien de ce qu'il dit n'est journalisé, sauf la raison d'un refus, bornée.

## Ce qui reste ouvert, exprès

- **Le port 10543 de nabd** et `/run/nabd-applis.sock` sont ouverts à tout programme du lapin
  (pas au réseau) : c'est le protocole de pynab, que les services et NabBlockly emploient. Un
  programme du lapin peut donc piloter le lapin, et l'éteindre.
- **L'interface sans mot de passe** est ouverte à tout le réseau de la maison : un invité sur
  le Wi-Fi peut régler le lapin. Un mot de passe l'empêche, pour qui le souhaite.
- **HTTP sans TLS** sur le réseau de la maison : pas de certificat à gérer sur un Pi Zero. Un
  proxy en HTTPS devant le lapin est possible (voir plus haut).
- **Les relais Nostr ne sont pas gardés du rebinding DNS** (`relay::connect`) : un relais public
  dont le nom pointerait plus tard vers la maison recevrait la connexion. Les relais viennent de
  la ligne Garenne, remplie par le propriétaire ; pour le compte des lapins, il n'y recevrait
  qu'un événement public de quelques octets.
