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
//! No data: Django's migrations insert none, and the settings rows are
//! created with their defaults when first read (`db::singleton`).

use std::collections::BTreeSet;

use anyhow::{Context, Result, bail};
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
    // The welcome by phone (presence by Bluetooth), new in nabz.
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
];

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
    /// Versions recorded in `nabz_migrations` (None: no such table).
    pub applied: Option<BTreeSet<i32>>,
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
) -> Result<Plan<'m>> {
    // An empty nabz_migrations says nothing: the database is judged by
    // its tables, as if it did not exist.
    if let Some(applied) = state.applied.as_ref().filter(|applied| !applied.is_empty()) {
        return Ok(Plan::Apply(pending(migrations, applied)));
    }
    if let Some(django) = &state.django {
        let missing: Vec<String> = expected
            .difference(django)
            .map(|(app, name)| format!("{app}.{name}"))
            .collect();
        if !missing.is_empty() {
            bail!(
                "a database made by Django, whose Django migrations are not all applied \
                 ({} missing: {}): run Django's `manage.py migrate` first, then \
                 nabweb-rs migrate",
                missing.len(),
                missing.join(", ")
            );
        }
        let adopted = migrations.first().context("no migration")?;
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
        bail!(
            "unknown database: tables without django_migrations nor nabz_migrations ({})",
            others.join(", ")
        );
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
            .query("SELECT version FROM nabz_migrations", &[])
            .await
            .context("reading nabz_migrations")?;
        Some(
            rows.iter()
                .map(|row| row.try_get(0))
                .collect::<Result<_, _>>()?,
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
            unknown: unknown_versions(MIGRATIONS, &state.applied.unwrap_or_default()),
        },
    };
    transaction.commit().await.context("committing")?;
    Ok(outcome)
}

/// `nabweb-rs migrate`, on the database of the settings.
pub async fn run(database: &str) -> Result<()> {
    let (mut db, connection) = tokio_postgres::connect(database, tokio_postgres::NoTls)
        .await
        .context("connection to PostgreSQL")?;
    let connection = tokio::spawn(connection);
    let outcome = migrate(&mut db).await;
    drop(db);
    match connection.await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => tracing::warn!("PostgreSQL connection: {error}"),
        Err(error) => tracing::warn!("PostgreSQL connection task: {error}"),
    }
    match outcome? {
        Outcome::Adopted { extra, applied } => {
            println!("Django database adopted: migration 0001_django recorded as applied.");
            if !extra.is_empty() {
                println!(
                    "Django migrations unknown to nabweb-rs (ignored): {}",
                    extra.join(", ")
                );
            }
            if !applied.is_empty() {
                println!("Migrations applied: {}", applied.join(", "));
            }
        }
        Outcome::Applied { applied, unknown } => {
            if !unknown.is_empty() {
                let unknown: Vec<String> = unknown.iter().map(|v| format!("{v:04}")).collect();
                tracing::warn!(
                    "nabz_migrations records migrations this nabweb-rs does not know ({}): \
                     a newer version migrated this database",
                    unknown.join(", ")
                );
            }
            if applied.is_empty() {
                println!("Database up to date.");
            } else {
                println!("Migrations applied: {}", applied.join(", "));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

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
            applied: Some([1].into()),
            ..State::default()
        };
        assert_eq!(plan(&state, &set(&[]), TWO)?, Plan::Apply(vec![&TWO[1]]));
        let state = State {
            applied: Some([1, 2].into()),
            ..State::default()
        };
        assert_eq!(plan(&state, &set(&[]), TWO)?, Plan::Apply(vec![]));
        // An empty tracking table, alone: a new database.
        let state = State {
            applied: Some(BTreeSet::new()),
            tables: ["nabz_migrations".to_owned()].into(),
            ..State::default()
        };
        assert_eq!(
            plan(&state, &set(&[]), TWO)?,
            Plan::Apply(vec![&TWO[0], &TWO[1]])
        );
        Ok(())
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
            applied: Some(BTreeSet::new()),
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
        assert_eq!(
            migrate(&mut db).await?,
            applied(&[
                "django",
                "mqtt",
                "bookmarks",
                "podcasts",
                "presence",
                "warren"
            ])
        );
        let created = tables(&db).await?;
        assert!(created.contains("nabd_config"));
        assert!(created.contains("nabmqttd_config"));
        assert!(created.contains("nabbookd_bookmark"));
        assert!(created.contains("nabpodcastd_feed"));
        assert!(created.contains("nabpresenced_phone"));
        assert!(created.contains("nabwarrend_member"));
        assert!(created.contains("nabz_migrations"));
        // The settings rows are created on first read, as with Django.
        let locale = crate::db::locale(&db).await?;
        assert_eq!(locale, crate::i18n::DEFAULT_LOCALE);
        assert_eq!(migrate(&mut db).await?, applied(&[]));
        assert_eq!(tables(&db).await?, created);
        Ok(())
    }

    /// A database made by Django: our schema, and django_migrations full.
    async fn django_database(name: &str, skip: usize) -> Result<Client> {
        let mut db = scratch_database(name).await?;
        migrate(&mut db).await?;
        // Only Django's schema: without the tables of the migrations of nabz.
        db.batch_execute(
            "DROP TABLE nabz_migrations; DROP TABLE nabmqttd_config; DROP TABLE nabbookd_bookmark; \
             DROP TABLE nabpodcastd_config; DROP TABLE nabpodcastd_feed; \
             DROP TABLE nabpresenced_config; DROP TABLE nabpresenced_phone; \
             DROP TABLE nabwarrend_config; DROP TABLE nabwarrend_member; \
             DROP TABLE nabwarrend_human; DROP TABLE nabwarrend_relay",
        )
        .await?;
        for (app, migration) in expected_django()?.iter().skip(skip) {
            db.execute(
                "INSERT INTO django_migrations (app, name, applied) VALUES ($1, $2, now())",
                &[app, migration],
            )
            .await?;
        }
        db.batch_execute("INSERT INTO nabd_config (id, locale) VALUES (1, 'en_US')")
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
                applied: vec!["mqtt", "bookmarks", "podcasts", "presence", "warren"]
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
        for table in [
            "nabwarrend_config",
            "nabwarrend_member",
            "nabwarrend_human",
            "nabwarrend_relay",
        ] {
            assert!(after.remove(table), "{table}");
        }
        assert_eq!(after, before);
        assert_eq!(crate::db::locale(&db).await?, "en_US");
        assert_eq!(migrate(&mut db).await?, applied(&[]));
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
