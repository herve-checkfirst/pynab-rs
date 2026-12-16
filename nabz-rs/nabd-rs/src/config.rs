//! Configuration of nabd in the pynab database, a single row each: the
//! locale (table nabd_config; pynab: nabd/i18n.py) and the colour of the
//! heartbeat (table nabd_heartbeat, nabz 1.9.1: migration 0010 of
//! nabweb-rs).

use anyhow::{Context, Result};
use nabclient::colours::{DEFAULT_HEARTBEAT, Rgb, parse_heartbeat};

const POSTGRES: &str = "host=/var/run/postgresql user=pynab dbname=pynab";
pub const DEFAULT_LOCALE: &str = "fr_FR";

pub async fn locale() -> Result<String> {
    Ok(text("SELECT locale FROM nabd_config LIMIT 1")
        .await?
        .unwrap_or_else(|| DEFAULT_LOCALE.to_owned()))
}

/// The colour of the heartbeat; an error without its table (a database
/// not migrated yet) or for a value that is not `#rrggbb`.
pub async fn heartbeat() -> Result<Rgb> {
    let text = text("SELECT colour::text FROM nabd_heartbeat LIMIT 1")
        .await?
        .unwrap_or_else(|| DEFAULT_HEARTBEAT.to_owned());
    parse_heartbeat(&text).with_context(|| format!("heartbeat {text:?}: not #rrggbb"))
}

/// The text that `query` selects; None without a row.
async fn text(query: &str) -> Result<Option<String>> {
    let (client, connection) = tokio_postgres::connect(POSTGRES, tokio_postgres::NoTls)
        .await
        .context("connection to PostgreSQL")?;
    let connection = tokio::spawn(connection);
    let row = client.query_opt(query, &[]).await;
    drop(client);
    let _ = connection.await;
    row?.map(|row| row.try_get(0))
        .transpose()
        .map_err(Into::into)
}
