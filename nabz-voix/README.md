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
- Tests, dans le conteneur : `docker exec nabz-voix python -m pytest -q /app/tests`.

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
2. Sur le lapin, carte **Messages** de la page Services : l'adresse du serveur, le code, puis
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

## Code

`src/nabz_voix/` : `base.py` (SQLite), `securite.py` (codes et jetons), `synthese.py` (Piper et
fil de synthèse), `api.py` (FastAPI), `cli.py` (commandes click), `config.py` (omegaconf).
Lint : `ruff check` et `ruff format`. Licence : GPL-3.0 ou ultérieure, comme le reste du dépôt.
