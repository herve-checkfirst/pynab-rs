//! Bounded reading of HTTP answers, shared by nabz, nabweb-rs and
//! meteofrance: a server of the Internet must not fill the rabbit's memory
//! (Pi Zero W: 512 MB for everything). The errors leave the URL out: it may
//! hold a secret (Telegram, the token of Météo-France).
//! And the one guarded resolver of nabz and nabweb-rs ([`GuardedResolver`]):
//! a name given by a third party must not lead to the rabbit or to the
//! local network.
//! And [`stun`]: the address of the rabbit on the Internet, asked of a STUN
//! server (UDP, not HTTP), for nabweb-rs and nabz.

use std::net::{IpAddr, SocketAddr};

use serde::de::DeserializeOwned;
use tokio::io::{AsyncWrite, AsyncWriteExt};

pub mod stun;

/// Largest JSON answer accepted.
pub const MAX_JSON_BYTES: usize = 256 * 1024;

/// Why a body was not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyError {
    TooLarge,
    Interrupted,
    /// Not what was expected (not the JSON asked for).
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

impl std::error::Error for BodyError {}

/// Reads the whole body, at most `max` bytes: a length announced beyond is
/// refused before reading. The buffer has the length announced (no copy as
/// it grows: the archives of the applications are up to 16 MiB); without
/// one, it starts small and never holds more than `max` bytes
/// ([`append_bounded`]).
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

/// A JSON answer of at most [`MAX_JSON_BYTES`].
pub async fn json_limited<T: DeserializeOwned>(
    mut response: reqwest::Response,
) -> Result<T, BodyError> {
    let body = read_limited(&mut response, MAX_JSON_BYTES).await?;
    serde_json::from_slice(&body).map_err(|_| BodyError::Invalid)
}

/// The start of the body, at most `max` bytes; the rest is not read (the
/// latest episode of a long feed is at its start).
pub async fn read_prefix(
    response: &mut reqwest::Response,
    max: usize,
) -> Result<Vec<u8>, BodyError> {
    let mut body = Vec::with_capacity(max.min(UNANNOUNCED_START));
    while body.len() < max {
        let Some(chunk) = response.chunk().await.map_err(|_| BodyError::Interrupted)? else {
            break;
        };
        let room = max - body.len();
        append_bounded(&mut body, &chunk[..chunk.len().min(room)], max)?;
    }
    Ok(body)
}

/// Why a body was not copied.
#[derive(Debug)]
pub enum CopyError {
    Body(BodyError),
    /// The copy could not be written (a full card).
    Write(std::io::Error),
}

/// Copies the whole body to `to` (then flushed), at most `max` bytes: a
/// length announced beyond is refused before reading. `seen` sees each
/// chunk (the start of an episode, to know its kind). The number of bytes
/// copied.
pub async fn copy_limited<W: AsyncWrite + Unpin>(
    response: &mut reqwest::Response,
    max: u64,
    to: &mut W,
    mut seen: impl FnMut(&[u8]),
) -> Result<u64, CopyError> {
    let too_large = CopyError::Body(BodyError::TooLarge);
    if response.content_length().is_some_and(|length| length > max) {
        return Err(too_large);
    }
    let mut size: u64 = 0;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| CopyError::Body(BodyError::Interrupted))?
    {
        size = size.saturating_add(chunk.len() as u64);
        if size > max {
            return Err(too_large);
        }
        seen(&chunk);
        to.write_all(&chunk).await.map_err(CopyError::Write)?;
    }
    to.flush().await.map_err(CopyError::Write)?;
    Ok(size)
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

/// Most redirections a guarded client follows (nabz and nabweb-rs).
pub const MAX_REDIRECTIONS: usize = 5;

/// An address that may not be reached (the local network, the rabbit
/// itself), refused by a [`GuardedResolver`] or by a redirection: its host,
/// for the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused(pub String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: an address of the local network", self.0)
    }
}

impl std::error::Error for Refused {}

/// The refusal an error carries (itself or one of its causes), if any.
pub fn refusal<'a>(error: &'a (dyn std::error::Error + 'static)) -> Option<&'a Refused> {
    let mut cause = Some(error);
    while let Some(error) = cause {
        if let Some(refused) = error.downcast_ref::<Refused>() {
            return Some(refused);
        }
        cause = error.source();
    }
    None
}

/// Resolves names as the system does, then refuses a name if one of its
/// addresses is not `allowed` (whatever order the server gives them in):
/// every connection goes to an address checked here.
pub struct GuardedResolver<F> {
    allowed: std::sync::Arc<F>,
    /// Names answered without the system, and checked the same way: the
    /// tests, which have no DNS.
    names: fn(&str) -> Option<IpAddr>,
}

impl<F: Fn(IpAddr) -> bool + Send + Sync + 'static> GuardedResolver<F> {
    pub fn new(allowed: F) -> Self {
        GuardedResolver {
            allowed: std::sync::Arc::new(allowed),
            names: |_| None,
        }
    }

    /// The same, `names` answered without the system (the tests).
    pub fn with_names(self, names: fn(&str) -> Option<IpAddr>) -> Self {
        GuardedResolver { names, ..self }
    }
}

