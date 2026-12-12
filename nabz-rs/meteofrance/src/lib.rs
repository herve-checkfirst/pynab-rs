//! Météo-France, as nabz (the forecasts, the weather of elsewhere) and
//! nabweb-rs (the search of the Weather card) call it: its token, its
//! search of places, the name of a place, and answers read up to a size
//! limit (the rabbit's memory is small).
//!
//! The HTTP client is the caller's (its TLS), made by [`client`] or not;
//! the address of the service too (a fake one in the tests).

use std::time::Duration;

use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

/// The address of the service.
pub const API: &str = "https://webservice.meteofrance.com";

/// Public token of the Météo-France application, the one of the library
/// meteofrance-api 1.4.0 used by pynab (`meteofrance_api/const.py`).
pub const TOKEN: &str = "__Wj7dVSTjV9YGu1guveLyDq0g7S7TfTjaHBTPTpO0kj8__";

/// Largest answer accepted: a forecast of 15 days is about 35 KiB.
pub const MAX_JSON_BYTES: usize = 256 * 1024;

/// Longest wait for an answer.
const TIMEOUT: Duration = Duration::from_secs(20);

/// A client for Météo-France: 20 s at most, and no redirection followed (the
/// token is in the address: it would go wherever a redirection says).
pub fn client() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
}

/// What went wrong with a call. The URL is left out: it holds the token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// No answer (no network, name not resolved, timeout).
    Unreachable,
    /// An HTTP status other than success (a redirection included).
    Status(u16),
    TooLarge,
    Interrupted,
    /// Not the JSON expected.
    Invalid,
}

impl Error {
    /// Météo-France is down or busy for a while (no answer, cut, too many
    /// requests, a server error): worth trying again later, unlike an
    /// answer not understood.
    pub fn is_unavailable(self) -> bool {
        match self {
            Error::Unreachable | Error::Interrupted => true,
            Error::Status(status) => status == 429 || (500..600).contains(&status),
            Error::TooLarge | Error::Invalid => false,
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Unreachable => f.write_str("Météo-France unreachable"),
            Error::Status(status) => write!(f, "Météo-France: HTTP {status}"),
            Error::TooLarge => f.write_str("Météo-France: answer too large"),
            Error::Interrupted => f.write_str("Météo-France: download interrupted"),
            Error::Invalid => f.write_str("Météo-France: unexpected answer"),
        }
    }
}

impl std::error::Error for Error {}

/// GET `{api}/{path}?token=…&{query}`: its JSON, of at most
/// [`MAX_JSON_BYTES`].
pub async fn get(
    http: &reqwest::Client,
    api: &str,
    path: &str,
    query: &[(&str, &str)],
) -> Result<Value, Error> {
    get_as(http, api, path, query).await
}

/// As [`get`], read as a `T`: what `T` does not name is skipped, not kept
/// in memory (a forecast has also its hours, unused here).
pub async fn get_as<T: DeserializeOwned>(
    http: &reqwest::Client,
    api: &str,
    path: &str,
    query: &[(&str, &str)],
) -> Result<T, Error> {
    let mut response = http
        .get(format!("{api}/{path}"))
        .query(&[("token", TOKEN)])
        .query(query)
        .send()
        .await
        .map_err(|_| Error::Unreachable)?;
    if !response.status().is_success() {
        return Err(Error::Status(response.status().as_u16()));
    }
    let body = read_limited(&mut response, MAX_JSON_BYTES).await?;
    serde_json::from_slice(&body).map_err(|_| Error::Invalid)
}

