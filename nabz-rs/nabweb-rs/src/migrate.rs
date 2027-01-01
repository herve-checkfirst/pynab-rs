//! `nabweb-rs migrate`: the schema of the database belongs to nabweb-rs.
//!
//! The migrations are SQL files embedded in the binary (`migrations/`),
//! applied in order and recorded in our own table, `nabz_migrations`. One
//! run is a single transaction, all or nothing: the migrations it applies
//! and their records are committed together, or none of them. A migration
//! file must not hold its own `BEGIN` or `COMMIT` (a test checks it). The
//! first migration, `0001_django.sql`, is the schema that pynab's Django
//! migrations created, dumped once before Django left the repository.
//! `reference-pynab.sql` is a frozen snapshot of the database they created
//! on a rabbit, which `test-web.sh` has `nabweb-rs migrate` adopt.
//!
//! An existing database (a rabbit installed with Django) is adopted: when
//! `nabz_migrations` does not exist yet (or is empty) and
//! `django_migrations` holds every migration of `django_migrations.txt`,
//! the first migration is recorded as applied without running it, then the
//! next ones are applied, in the same transaction. A database missing some
//! of them is refused: Django's own migrations must be applied first. The
//! `django_*` and `auth_*` tables stay.
//!
//! Each recorded migration must have, under its number, the name of the
//! file of the same number: a database whose record differs (the same
//! number for another migration) is refused before anything is changed,
//! rather than said up to date.
//!
//! `nabweb-rs migrate --check` says what would be done, and refuses the
//! same way (nabz-upgrade asks the new version before installing it). It
//! runs the migrations in a transaction rolled back at the end: nothing is
//! changed, but their locks are taken meanwhile (a table a service is
//! using makes it wait, 30 s at most).
//!
//! Exit codes of `migrate` and `migrate --check`: 0 done (or nothing to
//! do), [`REFUSED`] (3) this database is refused ([`Refusal`]: it would be
//! the same tomorrow), 1 any other error (PostgreSQL out of reach, a lock
//! waited for too long…: worth trying again later).
//!
//! Django's migrations insert no data; the settings rows (`id = 1`) are
//! created by `0007_settings.sql`, which holds their defaults (and again
//! by the cards, `db::singleton`, if one was deleted).

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result};
use tokio_postgres::{Client, GenericClient};

/// A migration: its number (order), name, and SQL.
#[derive(Debug, PartialEq, Eq)]
pub struct Migration {
    pub version: i32,
    pub name: &'static str,
    pub sql: &'static str,
}

/// Every migration, in order; a new one gets the next number, and is never
/// changed once released.
pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "django",
        sql: include_str!("../migrations/0001_django.sql"),
    },
    // The card MQTT (Home Assistant), new in nabz.
    Migration {
        version: 2,
        name: "mqtt",
        sql: include_str!("../migrations/0002_mqtt.sql"),
    },
    // The bookmarks of the interactive books (pynab #121).
    Migration {
        version: 3,
        name: "bookmarks",
        sql: include_str!("../migrations/0003_bookmarks.sql"),
    },
    // The podcasts (pynab #22).
    Migration {
        version: 4,
        name: "podcasts",
        sql: include_str!("../migrations/0004_podcasts.sql"),
    },
    // Welcome home (presence by Bluetooth), new in nabz.
    Migration {
        version: 5,
        name: "presence",
        sql: include_str!("../migrations/0005_presence.sql"),
    },
    // The warren (families of rabbits through Nostr), new in nabz.
    Migration {
        version: 6,
        name: "warren",
        sql: include_str!("../migrations/0006_warren.sql"),
    },
    // The settings row of every service and its defaults (pynab's models,
    // or nabz's for its own services): nabz finds them on a new database.
    Migration {
        version: 7,
        name: "settings",
        sql: include_str!("../migrations/0007_settings.sql"),
    },
    // The people of the warren row: who may restart and shut down the
    // rabbit, how each writes (new in 1.7).
    Migration {
        version: 8,
        name: "people",
        sql: include_str!("../migrations/0008_people.sql"),
    },
    // The voices prepared in advance: the scheduled messages, the phrases
    // of Welcome home (new in 1.8).
    Migration {
        version: 9,
        name: "voices",
        sql: include_str!("../migrations/0009_voices.sql"),
    },
    // The colour of the heartbeat, the bottom LED at rest (new in 1.9.1).
    Migration {
        version: 10,
        name: "heartbeat",
        sql: include_str!("../migrations/0010_heartbeat.sql"),
    },
    // « What's this song? »: its settings and the songs recognised (new in
    // 1.10.0).
    Migration {
        version: 11,
        name: "songs",
        sql: include_str!("../migrations/0011_songs.sql"),
    },
    // The radios, a list of their own, from the radios of the NFC tags (new
    // in 1.10.1).
    Migration {
        version: 12,
        name: "radios",
        sql: include_str!("../migrations/0012_radios.sql"),
    },
    // The actions of the gestures of the accelerometer (new in 1.12).
    Migration {
        version: 13,
        name: "gestures",
        sql: include_str!("../migrations/0013_gestures.sql"),
    },
    // The settings of the room and its history (new in 1.12).
    Migration {
        version: 14,
        name: "climate",
        sql: include_str!("../migrations/0014_climate.sql"),
    },
    // The audio books of LibriVox: the catalogue, the library, its
    // chapters (new in 1.13).
    Migration {
        version: 15,
        name: "librivox",
        sql: include_str!("../migrations/0015_librivox.sql"),
    },
    // How the gestures are recognised: their sensitivity, left and right
    // swapped (new in 1.14).
    Migration {
        version: 16,
        name: "gesture_tuning",
        sql: include_str!("../migrations/0016_gesture_tuning.sql"),
    },
    // The steady temperature of the board in the history of the room: the
    // heat of the rabbit set aside (new in 1.14).
    Migration {
        version: 17,
        name: "climate_steady",
        sql: include_str!("../migrations/0017_climate_steady.sql"),
    },
    // The alerts to the people of the warren and the remote help, on Nostr
    // (new in 1.15).
    Migration {
        version: 18,
        name: "nostr_help",
        sql: include_str!("../migrations/0018_nostr_help.sql"),
    },
    // The automations, both ways: the webhook of the events, the HTTP
    // address of the commands (new in 1.15).
    Migration {
        version: 19,
        name: "automations",
        sql: include_str!("../migrations/0019_automations.sql"),
    },
    // The favourite radios, and the directory of the radios of the world
    // copied by nabz (new in 1.16).
    Migration {
        version: 20,
        name: "radio_directory",
        sql: include_str!("../migrations/0020_radio_directory.sql"),
    },
    // Sharing a tag in the warren: what the members offer, and the button
    // of the NFC tags page (new in 1.16).
    Migration {
        version: 21,
        name: "tag_offers",
        sql: include_str!("../migrations/0021_tag_offers.sql"),
    },
    // The marriage in the warren: the roles in the family, its name, the
    // records received, the lineage, the crushes (new in 1.17).
    Migration {
        version: 22,
        name: "kin",
        sql: include_str!("../migrations/0022_kin.sql"),
    },
    Migration {
        version: 23,
        name: "chime",
        sql: include_str!("../migrations/0023_chime.sql"),
    },
    // The last send of the automations, and the button that sends a test
    // (new in 1.19).
    Migration {
        version: 24,
        name: "automations_sent",
        sql: include_str!("../migrations/0024_automations_sent.sql"),
    },
    // The remote help sends the last errors of the rabbit: one more
    // action in nabwarrend_help (new in 1.19).
    Migration {
        version: 25,
        name: "remote_journal",
        sql: include_str!("../migrations/0025_remote_journal.sql"),
    },
    // The messages received removed from the list of the card, their
    // rows kept for nabz (new in 1.19).
    Migration {
        version: 26,
        name: "messages_removed",
        sql: include_str!("../migrations/0026_messages_removed.sql"),
    },
    // The International Rabbit Day: on or off, its message (new in 1.20).
    Migration {
        version: 27,
        name: "rabbit_day",
        sql: include_str!("../migrations/0027_rabbit_day.sql"),
    },
    // The count of the rabbits: the answer of the owner, asked once (new
    // in 1.20).
    Migration {
        version: 28,
        name: "census",
        sql: include_str!("../migrations/0028_census.sql"),
    },
    // No default town: a new rabbit asks nothing of Météo-France nor of
    // api.waqi.info before its town is chosen (new in 1.21).
    Migration {
        version: 29,
        name: "no_default_town",
        sql: include_str!("../migrations/0029_no_default_town.sql"),
    },
    // The Rabbit Day greeted once a day, even after a restart (new in
    // 1.22).
    Migration {
        version: 30,
        name: "rabbit_day_greeted",
        sql: include_str!("../migrations/0030_rabbit_day_greeted.sql"),
    },
    // The messages said as soon as their voice is ready (new in 1.23).
    Migration {
        version: 31,
        name: "scheduled_as_ready",
        sql: include_str!("../migrations/0031_scheduled_as_ready.sql"),
    },
    // The rain within the hour announced: aloud, and written to the
    // Telegram accounts that ask for it (new in 1.24).
    Migration {
        version: 32,
        name: "rain_within_the_hour",
        sql: include_str!("../migrations/0032_rain_within_the_hour.sql"),
    },
    // The exquisite corpses: the row, the names of the family, the sentences
    // drawn in advance and their voices (new in 1.25).
    Migration {
        version: 33,
        name: "exquisite_corpses",
        sql: include_str!("../migrations/0033_exquisite_corpses.sql"),
    },
];

/// Exit code of `migrate` (and `--check`) for a refused database.
pub const REFUSED: i32 = 3;

/// A database this nabweb-rs refuses to migrate: nothing is changed, and
/// trying again will not help.
#[derive(Debug)]
pub struct Refusal(String);

impl std::fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for Refusal {}

/// The exit code of `migrate` for `error`: [`REFUSED`] for a refused
/// database, 1 for any other error.
pub fn exit_code(error: &anyhow::Error) -> i32 {
    if error.is::<Refusal>() { REFUSED } else { 1 }
}

/// The Django migrations that the first migration stands for: "app name"
/// lines.
const DJANGO_MIGRATIONS: &str = include_str!("../migrations/django_migrations.txt");

/// Our table of applied migrations.
const TRACKING_TABLE: &str = "CREATE TABLE IF NOT EXISTS nabz_migrations (\
     version integer PRIMARY KEY, \
     name text NOT NULL, \
     applied_at timestamp with time zone NOT NULL DEFAULT now(), \
     adopted boolean NOT NULL DEFAULT false)";

/// Key of the advisory lock that serializes two `migrate` at once.
const LOCK_KEY: i64 = 0x6e61_627a; // "nabz"

/// How long `migrate` waits for a lock (the advisory lock, or a table that
/// a service is using) before giving up, rather than hanging an upgrade.
const LOCK_TIMEOUT: &str = "SET LOCAL lock_timeout = '30s'";

/// What the database holds before `migrate`.
#[derive(Debug, Default)]
pub struct State {
    /// Versions recorded in `nabz_migrations`, with their names (None: no
    /// such table).
    pub applied: Option<BTreeMap<i32, String>>,
    /// Rows of `django_migrations` (None: no such table).
    pub django: Option<BTreeSet<(String, String)>>,
    /// Tables of the `public` schema.
    pub tables: BTreeSet<String>,
}

/// What `migrate` does.
#[derive(Debug, PartialEq, Eq)]
pub enum Plan<'m> {
    /// Records `adopted`, the first migration, as applied (a database made
    /// by Django), then applies `then`. `extra`: Django migrations the
    /// first migration does not know.
    Adopt {
        adopted: &'m Migration,
        then: Vec<&'m Migration>,
        extra: Vec<String>,
    },
    /// Applies these migrations, in order.
    Apply(Vec<&'m Migration>),
}

/// The Django migrations the first migration stands for.
pub fn expected_django() -> Result<BTreeSet<(String, String)>> {
    DJANGO_MIGRATIONS
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let (app, name) = line
                .split_once(' ')
                .with_context(|| format!("django_migrations.txt: {line:?}"))?;
            Ok((app.to_owned(), name.to_owned()))
        })
        .collect()
}

/// The migrations not recorded in `applied`, in order.
pub fn pending<'m>(migrations: &'m [Migration], applied: &BTreeSet<i32>) -> Vec<&'m Migration> {
    migrations
        .iter()
        .filter(|migration| !applied.contains(&migration.version))
        .collect()
}

