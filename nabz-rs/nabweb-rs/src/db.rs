//! The PostgreSQL database `pynab`: its schema is the one of `nabweb-rs
//! migrate` (`src/migrate.rs`, first made by pynab's Django migrations),
//! shared with nabz and nabd-rs. No ORM: one module per table family, plain
//! queries.
//!
//! Django's singletons (pynab: nabcommon/singleton_model.py) are the row `id = 1`,
//! created with the defaults of the model on first read (`get_or_create`):
//! the defaults live in Django's models, not in the database, so they are
//! repeated here.

use std::sync::Arc;

use anyhow::{Context, Result};
use tokio::sync::Mutex;
use tokio_postgres::Client;

use crate::i18n::DEFAULT_LOCALE;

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

/// Creates a singleton with its defaults if absent: `insert` is an
/// `INSERT … ON CONFLICT (id) DO NOTHING` without parameters.
pub async fn singleton(db: &Client, insert: &str) -> Result<()> {
    db.execute(insert, &[])
        .await
        .with_context(|| insert.to_owned())?;
    Ok(())
}

/// Locale of the rabbit (`nabd_config`; pynab: nabd/i18n.py).
pub async fn locale(db: &Client) -> Result<String> {
    db.execute(
        "INSERT INTO nabd_config (id, locale) VALUES (1, $1) ON CONFLICT (id) DO NOTHING",
        &[&DEFAULT_LOCALE],
    )
    .await
    .context("nabd_config")?;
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
