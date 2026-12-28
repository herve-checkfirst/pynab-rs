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
//! The voice command `nabradio/play` plays the first radio of the list
//! (the Radio card of the Services page: `actions::radios`).

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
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

/// Host of a URL (a webhook, a radio stream), the only part logged: the path or the query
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

/// Plays a radio stream, after the jingle of nabradio (`actions::radio`).
async fn play_radio(nabd: &Nabd, stream: &str) -> Result<()> {
    tracing::info!(host = url_host(stream), "radio");
    nabd.send(&crate::actions::radio(
        stream,
        &super::expires_in(TAG_EXPIRATION_MINUTES),
    ))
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
    let mut events = nabd.events();
    // Never the rabbit itself (its own interface, http://127.0.0.1/…), by
    // a name, an address or a redirection; the local network is allowed.
    let http = crate::http::to_the_owner(Duration::from_secs(10))?;
    while let Some(event) = nabd::next_event(&mut events).await {
        let (app, uid, data) = match event {
            Event::Rfid { app, uid, data } => (app, uid, data),
            Event::Asr { intent, .. } if intent == "nabradio/play" => {
                match crate::actions::radios(&db).await?.into_iter().next() {
                    Some(radio) => play_radio(&nabd, &radio.stream).await?,
                    None => {
                        tracing::warn!("radio asked by the voice, but the list has no radio");
                        without_target(&nabd).await?;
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
                if reqwest::Url::parse(&url).is_ok_and(|url| crate::http::is_rabbit_literal(&url)) {
                    tracing::warn!(host, "webhook to the rabbit itself: not called");
                    continue;
                }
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

    /// The voice command "radio": the failure sound without a radio, then
    /// the first radio of the list; with favourites, the first of them.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn radio_of_the_voice_postgres() -> anyhow::Result<()> {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let db = Arc::new(crate::testdb::scratch_database("nabz_radio_voix").await?);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?.to_string();
        let (connected, accepted) = tokio::join!(Nabd::connect(&address, &[]), listener.accept());
        let (nabd, _state, reader) = connected?;
        tokio::spawn(reader.run());
        let service = tokio::spawn(run(Arc::clone(&db), Arc::new(nabd)));
        let (read, mut write) = accepted?.0.into_split();
        let mut lines = BufReader::new(read).lines();
        let mut ask = async || -> anyhow::Result<serde_json::Value> {
            write
                .write_all(b"{\"type\":\"asr_event\",\"nlu\":{\"intent\":\"nabradio/play\"}}\n")
                .await?;
            let line = tokio::time::timeout(Duration::from_secs(5), lines.next_line())
                .await??
                .ok_or_else(|| anyhow::anyhow!("no packet: the connection closed"))?;
            Ok(serde_json::from_str(&line)?)
        };
        assert_eq!(ask().await?["sequence"][0]["audio"][0], "nabd/abort.wav");
        db.batch_execute(
            "INSERT INTO nabradio_station (name, url) VALUES \
             ('Jazz', 'https://radio.example/jazz.mp3'), ('FIP', 'https://radio.example/fip.mp3')",
        )
        .await?;
        let packet = ask().await?;
        assert_eq!(packet["type"], "message");
        assert_eq!(
            packet["body"][0]["audio"][0],
            "https://radio.example/jazz.mp3"
        );
        db.batch_execute("UPDATE nabradio_station SET favorite = true WHERE name = 'FIP'")
            .await?;
        assert_eq!(
            ask().await?["body"][0]["audio"][0],
            "https://radio.example/fip.mp3"
        );
        service.abort();
        Ok(())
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
