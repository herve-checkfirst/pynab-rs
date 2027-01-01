[English](en/envois.md) · **Français**

# Ce que le lapin envoie

Ce que le lapin envoie de lui-même sur Internet, hors de la maison : d'abord le compte des
lapins (nouveau en 1.20), en détail ; puis, en bref, les autres contacts du lapin vers
l'extérieur.

[Retour au sommaire](README.md)

## Compter les lapins (1.20)

Pour savoir combien de lapins utilisent nabz, un lapin peut envoyer **une fois par jour** un
petit message public. **Il ne le fait qu'avec votre accord** : rien ne part, aucune connexion ne
s'ouvre pour cela, tant que vous n'avez pas répondu oui.

### La question, une fois

À la première visite de l'interface après la mise à jour en 1.20 (et sur un lapin neuf), un
encadré en haut de la page **Lapin** demande : « Compter ce lapin ? », avec deux boutons, **Oui,
compter ce lapin** et **Non merci**. Une réponse le fait disparaître pour de bon. Sans réponse,
il reste là, sans rien bloquer, et le lapin n'est pas compté.

On change d'avis quand on veut : page **Système**, section **Compter les lapins**, interrupteur
**Compter ce lapin parmi les lapins nabz**. Tant que rien n'est choisi, la section dit « Pas
encore répondu : le lapin n'est pas compté. » Le lapin relit la réponse juste avant chaque
envoi : un non vaut tout de suite. Un oui donné en cours de journée compte dès ce jour-là : tant
que la réponse n'est pas oui, le lapin la relit à un instant tiré au hasard dans le reste de la
journée.

Confier le lapin à quelqu'un d'autre (page **Système**, partie « Alimentation », **Confier ce
lapin…**) efface la réponse : le lapin posera la question à son nouveau propriétaire.

La réponse est dans la base du lapin : elle est dans les [sauvegardes](nabzctl.md) et revient
avec une restauration.

### Ce qui part, et quand

Avec un oui, une fois par jour, à un instant tiré au hasard dans la journée (en temps universel,
entre une minute après le démarrage et deux minutes avant minuit), le lapin envoie cet
événement Nostr aux **deux premiers relais publics** de la ligne Garenne (par défaut `nos.lol`
et `relay.primal.net`), **même si la Garenne est éteinte** :

```json
{
  "kind": 10937,
  "pubkey": "<clé publique du jour>",
  "created_at": <instant de l'envoi, en secondes>,
  "tags": [["t", "nabz-census"], ["expiration", "<created_at + 15 jours>"]],
  "content": "{\"v\":1,\"version\":\"1.20.0\",\"board\":\"zero-w\"}",
  "id": "…", "sig": "…"
}
```

- `version` : la version de nabz installée ; `dev` pour un programme d'essai (une version qui
  n'est pas celle de `/opt/nabz/VERSION`).
- `board` : `zero-w` (Raspberry Pi Zero W), `zero-2-w` (Zero 2 W), sinon `other`.
- **Rien d'autre** : ni le nom du lapin, ni le vôtre, ni sa ville, ni ses réglages, ni sa clé de
  la Garenne.
- La **clé du jour** signe l'événement : elle est tirée de la clé du lapin et de la date
  (HMAC-SHA256, avec la clé du lapin, du message `nabz census v1 `, espace finale comprise,
  suivi de la date en temps universel au format AAAA-MM-JJ : par exemple
  `nabz census v1 2027-01-04`). Elle change chaque jour, et sans la clé du lapin, on ne la relie
  ni au lapin ni à celle de la veille.
- Le kind 10937 est **remplaçable** : un relais garde un seul événement par clé, donc un par lapin
  et par jour, même si le lapin a redémarré et l'a renvoyé.
- Les relais qui gèrent l'expiration (NIP-40) l'effacent au bout de 15 jours.
- Aucun relais public dans la ligne Garenne (tous retirés, ou seulement un relais de la maison) :
  rien ne part.
- Un relais en panne : l'autre suffit. Aucun des deux : le lapin réessaie 20 à 60 minutes plus
  tard, trois envois au plus dans la journée ; sinon, le jour est perdu.
- L'envoi passe par **une connexion à part**, ouverte pour lui seul puis fermée : jamais celle de
  la Garenne. Le lapin n'y prouve pas sa clé, même si un relais le demande (NIP-42), et n'y
  reprend aucune session TLS (qui la relierait à une autre connexion du lapin, de la Garenne ou
  de la veille).
- Rien n'est écrit sur la carte SD.

### Qui voit quoi

- **Le relais qui reçoit l'envoi** voit l'adresse IP de votre box et l'heure de la connexion,
  comme pour tout envoi sur Internet. Si l'adresse IP de la box ne change pas, il peut relier
  les jours d'un même lapin. S'il sert aussi la Garenne du lapin, il peut rapprocher les deux
  par l'adresse IP. La clé du jour protège des **lecteurs** des relais, pas de l'**opérateur**
  du relais.