/// The recorded migrations whose number is, in `migrations`, another
/// migration: `0006 (recorded: "settings", this nabweb-rs: "warren")`.
fn mismatches(migrations: &[Migration], applied: &BTreeMap<i32, String>) -> Vec<String> {
    applied
        .iter()
        .filter_map(|(version, name)| {
            let known = migrations
                .iter()
                .find(|migration| migration.version == *version)?;
            (known.name != name).then(|| {
                format!(
                    "{version:04} (recorded: {name:?}, this nabweb-rs: {:?})",
                    known.name
                )
            })
        })
        .collect()
}

/// What `migrate` does with a tracked database: a refusal if a number
/// holds another migration, else the migrations not recorded.
fn plan_tracked<'m>(
    applied: &BTreeMap<i32, String>,
    migrations: &'m [Migration],
) -> Result<Plan<'m>, Refusal> {
    let mismatched = mismatches(migrations, applied);
    if !mismatched.is_empty() {
        return Err(Refusal(format!(
            "nabz_migrations records other migrations under these numbers: {}. This \
             nabweb-rs does not know this database (a version made elsewhere?): nothing \
             was changed",
            mismatched.join(", ")
        )));
    }
    Ok(Plan::Apply(pending(
        migrations,
        &applied.keys().copied().collect(),
    )))
}

/// Versions recorded in `applied` that `migrations` does not know: a
/// database migrated by a newer nabweb-rs (an upgrade gone back).
pub fn unknown_versions(migrations: &[Migration], applied: &BTreeSet<i32>) -> Vec<i32> {
    applied
        .iter()
        .copied()
        .filter(|version| {
            !migrations
                .iter()
                .any(|migration| migration.version == *version)
        })
        .collect()
}

/// The decision, from the state of the database (pure: tested without one,
/// with migrations of its own).
pub fn plan<'m>(
    state: &State,
    expected: &BTreeSet<(String, String)>,
    migrations: &'m [Migration],
) -> Result<Plan<'m>, Refusal> {
    // An empty nabz_migrations says nothing: the database is judged by
    // its tables, as if it did not exist.
    if let Some(applied) = state.applied.as_ref().filter(|applied| !applied.is_empty()) {
        return plan_tracked(applied, migrations);
    }
    if let Some(django) = &state.django {
        let missing: Vec<String> = expected
            .difference(django)
            .map(|(app, name)| format!("{app}.{name}"))
            .collect();
        if !missing.is_empty() {
            return Err(Refusal(format!(
                "a database made by Django, whose Django migrations are not all applied \
                 ({} missing: {}): run Django's `manage.py migrate` first, then \
                 nabweb-rs migrate",
                missing.len(),
                missing.join(", ")
            )));
        }
        let Some(adopted) = migrations.first() else {
            return Err(Refusal("no migration".to_owned()));
        };
        let extra = django
            .difference(expected)
            .map(|(app, name)| format!("{app}.{name}"))
            .collect();
        return Ok(Plan::Adopt {
            adopted,
            then: pending(migrations, &[adopted.version].into()),
            extra,
        });
    }
    let others: Vec<&str> = state
        .tables
        .iter()
        .map(String::as_str)
        .filter(|table| *table != "nabz_migrations")
        .collect();
    if !others.is_empty() {
        return Err(Refusal(format!(
            "unknown database: tables without django_migrations or nabz_migrations ({})",
            others.join(", ")
        )));
    }
    Ok(Plan::Apply(pending(migrations, &BTreeSet::new())))
}

async fn state(db: &impl GenericClient) -> Result<State> {
    let tables: BTreeSet<String> = db
        .query(
            "SELECT tablename::text FROM pg_catalog.pg_tables WHERE schemaname = 'public'",
            &[],
        )
        .await
        .context("listing the tables")?
        .iter()
        .map(|row| row.try_get(0))
        .collect::<Result<_, _>>()?;
    let applied = if tables.contains("nabz_migrations") {
        let rows = db
            .query("SELECT version, name FROM nabz_migrations", &[])
            .await
            .context("reading nabz_migrations")?;
        Some(
            rows.iter()
                .map(|row| Ok((row.try_get(0)?, row.try_get(1)?)))
                .collect::<Result<_, tokio_postgres::Error>>()?,
        )
    } else {
        None
    };
    let django = if tables.contains("django_migrations") {
        let rows = db
            .query("SELECT app::text, name::text FROM django_migrations", &[])
            .await
            .context("reading django_migrations")?;
        Some(
            rows.iter()
                .map(|row| Ok((row.try_get(0)?, row.try_get(1)?)))
                .collect::<Result<_, tokio_postgres::Error>>()?,
        )
    } else {
        None
    };
    Ok(State {
        applied,
        django,
        tables,
    })
}

/// What `migrate` did, for its report.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// A database made by Django, adopted; then these migrations applied.
    Adopted {
        extra: Vec<String>,
        applied: Vec<&'static str>,
    },
    /// These migrations applied (none: up to date). `unknown`: versions
    /// recorded that this binary does not know.
    Applied {
        applied: Vec<&'static str>,
        unknown: Vec<i32>,
    },
}

/// Runs `migrations` and records them, in `transaction`.
async fn apply(
    transaction: &tokio_postgres::Transaction<'_>,
    migrations: &[&'static Migration],
) -> Result<Vec<&'static str>> {
    for migration in migrations {
        transaction
            .batch_execute(migration.sql)
            .await
            .with_context(|| format!("migration {:04}_{}", migration.version, migration.name))?;
        transaction
            .execute(
                "INSERT INTO nabz_migrations (version, name) VALUES ($1, $2)",
                &[&migration.version, &migration.name],
            )
            .await
            .context("recording the migration")?;
    }
    Ok(migrations.iter().map(|migration| migration.name).collect())
}

/// Brings the database up to date; one transaction (all or nothing), under
/// a lock (two `migrate` at once wait for each other).
pub async fn migrate(db: &mut Client) -> Result<Outcome> {
    run_plan(db, true).await
}

/// What [`migrate`] would do, with the same refusals, the transaction
/// rolled back: nothing is changed.
pub async fn check(db: &mut Client) -> Result<Outcome> {
    run_plan(db, false).await
}

/// [`migrate`], committed or not (`commit`).
async fn run_plan(db: &mut Client, commit: bool) -> Result<Outcome> {
    let transaction = db.transaction().await.context("starting a transaction")?;
    transaction
        .batch_execute(LOCK_TIMEOUT)
        .await
        .context("setting the lock timeout")?;
    transaction
        .execute("SELECT pg_advisory_xact_lock($1)", &[&LOCK_KEY])
        .await
        .context("taking the migration lock")?;
    let state = state(&transaction).await?;
    let plan = plan(&state, &expected_django()?, MIGRATIONS)?;
    let unknown = unknown_versions(
        MIGRATIONS,
        &state
            .applied
            .as_ref()
            .map(|applied| applied.keys().copied().collect())
            .unwrap_or_default(),
    );
    transaction
        .batch_execute(TRACKING_TABLE)
        .await
        .context("creating nabz_migrations")?;
    let outcome = match plan {
        Plan::Adopt {
            adopted,
            then,
            extra,
        } => {
            transaction
                .execute(
                    "INSERT INTO nabz_migrations (version, name, adopted) VALUES ($1, $2, true)",
                    &[&adopted.version, &adopted.name],
                )
                .await
                .context("recording the adoption")?;
            Outcome::Adopted {
                extra,
                applied: apply(&transaction, &then).await?,
            }
        }
        Plan::Apply(migrations) => Outcome::Applied {
            applied: apply(&transaction, &migrations).await?,
            unknown,
        },
    };
    if commit {
        transaction.commit().await.context("committing")?;
    } else {
        transaction.rollback().await.context("rolling back")?;
    }
    Ok(outcome)
}