impl<F: Fn(IpAddr) -> bool + Send + Sync + 'static> reqwest::dns::Resolve for GuardedResolver<F> {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let allowed = std::sync::Arc::clone(&self.allowed);
        let fixed = (self.names)(name.as_str());
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let addresses: Vec<SocketAddr> = match fixed {
                Some(address) => vec![SocketAddr::new(address, 0)],
                None => tokio::net::lookup_host((host.as_str(), 0)).await?.collect(),
            };
            if addresses.iter().any(|address| !allowed(address.ip())) {
                return Err(Box::new(Refused(host)) as Box<dyn std::error::Error + Send + Sync>);
            }
            Ok(Box::new(addresses.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;

    /// Serves one answer with this body (chunked, so without a length, when
    /// `chunked`), and returns its URL.
    async fn serve(body: Vec<u8>, chunked: bool) -> anyhow::Result<String> {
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
            let _ = socket.write_all(&answer).await;
            // Let the client read before the socket closes.
            let _ = tokio::time::timeout(std::time::Duration::from_secs(5), socket.read(&mut byte))
                .await;
        });
        Ok(url)
    }

    async fn read(
        body: Vec<u8>,
        chunked: bool,
        max: usize,
    ) -> anyhow::Result<Result<Vec<u8>, BodyError>> {
        let url = serve(body, chunked).await?;
        let mut response = reqwest::Client::new().get(url).send().await?;
        Ok(read_limited(&mut response, max).await)
    }

    /// Exactly the limit is read, one byte more refused, whether the length
    /// is announced or not (chunked); an empty body is read.
    #[tokio::test]
    async fn the_limit_holds() -> anyhow::Result<()> {
        for chunked in [false, true] {
            let exact = read(vec![b'x'; 100_000], chunked, 100_000).await?;
            assert_eq!(
                exact.map(|body| body.len()),
                Ok(100_000),
                "chunked: {chunked}"
            );
            let over = read(vec![b'x'; 100_001], chunked, 100_000).await?;
            assert_eq!(over, Err(BodyError::TooLarge), "chunked: {chunked}");
            assert_eq!(read(Vec::new(), chunked, 10).await?, Ok(Vec::new()));
        }
        Ok(())
    }

    #[tokio::test]
    async fn json_answers() -> anyhow::Result<()> {
        let get = |body: &[u8]| {
            let body = body.to_vec();
            async move {
                let url = serve(body, false).await?;
                anyhow::Ok(reqwest::Client::new().get(url).send().await?)
            }
        };
        let small: Vec<u8> = json_limited(get(b"[1, 2]").await?).await?;
        assert_eq!(small, [1, 2]);
        let big = format!("\"{}\"", "x".repeat(MAX_JSON_BYTES));
        let big = json_limited::<String>(get(big.as_bytes()).await?).await;
        assert_eq!(big, Err(BodyError::TooLarge));
        let text = json_limited::<String>(get(b"not json").await?).await;
        assert_eq!(text, Err(BodyError::Invalid));
        Ok(())
    }

    /// The start of a long answer, without error, its length announced or
    /// not; a short one whole.
    #[tokio::test]
    async fn prefixes_are_read() -> anyhow::Result<()> {
        for chunked in [false, true] {
            let url = serve(vec![b'x'; 100_000], chunked).await?;
            let mut response = reqwest::Client::new().get(url).send().await?;
            let prefix = read_prefix(&mut response, 1000).await?;
            assert_eq!(prefix.len(), 1000);
            assert!(prefix.capacity() <= 1000, "{}", prefix.capacity());
        }
        let url = serve(b"court".to_vec(), false).await?;
        let mut response = reqwest::Client::new().get(url).send().await?;
        assert_eq!(read_prefix(&mut response, 1000).await?, b"court");
        Ok(())
    }

    /// Exactly the limit is copied, one byte more refused, its length
    /// announced or not; every chunk is seen.
    #[tokio::test]
    async fn copies_are_bounded() -> anyhow::Result<()> {
        for chunked in [false, true] {
            let url = serve(vec![b'x'; 100_000], chunked).await?;
            let mut response = reqwest::Client::new().get(url).send().await?;
            let (mut copy, mut seen) = (Vec::new(), 0);
            let size = copy_limited(&mut response, 100_000, &mut copy, |chunk| {
                seen += chunk.len();
            })
            .await;
            assert_eq!(size.ok(), Some(100_000), "chunked: {chunked}");
            assert_eq!((copy.len(), seen), (100_000, 100_000));
            let url = serve(vec![b'x'; 100_001], chunked).await?;
            let mut response = reqwest::Client::new().get(url).send().await?;
            let over = copy_limited(&mut response, 100_000, &mut Vec::new(), |_| {}).await;
            assert!(
                matches!(over, Err(CopyError::Body(BodyError::TooLarge))),
                "chunked: {chunked}: {over:?}"
            );
        }
        Ok(())
    }

    /// A body without announced length: its buffer never holds more than
    /// the limit, however it comes (here, a chunk of a MiB at a time up to
    /// 16 MiB, the largest archive), and one byte more is refused.
    #[test]
    fn the_buffer_is_bounded() {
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
}
