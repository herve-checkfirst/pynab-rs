[English](README.en.md) · **Français**

# nabz-voix : le serveur de messages des Nabaztag

Le serveur de messages du service Messages de nabz (voir [docs/messages.md](../docs/messages.md)) :
il reçoit des textes, les transforme en parole avec [Piper](https://github.com/OHF-Voice/piper1-gpl)
(synthèse vocale locale, sur processeur), et les garde jusqu'à ce que le lapin destinataire
vienne les chercher. Il prépare aussi le vœu des [Anniversaires](../docs/anniversaires.md).

Vocabulaire : un **message** est écrit pour un ou plusieurs lapins et leur est **remis** ;
une **annonce** est un texte qu'un lapin fait dire pour lui seul (vœu d'anniversaire) ;
l'**enrôlement** échange un code à usage unique contre le **jeton** d'un lapin ; une
**empreinte** est un hachage SHA-256 (la base ne garde jamais un code ni un jeton en clair).

Le serveur tient une **file de messages par lapin**. Chaque lapin vient chercher ses messages,
les télécharge en mp3, les dit, puis confirme la remise. Le lapin interroge le serveur : il
fonctionne aussi chez quelqu'un d'autre, sans rien ouvrir chez lui.

La voix par défaut est **siwis** (français, qualité moyenne, 63 Mo), incluse dans l'image Docker.
Sur un processeur de bureau modeste, la voix se charge en moins d'une seconde et une phrase de
5 s se calcule en moins d'une seconde.

## Deux API, deux ports

| Port | Usage | Accès |
| --- | --- | --- |
| 8080 | API **publique** des lapins | Internet, derrière un proxy inverse en HTTPS ; jeton du lapin |
| 8081 | API **d'administration** | 127.0.0.1 (ou un réseau Docker privé) seulement ; jeton d'administration |

