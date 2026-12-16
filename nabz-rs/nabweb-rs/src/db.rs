//! The PostgreSQL database `pynab`: its schema is the one of `nabweb-rs
//! migrate` (`src/migrate.rs`, first made by pynab's Django migrations),
//! shared with nabz and nabd-rs. No ORM: one module per table family, plain
//! queries.
//!
//! Django's singletons (pynab: nabcommon/singleton_model.py) are the row `id = 1`.
//! Their defaults live in the database (`migrations/0007_settings.sql`),
//! which creates the row; a card creates it again if it was deleted
//! ([`singleton`]).

use std::sync::Arc;

use anyhow::{Context, Result};
use tokio::sync::Mutex;
use tokio_postgres::Client;

/// One connection, opened on first use and again after it is lost
/// (PostgreSQL restarted): nabweb-rs serves one person at a time.
pub struct Database {
    config: String,
    client: Mutex<Option<Arc<Client>>>,
}

impl Database {
    pub fn new(config: &str) -> Database {
        Database {
            config: config.to_owned(),
            client: Mutex::new(None),
        }
    }

    pub async fn client(&self) -> Result<Arc<Client>> {
        let mut client = self.client.lock().await;
        if let Some(open) = client.as_ref().filter(|open| !open.is_closed()) {
            return Ok(Arc::clone(open));
        }
        let (new, connection) = tokio_postgres::connect(&self.config, tokio_postgres::NoTls)
            .await
            .context("connection to PostgreSQL")?;
        tokio::spawn(async move {
            if let Err(error) = connection.await {
                tracing::error!(%error, "PostgreSQL connection lost");
            }
        });
        let new = Arc::new(new);
        *client = Some(Arc::clone(&new));
        Ok(new)
    }
}

impl Database {
    /// A connection of its own, for a transaction (the shared one may be
    /// used by another request meanwhile); closed when dropped.
    pub async fn dedicated(&self) -> Result<Client> {
        let (client, connection) = tokio_postgres::connect(&self.config, tokio_postgres::NoTls)
            .await
            .context("connection to PostgreSQL")?;
        tokio::spawn(async move {
            if let Err(error) = connection.await {
                tracing::error!(%error, "PostgreSQL connection lost");
            }
        });
        Ok(client)
    }
}

/// Creates the singleton of `table` with the defaults of the database if
/// absent. `table` is one of ours, never a user's input.
pub async fn singleton(db: &Client, table: &str) -> Result<()> {
    db.execute(
        &format!("INSERT INTO {table} (id) VALUES (1) ON CONFLICT (id) DO NOTHING"),
        &[],
    )
    .await
    .with_context(|| format!("{table}: settings row"))?;
    Ok(())
}

/// Locale of the rabbit (`nabd_config`; pynab: nabd/i18n.py).
pub async fn locale(db: &Client) -> Result<String> {
    singleton(db, "nabd_config").await?;
    let row = db
        .query_one("SELECT locale FROM nabd_config WHERE id = 1", &[])
        .await
        .context("nabd_config")?;
    Ok(row.try_get(0)?)
}

pub async fn set_locale(db: &Client, locale: &str) -> Result<()> {
    db.execute(
        "INSERT INTO nabd_config (id, locale) VALUES (1, $1) \
         ON CONFLICT (id) DO UPDATE SET locale = EXCLUDED.locale",
        &[&locale],
    )
    .await
    .context("nabd_config")?;
    Ok(())
}

/// Colour of the heartbeat of the rabbit, `#rrggbb` (`nabd_heartbeat`;
/// [`nabclient::colours::DEFAULT_HEARTBEAT`] by default).
pub async fn heartbeat(db: &Client) -> Result<String> {
    singleton(db, "nabd_heartbeat").await?;
    let row = db
        .query_one("SELECT colour::text FROM nabd_heartbeat WHERE id = 1", &[])
        .await
        .context("nabd_heartbeat")?;
    Ok(row.try_get(0)?)
}

/// `colour`: `#rrggbb` in lowercase, as the CHECK of the column wants.
pub async fn set_heartbeat(db: &Client, colour: &str) -> Result<()> {
    singleton(db, "nabd_heartbeat").await?;
    db.execute(
        "UPDATE nabd_heartbeat SET colour = $1 WHERE id = 1",
        &[&colour],
    )
    .await
    .context("nabd_heartbeat")?;
    Ok(())
}
