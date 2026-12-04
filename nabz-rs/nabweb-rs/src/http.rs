//! Calls to the services of the Internet (Météo-France, Mastodon, Telegram,
//! message server), as nabz does (`nabz-rs/src/http.rs`): answers read up to
//! a size limit, the rabbit's memory is small; no redirection followed;
//! errors without the URL, which may hold a secret (Telegram).

use std::time::Duration;

use serde::de::DeserializeOwned;

/// Largest JSON answer accepted.
pub const MAX_JSON_BYTES: usize = 256 * 1024;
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

#[derive(Debug, PartialEq)]
pub enum BodyError {
    TooLarge,
    Interrupted,
    Invalid,
}

impl std::fmt::Display for BodyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            BodyError::TooLarge => "answer too large",
            BodyError::Interrupted => "download interrupted",
            BodyError::Invalid => "unexpected answer",
        })
    }
}

/// Reads the whole body, at most `max` bytes.
pub async fn read_limited(
    response: &mut reqwest::Response,
    max: usize,
) -> Result<Vec<u8>, BodyError> {
    if response
        .content_length()
        .is_some_and(|length| usize::try_from(length).map_or(true, |length| length > max))
    {
        return Err(BodyError::TooLarge);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| BodyError::Interrupted)? {
        if body.len() + chunk.len() > max {
            return Err(BodyError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// A JSON answer of at most MAX_JSON_BYTES.
pub async fn json_limited<T: DeserializeOwned>(
    mut response: reqwest::Response,
) -> Result<T, BodyError> {
    let body = read_limited(&mut response, MAX_JSON_BYTES).await?;
    serde_json::from_slice(&body).map_err(|_| BodyError::Invalid)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use axum::Router;

    /// Serves `routes` on a free port; returns its address (host:port).
    pub async fn serve(routes: Router) -> anyhow::Result<String> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?.to_string();
        tokio::spawn(async move {
            let _ = axum::serve(listener, routes).await;
        });
        Ok(address)
    }

    #[tokio::test]
    async fn limits() -> anyhow::Result<()> {
        use axum::routing::get;
        let big = "x".repeat(MAX_JSON_BYTES + 1);
        let routes = Router::new()
            .route("/small", get(|| async { "[1, 2]" }))
            .route("/big", get(move || async move { format!("\"{big}\"") }))
            .route("/text", get(|| async { "not json" }));
        let address = serve(routes).await?;
        let get = |path: &str| client().get(format!("http://{address}{path}")).send();
        let small: Vec<u8> = json_limited(get("/small").await?)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        assert_eq!(small, [1, 2]);
        let big = json_limited::<String>(get("/big").await?).await;
        assert_eq!(big, Err(BodyError::TooLarge));
        let text = json_limited::<String>(get("/text").await?).await;
        assert_eq!(text, Err(BodyError::Invalid));
        Ok(())
    }
}
