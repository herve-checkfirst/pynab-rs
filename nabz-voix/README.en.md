**English** · [Français](README.md)

# nabz-voix: the Nabaztag message server

The message server for the nabz Messages service (see [docs/en/messages.md](../docs/en/messages.md)):
it receives texts, turns them into speech with [Piper](https://github.com/OHF-Voice/piper1-gpl)
(local speech synthesis, on CPU), and keeps them until the recipient rabbit comes to fetch
them. It also prepares the wish of [Birthdays](../docs/en/anniversaires.md).

Vocabulary: a **message** (`message`) is written for one or more rabbits and is **delivered**
(`remis`) to them; an **announcement** (`annonce`) is a text a rabbit has spoken for itself
alone (birthday wish); **enrolment** (`enrolement`) exchanges a one-time code for a rabbit's
**token** (`jeton`); a **fingerprint** (`empreinte`) is a SHA-256 hash (the database never
keeps a code or a token in clear).

The server keeps a **message queue per rabbit**. Each rabbit comes to fetch its messages,
downloads them as mp3, speaks them, then confirms delivery. The rabbit polls the server: it
also works at someone else's home, without opening anything there.

The default voice is **siwis** (French, medium quality, 63 MB), included in the Docker image.
On a modest desktop CPU, the voice loads in under a second and a 5 s sentence is computed in
under a second.

## Two APIs, two ports

| Port | Use | Access |
| --- | --- | --- |
| 8080 | **Public** API for the rabbits | Internet, behind an HTTPS reverse proxy; rabbit token |
| 8081 | **Administration** API | 127.0.0.1 (or a private Docker network) only; administration token |

Public API (`/api/v1`; no `/docs` page, nothing is described to visitors):

| Route | Use |
| --- | --- |
| `GET /sante` | `{"ok": true}`, or 503 if the synthesis thread is not working (missing voice…) |
| `POST /enrolement` `{"code": "NABZ-…", "nom": "Lapin de Léa"}` | exchanges a code for the rabbit's token (once only) |
| `GET /messages` | messages ready and not yet delivered to this rabbit: `id`, `texte`, `cree_le`, `duree_s`, `ton`, `de` (author rabbit, or null), `audio` |
| `GET /messages/{id}/audio` | the mp3 (only for a message addressed to this rabbit) |
| `POST /messages/{id}/remis` | confirms delivery |
| `GET /lapins` | active rabbits (number and name), to choose a recipient |
| `POST /messages` `{"texte": "…", "lapins": [1, 2], "ton": "enjoue"}` | the rabbit writes to other rabbits (without `lapins`: all) |
| `POST /annonces` `{"texte": "…", "ton": "calme"}` | the rabbit has a text synthesised for itself alone (birthday wish); never delivered as a message |
| `GET /annonces/{id}` | status of the announcement (`attente`, `synthese`, `pret`, `erreur`), `ton`, and `audio` link when it is ready |
| `GET /annonces/{id}/audio` | the mp3 (only for the rabbit that requested it) |
| `PUT /nostr` `{"cle": "<hex>"}` | the [doorbell](#the-doorbell): the rabbit gives its Nostr public key, the server returns its own and its relays `{"cle": "<hex>", "relais": ["wss://…"]}`; 404 without a doorbell, 409 if another active rabbit already gave this key |

A rabbit's messages and announcements count together towards the `envoi.max_par_heure` and
`envoi.max_par_jour` limits (429 beyond them). A request body of more than 16 KB is refused
(413). Message numbers are never reused, even after a purge.

Administration API (`/admin`, header `Authorization: Bearer <NABZ_VOIX_JETON_ADMIN>`,
documentation at `http://127.0.0.1:8081/docs`): `POST /codes`, `GET /lapins`
(→ `{"lapins": […]}`), `POST /lapins/{id}/revoquer`, `POST /messages`
`{"texte": "…", "lapins": [1, 2], "ton": "calme"}` (without `lapins`: all), `GET /messages`
(→ `{"messages": […]}`, with each one's `ton`).

## The tone of a message

A message or an announcement can carry a **tone**: optional field `ton` of the requests
`POST /api/v1/messages`, `POST /api/v1/annonces` and `POST /admin/messages`. Without this
field, the tone is `normal`; any value other than the three below is refused (422,
`detail[0].loc` = `["body", "ton"]`). The tone sets the Piper synthesis (section `tons` of
`config.yaml`; a configuration without this section takes these values):

| `ton` | `length_scale` | `noise_scale` | `noise_w_scale` | |
| --- | --- | --- | --- | --- |
| `normal` | 1.0 | 0.667 | 0.8 | default (Piper's usual values) |
| `enjoue` | 0.9 | 0.8 | 0.9 | faster and more varied (cheerful) |
| `calme` | 1.15 | 0.5 | 0.6 | slower and more even (calm) |

`length_scale` sets the duration (larger: slower); `noise_scale` and `noise_w_scale`, the
variations in timbre and rhythm.

## Installation

You need Docker with Compose, and a domain name over HTTPS pointing to port 8080 (Caddy,
Traefik, nginx…). From this folder:

```
mkdir -p data secrets
echo "NABZ_VOIX_JETON_ADMIN=$(openssl rand -hex 24)" > secrets/voix.env
chmod 600 secrets/voix.env
docker compose build --build-arg UID=$(id -u)
docker compose up -d
docker compose logs --tail 30 voix
```

- `data/`: SQLite database and mp3 files, owned by the user who built the image (`UID`).
- `secrets/voix.env`: the administration token (at least 32 characters), kept out of Git.
- `config.yaml`: settings (omegaconf), see the comments. Behind a reverse proxy, put its
  network in `public.reseaux_proxy`: otherwise, the block after 5 wrong codes would target the
  proxy itself, and therefore all the rabbits.
- The proxy must limit the request body size (16 KB is enough: the rabbits only send small
  JSON); the application also refuses beyond that.
- Tests: the `test` image, apart from the service's (the test tools are not in the production
  image):
  ```
  docker build --target test -t nabz-voix:test .
  docker run --rm --network none nabz-voix:test
  ```
- Dependencies: all locked with their hashes in `requirements.lock` (service) and
  `requirements-test.lock` (tests), installed with `pip --require-hashes`. After a change of the
  versions in `pyproject.toml`, make them again with [uv](https://docs.astral.sh/uv/):
  ```
  uv pip compile pyproject.toml --extra synthese --universal --python-version 3.11 \
    --generate-hashes -o requirements.lock
  uv pip compile --group pyproject.toml:test -c requirements.lock --universal \
    --python-version 3.11 --generate-hashes -o requirements-test.lock
  ```

### Another voice

Piper voices are listed at
[huggingface.co/rhasspy/piper-voices](https://huggingface.co/rhasspy/piper-voices) (each with
its `MODEL_CARD` and the licence of its dataset). To use another one: put its `.onnx` and its
`.onnx.json` in a `voix/` folder, add it to the volumes (`./voix:/voix-locales:ro`) and set
`NABZ_VOIX_VOIX=/voix-locales/<nom>.onnx` in the `environment` of `compose.yaml`.

## Enrolling a rabbit

1. Create a one-time code, valid for 24 h:
   ```
   docker exec nabz-voix nabz-voix code --nom "Lapin de Léa"
   ```
2. On the rabbit, **Messages** row of the Services page: the server address, the code, then
   **Enrol**.
3. The rabbit receives its token (256 bits). The server only keeps its SHA-256 fingerprint, as
   for the code. The code is then consumed.

Revoking a rabbit (lost, given away…): `docker exec nabz-voix nabz-voix revoquer <id>`; list:
`nabz-voix lapins`. After 5 wrong codes within 15 minutes, an IP address is blocked (429).

## Sending a message

```
docker exec nabz-voix nabz-voix dire "Coucou ! Bonne nuit, à demain !"        # all rabbits
docker exec nabz-voix nabz-voix dire --lapin 2 --ton enjoue "Bon anniversaire Léa !"
docker exec nabz-voix nabz-voix messages                                       # queue status
```

300 characters at most. States: `attente`, `synthese`, `pret`, `erreur`. Messages are deleted
after 7 days, delivered or not (`config.yaml`).

## The doorbell

With nothing more, a rabbit polls its messages at a regular interval (every minute by default).
With the **doorbell** (`sonnette`), the server tells it as soon as a message or an announcement
for it is ready, and the rabbit polls at once: a message is said a few seconds after it is
prepared, and a long text the rabbit has said no longer waits for the next poll.

It goes through [Nostr](https://nostr.com/) relays: for each rabbit concerned, the server
publishes there an **empty** ephemeral event (kind 20936), signed by the server's key and
addressed to the rabbit's public key (`p` tag). The rabbit, subscribed to these events, believes
nothing but what it then polls with its token: a fake ring only causes one more poll. The
rabbits take it up by themselves: at start-up and then every day, they give their key
(`PUT /api/v1/nostr`) and receive the server's key and its relays. An older rabbit, or a server
without a doorbell, does without: the regular poll remains the fallback.

Since nabz 1.15, while the doorbell works, the rabbit spaces out this fallback poll (once every
15 minutes at most often, instead of every minute by default): fewer requests for the server,
but a lost ring then costs up to 15 minutes. The rabbit also polls at each connection to a relay
of the doorbell, and goes back to its interval as soon as a poll finds a message no ring
announced: a relay the server no longer reaches catches up by itself. Nothing changes on the
server, nor in the event: it stays empty (nothing to encrypt: it only says "go and look", with
no message id nor text), and a 1.14 rabbit still hears it.

To enable it, at most two relays in `config.yaml`:

```
nostr:
  relais: [wss://relay.example.org]
```

then `docker compose up -d`. A relay in `ws://` (unencrypted) is accepted only at home (a name
without a dot, in `.local`, `.lan`, `.home.arpa` or `.internal`, a private IPv4 address): that is
the rule of the rabbit, which would listen to no other.

At the first start, the server makes its secret Nostr key in `data/nostr.key` (0600, written in
one go: a crash leaves no half-written file). Another file is set with `nostr.fichier_cle` (or
`NABZ_VOIX_FICHIER_CLE_NOSTR`): a path, never the key itself (a value that looks like a key is
refused). The server does not start if others than its owner can read or write this
file (`chmod 600`). A private relay may accept only the events of this key (its public key is in
the answer of `PUT /api/v1/nostr`); a refusal of the relay is logged as a warning.

Each active rabbit has its own Nostr key: a rabbit cannot give another one's (409). A revoked
rabbit frees its own.

What the relays see: the server's key, the key of each rabbit told and the time of each ring
(never the text nor the sender). The rabbit's Nostr key is the one of its
[Warren](../docs/en/garenne.md): the server and its relays can link the two.

Publishing runs in a thread of its own (one connection per event and per relay, 10 s at most
each): it never delays the synthesis, and an unreachable relay is only a line in the log. A
rabbit already waiting for its ring in the queue is not queued again: one is enough for
everything ready.

## Code

`src/nabz_voix/`: `base.py` (SQLite), `securite.py` (codes and tokens), `synthese.py` (Piper
and synthesis thread), `nostr.py` (doorbell), `api.py` (FastAPI), `cli.py` (click commands),
`config.py` (omegaconf).
Lint: `ruff check` and `ruff format`. Licence: GPL-3.0 or later, like the rest of the
repository.
