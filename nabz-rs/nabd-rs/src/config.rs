//! Configuration of nabd in the pynab database: the locale (table
//! nabd_config, a single row; pynab: nabd/i18n.py).

use anyhow::{Context, Result};

const POSTGRES: &str = "host=/var/run/postgresql user=pynab dbname=pynab";
pub const DEFAULT_LOCALE: &str = "fr_FR";

pub async fn locale() -> Result<String> {
    let (client, connection) = tokio_postgres::connect(POSTGRES, tokio_postgres::NoTls)
        .await
        .context("connection to PostgreSQL")?;
    let connection = tokio::spawn(connection);
    let row = client
        .query_opt("SELECT locale FROM nabd_config LIMIT 1", &[])
        .await?;
    drop(client);
    let _ = connection.await;
    match row {
        Some(row) => Ok(row.try_get(0)?),
        None => Ok(DEFAULT_LOCALE.to_owned()),
    }
}
