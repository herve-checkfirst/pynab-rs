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

/// Reads the whole body, at most `max` bytes, in a buffer of the length
/// announced (no copy as it grows: the archives of the applications are
/// up to 16 MiB). Without a length, the buffer starts small and never
/// holds more than `max` bytes ([`append_bounded`]).
pub async fn read_limited(
    response: &mut reqwest::Response,
    max: usize,
) -> Result<Vec<u8>, BodyError> {
    let announced = match response.content_length() {
        Some(length) => usize::try_from(length)
            .ok()
            .filter(|length| *length <= max)
            .ok_or(BodyError::TooLarge)?,
        None => max.min(UNANNOUNCED_START),
    };
    let mut body = Vec::with_capacity(announced);
    while let Some(chunk) = response.chunk().await.map_err(|_| BodyError::Interrupted)? {
        append_bounded(&mut body, &chunk, max)?;
    }
    Ok(body)
}

/// First buffer of a body whose length is not announced.
const UNANNOUNCED_START: usize = 64 * 1024;

/// Appends `chunk` to `body` if the whole stays within `max` bytes; the
/// buffer doubles as it grows, but never beyond `max` (a `Vec` left to
/// itself would double a body of just over 8 MiB to 32 MiB: more than the
/// limit of 16, and than nabweb.service may take).
fn append_bounded(body: &mut Vec<u8>, chunk: &[u8], max: usize) -> Result<(), BodyError> {
    let needed = body
        .len()
        .checked_add(chunk.len())
        .filter(|needed| *needed <= max)
        .ok_or(BodyError::TooLarge)?;
    if needed > body.capacity() {
        let wanted = needed.max(body.capacity().saturating_mul(2)).min(max);
        body.reserve_exact(wanted - body.len());
    }
    body.extend_from_slice(chunk);
    Ok(())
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

    /// A body without announced length: its buffer never holds more than
    /// the limit, however it comes (here, a chunk of a MiB at a time up to
    /// 16 MiB, the largest archive), and one byte more is refused.
    #[test]
    fn tampon_borne() {
        let max = 16 << 20;
        let chunk = vec![0u8; 1 << 20];
        let mut body = Vec::with_capacity(UNANNOUNCED_START);
        for _ in 0..16 {
            assert_eq!(append_bounded(&mut body, &chunk, max), Ok(()));
            assert!(body.capacity() <= max, "{}", body.capacity());
        }
        assert_eq!(body.len(), max);
        assert_eq!(
            append_bounded(&mut body, b"x", max),
            Err(BodyError::TooLarge)
        );
        assert_eq!(body.len(), max);
        // Small chunks: the buffer still doubles (no copy per chunk).
        let mut body = Vec::new();
        for _ in 0..1000 {
            assert_eq!(append_bounded(&mut body, &[1; 100], max), Ok(()));
        }
        assert!(body.capacity() < 2 * body.len() + 100);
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