/// The whole body, at most `max` bytes (a length announced beyond is
/// refused before reading), in a buffer of the length announced.
async fn read_limited(response: &mut reqwest::Response, max: usize) -> Result<Vec<u8>, Error> {
    let announced = match response.content_length() {
        Some(length) => usize::try_from(length)
            .ok()
            .filter(|length| *length <= max)
            .ok_or(Error::TooLarge)?,
        None => 0,
    };
    let mut body = Vec::with_capacity(announced);
    while let Some(chunk) = response.chunk().await.map_err(|_| Error::Interrupted)? {
        if body.len() + chunk.len() > max {
            return Err(Error::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// The places Météo-France finds for `search`, in its order (the closest
/// match first); what is not an object is left out. Out of France, the
/// names are often in English ("Moscou" finds "Moscow").
pub async fn search_places(
    http: &reqwest::Client,
    api: &str,
    search: &str,
) -> Result<Vec<Map<String, Value>>, Error> {
    match get(http, api, "places", &[("q", search)]).await? {
        Value::Array(places) => Ok(places
            .into_iter()
            .filter_map(|place| match place {
                Value::Object(place) => Some(place),
                _ => None,
            })
            .collect()),
        _ => Err(Error::Invalid),
    }
}

/// A field of a place as text (absent or null: empty).
pub fn place_field(place: &Map<String, Value>, field: &str) -> String {
    match place.get(field) {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
    }
}

/// `str(Place)` of meteofrance-api: `Paris 14 - Île-de-France (75) - FR`,
/// or `Montréal - Quebec - CA` out of France. None without name or country.
pub fn place_name(place: &Map<String, Value>) -> Option<String> {
    let name = place_field(place, "name");
    let country = place_field(place, "country");
    if name.is_empty() || country.is_empty() {
        return None;
    }
    let admin = place_field(place, "admin");
    Some(if country == "FR" {
        format!(
            "{name} - {admin} ({}) - {country}",
            place_field(place, "admin2")
        )
    } else {
        format!("{name} - {admin} - {country}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn object(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn place_names() {
        let paris = object(
            json!({"name": "Paris 14", "admin": "Île-de-France", "admin2": "75", "country": "FR"}),
        );
        assert_eq!(
            place_name(&paris).as_deref(),
            Some("Paris 14 - Île-de-France (75) - FR")
        );
        let montreal =
            object(json!({"name": "Montréal", "admin": "Quebec", "admin2": null, "country": "CA"}));
        assert_eq!(
            place_name(&montreal).as_deref(),
            Some("Montréal - Quebec - CA")
        );
        let lay =
            object(json!({"name": "L'Haÿ-les-Roses", "admin": "Île-de-France", "country": "FR"}));
        assert_eq!(
            place_name(&lay).as_deref(),
            Some("L'Haÿ-les-Roses - Île-de-France () - FR")
        );
        assert_eq!(place_name(&object(json!({"name": "x"}))), None);
    }

    /// Serves one answer, written as it is (status, headers, body), and
    /// returns the address of the service; the request is kept.
    async fn serve(answer: Vec<u8>) -> anyhow::Result<(String, tokio::task::JoinHandle<String>)> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let api = format!("http://{}", listener.local_addr()?);
        let request = tokio::spawn(async move {
            let Ok((mut socket, _)) = listener.accept().await else {
                return String::new();
            };
            let mut request = Vec::new();
            let mut byte = [0; 1];
            while !request.ends_with(b"\r\n\r\n") {
                match socket.read(&mut byte).await {
                    Ok(1) => request.push(byte[0]),
                    _ => break,
                }
            }
            let _ = socket.write_all(&answer).await;
            let _ = socket.shutdown().await;
            String::from_utf8_lossy(&request).into_owned()
        });
        Ok((api, request))
    }

    fn ok(body: &[u8]) -> Vec<u8> {
        let mut answer =
            format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len()).into_bytes();
        answer.extend_from_slice(body);
        answer
    }

    #[tokio::test]
    async fn places_are_objects_with_the_token() -> anyhow::Result<()> {
        let body = br#"[{"name": "Moscow", "country": "RU"}, "not a place", 3]"#;
        let (api, request) = serve(ok(body)).await?;
        let places = search_places(&reqwest::Client::new(), &api, "Moscou dimanche").await?;
        assert_eq!(places.len(), 1);
        assert_eq!(place_field(&places[0], "name"), "Moscow");
        let request = request.await?;
        assert!(
            request.starts_with(&format!(
                "GET /places?token={TOKEN}&q=Moscou+dimanche HTTP/1.1"
            )),
            "{request}"
        );
        Ok(())
    }

    #[tokio::test]
    async fn errors() -> anyhow::Result<()> {
        let http = reqwest::Client::new();
        let (api, _) =
            serve(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_vec()).await?;
        assert_eq!(
            get(&http, &api, "forecast", &[]).await,
            Err(Error::Status(404))
        );
        let (api, _) = serve(ok(br#"{"not": "a list"}"#)).await?;
        assert_eq!(search_places(&http, &api, "x").await, Err(Error::Invalid));
        let (api, _) = serve(ok(b"<html>")).await?;
        assert_eq!(get(&http, &api, "forecast", &[]).await, Err(Error::Invalid));
        // A port nobody listens on (bound then freed).
        let free = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let api = format!("http://{}", free.local_addr()?);
        drop(free);
        assert_eq!(
            get(&http, &api, "places", &[]).await,
            Err(Error::Unreachable)
        );
        assert_eq!(Error::Status(502).to_string(), "Météo-France: HTTP 502");
        Ok(())
    }

    /// A redirection is not followed: the token stays with Météo-France.
    #[tokio::test]
    async fn redirections_are_not_followed() -> anyhow::Result<()> {
        let (api, _) = serve(
            b"HTTP/1.1 302 Found\r\nLocation: http://192.0.2.1/\r\nContent-Length: 0\r\n\r\n"
                .to_vec(),
        )
        .await?;
        assert_eq!(
            get(&client()?, &api, "forecast", &[]).await,
            Err(Error::Status(302))
        );
        Ok(())
    }

    /// Read as a type: the fields it names, the others skipped.
    #[tokio::test]
    async fn typed_answers() -> anyhow::Result<()> {
        #[derive(Debug, PartialEq, serde::Deserialize)]
        struct Position {
            name: String,
        }
        let body = br#"{"name": "Moscow", "forecast": [{"dt": 1}, {"dt": 2}]}"#;
        let (api, _) = serve(ok(body)).await?;
        let position: Position = get_as(&client()?, &api, "forecast", &[]).await?;
        assert_eq!(position.name, "Moscow");
        let (api, _) = serve(ok(br#"{"other": 1}"#)).await?;
        let missing: Result<Position, _> = get_as(&client()?, &api, "forecast", &[]).await;
        assert_eq!(missing, Err(Error::Invalid));
        Ok(())
    }

    /// Down or busy (worth trying later), or not understood.
    #[test]
    fn unavailable_errors() {
        for error in [
            Error::Unreachable,
            Error::Interrupted,
            Error::Status(429),
            Error::Status(500),
            Error::Status(503),
            Error::Status(599),
        ] {
            assert!(error.is_unavailable(), "{error}");
        }
        for error in [
            Error::Status(302),
            Error::Status(400),
            Error::Status(404),
            Error::Status(600),
            Error::TooLarge,
            Error::Invalid,
        ] {
            assert!(!error.is_unavailable(), "{error}");
        }
    }

    /// Too large, whether announced or not (chunked).
    #[tokio::test]
    async fn large_answers_are_refused() -> anyhow::Result<()> {
        let http = reqwest::Client::new();
        let big = vec![b' '; MAX_JSON_BYTES + 1];
        let (api, _) = serve(ok(&big)).await?;
        assert_eq!(
            get(&http, &api, "forecast", &[]).await,
            Err(Error::TooLarge)
        );
        let mut chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
        for part in big.chunks(16 * 1024) {
            chunked.extend_from_slice(format!("{:x}\r\n", part.len()).as_bytes());
            chunked.extend_from_slice(part);
            chunked.extend_from_slice(b"\r\n");
        }
        chunked.extend_from_slice(b"0\r\n\r\n");
        let (api, _) = serve(chunked).await?;
        assert_eq!(
            get(&http, &api, "forecast", &[]).await,
            Err(Error::TooLarge)
        );
        // Just under the limit: read.
        let mut fits = vec![b' '; MAX_JSON_BYTES - 2];
        fits.extend_from_slice(b"[]");
        let (api, _) = serve(ok(&fits)).await?;
        assert_eq!(get(&http, &api, "places", &[]).await, Ok(json!([])));
        Ok(())
    }
}
