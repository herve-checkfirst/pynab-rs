**English** · [Français](../../dev/ecrire-un-service.md)

# Writing a service

A nabz service, end to end, on the simplest real example: the **Magic 8 Ball** (`nab8balld`).
You hold the button, ask a question, release it: the rabbit answers at random. Its card in the
interface has a single switch. Paths are those of the `nabz-rs/` folder.

A service is four pieces:

1. its **settings in the database** (a table, created by a migration);
2. its **code in nabz**, which reads these settings and talks to nabd-rs;
3. its **card in the interface** (nabweb-rs), which writes these settings;
4. its **texts** in English and French, its **sounds**, its **documentation**, its **tests**.

[Back to contents](README.md)

## 1. The settings in the database

Each service has its settings table, `<service>_config`, with a single row (`id = 1`). The Magic
8 Ball's comes from Django (`nabweb-rs/migrations/0001_django.sql`): one `enabled` column. Its
default and its row are set by `0007_settings.sql`:

```sql
ALTER TABLE nab8balld_config ALTER COLUMN enabled SET DEFAULT true;
INSERT INTO nab8balld_config (id) VALUES (1) ON CONFLICT (id) DO NOTHING;
```

For a **new** service, a new migration:

- a file `nabweb-rs/migrations/000N_<name>.sql`, with the next number, holding its tables, their
  defaults, their bounds (`CHECK`) and the settings row. Model: `0005_presence.sql`
  (`nabpresenced_config`, `id integer PRIMARY KEY CHECK (id = 1)`, then
  `INSERT INTO nabpresenced_config (id) VALUES (1);`);
- its entry in `MIGRATIONS`, in `nabweb-rs/src/migrate.rs`;
- no `BEGIN` nor `COMMIT` in the file: `migrate` runs everything in a single transaction (a test
  checks it);
- **a released migration never changes again**, and the schema stays readable by the previous
  version: the rollback of an upgrade does not undo migrations;
- `nabweb-rs/test-web.sh` knows the list of migrations ("Migrations applied: …") and of the
  tables of nabz: add the new ones there.

`nabweb-rs migrate` applies the migrations (installation and upgrade run it);
`nabweb-rs migrate --check` says what it would do.

## 2. The code in nabz

The Magic 8 Ball is in `src/services/interactive.rs`. What it does fits in three parts:

- **A pure state machine**, `EightBall::handle(event, now)`: an event from nabd-rs (button,
  voice command `nab8balld/8ball`, NFC tag of the `nab8balld` application) gives a list of
  actions (packets to send, back to listening). No input or output: it is tested alone.
- **The loop**, `eightball(db, reload)`: its own connection to nabd-rs (`on_own_connection`, for
  the interactive mode), its subscriptions (`button` only if the service is enabled,
  `asr/nab8balld`, `rfid/nab8balld`), reading `enabled` from `nab8balld_config`, and waiting for
  an event, a deadline or a reload.
- **The reload**: `reload` is a `watch::Receiver<()>`. When nabweb-rs saves the card, it sends
  SIGUSR1 to nabz, which tells every service; the Magic 8 Ball then reads `enabled` again and
  changes its subscriptions.

The service is started in `start_services`, `src/main.rs`:

```rust
start("magic 8 ball", |s| {
    Box::pin(services::interactive::eightball(s.db, s.reload))
});
```

`services::supervise` starts it again if it fails, without touching the others. A service has
at hand the database (`s.db`), the main connection to nabd-rs (`s.nabd`), the rabbit's state
(`s.state`), the reload (`s.reload`) and the Nostr hub (`s.nostr`, see
[Nostr in nabz](../nostr.md)). The nabd-rs protocol is described in
[PROTOCOL.en.md](../../../PROTOCOL.en.md).

If the service writes files, its folder goes to three places, compared by a test:
`ReadWritePaths` of `nabz.service`, the creation of the folders at the end of
`paquet/installer-paquet.sh`, and `WRITTEN_FOLDERS` of `nabzctl/src/archive.rs` (the backup).

## 3. The card in the interface

On the nabweb-rs side, four files:

| File | What it holds |
|---|---|
| `nabweb-rs/src/pages/eightball.rs` | `load` (reads the row, creates it if missing: `db::singleton`), `settings` (GET, the card), `save` (POST: checks the form, writes, then `app.privileged.reload("nab8balld")`, the SIGUSR1). |
| `nabweb-rs/templates/nab8balld/settings.html` | The card: `<details class="service" id="nab8balld" data-card="/nab8balld/settings">`, the switch `data-bool data-autosave`, the `csrfmiddlewaretoken` token. |
| `nabweb-rs/src/app.rs` | The routes: `.route("/nab8balld/settings", get(eightball::settings).post(eightball::save))`. |
| `nabweb-rs/src/services.rs` | Its place in the pages: `service("nab8balld", "Magic 8 Ball", Place::Services(Category::Fun), Some("Magic 8 Ball"))` (the last one: its name in the NFC tags page, if it has tags). |

An invalid value is refused without writing anything (400, like `enabled: missing`). The
`places_of_the_cards` test of `services.rs` lists the cards of each page: add the new one.

## 4. The texts, the sounds, the documentation

- **The texts** are written in English in the template, with `lang.t("…")` (`lang.t_html` if
  they hold HTML; a test checks it). Their French translation goes into
  `nabweb-rs/locale/nabweb-rs/fr_FR/LC_MESSAGES/nabweb-rs.po`:

  ```po
  msgid "Answers a question asked aloud"
  msgstr "Répond à une question posée à voix haute"
  ```

  `build.rs` embeds it at compile time. A text without translation shows in English. The
  catalogs that came from Django (`locale/<service>/…/django.po`) stay as they are.
- **The sounds** go into `donnees/<service>/sounds/…` (one language per folder, `fr_FR/…`), the
  choreographies into `donnees/<service>/choreographies/`. A sound added later must also be
  listed in `paquet/sons-paquet.txt`: otherwise an already installed rabbit never gets it (the
  upgrade does not install the data archive). The generated sounds and their licences:
  [The added sounds](../sons.md).
- **The documentation**: a page `docs/<service>.md` and its translation `docs/en/<service>.md`,
  aligned, a row in the table of [docs/en/README.md](../README.md), and the release notes.

## 5. The tests

| What | Where, how |
|---|---|
| The state machine | `#[test]` in the module, without a database: `ball.handle(voice("nab8balld/8ball"), now)` must send the answer. |
| The card | `TestApp::with_database` (`nabweb-rs/src/app.rs`): GET of the card, POST that changes `enabled`, POST without the field refused (`card` test of `eightball.rs`). |
| What needs PostgreSQL | Marked `#[ignore = "needs PostgreSQL: test-web.sh"]`; in nabz, `postgres` in its name (this is how `test-web.sh` picks them). |
| The schema | `nabweb-rs/test-web.sh`: `migrate` on an empty database and on the reference database of a pynab rabbit, on PostgreSQL 17, 15 and 13. |

`cargo test --workspace` skips the tests marked `#[ignore]`; `docker compose run --rm tests`
([Docker environment](environnement.md)) or `nabweb-rs/test-web.sh` run them. Before proposing
the change, the full [battery](batterie.md).

## To finish

Try the card in the [Docker environment](environnement.md) (`docker compose up` in
`nabz-rs/dev/`), then on a rabbit: the card saves, nabz reads its settings again (`journalctl -u nabz`: "reloading
settings"), the service does what it should.