- **Qui lit les relais** (le projet nabz compris) voit combien de lapins nabz sont allumés chaque
  jour, leurs versions et leurs cartes. Il ne relie aucun lapin d'un jour à l'autre, et ne voit
  ni l'adresse IP, ni la ville, ni l'heure de réveil (l'heure d'envoi est tirée au hasard).
- **Votre fournisseur d'accès** voit une connexion chiffrée par jour, de quelques centaines
  d'octets, vers un relais Nostr connu.

Les événements sont publics, et leur format est ici : chacun peut compter aussi. N'importe qui
peut aussi fabriquer de faux comptes : le chiffre est un ordre de grandeur, pas un audit.

Deux lapins restaurés depuis la même sauvegarde ont la même clé : ils comptent pour un (la
Garenne, elle, ne marche déjà plus bien dans ce cas).

**Le nombre du site** (1.21) : la page d'accueil du [site de
nabz](https://herve-checkfirst.github.io/pynab-rs/fr/) dit « Au moins N lapins utilisent nabz chaque
jour ». Ce nombre est calculé chaque jour par le dépôt public (le workflow du site, avec
`nabz-rs/paquet/compte-lapins.py`) : la moyenne des lapins comptés sur les 7 derniers jours complets
(UTC), et rien d'autre. Chaque jour compte la médiane des relais qui répondent : un relais qui
inventerait des lapins ne change rien tant que les autres sont plus nombreux. Le site ne montre
aucun événement, aucune clé, ni version ni carte, et le visiteur du site ne contacte aucun relais.
Tant que la moyenne est sous 10 lapins, la phrase n'apparaît pas.

## Les autres contacts du lapin

Sans rien régler, un lapin neuf contacte :

| Quoi | Où | Quand | Ce qui part |
|---|---|---|---|
| Versions publiées de nabz | `api.github.com` | À l'ouverture de l'interface, une fois par jour au plus, et sur **Vérifier maintenant** | Rien que la demande |
| Adresse internet (page Système, section État ; `/etat` par Telegram ou Nostr) | `stun.cloudflare.com` (STUN, UDP 3478) | À l'ouverture de la page Système, et quand on envoie `/etat`, une fois par 10 minutes au plus pour chacun (30 secondes après un échec) ; rien en tâche de fond | Rien que la demande ; le service voit l'adresse de la box et la renvoie. `/etat` donne l'adresse internet de la box à toute personne autorisée sur le bot ; le message passe par les serveurs de Telegram |
| Heure du réseau | Les serveurs de temps de DietPi | En continu | Rien que la demande |
| Mises à jour du système | Les dépôts de Debian et de DietPi | Une fois par jour | Rien que la demande |

Seulement si vous les réglez ou les utilisez :

| Quoi | Où | Quand |
|---|---|---|
| Météo | `webservice.meteofrance.com` (les coordonnées de la ville) | Une fois la ville choisie dans la ligne Météo (un lapin neuf n'en a pas) : toutes les 5 minutes si l'animation montre la météo ou la pluie, et à chaque prévision dite |
| Qualité de l'air | `api.waqi.info` (les coordonnées de la ville de la météo) | Une fois la ville de la météo choisie : toutes les heures sauf avec « Aucune information visuelle », et à chaque demande |
| [Garenne](garenne.md) | Ses relais Nostr (par défaut `nos.lol`, `relay.primal.net`, `nostr.mom`) | En continu, ligne Garenne allumée |
| [Telegram](telegram.md) | `api.telegram.org` | En continu, avec un bot enregistré |
| Mastodon | L'instance choisie | En continu, une fois le compte relié |
| [Messages](messages.md) | Le serveur de messages choisi | Toutes les minutes, le lapin inscrit |
| [Podcasts](podcasts.md) | Les flux suivis | Toutes les heures |
| [Radios](radios.md) | Le flux de la radio | En l'écoutant |
| Trouver une radio | `iprd-org.github.io` (l'annuaire IPRD) | Après la première visite de la page, puis une fois par mois |
| [Livres audio](livres-audio.md) | `librivox.org` (le catalogue), `archive.org` (les chapitres) | Ligne allumée : le catalogue une fois par semaine ; un chapitre en l'écoutant |
| [Quel est ce morceau ?](morceau.md) | `amp.shazam.com` | À la demande ; Shazam reçoit une empreinte du son, pas le son |
| [MQTT](mqtt.md), [automatisations](automatisations.md), tags webhook et IFTTT | L'adresse choisie (`maker.ifttt.com` pour IFTTT) | À chaque événement, ou en posant le tag |
| Mise à jour de nabz | GitHub | Sur **Mettre à jour**, ou par l'aide à distance |
| [Applications tierces](applications-tierces.md) | L'adresse donnée, puis ce que l'application contacte | À l'installation, puis selon l'application |

Le détail des protections (adresses refusées, connexions chiffrées, jetons) est dans le [modèle
de sécurité](dev/securite.md).
