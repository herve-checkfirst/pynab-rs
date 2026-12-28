//! Calls to the services of the Internet (Météo-France, Mastodon, Telegram,
//! message server), as nabz does (`nabz-rs/src/http.rs`): answers read up to
//! a size limit (crate nabhttp), the rabbit's memory is small; no
//! redirection followed; errors without the URL, which may hold a secret
//! (Telegram).

use std::time::Duration;

// The bounded reading, shared with nabz and meteofrance.
pub use nabhttp::{BodyError, MAX_JSON_BYTES, json_limited, read_limited};

/// Longest wait for an answer (the message server takes up to 20 s).
const TIMEOUT: Duration = Duration::from_secs(20);

/// The HTTP client of nabweb-rs.
pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("nabweb-rs/", env!("CARGO_PKG_VERSION")))
        .build()
        // Only fails without TLS backend: then, the default client.
        .unwrap_or_default()
}

#[cfg(test)]
pub mod tests {
    use axum::Router;

    /// Serves `routes` on a free port; returns its address (host:port).
    pub async fn serve(routes: Router) -> anyhow::Result<String> {
        serve_at(std::net::Ipv4Addr::LOCALHOST, routes).await
    }

    /// The same on `address` (`crate::fetch::TEST_HOME`: the house).
    pub async fn serve_at(address: std::net::Ipv4Addr, routes: Router) -> anyhow::Result<String> {
        let listener = tokio::net::TcpListener::bind((address, 0)).await?;
        let address = listener.local_addr()?.to_string();
        tokio::spawn(async move {
            let _ = axum::serve(listener, routes).await;
        });
        Ok(address)
    }
}
