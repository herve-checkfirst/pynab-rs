//! Radio, Webhook and IFTTT: actions of NFC tags (replace the Python
//! daemons nabradio, nabwebhook and nabiftttd); the tags of the
//! application nabchor, which play a choreography saved in the web page
//! (chosen per tag on the NFC page, kept in usages.json: see
//! choreographies.rs); those of the application nabshutdown, which shut
//! the rabbit down or reboot it (pynab #418); and those of nabpodcastd,
//! which play the latest episode of a podcast (pynab #22).
//!
//! Each tag (by its uid) has a radio stream, a URL or an IFTTT event name,
//! chosen on the card's tag page and kept as JSON in `json_data_base`
//! ({uid: value}).
//!
//! The voice command `nabradio/play` plays the stream of the first radio
//! tag (see `first_stream`).

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use serde_json::json;
use tokio_postgres::Client;

use crate::choreographies::{self, Library};
use crate::nabd::{self, Event, Nabd};

/// Value of a tag in `json_data_base` (None: unknown tag or unreadable).
pub fn tag_value(json_data_base: &str, uid: &str) -> Option<String> {
    let base: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(json_data_base).ok()?;
    base.get(uid)?
        .as_str()
        .map(str::to_owned)
        .filter(|value| !value.is_empty())
}

/// Stream played by the voice: the first non-empty value of
/// `json_data_base`, in the order of the keys (the uids, sorted).
pub fn first_stream(json_data_base: &str) -> Option<String> {
    let base: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(json_data_base).ok()?;
    // Sorted here: the order of a Map depends on a feature of serde_json.
    let mut streams: Vec<(&String, &str)> = base
        .iter()
        .filter_map(|(uid, value)| value.as_str().map(|stream| (uid, stream.trim())))
        .filter(|(_, stream)| !stream.is_empty())
        .collect();
    streams.sort_unstable();
    streams.first().map(|(_, stream)| (*stream).to_owned())
}

