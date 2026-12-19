//! The recognition service of Shazam (unofficial: the endpoint of its
//! Android application, as SongRec uses it, <https://github.com/marin-m/SongRec>,
//! `src/fingerprinting/communication.rs`, GPL-3.0-or-later). Only the
//! signature computed by nabd-rs goes there, with its length and the time:
//! no position, no time zone, no identifier of the rabbit (two random UUIDs
//! a request).
//!
//! The answer is read with care: its shape is not documented and may
//! change; anything unexpected is a failure, never a panic.

use std::time::Duration;

use serde_json::{Value, json};

use crate::http::{BodyError, read_limited};

/// The whole request (TLS included) gives up after this long.
pub const TIMEOUT: Duration = Duration::from_secs(15);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Largest answer read (the answers of a match hold a few tens of kB).
const MAX_ANSWER: usize = 512 * 1024;
/// The beginning of the address; the two UUIDs follow.
const ENDPOINT: &str = "https://amp.shazam.com/discovery/v5/en/US/android/-/tag";
/// The parameters of SongRec's request.
const QUERY: &str =
    "sync=true&webv3=true&sampling=true&connected=&shazamapiversion=v3&sharehub=true&video=v3";
/// One user agent of the Android application (SongRec draws one of a hundred
/// at random; one is enough).
const USER_AGENT: &str = "Dalvik/2.1.0 (Linux; U; Android 5.0.2; VS980 4G Build/LRX22G)";
/// Longest title or artist kept (the column holds 200 characters).
pub const MAX_NAME: usize = 200;
/// Longest address kept (the column holds 500 characters).
const MAX_ADDRESS: usize = 500;

/// A song recognised.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Song {
    pub title: String,
    pub artist: String,
    /// The page of the song at Shazam: https, or empty. The cover
    /// (`track.images.coverart`, at Apple) is not read: shown in the web
    /// page, it would give Apple the IP address of the browser.
    pub link: String,
}

/// What the service answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Found(Song),
    /// The service does not know the sound.
    Unknown,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Failure {
    /// Too many requests (HTTP 429).
    #[error("too many requests")]
    Limited,
    #[error("service unreachable ({0})")]
    Unreachable(&'static str),
    #[error("HTTP {0}")]
    Refused(u16),
    #[error("unexpected answer")]
    Unexpected,
}

/// The client of the service: rustls as the rest of nabz, no redirection
/// followed.
pub fn client() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(TIMEOUT)
        .connect_timeout(CONNECT_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(USER_AGENT)
        .build()
}

/// A random UUID (version 4), in lowercase.
fn uuid() -> String {
    let mut bytes: [u8; 16] = std::array::from_fn(|_| fastrand::u8(..));
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// The address of a request: two new UUIDs, the first in capitals as the
/// application sends them.
pub fn address() -> String {
    format!("{ENDPOINT}/{}/{}?{QUERY}", uuid().to_uppercase(), uuid())
}

/// The body of a request: the signature (`data:` URI), its length and the
/// time in milliseconds (cut to 32 bits, as SongRec). SongRec also sends a
/// fixed position and time zone: the service answers as well without them
/// (tried in December 2026), so they are left out.
pub fn body(signature: &str, samplems: u64, now_ms: u64) -> Value {
    let timestamp = now_ms & u64::from(u32::MAX);
    json!({
        "signature": {"samplems": samplems, "timestamp": timestamp, "uri": signature},
        "timestamp": timestamp,
    })
}

/// Asks the service what the signature is.
pub async fn recognise(
    http: &reqwest::Client,
    signature: &str,
    samplems: u64,
) -> Result<Answer, Failure> {
    let now_ms = jiff::Timestamp::now().as_millisecond().unsigned_abs();
    let mut response = http
        .post(address())
        .header("Content-Language", "en_US")
        .json(&body(signature, samplems, now_ms))
        .send()
        .await
        .map_err(|error| Failure::Unreachable(kind(&error)))?;
    let status = response.status();
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(Failure::Limited);
    }
    if !status.is_success() {
        return Err(Failure::Refused(status.as_u16()));
    }
    let bytes = read_limited(&mut response, MAX_ANSWER)
        .await
        .map_err(|error| match error {
            BodyError::TooLarge => Failure::Unexpected,
            BodyError::Interrupted | BodyError::Invalid => Failure::Unreachable("interrupted"),
        })?;
    let answer: Value = serde_json::from_slice(&bytes).map_err(|_| Failure::Unexpected)?;
    parse(&answer)
}

fn kind(error: &reqwest::Error) -> &'static str {
    if error.is_timeout() {
        "timeout"
    } else if error.is_connect() {
        "connection"
    } else {
        "network"
    }
}

/// A name of the answer as said and shown: no control characters, spaces
/// trimmed, cut at [`MAX_NAME`] characters.
fn name(value: &Value) -> Option<String> {
    let text: String = value
        .as_str()?
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let text: String = text.trim().chars().take(MAX_NAME).collect();
    (!text.is_empty()).then_some(text)
}

/// An address of the answer, if it is https and not too long.
fn https(value: &Value) -> String {
    value
        .as_str()
        .filter(|address| {
            address.starts_with("https://")
                && address.len() <= MAX_ADDRESS
                && !address.chars().any(|c| c.is_control() || c.is_whitespace())
        })
        .unwrap_or_default()
        .to_owned()
}

