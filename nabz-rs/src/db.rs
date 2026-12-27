//! The PostgreSQL database `pynab`, shared with nabweb-rs (the settings
//! cards), which owns its schema (`nabweb-rs migrate`).

use std::sync::Arc;

use anyhow::{Context, Result};
use tokio_postgres::Client;

use crate::voice::Enrolment;

/// The locale of a rabbit that has none (pynab's default).
const DEFAULT_LOCALE: &str = "fr_FR";
/// Through the local socket (user pynab, trusted locally).
const POSTGRES: &str = "host=/var/run/postgresql user=pynab dbname=pynab";

/// Connects; the returned task ends when the connection is lost.
pub async fn connect() -> Result<(Arc<Client>, tokio::task::JoinHandle<()>)> {
    let (client, connection) = tokio_postgres::connect(POSTGRES, tokio_postgres::NoTls)
        .await
        .context("connection to PostgreSQL")?;
    let task = tokio::spawn(async move {
        if let Err(error) = connection.await {
            tracing::error!(%error, "PostgreSQL connection lost");
        }
    });
    Ok((Arc::new(client), task))
}

/// A connection of its own, for a transaction (the shared one serves
/// every service meanwhile); closed when dropped.
pub async fn dedicated() -> Result<Client> {
    let (client, connection) = tokio_postgres::connect(POSTGRES, tokio_postgres::NoTls)
        .await
        .context("connection to PostgreSQL")?;
    tokio::spawn(async move {
        if let Err(error) = connection.await {
            tracing::warn!(%error, "PostgreSQL connection of a transaction lost");
        }
    });
    Ok(client)
}

/// The locale of the rabbit (`nabd_config.locale`); French without it, as
/// pynab.
pub async fn locale(db: &Client) -> Result<String, tokio_postgres::Error> {
    let row = db
        .query_opt("SELECT locale::text FROM nabd_config WHERE id = 1", &[])
        .await?;
    Ok(row
        .map(|row| row.try_get::<_, Option<String>>(0))
        .transpose()?
        .flatten()
        .unwrap_or_else(|| DEFAULT_LOCALE.to_owned()))
}

/// The rabbit speaks French ([`locale`], `nabvoices::is_french`): its
/// prepared voices, its answers.
pub async fn french(db: &Client) -> Result<bool, tokio_postgres::Error> {
    Ok(nabvoices::is_french(&locale(db).await?))
}

/// Settings of the Messages card (enrolment on the message server); empty if
/// absent or unreadable.
pub async fn enrolment(db: &Client) -> Enrolment {
    let enrolment = async {
        let row = db
            .query_opt(
                "SELECT server_url, token, rabbit_name FROM nabmessagesd_config WHERE id = 1",
                &[],
            )
            .await?;
        Ok::<_, tokio_postgres::Error>(match row {
            Some(row) => Enrolment {
                server_url: row.try_get(0)?,
                token: row.try_get(1)?,
                rabbit_name: row.try_get(2)?,
            },
            None => Enrolment::default(),
        })
    };
    match enrolment.await {
        Ok(enrolment) => enrolment,
        Err(error) => {
            tracing::warn!(%error, "reading nabmessagesd_config");
            Enrolment::default()
        }
    }
}
