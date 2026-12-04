//! Bounded reading of HTTP answers: a server of the Internet must not fill
//! the rabbit's memory (Pi Zero W: 512 MB for everything).

use serde::de::DeserializeOwned;

/// Largest JSON answer accepted.
pub const MAX_JSON_BYTES: usize = 256 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum BodyError {
    #[error("answer too large")]
    TooLarge,
    /// The URL is left out of the error: it may hold a secret.
    #[error("download interrupted")]
    Interrupted,
    #[error("unexpected answer")]
    Invalid,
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

/// Reads a JSON answer of at most MAX_JSON_BYTES.
pub async fn json_limited<T: DeserializeOwned>(
    mut response: reqwest::Response,
) -> Result<T, BodyError> {
    let body = read_limited(&mut response, MAX_JSON_BYTES).await?;
    serde_json::from_slice(&body).map_err(|_| BodyError::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Serves one answer with this body (chunked, so without a length when
    /// `chunked`), and returns its URL.
    async fn serve(body: Vec<u8>, chunked: bool) -> anyhow::Result<String> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}/", listener.local_addr()?);
        tokio::spawn(async move {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            // Read the whole request first: closing a socket with unread
            // data resets the connection.
            let mut request = Vec::new();
            let mut byte = [0; 1];
            while !request.ends_with(b"\r\n\r\n") {
                match socket.read(&mut byte).await {
                    Ok(1) => request.push(byte[0]),
                    _ => return,
                }
            }
            let mut answer = Vec::new();
            if chunked {
                answer.extend_from_slice(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n");
                for part in body.chunks(16 * 1024) {
                    answer.extend_from_slice(format!("{:x}\r\n", part.len()).as_bytes());
                    answer.extend_from_slice(part);
                    answer.extend_from_slice(b"\r\n");
                }
                answer.extend_from_slice(b"0\r\n\r\n");
            } else {
                answer.extend_from_slice(
                    format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len()).as_bytes(),
                );
                answer.extend_from_slice(&body);
            }
            let _ = socket.write_all(&answer).await;
            // Let the client read before the socket closes.
            let _ = tokio::time::timeout(std::time::Duration::from_secs(5), socket.read(&mut byte))
                .await;
        });
        Ok(url)
    }

    async fn get(url: &str) -> anyhow::Result<reqwest::Response> {
        Ok(reqwest::Client::new().get(url).send().await?)
    }

    #[tokio::test]
    async fn small_answers_are_read() -> anyhow::Result<()> {
        let url = serve(br#"{"id": 3}"#.to_vec(), false).await?;
        let answer: serde_json::Value = json_limited(get(&url).await?).await?;
        assert_eq!(answer["id"], 3);
        Ok(())
    }

    #[tokio::test]
    async fn large_answers_are_refused() -> anyhow::Result<()> {
        for chunked in [false, true] {
            let url = serve(vec![b' '; MAX_JSON_BYTES + 1], chunked).await?;
            let mut response = get(&url).await?;
            let result = read_limited(&mut response, MAX_JSON_BYTES).await;
            assert!(
                matches!(result, Err(BodyError::TooLarge)),
                "chunked: {chunked}, {result:?}"
            );
        }
        Ok(())
    }
}