/// The song of an answer: `track.title` and `track.subtitle` (the artist);
/// no match is `matches: []` without a track.
pub fn parse(answer: &Value) -> Result<Answer, Failure> {
    let track = &answer["track"];
    if track.is_null() {
        return match answer["matches"].as_array() {
            Some(matches) if matches.is_empty() => Ok(Answer::Unknown),
            _ => Err(Failure::Unexpected),
        };
    }
    let (Some(title), Some(artist)) = (name(&track["title"]), name(&track["subtitle"])) else {
        return Err(Failure::Unexpected);
    };
    Ok(Answer::Found(Song {
        title,
        artist,
        link: https(&track["url"]),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_match() {
        // The shape of a real answer (December 2026), shortened.
        let answer = json!({
            "matches": [{"id": "247597024", "offset": 60.004, "timeskew": 4.1e-05, "frequencyskew": 0.0}],
            "timestamp": 2_397_230_030_u64,
            "track": {
                "layout": "5",
                "type": "MUSIC",
                "key": "20066955",
                "title": "Bohemian Rhapsody",
                "subtitle": "Queen",
                "images": {"coverart": "https://is1-ssl.mzstatic.com/image/thumb/a/400x400cc.jpg"},
                "url": "https://www.shazam.com/track/20066955/bohemian-rhapsody",
                "sections": [{"type": "SONG"}]
            },
            "tagid": "X"
        });
        assert_eq!(
            parse(&answer),
            Ok(Answer::Found(Song {
                title: "Bohemian Rhapsody".into(),
                artist: "Queen".into(),
                link: "https://www.shazam.com/track/20066955/bohemian-rhapsody".into(),
            }))
        );
    }

    #[test]
    fn no_match() {
        let answer = json!({"matches": [], "tagid": "X", "retryms": 12000});
        assert_eq!(parse(&answer), Ok(Answer::Unknown));
    }

    #[test]
    fn odd_answers_fail_without_panic() {
        for answer in [
            json!({}),
            json!([]),
            json!(null),
            json!("matches"),
            json!({"matches": "none"}),
            json!({"matches": [{"id": "1"}]}),
            json!({"track": {}}),
            json!({"track": {"title": "T"}}),
            json!({"track": {"title": 3, "subtitle": "A"}}),
            json!({"track": {"title": "  ", "subtitle": "A"}}),
            json!({"track": []}),
        ] {
            assert_eq!(parse(&answer), Err(Failure::Unexpected), "{answer}");
        }
    }

    #[test]
    fn names_and_addresses_cleaned() -> Result<(), Failure> {
        let long = "é".repeat(MAX_NAME + 20);
        let answer = json!({"track": {
            "title": " Le\nlac\u{7} ",
            "subtitle": long,
            "url": "http://www.shazam.com/track/1",
        }});
        let Answer::Found(song) = parse(&answer)? else {
            return Err(Failure::Unexpected);
        };
        assert_eq!(song.title, "Le lac");
        assert_eq!(song.artist.chars().count(), MAX_NAME);
        assert_eq!(song.link, "");
        let spaced = json!({"track": {"title": "T", "subtitle": "A", "url": "https://a b"}});
        assert!(matches!(parse(&spaced)?, Answer::Found(Song { link, .. }) if link.is_empty()));
        let too_long = format!("https://{}", "a".repeat(MAX_ADDRESS));
        let long_url = json!({"track": {"title": "T", "subtitle": "A", "url": too_long}});
        assert!(matches!(parse(&long_url)?, Answer::Found(Song { link, .. }) if link.is_empty()));
        Ok(())
    }

    #[test]
    fn request_sends_the_signature_only() {
        let body = body(
            "data:audio/vnd.shazam.sig;base64,AAAA",
            10_000,
            (1 << 40) + 5,
        );
        assert_eq!(
            body["signature"]["uri"],
            "data:audio/vnd.shazam.sig;base64,AAAA"
        );
        assert_eq!(body["signature"]["samplems"], 10_000);
        // Cut to 32 bits, as SongRec.
        assert_eq!(body["timestamp"], 5);
        let mut keys: Vec<&str> = body
            .as_object()
            .map(|object| object.keys().map(String::as_str).collect())
            .unwrap_or_default();
        keys.sort_unstable();
        assert_eq!(keys, ["signature", "timestamp"]);
    }

    #[test]
    fn addresses_of_requests() {
        let first = address();
        let second = address();
        assert_ne!(first, second);
        assert!(first.starts_with("https://amp.shazam.com/discovery/v5/en/US/android/-/tag/"));
        let tag = first
            .trim_start_matches(ENDPOINT)
            .split('?')
            .next()
            .unwrap_or_default();
        let [upper, lower]: [&str; 2] = tag
            .trim_start_matches('/')
            .split('/')
            .collect::<Vec<_>>()
            .try_into()
            .unwrap_or_default();
        assert_eq!(upper.len(), 36);
        assert_eq!(upper, upper.to_uppercase());
        assert_eq!(lower, lower.to_lowercase());
        assert_eq!(lower.as_bytes()[14], b'4');
        assert!(matches!(lower.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
    }
}