/// Host of a webhook URL, the only part logged: the path or the query
/// often holds a secret.
pub fn url_host(url: &str) -> String {
    reqwest::Url::parse(url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_else(|| "invalid URL".to_owned())
}

/// `json_data_base` of a card (None: no settings yet).
async fn data_base(db: &Client, table: &str) -> Result<Option<String>> {
    let row = db
        .query_opt(
            &format!("SELECT json_data_base FROM {table} WHERE id = 1"),
            &[],
        )
        .await?;
    Ok(match row {
        Some(row) => row.try_get(0)?,
        None => None,
    })
}

async fn value_of(db: &Client, table: &str, uid: &str) -> Result<Option<String>> {
    Ok(data_base(db, table)
        .await?
        .and_then(|base| tag_value(&base, uid)))
}

/// Plays a radio stream, after the jingle of nabradio.
async fn play_radio(nabd: &Nabd, stream: &str) -> Result<()> {
    tracing::info!(stream, "radio");
    nabd.send(&json!({
        "type": "message",
        "signature": {"audio": ["nabradio/*.mp3"]},
        "body": [{"audio": [stream]}],
        "expiration": super::expires_in(TAG_EXPIRATION_MINUTES),
    }))
    .await
}

/// What a tag asks is done within this many minutes, or never.
const TAG_EXPIRATION_MINUTES: i64 = 1;

/// A tag without its target (no stream, URL, choreography or podcast):
/// the sound of a request that cannot be done, as for every application.
async fn without_target(nabd: &Nabd) -> Result<()> {
    nabd.send(&crate::actions::abort_packet(&super::expires_in(
        TAG_EXPIRATION_MINUTES,
    )))
    .await
}

/// A shutdown tag is obeyed only this long after nabz started: a tag left
/// on the nose would otherwise stop the rabbit at each start (a reboot tag:
/// in a loop).
const SHUTDOWN_GRACE: Duration = Duration::from_secs(60);

/// Is a shutdown tag obeyed, `since_start` after nabz started?
pub fn shutdown_obeyed(since_start: Duration) -> bool {
    since_start >= SHUTDOWN_GRACE
}

/// Plays the radio, calls the webhook or triggers IFTTT for each tag put
/// on the nose, plays a choreography or the latest episode of a podcast, or
/// shuts the rabbit down; plays the radio when asked by the voice; runs
/// until nabd goes away.
pub async fn run(db: Arc<Client>, nabd: Arc<Nabd>) -> Result<()> {
    let started = tokio::time::Instant::now();
    let mut events = nabd.subscribe();
    // No redirection: a webhook could send the request to nabz's own
    // interface (http://127.0.0.1/…) or to the local network.
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    while let Some(event) = nabd::next_event(&mut events).await {
        let (app, uid, data) = match event {
            Event::Rfid { app, uid, data } => (app, uid, data),
            Event::Asr { intent, .. } if intent == "nabradio/play" => {
                let stream = data_base(&db, "nabradio_config")
                    .await?
                    .and_then(|base| first_stream(&base));
                match stream {
                    Some(stream) => play_radio(&nabd, &stream).await?,
                    None => {
                        tracing::warn!("radio asked by the voice, but no radio tag has a stream")
                    }
                }
                continue;
            }
            _ => continue,
        };
        match app.as_str() {
            "nabshutdown" => {
                let mode = nabtags::shutdown_mode(data.as_deref());
                if !shutdown_obeyed(started.elapsed()) {
                    tracing::warn!(mode, "shutdown tag ignored: the rabbit has just started");
                    continue;
                }
                tracing::info!(mode, "shutdown tag");
                nabd.send(&crate::actions::shutdown_packet(mode)).await?;
            }
            "nabpodcastd" => {
                let Some(feed) = data.as_deref().and_then(|data| data.trim().parse().ok()) else {
                    tracing::warn!(uid, "podcast tag without a podcast");
                    without_target(&nabd).await?;
                    continue;
                };
                let expiration = super::expires_in(TAG_EXPIRATION_MINUTES);
                match crate::actions::podcast(&db, feed, &expiration).await {
                    Ok(packet) => nabd.send(&packet).await?,
                    Err(refusal) => {
                        tracing::warn!(uid, feed, ?refusal, "podcast tag");
                        without_target(&nabd).await?;
                    }
                }
            }
            "nabchor" => {
                let Some(choreography) = Library::default().for_tag(&uid).await else {
                    tracing::warn!(uid, "choreography tag without a saved choreography");
                    without_target(&nabd).await?;
                    continue;
                };
                let expiration = super::expires_in(TAG_EXPIRATION_MINUTES);
                nabd.send(&choreographies::command(&choreography, &expiration))
                    .await?;
            }
            "nabradio" => {
                let Some(stream) = value_of(&db, "nabradio_config", &uid).await? else {
                    tracing::warn!(uid, "radio tag without stream");
                    without_target(&nabd).await?;
                    continue;
                };
                play_radio(&nabd, &stream).await?;
            }
            "nabwebhook" => {
                let Some(url) = value_of(&db, "nabwebhook_config", &uid).await? else {
                    tracing::warn!(uid, "webhook tag without URL");
                    without_target(&nabd).await?;
                    continue;
                };
                let host = url_host(&url);
                tracing::info!(host, "webhook");
                match http.get(&url).send().await {
                    Ok(response) => {
                        tracing::info!(host, status = %response.status(), "webhook called")
                    }
                    Err(error) => tracing::warn!(host, error = %error.without_url(), "webhook"),
                }
            }
            "nabiftttd" => {
                let event = value_of(&db, "nabiftttd_config", &uid)
                    .await?
                    .unwrap_or_else(|| "NO_EVENT_NAME".to_owned());
                let key: Option<String> = match db
                    .query_opt("SELECT ifttt_key FROM nabiftttd_config WHERE id = 1", &[])
                    .await?
                {
                    Some(row) => row.try_get(0)?,
                    None => None,
                };
                let key = key.filter(|key| !key.is_empty());
                let Some(key) = key else {
                    tracing::warn!("IFTTT tag without key on the card");
                    continue;
                };
                tracing::info!(event, "IFTTT");
                let result = http
                    .get(format!(
                        "https://maker.ifttt.com/trigger/{event}/with/key/{key}"
                    ))
                    .query(&[("value1", uid.as_str()), ("value2", "❤️"), ("value3", "🐇")])
                    .send()
                    .await;
                match result {
                    Ok(response) => tracing::info!(status = %response.status(), "IFTTT called"),
                    // The URL holds the key: only the kind of error is logged.
                    Err(error) => tracing::warn!(timeout = error.is_timeout(), "IFTTT unreachable"),
                }
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shutdown or reboot tag left on the nose: not obeyed at start.
    #[test]
    fn shutdown_tags_after_the_start() {
        assert!(!shutdown_obeyed(Duration::ZERO));
        assert!(!shutdown_obeyed(Duration::from_secs(59)));
        assert!(shutdown_obeyed(Duration::from_secs(60)));
    }

    #[test]
    fn tag_values() {
        let base = r#"{"d0:02:1a": "http://radio.example/stream", "d0:03": ""}"#;
        assert_eq!(
            tag_value(base, "d0:02:1a").as_deref(),
            Some("http://radio.example/stream")
        );
        assert_eq!(tag_value(base, "d0:03"), None);
        assert_eq!(tag_value(base, "inconnu"), None);
        assert_eq!(tag_value("", "d0:02:1a"), None);
        assert_eq!(tag_value("[]", "d0:02:1a"), None);
    }

    #[test]
    fn radio_of_the_voice() {
        let base = r#"{"d0:09": "http://b.example/b", "d0:02": "  ", "d0:05": "http://a.example/a", "d0:01": 3}"#;
        assert_eq!(first_stream(base).as_deref(), Some("http://a.example/a"));
        assert_eq!(first_stream(r#"{"d0:02": ""}"#), None);
        assert_eq!(first_stream("{}"), None);
        assert_eq!(first_stream(""), None);
        assert_eq!(first_stream("[]"), None);
    }

    #[test]
    fn only_the_host_of_a_webhook_is_logged() {
        assert_eq!(
            url_host("https://user:secret@hooks.example.org/t/abc123?key=s3cret"),
            "hooks.example.org"
        );
        assert_eq!(url_host("not a url"), "invalid URL");
    }
}