API publique (`/api/v1` ; pas de page `/docs`, rien n'est décrit aux visiteurs) :

| Route | Usage |
| --- | --- |
| `GET /sante` | `{"ok": true}`, ou 503 si le fil de synthèse ne travaille pas (voix absente…) |
| `POST /enrolement` `{"code": "NABZ-…", "nom": "Lapin de Léa"}` | échange un code contre le jeton du lapin (une seule fois) |
| `GET /messages` | messages prêts et pas encore remis à ce lapin : `id`, `texte`, `cree_le`, `duree_s`, `ton`, `de` (lapin auteur, ou null), `audio` |
| `GET /messages/{id}/audio` | le mp3 (seulement pour un message destiné à ce lapin) |
| `POST /messages/{id}/remis` | confirme la remise |
| `GET /lapins` | lapins actifs (numéro et nom), pour choisir un destinataire |
| `POST /messages` `{"texte": "…", "lapins": [1, 2], "ton": "enjoue"}` | le lapin écrit à d'autres lapins (sans `lapins` : tous) |
| `POST /annonces` `{"texte": "…", "ton": "calme"}` | le lapin fait synthétiser un texte pour lui seul (vœu d'anniversaire) ; jamais remis comme message |
| `GET /annonces/{id}` | statut de l'annonce (`attente`, `synthese`, `pret`, `erreur`), `ton`, et lien `audio` quand elle est prête |
| `GET /annonces/{id}/audio` | le mp3 (seulement pour le lapin qui l'a demandé) |
| `PUT /nostr` `{"cle": "<hex>"}` | la [sonnette](#la-sonnette) : le lapin donne sa clé publique Nostr, le serveur rend la sienne et ses relais `{"cle": "<hex>", "relais": ["wss://…"]}` ; 404 sans sonnette, 409 si un autre lapin actif a déjà donné cette clé |

Messages et annonces d'un lapin comptent ensemble dans les limites `envoi.max_par_heure` et
`envoi.max_par_jour` (429 au-delà). Un corps de requête de plus de 16 Ko est refusé (413).
Les numéros de messages ne sont jamais réutilisés, même après une purge.

API d'administration (`/admin`, en-tête `Authorization: Bearer <NABZ_VOIX_JETON_ADMIN>`,
documentation sur `http://127.0.0.1:8081/docs`) : `POST /codes`, `GET /lapins`
(→ `{"lapins": […]}`), `POST /lapins/{id}/revoquer`, `POST /messages`
`{"texte": "…", "lapins": [1, 2], "ton": "calme"}` (sans `lapins` : tous), `GET /messages`
(→ `{"messages": […]}`, avec le `ton` de chacun).

## Le ton d'un message

Un message ou une annonce peut porter un **ton** : champ facultatif `ton` des requêtes
`POST /api/v1/messages`, `POST /api/v1/annonces` et `POST /admin/messages`. Sans ce champ, le
ton est `normal` ; une autre valeur que les trois ci-dessous est refusée (422,
`detail[0].loc` = `["body", "ton"]`). Le ton règle la synthèse Piper (section `tons` de
`config.yaml` ; une configuration sans cette section prend ces valeurs) :

| `ton` | `length_scale` | `noise_scale` | `noise_w_scale` | |
| --- | --- | --- | --- | --- |
| `normal` | 1.0 | 0.667 | 0.8 | défaut (les valeurs habituelles de Piper) |
| `enjoue` | 0.9 | 0.8 | 0.9 | plus rapide et plus varié |
| `calme` | 1.15 | 0.5 | 0.6 | plus lent et plus régulier |

`length_scale` règle la durée (plus grand : plus lent) ; `noise_scale` et `noise_w_scale`, les
variations du timbre et du rythme.

## Installation

Il faut Docker avec Compose, et un nom de domaine en HTTPS vers le port 8080 (Caddy, Traefik,
nginx…). Depuis ce dossier :

```
mkdir -p data secrets
echo "NABZ_VOIX_JETON_ADMIN=$(openssl rand -hex 24)" > secrets/voix.env
chmod 600 secrets/voix.env
docker compose build --build-arg UID=$(id -u)
docker compose up -d
docker compose logs --tail 30 voix
```

- `data/` : base SQLite et mp3, à l'utilisateur qui a construit l'image (`UID`).
- `secrets/voix.env` : le jeton d'administration (32 caractères au moins), hors Git.
- `config.yaml` : réglages (omegaconf), voir les commentaires. Derrière un proxy inverse,
  mettre son réseau dans `public.reseaux_proxy` : sans cela, le blocage après 5 codes erronés
  viserait le proxy lui-même, et donc tous les lapins.
- Le proxy doit limiter le corps des requêtes (16 Ko suffisent : les lapins n'envoient que de
  petits JSON) ; l'application refuse aussi au-delà.
- Tests : l'image `test`, à part de celle du service (les outils d'essai ne sont pas dans
  l'image de production) :
  ```
  docker build --target test -t nabz-voix:test .
  docker run --rm --network none nabz-voix:test
  ```
- Dépendances : toutes verrouillées avec leurs empreintes dans `requirements.lock` (service) et
  `requirements-test.lock` (essais), installées avec `pip --require-hashes`. Après un
  changement des versions de `pyproject.toml`, les refaire avec
  [uv](https://docs.astral.sh/uv/) :
  ```
  uv pip compile pyproject.toml --extra synthese --universal --python-version 3.11 \
    --generate-hashes -o requirements.lock
  uv pip compile --group pyproject.toml:test -c requirements.lock --universal \
    --python-version 3.11 --generate-hashes -o requirements-test.lock
  ```

### Une autre voix

Les voix de Piper sont listées sur
[huggingface.co/rhasspy/piper-voices](https://huggingface.co/rhasspy/piper-voices) (chacune avec
sa fiche `MODEL_CARD` et la licence de son jeu de données). Pour en prendre une autre : déposer
son `.onnx` et son `.onnx.json` dans un dossier `voix/`, l'ajouter aux volumes
(`./voix:/voix-locales:ro`) et régler `NABZ_VOIX_VOIX=/voix-locales/<nom>.onnx` dans
`environment` de `compose.yaml`.

## Enrôler un lapin

1. Créer un code à usage unique, valable 24 h :
   ```
   docker exec nabz-voix nabz-voix code --nom "Lapin de Léa"
   ```
2. Sur le lapin, ligne **Messages** de la page Services : l'adresse du serveur, le code, puis
   **Enrôler**.
3. Le lapin reçoit son jeton (256 bits). Le serveur n'en garde que l'empreinte SHA-256, comme
   pour le code. Le code est alors consommé.

Révoquer un lapin (perdu, donné…) : `docker exec nabz-voix nabz-voix revoquer <id>` ; liste :
`nabz-voix lapins`. Après 5 codes erronés en 15 minutes, une adresse IP est bloquée (429).

## Envoyer un message

```
docker exec nabz-voix nabz-voix dire "Coucou ! Bonne nuit, à demain !"        # tous les lapins
docker exec nabz-voix nabz-voix dire --lapin 2 --ton enjoue "Bon anniversaire Léa !"
docker exec nabz-voix nabz-voix messages                                       # état de la file
```

300 caractères au plus. États : `attente`, `synthese`, `pret`, `erreur`. Les messages sont
supprimés après 7 jours, remis ou non (`config.yaml`).

## La sonnette

Sans rien de plus, un lapin relève ses messages à intervalle régulier (chaque minute par
défaut). Avec la **sonnette**, le serveur le prévient dès qu'un message ou une annonce pour lui
est prêt, et le lapin le relève aussitôt : un message est dit quelques secondes après sa
préparation, et un texte long que le lapin fait dire n'attend plus le relevé suivant.

Elle passe par des relais [Nostr](https://nostr.com/) : le serveur y publie, pour chaque lapin
concerné, un événement éphémère (kind 20936) **vide**, signé par la clé du serveur et adressé à
la clé publique du lapin (étiquette `p`). Le lapin, abonné à ces événements, ne croit rien
d'autre que ce qu'il relève ensuite avec son jeton : un faux coup de sonnette ne fait qu'un
relevé de plus. Les lapins la prennent seuls : au démarrage puis chaque jour, ils donnent leur
clé (`PUT /api/v1/nostr`) et reçoivent celle du serveur et ses relais. Un lapin plus ancien, ou
un serveur sans sonnette, s'en passe : le relevé régulier reste le secours.

Depuis nabz 1.15, tant que la sonnette marche, le lapin espace cette relève de secours (une fois
toutes les 15 minutes au plus souvent, au lieu de chaque minute par défaut) : moins de requêtes
pour le serveur, mais un coup de sonnette perdu coûte alors jusqu'à 15 minutes. Le lapin relève
aussi à chaque connexion à un relais de la sonnette, et revient à son intervalle dès qu'une
relève trouve un message qu'aucun coup de sonnette n'a annoncé : un relais que le serveur ne
joint plus se rattrape seul. Rien ne change côté serveur, ni dans l'événement : il reste vide
(rien à chiffrer : il ne dit que « va voir », sans identifiant de message ni texte), et un
lapin 1.14 continue de l'entendre.

Pour l'activer, deux relais au plus dans `config.yaml` :

```
nostr:
  relais: [wss://relais.example.org]
```

puis `docker compose up -d`. Un relais en `ws://` (non chiffré) n'est accepté que s'il est à la
maison (un nom sans point, en `.local`, `.lan`, `.home.arpa` ou `.internal`, une adresse IPv4
privée) : c'est la règle du lapin, qui n'en écouterait pas d'autre.

Au premier lancement, le serveur fait sa clé secrète Nostr dans `data/nostr.key` (0600, écrite
d'un coup : un arrêt brutal ne laisse pas de fichier à moitié écrit). Un autre fichier se règle
avec `nostr.fichier_cle` (ou `NABZ_VOIX_FICHIER_CLE_NOSTR`) : c'est un chemin, jamais la clé
elle-même (une valeur qui ressemble à une clé est refusée). Le serveur ne démarre pas si ce
fichier est lisible ou modifiable par d'autres que son propriétaire (`chmod 600`). Un relais
privé peut n'accepter que les événements de cette clé (sa clé publique est dans la réponse de
`PUT /api/v1/nostr`) ; un refus du relais est noté en avertissement dans le journal.

Chaque lapin actif a sa propre clé Nostr : un lapin ne peut pas donner celle d'un autre (409).
Un lapin révoqué libère la sienne.

Ce que voient les relais : la clé du serveur, la clé de chaque lapin prévenu et l'heure de
chaque coup de sonnette (jamais le texte ni l'expéditeur). La clé Nostr du lapin est celle de sa
[Garenne](../docs/garenne.md) : le serveur et ses relais peuvent rapprocher les deux.

La publication se fait dans un fil à part (une connexion par événement et par relais, 10 s au
plus chacune) : elle ne retarde jamais la synthèse, et un relais injoignable n'est qu'une ligne
du journal. Un lapin qui attend déjà son coup de sonnette dans la file n'y est pas remis : un
seul suffit pour tout ce qui est prêt.

## Code

`src/nabz_voix/` : `base.py` (SQLite), `securite.py` (codes et jetons), `synthese.py` (Piper et
fil de synthèse), `nostr.py` (sonnette), `api.py` (FastAPI), `cli.py` (commandes click),
`config.py` (omegaconf).
Lint : `ruff check` et `ruff format`. Licence : GPL-3.0 ou ultérieure, comme le reste du dépôt.