/// `nabweb-rs migrate` (`--check`: what it would do, nothing changed), on
/// the database of the settings.
pub async fn run(database: &str, only_check: bool) -> Result<()> {
    let (mut db, connection) = tokio_postgres::connect(database, tokio_postgres::NoTls)
        .await
        .context("connection to PostgreSQL")?;
    let connection = tokio::spawn(connection);
    let outcome = if only_check {
        check(&mut db).await
    } else {
        migrate(&mut db).await
    };
    // The same words, said as a plan.
    let (adopted, applied, up_to_date) = if only_check {
        (
            "Django database to adopt: migration 0001_django to record as applied.",
            "Migrations to apply:",
            "Nothing to do.",
        )
    } else {
        (
            "Django database adopted: migration 0001_django recorded as applied.",
            "Migrations applied:",
            "Database up to date.",
        )
    };
    drop(db);
    match connection.await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => tracing::warn!("PostgreSQL connection: {error}"),
        Err(error) => tracing::warn!("PostgreSQL connection task: {error}"),
    }
    match outcome? {
        Outcome::Adopted {
            extra,
            applied: done,
        } => {
            println!("{adopted}");
            if !extra.is_empty() {
                println!(
                    "Django migrations unknown to nabweb-rs (ignored): {}",
                    extra.join(", ")
                );
            }
            if !done.is_empty() {
                println!("{applied} {}", done.join(", "));
            }
        }
        Outcome::Applied {
            applied: done,
            unknown,
        } => {
            if !unknown.is_empty() {
                let unknown: Vec<String> = unknown.iter().map(|v| format!("{v:04}")).collect();
                tracing::warn!(
                    "nabz_migrations records migrations this nabweb-rs does not know ({}): \
                     a newer version migrated this database",
                    unknown.join(", ")
                );
            }
            if done.is_empty() {
                println!("{up_to_date}");
            } else {
                println!("{applied} {}", done.join(", "));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use anyhow::bail;

    fn set(rows: &[(&str, &str)]) -> BTreeSet<(String, String)> {
        rows.iter()
            .map(|(app, name)| ((*app).to_owned(), (*name).to_owned()))
            .collect()
    }

    /// The rows of `django_migrations` in the frozen database of a rabbit
    /// installed with pynab (`migrations/reference-pynab.sql`, the data of
    /// its `COPY` block: id, app, name, applied, separated by tabs).
    fn reference_django_migrations() -> Result<BTreeSet<(String, String)>> {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations/reference-pynab.sql");
        let text = std::fs::read_to_string(&path)?;
        let block = text
            .split_once("COPY public.django_migrations (id, app, name, applied) FROM stdin;\n")
            .and_then(|(_, rest)| rest.split_once("\n\\.\n"))
            .map(|(rows, _)| rows)
            .context("reference-pynab.sql: no django_migrations rows")?;
        block
            .lines()
            .map(|row| match row.split('\t').collect::<Vec<_>>().as_slice() {
                [_, app, name, _] => Ok(((*app).to_owned(), (*name).to_owned())),
                _ => bail!("reference-pynab.sql: django_migrations row {row:?}"),
            })
            .collect()
    }

    #[test]
    fn liste_des_migrations_django() -> Result<()> {
        let expected = expected_django()?;
        assert!(expected.contains(&("nabd".to_owned(), "0002_alter_config_id".to_owned())));
        assert!(expected.contains(&("auth".to_owned(), "0001_initial".to_owned())));
        // Exactly the migrations of the frozen database of pynab: the one
        // test-web.sh has nabweb-rs adopt.
        let reference = reference_django_migrations()?;
        assert_eq!(expected, reference);
        Ok(())
    }

    /// Rows of `nabz_migrations`.
    fn recorded(rows: &[(i32, &str)]) -> BTreeMap<i32, String> {
        rows.iter()
            .map(|(version, name)| (*version, (*name).to_owned()))
            .collect()
    }

    /// Two migrations of their own: the first stands for Django's schema.
    const TWO: &[Migration] = &[
        Migration {
            version: 1,
            name: "base",
            sql: "CREATE TABLE a (id integer)",
        },
        Migration {
            version: 2,
            name: "next",
            sql: "ALTER TABLE a ADD COLUMN b text",
        },
    ];

    #[test]
    fn base_vide_toutes_les_migrations() -> Result<()> {
        assert_eq!(
            plan(&State::default(), &set(&[("a", "1")]), TWO)?,
            Plan::Apply(vec![&TWO[0], &TWO[1]])
        );
        Ok(())
    }

    #[test]
    fn base_suivie_les_migrations_manquantes() -> Result<()> {
        let state = State {
            applied: Some(recorded(&[(1, "base")])),
            ..State::default()
        };
        assert_eq!(plan(&state, &set(&[]), TWO)?, Plan::Apply(vec![&TWO[1]]));
        let state = State {
            applied: Some(recorded(&[(1, "base"), (2, "next")])),
            ..State::default()
        };
        assert_eq!(plan(&state, &set(&[]), TWO)?, Plan::Apply(vec![]));
        // An empty tracking table, alone: a new database.
        let state = State {
            applied: Some(BTreeMap::new()),
            tables: ["nabz_migrations".to_owned()].into(),
            ..State::default()
        };
        assert_eq!(
            plan(&state, &set(&[]), TWO)?,
            Plan::Apply(vec![&TWO[0], &TWO[1]])
        );
        Ok(())
    }

    /// The rows of `nabz_migrations` of a rabbit installed with the image
    /// made before 1.5 (seen on a real one): 1 to 5, then the settings as 6,
    /// and no warren.
    const IMAGE_BEFORE_1_5: &[(i32, &str)] = &[
        (1, "django"),
        (2, "mqtt"),
        (3, "bookmarks"),
        (4, "podcasts"),
        (5, "presence"),
        (6, "settings"),
    ];

    #[test]
    fn image_d_avant_la_1_5_refusee() {
        let state = State {
            applied: Some(recorded(IMAGE_BEFORE_1_5)),
            ..State::default()
        };
        let error = plan(&state, &set(&[]), MIGRATIONS)
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();
        assert!(
            error.contains("0006 (recorded: \"settings\", this nabweb-rs: \"warren\")"),
            "{error}"
        );
    }

    #[test]
    fn numero_d_une_autre_migration_refuse() {
        let refusal = |rows: &[(i32, &str)]| {
            let state = State {
                applied: Some(recorded(rows)),
                ..State::default()
            };
            plan(&state, &set(&[]), TWO)
                .err()
                .map(|error| error.to_string())
                .unwrap_or_default()
        };
        let error = refusal(&[(1, "base"), (2, "other")]);
        assert!(
            error.contains("0002 (recorded: \"other\", this nabweb-rs: \"next\")"),
            "{error}"
        );
        assert!(error.contains("nothing was changed"), "{error}");
        // The same names: no refusal.
        assert!(refusal(&[(1, "base"), (2, "next")]).is_empty());
    }

    #[test]
    fn code_de_sortie_3_pour_une_base_refusee() {
        let refused = |state: &State| {
            plan(state, &set(&[("a", "1")]), TWO)
                .err()
                .map(|refusal| exit_code(&refusal.into()))
        };
        assert_eq!(REFUSED, 3);
        // Another migration under a number.
        let state = State {
            applied: Some(recorded(&[(1, "other")])),
            ..State::default()
        };
        assert_eq!(refused(&state), Some(REFUSED));
        // An unknown database, Django's migrations missing.
        let state = State {
            tables: ["other".to_owned()].into(),
            ..State::default()
        };
        assert_eq!(refused(&state), Some(REFUSED));
        let state = State {
            django: Some(BTreeSet::new()),
            ..State::default()
        };
        assert_eq!(refused(&state), Some(REFUSED));
        // Another error: 1, worth trying again later.
        assert_eq!(exit_code(&anyhow::anyhow!("connection refused")), 1);
    }

    /// PostgreSQL out of reach: an error, not a refusal (exit code 1).
    #[tokio::test]
    async fn base_injoignable_pas_un_refus() {
        let error = run(
            "host=/nonexistent/nabz dbname=pynab connect_timeout=2",
            true,
        )
        .await
        .err();
        assert_eq!(error.as_ref().map(exit_code), Some(1));
    }

    #[test]
    fn versions_inconnues() {
        assert_eq!(unknown_versions(TWO, &[1, 2].into()), Vec::<i32>::new());
        assert_eq!(unknown_versions(TWO, &[1, 2, 3].into()), vec![3]);
        assert_eq!(unknown_versions(TWO, &BTreeSet::new()), Vec::<i32>::new());
    }

    #[test]
    fn base_de_django_adoptee_puis_migrations_suivantes() -> Result<()> {
        let state = State {
            django: Some(set(&[("a", "1"), ("a", "2"), ("old", "1")])),
            tables: ["django_migrations".to_owned()].into(),
            ..State::default()
        };
        assert_eq!(
            plan(&state, &set(&[("a", "1"), ("a", "2")]), TWO)?,
            Plan::Adopt {
                adopted: &TWO[0],
                then: vec![&TWO[1]],
                extra: vec!["old.1".to_owned()]
            }
        );
        // With the migrations of the binary: those of nabz after the
        // adoption (0002_mqtt…).
        assert!(matches!(
            plan(&state, &set(&[("a", "1")]), MIGRATIONS)?,
            Plan::Adopt { then, .. } if then.iter().map(|m| m.version).eq(2..=MIGRATIONS.len().try_into()?)
        ));
        Ok(())
    }

    #[test]
    fn suivi_vide_et_base_de_django_jugee_comme_django() -> Result<()> {
        // nabz_migrations empty: the Django tables decide (adoption or refusal).
        let state = State {
            applied: Some(BTreeMap::new()),
            django: Some(set(&[("a", "1")])),
            tables: ["django_migrations".to_owned(), "nabz_migrations".to_owned()].into(),
        };
        assert!(matches!(
            plan(&state, &set(&[("a", "1")]), TWO)?,
            Plan::Adopt { .. }
        ));
        let error = plan(&state, &set(&[("a", "1"), ("a", "2")]), TWO)
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();
        assert!(error.contains("made by Django"), "{error}");
        assert!(error.contains("1 missing: a.2"), "{error}");
        Ok(())
    }

    #[test]
    fn base_de_django_incomplete_refusee() {
        let state = State {
            django: Some(set(&[("a", "1")])),
            ..State::default()
        };
        let error = plan(&state, &set(&[("a", "1"), ("a", "2"), ("b", "1")]), TWO)
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();
        assert!(error.contains("2 missing: a.2, b.1"), "{error}");
        assert!(error.contains("manage.py migrate"), "{error}");
    }

    #[test]
    fn base_inconnue_refusee() {
        let state = State {
            tables: ["other".to_owned(), "nabz_migrations".to_owned()].into(),
            ..State::default()
        };
        let error = plan(&state, &set(&[]), TWO)
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();
        assert!(error.contains("(other)"), "{error}");
    }

    /// The first statement of `sql` that controls the transaction (each
    /// migration runs inside the transaction of `migrate`), if any.
    fn transaction_control(sql: &str) -> Option<String> {
        const WORDS: [&str; 6] = ["BEGIN", "COMMIT", "ROLLBACK", "END", "START", "SAVEPOINT"];
        sql.split(';')
            .map(|statement| {
                statement
                    .lines()
                    .filter(|line| !line.trim_start().starts_with("--"))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .find(|statement| {
                let first = statement
                    .split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .to_ascii_uppercase();
                WORDS.contains(&first.as_str())
            })
    }

    #[test]
    fn pas_de_transaction_dans_les_migrations() {
        assert!(transaction_control("-- x\nBEGIN;\nCREATE TABLE a ();").is_some());
        assert!(transaction_control("CREATE TABLE a ();\n  commit ;").is_some());
        assert!(transaction_control("-- BEGIN\nCREATE TABLE a ();").is_none());
        for migration in MIGRATIONS {
            assert_eq!(
                transaction_control(migration.sql),
                None,
                "{:04}_{}",
                migration.version,
                migration.name
            );
        }
    }

    #[test]
    fn versions_dans_l_ordre() {
        let versions: Vec<i32> = MIGRATIONS
            .iter()
            .map(|migration| migration.version)
            .collect();
        let expected: Vec<i32> = (1..).take(versions.len()).collect();
        assert_eq!(versions, expected);
    }

    /// With the database of test-web.sh: a database of its own per test.
    /// A connection to an empty database `name`, made on the PostgreSQL of
    /// test-web.sh.
    pub(crate) async fn scratch_database(name: &str) -> Result<Client> {
        let base = std::env::var("NABWEB_TEST_DATABASE")
            .map_err(|_| anyhow::anyhow!("NABWEB_TEST_DATABASE: run test-web.sh"))?;
        let (admin, connection) = tokio_postgres::connect(&base, tokio_postgres::NoTls).await?;
        tokio::spawn(connection);
        // One statement each: not in a transaction block.
        admin
            .batch_execute(&format!("DROP DATABASE IF EXISTS {name}"))
            .await?;
        admin
            .batch_execute(&format!("CREATE DATABASE {name}"))
            .await?;
        let mut config: tokio_postgres::Config = base.parse()?;
        config.dbname(name);
        let (client, connection) = config.connect(tokio_postgres::NoTls).await?;
        tokio::spawn(connection);
        Ok(client)
    }

    /// The names of the migrations from `version` on, in order: those a
    /// database migrated up to `version - 1` gets.
    fn names_from(version: i32) -> Vec<&'static str> {
        MIGRATIONS
            .iter()
            .filter(|migration| migration.version >= version)
            .map(|migration| migration.name)
            .collect()
    }

    /// The number of the last migration of this binary.
    fn last_version() -> i32 {
        MIGRATIONS.last().map_or(0, |migration| migration.version)
    }

    fn applied(names: &[&'static str]) -> Outcome {
        Outcome::Applied {
            applied: names.to_vec(),
            unknown: vec![],
        }
    }

    async fn tables(db: &Client) -> Result<BTreeSet<String>> {
        Ok(state(db).await?.tables)
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn base_neuve_puis_idempotence() -> Result<()> {
        let mut db = scratch_database("nabz_migrate_neuve").await?;
        assert_eq!(migrate(&mut db).await?, applied(&names_from(1)));
        let created = tables(&db).await?;
        assert!(created.contains("nabd_config"));
        assert!(created.contains("nabmqttd_config"));
        assert!(created.contains("nabbookd_bookmark"));
        assert!(created.contains("nabpodcastd_feed"));
        assert!(created.contains("nabpresenced_phone"));
        assert!(created.contains("nabd_heartbeat"));
        assert!(created.contains("nabwarrend_member"));
        assert!(created.contains("nabradio_station"));
        assert!(created.contains("nabd_gesture"));
        assert!(created.contains("nabd_climate"));
        assert!(created.contains("nabd_climate_reading"));
        assert!(created.contains("nablibrivox_chapter"));
        assert!(created.contains("nabd_gesture_tuning"));
        assert!(created.contains("nabautomationsd_config"));
        assert!(created.contains("nabclockd_chime"));
        assert!(created.contains("nabmessagesd_removed"));
        assert!(created.contains("nabbirthdayd_rabbit_day"));
        assert!(created.contains("nabz_census"));
        assert!(created.contains("nabcadavred_config"));
        assert!(created.contains("nabcadavred_name"));
        assert!(created.contains("nabcadavred_phrase"));
        assert!(created.contains("nabcadavred_voice"));
        assert!(created.contains("nabz_migrations"));
        // Every settings table has its row: nabz reads them at once.
        for table in created.iter().filter(|table| table.ends_with("_config")) {
            let rows: i64 = db
                .query_one(&format!("SELECT count(*) FROM {table} WHERE id = 1"), &[])
                .await?
                .try_get(0)?;
            assert_eq!(rows, 1, "{table}");
        }
        // A card makes a deleted row again: the same, the defaults being
        // in the database only.
        for table in created.iter().filter(|table| table.ends_with("_config")) {
            let row = format!("SELECT row_to_json(t)::text FROM {table} t WHERE id = 1");
            let before: String = db.query_one(&row, &[]).await?.try_get(0)?;
            db.execute(&format!("DELETE FROM {table}"), &[]).await?;
            crate::db::singleton(&db, table).await?;
            let after: String = db.query_one(&row, &[]).await?.try_get(0)?;
            assert_eq!(after, before, "{table}");
        }
        let locale = crate::db::locale(&db).await?;
        assert_eq!(locale, crate::i18n::DEFAULT_LOCALE);
        assert_eq!(migrate(&mut db).await?, applied(&[]));
        assert_eq!(tables(&db).await?, created);
        Ok(())
    }

    /// 0012: the radios of the tags, one per stream, in the order of the
    /// tags, named as /radio named them.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn radios_des_tags() -> Result<()> {
        let mut db = scratch_database("nabz_migrate_radios").await?;
        migrate(&mut db).await?;
        let radios = MIGRATIONS
            .iter()
            .find(|migration| migration.name == "radios")
            .context("the migration of the radios")?;
        let start = radios
            .sql
            .find("INSERT INTO nabradio_station")
            .context("the import of 0012")?;
        let import = &radios.sql[start..];
        let base = serde_json::json!({
            "d0:05": "https://www.exemple.fr/live.mp3",
            "d0:01": " http://icecast.radiofrance.fr/fip-midfi.mp3 ",
            "d0:03": "http://icecast.radiofrance.fr/fip-midfi.mp3",
            "d0:02": "https://flux.exemple.org/",
            "d0:04": "https://autre.exemple.net/live?cle=secret",
            "d0:06": "",
            "d0:07": 12,
        });
        for (json, expected) in [
            (
                base.to_string(),
                vec![
                    ("fip-midfi", "http://icecast.radiofrance.fr/fip-midfi.mp3"),
                    ("flux.exemple.org", "https://flux.exemple.org/"),
                    (
                        "autre.exemple.net / live",
                        "https://autre.exemple.net/live?cle=secret",
                    ),
                    ("exemple.fr / live", "https://www.exemple.fr/live.mp3"),
                ],
            ),
            (String::new(), vec![]),
            ("{}".to_owned(), vec![]),
            // Too long, not on the web, without a scheme: left on their tag.
            (
                serde_json::json!({
                    "d0:01": format!("https://a.example/{}", "x".repeat(600)),
                    "d0:02": "https://a.example/fip.mp3",
                    "d0:03": "fip.mp3",
                    "d0:04": "file:///etc/passwd",
                })
                .to_string(),
                vec![("fip", "https://a.example/fip.mp3")],
            ),
            // Blanks around the object and the address; uppercase scheme.
            (
                "\n{\"d0:01\": \"\\tHTTPS://a.example/x.mp3\\n\"}\t".to_owned(),
                vec![("x", "HTTPS://a.example/x.mp3")],
            ),
            ("[\"https://a.example/x.mp3\"]".to_owned(), vec![]),
            ("null".to_owned(), vec![]),
            // In the order of the tags byte by byte, as nabz sorted them.
            (
                serde_json::json!({
                    "d0:09": "https://a.example/b.mp3",
                    "D0:02": "https://a.example/a.mp3",
                })
                .to_string(),
                vec![
                    ("a", "https://a.example/a.mp3"),
                    ("b", "https://a.example/b.mp3"),
                ],
            ),
            // The same name in two cases: numbered.
            (
                serde_json::json!({
                    "d0:01": "https://a.example/fm.mp3",
                    "d0:02": "https://a.example/FM.aac",
                })
                .to_string(),
                vec![
                    ("a.example / fm", "https://a.example/fm.mp3"),
                    ("a.example / FM 2", "https://a.example/FM.aac"),
                ],
            ),
        ] {
            db.batch_execute("DELETE FROM nabradio_station").await?;
            db.execute(
                "UPDATE nabradio_config SET json_data_base = $1 WHERE id = 1",
                &[&json],
            )
            .await?;
            db.batch_execute(import).await?;
            // Run again: the radios already in the list are left, no failure.
            db.batch_execute(import).await?;
            let rows = db
                .query("SELECT name, url FROM nabradio_station ORDER BY id", &[])
                .await?;
            let radios: Vec<(String, String)> = rows
                .iter()
                .map(|row| Ok((row.try_get(0)?, row.try_get(1)?)))
                .collect::<Result<_>>()?;
            let expected: Vec<(String, String)> = expected
                .into_iter()
                .map(|(name, url)| (name.to_owned(), url.to_owned()))
                .collect();
            assert_eq!(radios, expected, "{json}");
        }
        // NULL, and more radios than the card takes: all of them.
        db.batch_execute(
            "DELETE FROM nabradio_station; UPDATE nabradio_config SET json_data_base = NULL",
        )
        .await?;
        db.batch_execute(import).await?;
        async fn count(db: &Client) -> Result<i64> {
            Ok(db
                .query_one("SELECT count(*) FROM nabradio_station", &[])
                .await?
                .try_get(0)?)
        }
        assert_eq!(count(&db).await?, 0);
        let many: serde_json::Map<String, serde_json::Value> = (0..35)
            .map(|n| {
                (
                    format!("d0:{n:02}"),
                    serde_json::json!(format!("https://a.example/{n}.mp3")),
                )
            })
            .collect();
        db.execute(
            "UPDATE nabradio_config SET json_data_base = $1 WHERE id = 1",
            &[&serde_json::Value::Object(many).to_string()],
        )
        .await?;
        db.batch_execute(import).await?;
        assert_eq!(count(&db).await?, 35);
        Ok(())
    }

    /// A database made by Django: our schema, and django_migrations full.
    async fn django_database(name: &str, skip: usize) -> Result<Client> {
        let mut db = scratch_database(name).await?;
        migrate(&mut db).await?;
        // Only Django's schema: without the tables of the migrations of nabz,
        // nor the columns they add to Django's tables (the constraint of
        // `rain_ahead` goes with its column).
        db.batch_execute(
            "DROP TABLE nabz_migrations; DROP TABLE nabmqttd_config; DROP TABLE nabbookd_bookmark; \
             DROP TABLE nabpodcastd_config; DROP TABLE nabpodcastd_feed; \
             DROP TABLE nabpresenced_config; DROP TABLE nabpresenced_phrase; \
             DROP TABLE nabpresenced_phone; DROP TABLE nabmessagesd_scheduled; \
             DROP TABLE nabwarrend_config; DROP TABLE nabwarrend_member; \
             DROP TABLE nabwarrend_human; DROP TABLE nabwarrend_relay; \
             DROP TABLE nabd_heartbeat; DROP TABLE nabsongd_config; DROP TABLE nabsongd_song; \
             DROP TABLE nabradio_station; DROP TABLE nabd_gesture; DROP TABLE nabd_climate; \
             DROP TABLE nabd_climate_reading; \
             DROP TABLE nablibrivox_config; DROP TABLE nablibrivox_book; \
             DROP TABLE nablibrivox_chapter; DROP TABLE nablibrivox_library; \
             DROP TABLE nabd_gesture_tuning; DROP TABLE nabwarrend_help; \
             DROP TABLE nabautomationsd_config; DROP TABLE nabradio_directory_config; \
             DROP TABLE nabradio_directory; \
             DROP TABLE nabwarrend_offer; DROP TABLE nabwarrend_record; \
             DROP TABLE nabwarrend_kin; DROP TABLE nabwarrend_crush; \
             DROP TABLE nabclockd_chime; DROP TABLE nabmessagesd_removed; \
             DROP TABLE nabbirthdayd_rabbit_day; DROP TABLE nabz_census; \
             DROP TABLE nabcadavred_config; DROP TABLE nabcadavred_name; \
             DROP TABLE nabcadavred_phrase; DROP TABLE nabcadavred_voice; \
             ALTER TABLE nabweatherd_config DROP COLUMN rain_aloud, DROP COLUMN rain_ahead; \
             ALTER TABLE nabtelegramd_account DROP COLUMN rain_alerts",
        )
        .await?;
        for (app, migration) in expected_django()?.iter().skip(skip) {
            db.execute(
                "INSERT INTO django_migrations (app, name, applied) VALUES ($1, $2, now())",
                &[app, migration],
            )
            .await?;
        }
        // Django's rows: its locale, and no others (pynab made them when
        // first read; a table left empty must stay so).
        db.batch_execute(
            "DELETE FROM nabd_config; INSERT INTO nabd_config (id, locale) VALUES (1, 'en_US'); \
             DELETE FROM nabweatherd_config",
        )
        .await?;
        Ok(db)
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn adoption_sans_rien_toucher() -> Result<()> {
        let mut db = django_database("nabz_migrate_adoption", 0).await?;
        let before = tables(&db).await?;
        assert_eq!(
            migrate(&mut db).await?,
            Outcome::Adopted {
                extra: vec![],
                applied: names_from(2)
            }
        );
        let row = db
            .query_one(
                "SELECT version, adopted FROM nabz_migrations ORDER BY version LIMIT 1",
                &[],
            )
            .await?;
        assert_eq!(
            (row.try_get::<_, i32>(0)?, row.try_get::<_, bool>(1)?),
            (1, true)
        );
        let mut after = tables(&db).await?;
        after.remove("nabz_migrations");
        assert!(after.remove("nabmqttd_config"));
        assert!(after.remove("nabbookd_bookmark"));
        assert!(after.remove("nabpodcastd_config"));
        assert!(after.remove("nabpodcastd_feed"));
        assert!(after.remove("nabpresenced_config"));
        assert!(after.remove("nabpresenced_phone"));
        assert!(after.remove("nabpresenced_phrase"));
        assert!(after.remove("nabmessagesd_scheduled"));
        assert!(after.remove("nabd_heartbeat"));
        assert!(after.remove("nabsongd_config"));
        assert!(after.remove("nabsongd_song"));
        assert!(after.remove("nabradio_station"));
        assert!(after.remove("nabd_gesture"));
        assert!(after.remove("nabd_climate"));
        assert!(after.remove("nabd_climate_reading"));
        for table in [
            "nablibrivox_config",
            "nablibrivox_book",
            "nablibrivox_library",
            "nablibrivox_chapter",
            "nabd_gesture_tuning",
            "nabautomationsd_config",
            "nabradio_directory_config",
            "nabradio_directory",
            "nabclockd_chime",
            "nabmessagesd_removed",
            "nabbirthdayd_rabbit_day",
            "nabz_census",
            "nabcadavred_config",
            "nabcadavred_name",
            "nabcadavred_phrase",
            "nabcadavred_voice",
        ] {
            assert!(after.remove(table), "{table}");
        }
        for table in [
            "nabwarrend_config",
            "nabwarrend_member",
            "nabwarrend_human",
            "nabwarrend_relay",
            "nabwarrend_help",
            "nabwarrend_offer",
            "nabwarrend_record",
            "nabwarrend_kin",
            "nabwarrend_crush",
        ] {
            assert!(after.remove(table), "{table}");
        }
        assert_eq!(after, before);
        // The rabbit's own rows kept; the missing ones made.
        assert_eq!(crate::db::locale(&db).await?, "en_US");
        let weather: i64 = db
            .query_one("SELECT count(*) FROM nabweatherd_config", &[])
            .await?
            .try_get(0)?;
        assert_eq!(weather, 1);
        assert_eq!(migrate(&mut db).await?, applied(&[]));
        Ok(())
    }

    /// The people of a 1.6 (migrations 1 to 7) keep their rows and get the
    /// defaults (no role, NIP-17); once migrated, the inserts of a 1.6 gone
    /// back still work, and a second run has nothing to do.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn personnes_de_la_1_6_postgres() -> Result<()> {
        let mut db = migrated_up_to("nabz_migrate_personnes", 7).await?;
        let lea = "1".repeat(64);
        let tom = "2".repeat(64);
        let insert_1_6 = "INSERT INTO nabwarrend_human (name, public_key) VALUES ($1, $2)";
        db.execute(insert_1_6, &[&"Léa", &lea]).await?;
        assert_eq!(migrate(&mut db).await?, applied(&names_from(8)));
        db.execute(insert_1_6, &[&"Tom", &tom]).await?;
        let people = db
            .query(
                "SELECT name::text, admin, dm_format::text FROM nabwarrend_human ORDER BY name",
                &[],
            )
            .await?
            .iter()
            .map(|row| Ok((row.try_get(0)?, row.try_get(1)?, row.try_get(2)?)))
            .collect::<Result<Vec<(String, bool, String)>>>()?;
        assert_eq!(
            people,
            [
                ("Léa".to_owned(), false, "nip17".to_owned()),
                ("Tom".to_owned(), false, "nip17".to_owned())
            ]
        );
        let refused = db
            .execute(
                "UPDATE nabwarrend_human SET dm_format = 'nip44' WHERE name = 'Tom'",
                &[],
            )
            .await;
        assert!(refused.is_err(), "only nip17 and nip04");
        assert_eq!(migrate(&mut db).await?, applied(&[]));
        Ok(())
    }

    /// The phones of a 1.7 (migrations 1 to 8) keep their rows and get the
    /// default (no phrase said); the three phrases for everyone come with
    /// the migration. Once migrated, a 1.7 gone back still adds and deletes
    /// its phones (the deletion takes their phrases), and its scheduled
    /// messages are checked; a second run has nothing to do.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn telephones_de_la_1_7_postgres() -> Result<()> {
        let mut db = migrated_up_to("nabz_migrate_telephones", 8).await?;
        // As pages/presence.rs of 1.7 adds and deletes them.
        let insert_1_7 = "INSERT INTO nabpresenced_phone (name, address, greeting) VALUES ($1, $2, $3) RETURNING id";
        db.execute(insert_1_7, &[&"Léa", &"AA:BB:CC:DD:EE:01", &"taichi"])
            .await?;
        assert_eq!(migrate(&mut db).await?, applied(&names_from(9)));
        let tom: i32 = db
            .query_one(
                insert_1_7,
                &[&"Tom", &"AA:BB:CC:DD:EE:02", &"ears-and-lights"],
            )
            .await?
            .try_get(0)?;
        let phones = db
            .query(
                "SELECT name::text, speak_phrase FROM nabpresenced_phone ORDER BY name",
                &[],
            )
            .await?
            .iter()
            .map(|row| Ok((row.try_get(0)?, row.try_get(1)?)))
            .collect::<Result<Vec<(String, bool)>>>()?;
        assert_eq!(
            phones,
            [("Léa".to_owned(), false), ("Tom".to_owned(), false)]
        );
        let general: Vec<String> = db
            .query(
                "SELECT text::text FROM nabpresenced_phrase WHERE phone_id IS NULL ORDER BY id",
                &[],
            )
            .await?
            .iter()
            .map(|row| row.try_get(0))
            .collect::<Result<_, _>>()?;
        assert_eq!(
            general,
            [
                "Bonjour {prénom} !",
                "Te revoilà, {prénom} !",
                "Contente de te revoir, {prénom}."
            ]
        );
        db.execute(
            "INSERT INTO nabpresenced_phrase (phone_id, text) VALUES ($1, 'Salut {prénom}')",
            &[&tom],
        )
        .await?;
        db.execute("DELETE FROM nabpresenced_phone WHERE id = $1", &[&tom])
            .await?;
        let count: i64 = db
            .query_one("SELECT count(*) FROM nabpresenced_phrase", &[])
            .await?
            .try_get(0)?;
        assert_eq!(count, 3, "the phrase of Tom went with his phone");
        // The scheduled messages: a text, a known tone and a known asker.
        let insert = "INSERT INTO nabmessagesd_scheduled (text, tone, at, asked_by) \
                      VALUES ($1, $2, now() + interval '1 day', $3)";
        let nostr = format!("nostr:{}", "a1".repeat(32));
        for (text, tone, asked_by) in [
            ("Coucou", "normal", "web"),
            ("Bonne nuit", "calme", "telegram:-1001234567890"),
            ("Debout !", "enjoue", nostr.as_str()),
        ] {
            db.execute(insert, &[&text, &tone, &asked_by]).await?;
        }
        for (text, tone, asked_by) in [
            ("  ", "normal", "web"),
            ("Coucou", "enjoué", "web"),
            ("Coucou", "normal", "telegram:abc"),
            ("Coucou", "normal", "nostr:A1"),
            ("Coucou", "normal", "webmaster"),
        ] {
            let refused = db.execute(insert, &[&text, &tone, &asked_by]).await;
            assert!(refused.is_err(), "{text:?} {tone} {asked_by}");
        }
        let row = db
            .query_one(
                "SELECT said, warned, created_at <= now() FROM nabmessagesd_scheduled LIMIT 1",
                &[],
            )
            .await?;
        assert_eq!(
            (
                row.try_get::<_, bool>(0)?,
                row.try_get::<_, bool>(1)?,
                row.try_get::<_, bool>(2)?
            ),
            (false, false, true)
        );
        assert_eq!(migrate(&mut db).await?, applied(&[]));
        Ok(())
    }

    /// A database migrated by the first `count` migrations of this binary.
    async fn migrated_up_to(name: &str, count: usize) -> Result<Client> {
        let mut db = scratch_database(name).await?;
        let transaction = db.transaction().await?;
        transaction.batch_execute(TRACKING_TABLE).await?;
        let first: Vec<&'static Migration> = MIGRATIONS.iter().take(count).collect();
        apply(&transaction, &first).await?;
        transaction.commit().await?;
        Ok(db)
    }

    /// A database as the image made before 1.5 left it: the migrations 1 to
    /// 5, then the settings of that time (without the row of the warren,
    /// whose table did not exist) recorded as 6.
    async fn image_before_1_5(name: &str) -> Result<Client> {
        let db = migrated_up_to(name, 5).await?;
        let settings = MIGRATIONS
            .iter()
            .find(|migration| migration.name == "settings")
            .context("no settings migration")?;
        let old_settings: String = settings
            .sql
            .lines()
            .filter(|line| !line.contains("nabwarrend"))
            .collect::<Vec<_>>()
            .join("\n");
        db.batch_execute(&old_settings).await?;
        db.execute(
            "INSERT INTO nabz_migrations (version, name) VALUES (6, 'settings')",
            &[],
        )
        .await?;
        Ok(db)
    }

    /// What must be the same on every database once migrated: the columns,
    /// constraints and indexes of the public schema, the record of the
    /// migrations, and the tables that have their settings row.
    async fn signature(db: &Client) -> Result<Vec<String>> {
        let mut lines = Vec::new();
        for query in [
            "SELECT table_name || '.' || column_name || ' ' || data_type || ' ' || is_nullable \
             || ' ' || coalesce(column_default, '') FROM information_schema.columns \
             WHERE table_schema = 'public' ORDER BY 1",
            "SELECT conrelid::regclass::text || ' ' || conname || ' ' || pg_get_constraintdef(oid) \
             FROM pg_constraint WHERE connamespace = 'public'::regnamespace ORDER BY 1",
            "SELECT indexdef FROM pg_indexes WHERE schemaname = 'public' ORDER BY 1",
            "SELECT version || ' ' || name FROM nabz_migrations ORDER BY version",
        ] {
            for row in db.query(query, &[]).await? {
                lines.push(row.try_get(0)?);
            }
        }
        for table in tables(db).await? {
            if table.ends_with("_config") {
                let rows: i64 = db
                    .query_one(&format!("SELECT count(*) FROM {table} WHERE id = 1"), &[])
                    .await?
                    .try_get(0)?;
                lines.push(format!("{table}: {rows} settings row"));
            }
        }
        Ok(lines)
    }

    /// The rows of nabz_migrations, in order.
    async fn recorded_now(db: &Client) -> Result<Vec<(i32, String)>> {
        db.query(
            "SELECT version, name FROM nabz_migrations ORDER BY version",
            &[],
        )
        .await?
        .iter()
        .map(|row| Ok((row.try_get(0)?, row.try_get(1)?)))
        .collect()
    }

    /// The real case of the image made before 1.5 (the settings recorded
    /// as 0006, the number of the warren): refused by `--check` and by
    /// `migrate` with the exit code 3, nothing changed. Such a rabbit is
    /// mended by hand.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn image_d_avant_la_1_5_refusee_postgres() -> Result<()> {
        let mut db = image_before_1_5("nabz_migrate_image").await?;
        let before = recorded_now(&db).await?;
        for error in [check(&mut db).await.err(), migrate(&mut db).await.err()] {
            let error = error.context("not refused")?;
            assert_eq!(exit_code(&error), REFUSED, "{error:#}");
            assert!(format!("{error}").contains("0006 (recorded: \"settings\""));
        }
        assert_eq!(recorded_now(&db).await?, before);
        assert!(!tables(&db).await?.contains("nabwarrend_config"));
        Ok(())
    }

    /// A number recorded for another migration: refused by migrate and by
    /// --check, before anything is changed.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn autre_migration_sous_le_meme_numero_postgres() -> Result<()> {
        let mut db = migrated_up_to("nabz_migrate_autre", 5).await?;
        db.execute(
            "INSERT INTO nabz_migrations (version, name) VALUES (6, 'elsewhere')",
            &[],
        )
        .await?;
        for error in [check(&mut db).await.err(), migrate(&mut db).await.err()] {
            let error = error.map(|error| format!("{error:#}")).unwrap_or_default();
            assert!(error.contains("0006 (recorded: \"elsewhere\""), "{error}");
        }
        assert!(!tables(&db).await?.contains("nabwarrend_config"));
        let count: i64 = db
            .query_one("SELECT count(*) FROM nabz_migrations", &[])
            .await?
            .try_get(0)?;
        assert_eq!(count, 6);
        Ok(())
    }

    /// A 1.9.0 (migrations 1 to 9) gets the violet heartbeat, its settings
    /// row untouched; only `#rrggbb` in lowercase is taken.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn battement_de_la_1_9_postgres() -> Result<()> {
        let mut db = migrated_up_to("nabz_migrate_battement", 9).await?;
        db.execute("UPDATE nabd_config SET locale = 'en_GB' WHERE id = 1", &[])
            .await?;
        assert_eq!(migrate(&mut db).await?, applied(&names_from(10)));
        let row = db
            .query_one(
                "SELECT locale, colour::text FROM nabd_config, nabd_heartbeat",
                &[],
            )
            .await?;
        assert_eq!(row.try_get::<_, String>(0)?, "en_GB");
        assert_eq!(
            row.try_get::<_, String>(1)?,
            nabclient::colours::DEFAULT_HEARTBEAT
        );
        let set = "UPDATE nabd_heartbeat SET colour = $1 WHERE id = 1";
        db.execute(set, &[&"#00ffff"]).await?;
        for refused in ["#00FFFF", "00ffff", "#0ff", "#00ffff0"] {
            assert!(db.execute(set, &[&refused]).await.is_err(), "{refused}");
        }
        Ok(())
    }

    /// A 1.9.3 (migrations 1 to 10) gets « What's this song? » off, without
    /// a song; the link of a song is https or empty, and there is no cover.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn morceaux_de_la_1_10_0_postgres() -> Result<()> {
        let mut db = migrated_up_to("nabz_migrate_morceaux", 10).await?;
        assert_eq!(migrate(&mut db).await?, applied(&names_from(11)));
        let row = db
            .query_one(
                "SELECT enabled, outcome::text, asked_at IS NULL FROM nabsongd_config WHERE id = 1",
                &[],
            )
            .await?;
        assert!(!row.try_get::<_, bool>(0)?);
        assert_eq!(row.try_get::<_, String>(1)?, "none");
        assert!(row.try_get::<_, bool>(2)?);
        let insert = "INSERT INTO nabsongd_song (title, artist, link) VALUES ('T', 'A', $1)";
        db.execute(insert, &[&""]).await?;
        db.execute(insert, &[&"https://www.shazam.com/track/1"])
            .await?;
        for link in ["javascript:alert(1)", "http://example.com"] {
            assert!(db.execute(insert, &[&link]).await.is_err(), "{link}");
        }
        let cover = "SELECT 1 FROM information_schema.columns \
                     WHERE table_name = 'nabsongd_song' AND column_name = 'cover_url'";
        assert!(db.query(cover, &[]).await?.is_empty());
        let set = "UPDATE nabsongd_config SET outcome = $1 WHERE id = 1";
        assert!(db.execute(set, &[&"maybe"]).await.is_err());
        db.execute(set, &[&"limited"]).await?;
        Ok(())
    }

    /// A 1.11 (migrations 1 to 12) gets the gestures without a row: no
    /// gesture does anything; the names of nabclient::gestures hold.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn gestes_de_la_1_11_postgres() -> Result<()> {
        let mut db = migrated_up_to("nabz_migrate_gestes", 12).await?;
        assert_eq!(migrate(&mut db).await?, applied(&names_from(13)));
        let count: i64 = db
            .query_one("SELECT count(*) FROM nabd_gesture", &[])
            .await?
            .try_get(0)?;
        assert_eq!(count, 0);
        let insert = "INSERT INTO nabd_gesture (gesture, action) VALUES ($1, $2)";
        for gesture in nabclient::gestures::GESTURES {
            db.execute(insert, &[&gesture, &"weather"]).await?;
        }
        for (gesture, action) in [
            ("shake", "weather"),
            ("tap", "weather"),
            ("tilt_left", "Weather"),
            ("tilt_right", ""),
        ] {
            assert!(
                db.execute(insert, &[&gesture, &action]).await.is_err(),
                "{gesture} {action}"
            );
        }
        Ok(())
    }

    /// A 1.11 or a 1.12 before the room (migrations 1 to 13) gets its
    /// settings row, the default correction (NULL) and the alerts off, and
    /// an empty history; the bounds of nabclient::climate hold.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn piece_de_la_1_11_postgres() -> Result<()> {
        let mut db = migrated_up_to("nabz_migrate_piece", 13).await?;
        assert_eq!(migrate(&mut db).await?, applied(&names_from(14)));
        let row = db
            .query_one(
                "SELECT temperature_offset, humidity_offset, corrected_at IS NULL, alerts, too_dry, too_humid \
                 FROM nabd_climate WHERE id = 1",
                &[],
            )
            .await?;
        assert_eq!(row.try_get::<_, Option<f32>>(0)?, None);
        assert_eq!(row.try_get::<_, Option<f32>>(1)?, None);
        assert!(row.try_get::<_, bool>(2)?);
        assert!(!row.try_get::<_, bool>(3)?);
        let thresholds = nabclient::climate::Thresholds::default();
        assert_eq!(row.try_get::<_, i16>(4)?, thresholds.too_dry);
        assert_eq!(row.try_get::<_, i16>(5)?, thresholds.too_humid);
        for refused in [
            "UPDATE nabd_climate SET temperature_offset = 5.5",
            "UPDATE nabd_climate SET temperature_offset = -25.5",
            "UPDATE nabd_climate SET humidity_offset = 31",
            "UPDATE nabd_climate SET too_dry = 61, too_humid = 90",
            "UPDATE nabd_climate SET too_humid = 39",
            "UPDATE nabd_climate SET too_dry = 41, too_humid = 50",
            "INSERT INTO nabd_climate (id) VALUES (2)",
        ] {
            assert!(db.execute(refused, &[]).await.is_err(), "{refused}");
        }
        db.execute(
            "UPDATE nabd_climate SET temperature_offset = -7.7, too_dry = 40, too_humid = 50",
            &[],
        )
        .await?;
        let insert = "INSERT INTO nabd_climate_reading (at, board_temperature, board_humidity) \
                      VALUES (date_trunc('minute', now()), 30.4, 35) ON CONFLICT DO NOTHING";
        assert_eq!(db.execute(insert, &[]).await?, 1);
        assert_eq!(db.execute(insert, &[]).await?, 0, "one row a minute");
        Ok(())
    }

    /// A 1.13 (migrations 1 to 15) gets the tuning of the gestures, one
    /// row with the setting of origin, which nabclient::gestures reads so,
    /// and the steady temperature of the room; a 1.13 put back on the
    /// database keeps working (the unknown migrations 16 and later are only
    /// told).
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn reglage_des_gestes_de_la_1_13_postgres() -> Result<()> {
        let mut db = migrated_up_to("nabz_migrate_reglage_gestes", 15).await?;
        assert_eq!(migrate(&mut db).await?, applied(&names_from(16)));
        let row = db
            .query_one(
                "SELECT tilt, tap, swap_sides FROM nabd_gesture_tuning WHERE id = 1",
                &[],
            )
            .await?;
        assert_eq!(
            nabclient::gestures::Tuning::of_columns(
                row.try_get(0)?,
                row.try_get(1)?,
                row.try_get(2)?
            ),
            nabclient::gestures::Tuning::default()
        );
        for refused in [
            "UPDATE nabd_gesture_tuning SET tilt = 'High'",
            "UPDATE nabd_gesture_tuning SET tap = ''",
            "UPDATE nabd_gesture_tuning SET swap_sides = NULL",
            "INSERT INTO nabd_gesture_tuning (id) VALUES (2)",
        ] {
            assert!(db.execute(refused, &[]).await.is_err(), "{refused}");
        }
        db.execute(
            "UPDATE nabd_gesture_tuning SET tilt = 'low', tap = 'high', swap_sides = true",
            &[],
        )
        .await?;
        let release_1_13 = &MIGRATIONS[..15];
        let last = last_version();
        let applied_now: BTreeSet<i32> = (1..=last).collect();
        assert!(pending(release_1_13, &applied_now).is_empty());
        assert_eq!(
            unknown_versions(release_1_13, &applied_now),
            (16..=last).collect::<Vec<_>>()
        );
        Ok(())
    }

    /// A 1.14 (migrations 1 to 17) gets the alerts and the remote help:
    /// nobody alerted, every alert ticked, the remote help off; a 1.14 put
    /// back on the database keeps working (the unknown migrations 18 and
    /// later are only told) and adds people as before.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn alertes_et_aide_de_la_1_15_postgres() -> Result<()> {
        let mut db = migrated_up_to("nabz_migrate_aide", 17).await?;
        db.execute(
            "INSERT INTO nabwarrend_human (name, public_key) VALUES ('Léa', repeat('a', 64))",
            &[],
        )
        .await?;
        assert_eq!(migrate(&mut db).await?, applied(&names_from(18)));
        let row = db
            .query_one(
                "SELECT alert_upgrade, alert_failure, alert_room, alerted_release, remote_help \
                 FROM nabwarrend_config WHERE id = 1",
                &[],
            )
            .await?;
        assert!(
            row.try_get::<_, bool>(0)?
                && row.try_get::<_, bool>(1)?
                && row.try_get::<_, bool>(2)?
        );
        assert_eq!(row.try_get::<_, String>(3)?, "");
        assert!(!row.try_get::<_, bool>(4)?);
        // As a 1.14 adds a person: not alerted.
        db.execute(
            "INSERT INTO nabwarrend_human (name, public_key) VALUES ('Tom', repeat('b', 64))",
            &[],
        )
        .await?;
        let alerted: i64 = db
            .query_one("SELECT count(*) FROM nabwarrend_human WHERE alerts", &[])
            .await?
            .try_get(0)?;
        assert_eq!(alerted, 0);
        db.execute(
            "INSERT INTO nabwarrend_help (person, action) VALUES ('Léa', 'upgrade'), \
             ('Léa', 'journal')",
            &[],
        )
        .await?;
        for refused in [
            "INSERT INTO nabwarrend_help (person, action) VALUES ('Léa', 'shell')",
            "INSERT INTO nabwarrend_help (person, action) VALUES ('Léa', 'nabz ')",
            "INSERT INTO nabwarrend_help (person, action) VALUES ('Léa', 'journal2')",
        ] {
            assert!(db.execute(refused, &[]).await.is_err(), "{refused}");
        }
        let release_1_14 = &MIGRATIONS[..17];
        let last = last_version();
        let applied_now: BTreeSet<i32> = (1..=last).collect();
        assert!(pending(release_1_14, &applied_now).is_empty());
        assert_eq!(
            unknown_versions(release_1_14, &applied_now),
            (18..=last).collect::<Vec<_>>()
        );
        Ok(())
    }

    /// A 1.14 (migrations 1 to 17) gets the row of the automations, all of
    /// it off; gone back to 1.14.1, the database keeps working (the unknown
    /// migrations 18 and later are only told).
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn automatisations_de_la_1_14_postgres() -> Result<()> {
        let mut db = migrated_up_to("nabz_migrate_automatisations", 17).await?;
        assert_eq!(migrate(&mut db).await?, applied(&names_from(18)));
        let row = db
            .query_one(
                "SELECT enabled, webhook_url, webhook_secret, commands, token_hash, allow_reboot \
                 FROM nabautomationsd_config WHERE id = 1",
                &[],
            )
            .await?;
        assert!(!row.try_get::<_, bool>(0)?);
        assert_eq!(row.try_get::<_, String>(1)?, "");
        assert_eq!(row.try_get::<_, String>(2)?, "");
        assert!(!row.try_get::<_, bool>(3)?);
        assert_eq!(row.try_get::<_, String>(4)?, "");
        assert!(!row.try_get::<_, bool>(5)?);
        for refused in [
            "INSERT INTO nabautomationsd_config (id) VALUES (2)",
            "UPDATE nabautomationsd_config SET commands = NULL",
            "UPDATE nabautomationsd_config SET token_hash = repeat('a', 65)",
        ] {
            assert!(db.execute(refused, &[]).await.is_err(), "{refused}");
        }
        let release_1_14 = &MIGRATIONS[..17];
        let last = last_version();
        let applied_now: BTreeSet<i32> = (1..=last).collect();
        assert!(pending(release_1_14, &applied_now).is_empty());
        assert_eq!(
            unknown_versions(release_1_14, &applied_now),
            (18..=last).collect::<Vec<_>>()
        );
        Ok(())
    }

    /// A 1.15 (migrations 1 to 19) gets the favourites, none marked, and
    /// the directory of radios, empty, never asked; gone back to 1.15.2,
    /// the database keeps working (the unknown migrations 20 and later are
    /// only told) and its radios keep the order they were added in.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn annuaire_des_radios_de_la_1_15_postgres() -> Result<()> {
        let mut db = migrated_up_to("nabz_migrate_annuaire", 19).await?;
        db.batch_execute(
            "INSERT INTO nabradio_station (name, url) VALUES \
             ('Jazz', 'https://jazz.example.org/live.mp3'), ('FIP', 'https://fip.example.org/fip.mp3')",
        )
        .await?;
        assert_eq!(migrate(&mut db).await?, applied(&names_from(20)));
        let favorites: i64 = db
            .query_one("SELECT count(*) FROM nabradio_station WHERE favorite", &[])
            .await?
            .try_get(0)?;
        assert_eq!(favorites, 0);
        let row = db
            .query_one(
                "SELECT update_asked, copy_offset, copied_at, next_update_at, copy_error \
                 FROM nabradio_directory_config WHERE id = 1",
                &[],
            )
            .await?;
        assert!(!row.try_get::<_, bool>(0)?);
        assert_eq!(row.try_get::<_, Option<i32>>(1)?, None);
        assert_eq!(row.try_get::<_, Option<jiff::Timestamp>>(2)?, None);
        assert_eq!(row.try_get::<_, Option<jiff::Timestamp>>(3)?, None);
        assert_eq!(row.try_get::<_, String>(4)?, "");
        let radio = |url: &str, country: &str| {
            format!(
                "INSERT INTO nabradio_directory (url, name, country, genres, themes, words, \
                 name_words, copied_at) VALUES ('{url}', 'FIP', '{country}', '', 0, 'fip', 'fip', now())"
            )
        };
        db.execute(&radio("https://fip.example.org/fip.mp3", "fr"), &[])
            .await?;
        for refused in [
            radio("https://fip.example.org/fip.mp3", "fr"),
            radio("file:///etc/passwd", "fr"),
            radio("https://b.example.org/b.mp3", "FR"),
            radio("https://b.example.org/b.mp3", "fra"),
            "INSERT INTO nabradio_directory_config (id) VALUES (2)".to_owned(),
            "UPDATE nabradio_directory_config SET copy_error = 'Bad code'".to_owned(),
            "UPDATE nabradio_directory_config SET copy_offset = -1".to_owned(),
            "UPDATE nabradio_station SET favorite = NULL".to_owned(),
        ] {
            assert!(db.execute(&refused, &[]).await.is_err(), "{refused}");
        }
        // As a 1.15 lists them.
        let names: Vec<String> = db
            .query("SELECT name FROM nabradio_station ORDER BY id", &[])
            .await?
            .iter()
            .map(|row| row.try_get(0))
            .collect::<Result<_, _>>()?;
        assert_eq!(names, ["Jazz", "FIP"]);
        let release_1_15 = &MIGRATIONS[..19];
        let last = last_version();
        let applied_now: BTreeSet<i32> = (1..=last).collect();
        assert!(pending(release_1_15, &applied_now).is_empty());
        assert_eq!(
            unknown_versions(release_1_15, &applied_now),
            (20..=last).collect::<Vec<_>>()
        );
        Ok(())
    }

    /// A 1.15 (migrations 1 to 19) gets the offers of the warren, none
    /// kept, nothing asked; gone back to 1.15.2, the database keeps working
    /// (the unknown migrations 20 and later are only told) and its rows of the
    /// warren read as before.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn partage_de_la_1_15_postgres() -> Result<()> {
        let mut db = migrated_up_to("nabz_migrate_partage", 19).await?;
        assert_eq!(migrate(&mut db).await?, applied(&names_from(20)));
        let row = db
            .query_one(
                "SELECT share_request, share_asked IS NULL, share_state, \
                 (SELECT count(*) FROM nabwarrend_offer) FROM nabwarrend_config WHERE id = 1",
                &[],
            )
            .await?;
        assert_eq!(row.try_get::<_, String>(0)?, "");
        assert!(row.try_get::<_, bool>(1)?);
        assert_eq!(row.try_get::<_, String>(2)?, "none");
        assert_eq!(row.try_get::<_, i64>(3)?, 0);
        let offer = "INSERT INTO nabwarrend_offer (sender, payload) \
                     VALUES (repeat('a', 64), '{\"type\":\"radio\"}')";
        db.execute(offer, &[]).await?;
        for refused in [
            // The same offer of the same member, kept once.
            offer,
            "INSERT INTO nabwarrend_offer (sender, payload) VALUES ('Léa', '{}')",
            "INSERT INTO nabwarrend_offer (sender, payload) VALUES (repeat('A', 64), '{}')",
            "INSERT INTO nabwarrend_offer (sender, payload) VALUES (repeat('b', 64), repeat('x', 5001))",
            "UPDATE nabwarrend_config SET share_state = 'shutdown'",
            "UPDATE nabwarrend_config SET share_request = repeat('x', 201)",
        ] {
            assert!(db.execute(refused, &[]).await.is_err(), "{refused}");
        }
        // What a 1.15 reads and writes of the warren; a podcast it adds is
        // the owner's (`elsewhere` false).
        db.execute(
            "UPDATE nabwarrend_config SET leave_requested = true, pairing_state = 'done' \
             WHERE id = 1",
            &[],
        )
        .await?;
        let elsewhere: bool = db
            .query_one(
                "INSERT INTO nabpodcastd_feed (name, url) \
                 VALUES ('Pompon', 'https://podcast.example.org/rss') RETURNING elsewhere",
                &[],
            )
            .await?
            .try_get(0)?;
        assert!(!elsewhere);
        let release_1_15 = &MIGRATIONS[..19];
        let last = last_version();
        let applied_now: BTreeSet<i32> = (1..=last).collect();
        assert!(pending(release_1_15, &applied_now).is_empty());
        assert_eq!(
            unknown_versions(release_1_15, &applied_now),
            (20..=last).collect::<Vec<_>>()
        );
        Ok(())
    }

    /// A 1.16 (migrations 1 to 21) gets the marriage of the
    /// warren: no role, no family name, no wedding, no request, no record,
    /// no lineage, no crush (every date in milliseconds, the payload
    /// bounded in bytes); gone back to 1.16.3, the database keeps working
    /// (the unknown migrations 22 and later are only told), even with a pairing state
    /// it does not know.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn mariage_de_la_1_16_postgres() -> Result<()> {
        let mut db = migrated_up_to("nabz_migrate_mariage", 21).await?;
        db.execute(
            "INSERT INTO nabwarrend_member (public_key, name, present, changed_at) \
             VALUES (repeat('a', 64), 'Pompon', true, 1)",
            &[],
        )
        .await?;
        assert_eq!(migrate(&mut db).await?, applied(&names_from(22)));
        let row = db
            .query_one(
                "SELECT pairing_intent, family_name, family_name_at, \
                 wed_at IS NULL AND mastodon_wed_at IS NULL AND wed_at_request IS NULL, \
                 family_name_request, forget_request, let_pass_request, \
                 (SELECT role FROM nabwarrend_member WHERE name = 'Pompon'), \
                 (SELECT count(*) FROM nabwarrend_record) + (SELECT count(*) FROM nabwarrend_kin) \
                 + (SELECT count(*) FROM nabwarrend_crush) \
                 FROM nabwarrend_config WHERE id = 1",
                &[],
            )
            .await?;
        assert_eq!(row.try_get::<_, String>(0)?, "marry");
        assert_eq!(row.try_get::<_, String>(1)?, "");
        assert_eq!(row.try_get::<_, i64>(2)?, 0);
        assert!(row.try_get::<_, bool>(3)?);
        assert_eq!(row.try_get::<_, String>(4)?, "");
        assert_eq!(row.try_get::<_, String>(5)?, "");
        assert_eq!(row.try_get::<_, String>(6)?, "");
        assert_eq!(row.try_get::<_, String>(7)?, "");
        assert_eq!(row.try_get::<_, i64>(8)?, 0);
        for accepted in [
            "UPDATE nabwarrend_config SET pairing_intent = 'crush', pairing_state = 'adoption', \
             forget_request = repeat('b', 64), wed_at = 1800000000000, \
             mastodon_wed_at = 1800000000000, family_name_request = 'des Choux', \
             wed_at_request = 1800000000000, let_pass_request = repeat('c', 64)",
            "UPDATE nabwarrend_member SET role = 'spouse'",
            "INSERT INTO nabwarrend_record (public_key, payload, signed_at) \
             VALUES (repeat('a', 64), '{\"v\":1}', 1800000000000)",
            "INSERT INTO nabwarrend_record (public_key, payload, signed_at) \
             VALUES (repeat('b', 64), repeat('é', 2000), 1)",
            "INSERT INTO nabwarrend_kin (relation, name, at) VALUES ('grandparent', 'Noisette', 1)",
            "INSERT INTO nabwarrend_crush (public_key, name, since, last_meadow, passed_at) \
             VALUES (repeat('c', 64), 'Praline', 1800000000000, 1800000000000, NULL)",
        ] {
            db.execute(accepted, &[]).await?;
        }
        for refused in [
            "UPDATE nabwarrend_config SET pairing_intent = 'adopt'",
            "UPDATE nabwarrend_config SET pairing_state = 'divorce'",
            "UPDATE nabwarrend_config SET forget_request = repeat('A', 64)",
            "UPDATE nabwarrend_config SET let_pass_request = 'Praline'",
            "UPDATE nabwarrend_config SET family_name = repeat('x', 41)",
            "UPDATE nabwarrend_config SET family_name_request = repeat('x', 41)",
            "UPDATE nabwarrend_member SET role = 'uncle'",
            "INSERT INTO nabwarrend_record (public_key, payload, signed_at) \
             VALUES (repeat('d', 64), repeat('x', 4001), 1)",
            // 2001 characters, 4002 bytes: bounded in bytes.
            "INSERT INTO nabwarrend_record (public_key, payload, signed_at) \
             VALUES (repeat('d', 64), repeat('é', 2001), 1)",
            "INSERT INTO nabwarrend_kin (relation, name, at) VALUES ('cousin', 'Grain', 1)",
            "INSERT INTO nabwarrend_kin (relation, public_key, at) VALUES ('parent', 'Flocon', 1)",
            "INSERT INTO nabwarrend_crush (public_key, name) VALUES (repeat('f', 64), 'Sans date')",
        ] {
            assert!(db.execute(refused, &[]).await.is_err(), "{refused}");
        }
        // What a 1.16 writes of the warren: its members (every column
        // named), the end of a pairing.
        db.execute(
            "INSERT INTO nabwarrend_member (public_key, name, present, changed_at) \
             VALUES (repeat('e', 64), 'Caramel', true, 2)",
            &[],
        )
        .await?;
        db.execute(
            "UPDATE nabwarrend_config SET pairing_role = 'none', pairing_code = '', \
             pairing_expires = NULL, pairing_state = 'done', leave_requested = true WHERE id = 1",
            &[],
        )
        .await?;
        let release_1_16 = &MIGRATIONS[..21];
        let last = last_version();
        let applied_now: BTreeSet<i32> = (1..=last).collect();
        assert!(pending(release_1_16, &applied_now).is_empty());
        assert_eq!(
            unknown_versions(release_1_16, &applied_now),
            (22..=last).collect::<Vec<_>>()
        );
        Ok(())
    }

    /// A 1.18 (migrations 1 to 23) gets the last send of the automations:
    /// never sent, no test asked; gone back to 1.18.0, the database keeps
    /// working (the unknown migrations 24 and later are only told), its row read and
    /// saved as before.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn envois_des_automatisations_de_la_1_18_postgres() -> Result<()> {
        let mut db = migrated_up_to("nabz_migrate_envois", 23).await?;
        assert_eq!(migrate(&mut db).await?, applied(&names_from(24)));
        let row = db
            .query_one(
                "SELECT test_asked_at IS NULL AND test_answered_at IS NULL AND sent_at IS NULL \
                 AND sent_status IS NULL AND test_outcome IS NULL AND test_status IS NULL, \
                 sent_outcome::text FROM nabautomationsd_config",
                &[],
            )
            .await?;
        assert!(row.try_get::<_, bool>(0)?);
        assert_eq!(row.try_get::<_, String>(1)?, "none");
        for accepted in [
            "UPDATE nabautomationsd_config SET sent_at = now(), sent_outcome = 'refused', \
             sent_status = 404, test_asked_at = now(), test_answered_at = test_asked_at",
            "UPDATE nabautomationsd_config SET sent_outcome = 'late', sent_status = NULL",
            "UPDATE nabautomationsd_config SET sent_outcome = 'received', \
             test_outcome = 'received', test_status = 204",
        ] {
            db.execute(accepted, &[]).await?;
        }
        for refused in [
            "UPDATE nabautomationsd_config SET sent_outcome = 'lost'",
            "UPDATE nabautomationsd_config SET sent_outcome = NULL",
            "UPDATE nabautomationsd_config SET sent_status = 42",
            "UPDATE nabautomationsd_config SET sent_outcome = 'sent'",
            "UPDATE nabautomationsd_config SET test_outcome = 'none'",
            "UPDATE nabautomationsd_config SET test_status = 42",
        ] {
            assert!(db.execute(refused, &[]).await.is_err(), "{refused}");
        }
        // What a 1.18 reads and writes of the row (every column named).
        db.execute(
            "UPDATE nabautomationsd_config SET enabled = true, webhook_url = '', commands = false, \
             allow_reboot = false WHERE id = 1",
            &[],
        )
        .await?;
        db.query_one(
            "SELECT enabled, webhook_url, webhook_secret, commands, token_hash, allow_reboot \
             FROM nabautomationsd_config WHERE id = 1",
            &[],
        )
        .await?;
        let release_1_18 = &MIGRATIONS[..23];
        let last = last_version();
        let applied_now: BTreeSet<i32> = (1..=last).collect();
        assert!(pending(release_1_18, &applied_now).is_empty());
        assert_eq!(
            unknown_versions(release_1_18, &applied_now),
            (24..=last).collect::<Vec<_>>()
        );
        Ok(())
    }

    /// The town of the Weather row, as nabz reads it (None: no town
    /// chosen), and the name the card shows.
    async fn weather_town(db: &Client) -> Result<(Option<String>, Option<String>)> {
        let row = db
            .query_one(
                "SELECT location->>'name', location_user_friendly FROM nabweatherd_config \
                 WHERE id = 1",
                &[],
            )
            .await?;
        Ok((row.try_get(0)?, row.try_get(1)?))
    }

    /// 0029: no default town. A new base, or a base of pynab without its
    /// Weather row, has no town; a rabbit already installed (1.20, pynab)
    /// keeps its own, the Paris 14 of the old default included; a row
    /// made again by a card has none. Gone back to 1.20, the database
    /// keeps working (29 only told).
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn pas_de_ville_par_defaut_de_la_1_21_postgres() -> Result<()> {
        let none = (None, None);
        let paris = (
            Some("Paris 14".to_owned()),
            Some("Paris 14 - Île-de-France (75) - FR".to_owned()),
        );
        let mut new = scratch_database("nabz_ville_neuve").await?;
        migrate(&mut new).await?;
        assert_eq!(weather_town(&new).await?, none);
        let default: Option<String> = new
            .query_one(
                "SELECT column_default FROM information_schema.columns \
                 WHERE table_name = 'nabweatherd_config' AND column_name = 'location'",
                &[],
            )
            .await?
            .try_get(0)?;
        assert_eq!(default, None);

        // A 1.20 whose town was never chosen (Paris 14), and one with its
        // own town.
        let mut release_1_20 = migrated_up_to("nabz_ville_1_20", 28).await?;
        assert_eq!(weather_town(&release_1_20).await?, paris);
        assert_eq!(migrate(&mut release_1_20).await?, applied(&names_from(29)));
        assert_eq!(weather_town(&release_1_20).await?, paris);
        let mut brest = migrated_up_to("nabz_ville_brest", 28).await?;
        brest
            .execute(
                "UPDATE nabweatherd_config SET location = '{\"name\": \"Brest\", \
                 \"lat\": 48.39, \"lon\": -4.49}', location_user_friendly = 'Brest - FR'",
                &[],
            )
            .await?;
        migrate(&mut brest).await?;
        let brest_town = (Some("Brest".to_owned()), Some("Brest - FR".to_owned()));
        assert_eq!(weather_town(&brest).await?, brest_town);

        // pynab: its row kept (adopted in the same transaction as 0007);
        // without a row, none made with a town. So does an old nabz whose
        // row was written before 0007: every migration after it runs with
        // 0029, none may rewrite the row.
        let brest_row = "INSERT INTO nabweatherd_config (id, unit, weather_playtime_hour, \
                         weather_playtime_min, weather_frequency, \
                         next_performance_weather_vocal_flag, location, location_user_friendly) \
                         VALUES (1, 1, 7, 0, 0, 0, \
                         '{\"name\": \"Brest\", \"lat\": 48.39, \"lon\": -4.49}', 'Brest - FR')";
        let mut pynab = django_database("nabz_ville_pynab", 0).await?;
        pynab.execute(brest_row, &[]).await?;
        migrate(&mut pynab).await?;
        assert_eq!(weather_town(&pynab).await?, brest_town);
        let mut before_0007 = migrated_up_to("nabz_ville_avant_0007", 6).await?;
        before_0007.execute(brest_row, &[]).await?;
        assert_eq!(migrate(&mut before_0007).await?, applied(&names_from(7)));
        assert_eq!(weather_town(&before_0007).await?, brest_town);
        let mut pynab_without_row = django_database("nabz_ville_pynab_vide", 0).await?;
        migrate(&mut pynab_without_row).await?;
        assert_eq!(weather_town(&pynab_without_row).await?, none);

        // The row made again by a card: no town, on every base.
        for db in [&release_1_20, &pynab] {
            db.execute("DELETE FROM nabweatherd_config", &[]).await?;
            crate::db::singleton(db, "nabweatherd_config").await?;
            assert_eq!(weather_town(db).await?, none);
        }

        let migrations_1_20 = &MIGRATIONS[..28];
        let applied_now: BTreeSet<i32> = (1..=last_version()).collect();
        assert!(pending(migrations_1_20, &applied_now).is_empty());
        assert_eq!(
            unknown_versions(migrations_1_20, &applied_now),
            (29..=last_version()).collect::<Vec<_>>()
        );
        Ok(())
    }

    /// 0030: the Day greeted kept. A 1.21 (migrations 1 to 29) keeps its
    /// card of the Rabbit Day, never greeted yet; the row made again by
    /// the card has none. Gone back to 1.21, the database keeps working
    /// (30 only told), the card read and saved as before.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn jour_du_salut_de_la_1_22_postgres() -> Result<()> {
        let mut db = migrated_up_to("nabz_migrate_salut", 29).await?;
        db.execute(
            "UPDATE nabbirthdayd_rabbit_day SET enabled = false, phrase = 'Coucou'",
            &[],
        )
        .await?;
        assert_eq!(migrate(&mut db).await?, applied(&names_from(30)));
        let card = "SELECT enabled, phrase, greeted IS NULL FROM nabbirthdayd_rabbit_day \
                    WHERE id = 1";
        let row = db.query_one(card, &[]).await?;
        assert_eq!(
            (row.try_get(0)?, row.try_get(1)?, row.try_get(2)?),
            (false, "Coucou".to_owned(), true)
        );
        db.execute(
            "UPDATE nabbirthdayd_rabbit_day SET greeted = '2027-09-25'",
            &[],
        )
        .await?;
        // What a 1.21 reads and writes of the row.
        db.execute(
            "UPDATE nabbirthdayd_rabbit_day SET enabled = true, phrase = '' WHERE id = 1",
            &[],
        )
        .await?;
        db.query_one(
            "SELECT enabled, phrase FROM nabbirthdayd_rabbit_day WHERE id = 1",
            &[],
        )
        .await?;
        db.execute("DELETE FROM nabbirthdayd_rabbit_day", &[])
            .await?;
        crate::db::singleton(&db, "nabbirthdayd_rabbit_day").await?;
        assert!(db.query_one(card, &[]).await?.try_get::<_, bool>(2)?);
        let release_1_21 = &MIGRATIONS[..29];
        let applied_now: BTreeSet<i32> = (1..=last_version()).collect();
        assert!(pending(release_1_21, &applied_now).is_empty());
        assert_eq!(
            unknown_versions(release_1_21, &applied_now),
            (30..=last_version()).collect::<Vec<_>>()
        );
        Ok(())
    }

    /// 0031: the messages said as soon as ready. A 1.22 (migrations 1 to
    /// 30) keeps its scheduled messages, none of them as soon as ready;
    /// only the card (web) may ask for one. Gone back to 1.22, the
    /// database keeps working (31 only told), the rows read as before.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn des_que_pret_de_la_1_23_postgres() -> Result<()> {
        let mut db = migrated_up_to("nabz_migrate_pret", 30).await?;
        db.execute(
            "INSERT INTO nabmessagesd_scheduled (text, at, asked_by) \
             VALUES ('Coucou', now(), 'telegram:42')",
            &[],
        )
        .await?;
        assert_eq!(migrate(&mut db).await?, applied(&names_from(31)));
        let kept = db
            .query_one("SELECT as_ready FROM nabmessagesd_scheduled", &[])
            .await?;
        assert!(!kept.try_get::<_, bool>(0)?);
        let insert = "INSERT INTO nabmessagesd_scheduled (text, at, asked_by, as_ready) \
                      VALUES ('Coucou', now(), $1, true)";
        db.execute(insert, &[&"web"]).await?;
        assert!(db.execute(insert, &[&"telegram:42"]).await.is_err());
        // What a 1.22 reads of the rows.
        db.query(
            "SELECT id, text, tone, at, asked_by, said, warned FROM nabmessagesd_scheduled",
            &[],
        )
        .await?;
        let release_1_22 = &MIGRATIONS[..30];
        let applied_now: BTreeSet<i32> = (1..=last_version()).collect();
        assert!(pending(release_1_22, &applied_now).is_empty());
        assert_eq!(
            unknown_versions(release_1_22, &applied_now),
            (31..=last_version()).collect::<Vec<_>>()
        );
        Ok(())
    }

    /// 0032: the rain within the hour. A 1.23 (migrations 1 to 31) keeps
    /// its Weather row and its Telegram accounts: the rain not said aloud,
    /// 15 minutes ahead, no account alerted; only 15, 30 or 45 minutes
    /// ahead. Gone back to 1.23, the database keeps working (32 only told),
    /// the rows read as before.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn pluie_de_la_1_24_postgres() -> Result<()> {
        let mut db = migrated_up_to("nabz_migrate_pluie", 31).await?;
        crate::db::singleton(&db, "nabweatherd_config").await?;
        db.execute(
            "INSERT INTO nabtelegramd_account (chat_id, name, paired_at) VALUES (42, 'Léa', now())",
            &[],
        )
        .await?;
        assert_eq!(migrate(&mut db).await?, applied(&names_from(32)));
        let weather = db
            .query_one("SELECT rain_aloud, rain_ahead FROM nabweatherd_config", &[])
            .await?;
        assert!(!weather.try_get::<_, bool>(0)?);
        assert_eq!(weather.try_get::<_, i32>(1)?, 15);
        let account = db
            .query_one("SELECT rain_alerts FROM nabtelegramd_account", &[])
            .await?;
        assert!(!account.try_get::<_, bool>(0)?);
        let ahead = "UPDATE nabweatherd_config SET rain_ahead = $1";
        db.execute(ahead, &[&45]).await?;
        assert!(db.execute(ahead, &[&20]).await.is_err());
        // What a 1.23 reads of the rows.
        db.query(
            "SELECT location, unit, weather_animation_type, weather_frequency \
             FROM nabweatherd_config",
            &[],
        )
        .await?;
        db.query(
            "SELECT id::bigint, chat_id, name, paired_at FROM nabtelegramd_account",
            &[],
        )
        .await?;
        let release_1_23 = &MIGRATIONS[..31];
        let applied_now: BTreeSet<i32> = (1..=last_version()).collect();
        assert!(pending(release_1_23, &applied_now).is_empty());
        assert_eq!(
            unknown_versions(release_1_23, &applied_now),
            (32..=last_version()).collect::<Vec<_>>()
        );
        Ok(())
    }

    /// 0033: the exquisite corpses. A 1.24 (migrations 1 to 32) gets the
    /// row off, once a day, every style, no answer yet; the names and the
    /// sentences checked by their table, as long as nabcadavre says. Gone back to 1.24, the database keeps
    /// working (33 only told): it reads none of these tables.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn cadavres_de_la_1_25_postgres() -> Result<()> {
        let mut db = migrated_up_to("nabz_migrate_cadavres", 32).await?;
        assert_eq!(migrate(&mut db).await?, applied(&names_from(33)));
        let row = db
            .query_one(
                "SELECT enabled, frequency, styles::text, next_at IS NULL, outcome IS NULL, \
                 said_count FROM nabcadavred_config WHERE id = 1",
                &[],
            )
            .await?;
        assert!(!row.try_get::<_, bool>(0)?);
        assert_eq!(row.try_get::<_, i32>(1)?, 1);
        assert_eq!(
            row.try_get::<_, String>(2)?,
            "classic,proverb,forecast,fact,ad"
        );
        assert!(row.try_get::<_, bool>(3)?);
        assert!(row.try_get::<_, bool>(4)?);
        assert_eq!(row.try_get::<_, i32>(5)?, 0);
        let outcome = "UPDATE nabcadavred_config SET outcome = $1";
        db.execute(outcome, &[&nabcadavre::Outcome::Said.id()])
            .await?;
        assert!(db.execute(outcome, &[&"none"]).await.is_err());
        assert!(
            db.execute("UPDATE nabcadavred_config SET said_count = -1", &[])
                .await
                .is_err()
        );
        let frequency = "UPDATE nabcadavred_config SET frequency = $1";
        db.execute(frequency, &[&nabcadavre::MAX_FREQUENCY]).await?;
        assert!(
            db.execute(frequency, &[&(nabcadavre::MAX_FREQUENCY + 1)])
                .await
                .is_err()
        );
        let styles = "UPDATE nabcadavred_config SET styles = $1";
        db.execute(styles, &[&"ad"]).await?;
        for refused in ["", "ad,", "haiku", "ad,,fact"] {
            assert!(db.execute(styles, &[&refused]).await.is_err(), "{refused}");
        }
        let name = "INSERT INTO nabcadavred_name (name) VALUES ($1)";
        db.execute(name, &[&"Léa"]).await?;
        assert!(db.execute(name, &[&"Léa"]).await.is_err());
        assert!(db.execute(name, &[&""]).await.is_err());
        db.execute(name, &[&"a".repeat(nabcadavre::MAX_NAME)])
            .await?;
        assert!(
            db.execute(name, &[&"b".repeat(nabcadavre::MAX_NAME + 1)])
                .await
                .is_err()
        );
        let phrase = "INSERT INTO nabcadavred_phrase (text, language, style) VALUES ($1, $2, 'ad')";
        db.execute(phrase, &[&"a".repeat(nabcadavre::MAX_TEXT), &"fr"])
            .await?;
        assert!(
            db.execute(phrase, &[&"b".repeat(nabcadavre::MAX_TEXT + 1), &"fr"])
                .await
                .is_err()
        );
        db.execute(phrase, &[&"Vends girafe polie.", &"fr"]).await?;
        assert!(
            db.execute(phrase, &[&"Vends girafe polie.", &"fr"])
                .await
                .is_err()
        );
        assert!(db.execute(phrase, &[&"Autre.", &"de"]).await.is_err());
        let voice = "INSERT INTO nabcadavred_voice (key) VALUES ($1)";
        let key = nabvoices::key("Vends girafe polie.", nabvoices::Tone::Normal);
        db.execute(voice, &[&key]).await?;
        assert!(db.execute(voice, &[&key]).await.is_err());
        assert!(db.execute(voice, &[&"voices/a.mp3"]).await.is_err());
        let release_1_24 = &MIGRATIONS[..32];
        let applied_now: BTreeSet<i32> = (1..=last_version()).collect();
        assert!(pending(release_1_24, &applied_now).is_empty());
        assert_eq!(
            unknown_versions(release_1_24, &applied_now),
            (33..=last_version()).collect::<Vec<_>>()
        );
        Ok(())
    }

    /// The three databases a 1.5 may find, new, made by pynab (Django),
    /// left by 1.4.0: all end with the same schema, the same record of the
    /// migrations and every settings row.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn trois_bases_meme_schema_postgres() -> Result<()> {
        let mut new = scratch_database("nabz_quatre_neuve").await?;
        migrate(&mut new).await?;
        let reference = signature(&new).await?;
        let mut pynab = django_database("nabz_quatre_pynab", 0).await?;
        let mut release_1_4 = migrated_up_to("nabz_quatre_1_4", 6).await?;
        assert_eq!(migrate(&mut release_1_4).await?, applied(&names_from(7)));
        for (name, db) in [("pynab", &mut pynab), ("1.4.0", &mut release_1_4)] {
            migrate(db).await?;
            assert_eq!(signature(db).await?, reference, "{name}");
        }
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn refus_si_des_migrations_django_manquent() -> Result<()> {
        let mut db = django_database("nabz_migrate_refus", 1).await?;
        let error = migrate(&mut db)
            .await
            .err()
            .map(|error| format!("{error:#}"))
            .unwrap_or_default();
        assert!(error.contains("1 missing"), "{error}");
        // Nothing written: no tracking table.
        assert!(!tables(&db).await?.contains("nabz_migrations"));
        Ok(())
    }
}
