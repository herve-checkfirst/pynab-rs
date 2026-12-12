//! What the rabbit can be asked to do from outside (Telegram, Nostr, MQTT,
//! the NFC tags): the packets for nabd and the settings they change, in one
//! place, so that every channel does the same thing (pynab #453).

use serde_json::{Value, json};
use tokio_postgres::Client;

use crate::choreographies::{self, Library, Usage};
use crate::nabd::Nabd;

/// Sleep or wake up now, whatever the schedule of the clock says: the
/// override holds until the next scheduled change, as the sleep tag (send
/// `sleep_packet` after it).
pub async fn override_schedule(db: &Client, asleep: bool) {
    if let Err(error) = crate::services::clock::set_override(db, Some(asleep)).await {
        tracing::error!(%error, "clock override");
    }
}

pub fn sleep_packet(asleep: bool) -> Value {
    if asleep {
        json!({"type": "sleep"})
    } else {
        json!({"type": "wakeup"})
    }
}

/// Shuts the rabbit down (`shutdown`) or reboots it (`reboot`).
pub fn shutdown_packet(mode: &str) -> Value {
    json!({"type": "shutdown", "mode": mode})
}

/// The tai chi, with the choreography chosen for it if any.
pub async fn taichi(library: &Library, expiration: &str) -> Value {
    let mut packet = choreographies::command(crate::services::random::TAICHI, expiration);
    library.apply(Usage::Taichi, &mut packet).await;
    packet
}

/// A mood at random (the surprise), with its choreography if any.
pub async fn mood(library: &Library, expiration: &str) -> Value {
    let mut packet = json!({
        "type": "message",
        "signature": {"audio": ["nabsurprised/respirations/*.mp3"]},
        "body": [{"audio": ["nabsurprised/*.mp3"]}],
        "expiration": expiration,
    });
    library.apply(Usage::Surprise, &mut packet).await;
    packet
}

/// A saved choreography; None if it is not (or no longer) saved.
pub async fn dance(library: &Library, name: &str, expiration: &str) -> Option<Value> {
    let choreography = library.named(name).await?;
    Some(choreographies::command(&choreography, expiration))
}

/// A radio stream, after the jingle of nabradio.
pub fn radio(stream: &str, expiration: &str) -> Value {
    json!({
        "type": "message",
        "signature": {"audio": ["nabradio/*.mp3"]},
        "body": [{"audio": [stream]}],
        "expiration": expiration,
    })
}

/// A radio of the NFC tags (page Tags NFC): the uid of its tag, its
/// stream, and its name in a list (the stream has no other).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Radio {
    pub uid: String,
    pub label: String,
    pub stream: String,
}

/// The radios of `json_data_base` of nabradio (`{uid: stream}`), in the
/// order of the uids, empty streams left out.
pub fn radios_of(json_data_base: &str) -> Vec<Radio> {
    let Ok(base) = serde_json::from_str::<serde_json::Map<String, Value>>(json_data_base) else {
        return Vec::new();
    };
    // Sorted here: the order of a Map depends on a feature of serde_json.
    let mut radios: Vec<Radio> = base
        .iter()
        .filter_map(|(uid, value)| {
            let stream = value.as_str()?.trim();
            (!stream.is_empty()).then(|| Radio {
                uid: uid.clone(),
                label: radio_label(stream),
                stream: stream.to_owned(),
            })
        })
        .collect();
    radios.sort_unstable_by(|a, b| a.uid.cmp(&b.uid));
    // Two radios of the same name (`live`, `stream`…): the site of each.
    let names: Vec<String> = radios
        .iter()
        .map(|radio| radio.label.to_lowercase())
        .collect();
    for radio in &mut radios {
        let name = radio.label.to_lowercase();
        let shared = names.iter().filter(|other| **other == name).count() > 1;
        if (shared || GENERIC_NAMES.contains(&name.as_str()))
            && let Some(site) = site(&radio.stream).filter(|site| *site != radio.label)
        {
            radio.label = format!("{site} / {}", radio.label);
        }
    }
    radios
}

/// Names of files that say nothing of their radio.
const GENERIC_NAMES: [&str; 8] = [
    "live", "stream", "listen", "radio", "play", "index", "direct", "audio",
];

/// The site of a stream, without `www.`.
fn site(stream: &str) -> Option<String> {
    let url = reqwest::Url::parse(stream).ok()?;
    let host = url.host_str()?;
    Some(host.strip_prefix("www.").unwrap_or(host).to_owned())
}

/// The name of a stream in a list: its file without the extension
/// (`fip-midfi`), else its site; never its query (it may hold a key).
fn radio_label(stream: &str) -> String {
    let Ok(url) = reqwest::Url::parse(stream) else {
        return "Radio".to_owned();
    };
    let file = url
        .path_segments()
        .and_then(|mut segments| segments.next_back())
        .map(|file| file.rsplit_once('.').map_or(file, |(stem, _)| stem))
        .filter(|stem| !stem.is_empty());
    match (file, site(stream)) {
        (Some(file), _) => file.to_owned(),
        (None, Some(site)) => site,
        (None, None) => "Radio".to_owned(),
    }
}

/// The radios of the NFC tags.
pub async fn radios(db: &Client) -> Result<Vec<Radio>, tokio_postgres::Error> {
    let row = db
        .query_opt(
            "SELECT json_data_base FROM nabradio_config WHERE id = 1",
            &[],
        )
        .await
        .inspect_err(|error| tracing::warn!(%error, "reading the radios"))?;
    let base: Option<String> = match row {
        Some(row) => row.try_get(0)?,
        None => None,
    };
    Ok(base.as_deref().map(radios_of).unwrap_or_default())
}

/// The sound of a request that cannot be done (a tag without its target…).
pub fn abort_packet(expiration: &str) -> Value {
    json!({
        "type": "command",
        "sequence": [{"audio": ["nabd/abort.wav"]}],
        "expiration": expiration,
    })
}

/// Why a podcast cannot be played.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PodcastRefusal {
    /// No podcast of this number (or, from Home Assistant, of this name) on
    /// the card: removed since.
    Unknown,
    /// No episode downloaded yet.
    NotDownloaded,
    /// The feeds could not be read.
    Unreadable,
}

async fn feeds(db: &Client) -> Result<Vec<crate::podcasts::Feed>, PodcastRefusal> {
    crate::podcasts::feeds(db).await.map_err(|error| {
        tracing::warn!(error = format!("{error:#}"), "podcasts: reading the feeds");
        PodcastRefusal::Unreadable
    })
}

/// The podcasts with an episode to play: (feed id, name), by name.
pub async fn podcasts(db: &Client) -> Result<Vec<(i32, String)>, PodcastRefusal> {
    let mut playable = Vec::new();
    for feed in feeds(db).await? {
        if feed.episode().await.is_some() {
            playable.push((feed.id, feed.name));
        }
    }
    Ok(playable)
}

/// The latest episode of a podcast, played to its end (then listened to).
pub async fn podcast(db: &Client, feed_id: i32, expiration: &str) -> Result<Value, PodcastRefusal> {
    let feeds = feeds(db).await?;
    let feed = feeds.iter().find(|feed| feed.id == feed_id);
    play_podcast(feed, expiration).await
}

/// The same, the podcast found by its name (Home Assistant).
pub async fn podcast_named(
    db: &Client,
    name: &str,
    expiration: &str,
) -> Result<Value, PodcastRefusal> {
    let feeds = feeds(db).await?;
    let feed = feeds.iter().find(|feed| feed.name == name);
    play_podcast(feed, expiration).await
}

async fn play_podcast(
    feed: Option<&crate::podcasts::Feed>,
    expiration: &str,
) -> Result<Value, PodcastRefusal> {
    let feed = feed.ok_or(PodcastRefusal::Unknown)?;
    if feed.episode().await.is_none() {
        return Err(PodcastRefusal::NotDownloaded);
    }
    Ok(crate::podcasts::play_packet(
        feed.id,
        &feed.episode_file,
        &feed.episode_guid,
        expiration,
    ))
}

/// Why the weather cannot be said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherRefusal {
    /// No city in the Weather card.
    NoPlace,
    /// The settings could not be read.
    Unreadable,
}

/// The weather of today then tomorrow, said by the weather service (as the
/// voice command).
pub async fn say_weather(db: &Client, nabd: &Nabd) -> Result<(), WeatherRefusal> {
    let place = db
        .query_opt(
            "SELECT location IS NOT NULL FROM nabweatherd_config WHERE id = 1",
            &[],
        )
        .await;
    match place {
        Ok(Some(row)) if row.try_get::<_, bool>(0).unwrap_or(false) => {}
        Ok(_) => return Err(WeatherRefusal::NoPlace),
        Err(error) => {
            tracing::warn!(%error, "reading the weather settings");
            return Err(WeatherRefusal::Unreadable);
        }
    }
    let today = crate::services::local_now().date();
    for request in crate::services::info::weather::today_and_tomorrow(today) {
        nabd.inject(request);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn packets() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let library = Library::at(directory.path());
        let taichi = taichi(&library, "2026-12-05T12:00:00Z").await;
        assert_eq!(
            taichi["sequence"][0]["choreography"],
            crate::services::random::TAICHI
        );
        assert_eq!(taichi["expiration"], "2026-12-05T12:00:00Z");
        let mood = mood(&library, "2026-12-05T12:00:00Z").await;
        assert_eq!(mood["body"][0]["audio"][0], "nabsurprised/*.mp3");
        assert_eq!(dance(&library, "absente", "x").await, None);
        assert_eq!(sleep_packet(true), json!({"type": "sleep"}));
        assert_eq!(sleep_packet(false), json!({"type": "wakeup"}));
        let radio = radio("http://radio.example/fip.mp3", "x");
        assert_eq!(radio["body"][0]["audio"][0], "http://radio.example/fip.mp3");
        assert_eq!(radio["signature"]["audio"][0], "nabradio/*.mp3");
        Ok(())
    }

    #[test]
    fn radios_of_the_tags() {
        let base = r#"{"d0:09": "http://b.example/live/fip-midfi.mp3?key=s3cret",
            "d0:02": "  ", "d0:05": "https://a.example/", "d0:01": 3}"#;
        let radios = radios_of(base);
        let labels: Vec<(&str, &str)> = radios
            .iter()
            .map(|radio| (radio.uid.as_str(), radio.label.as_str()))
            .collect();
        assert_eq!(labels, [("d0:05", "a.example"), ("d0:09", "fip-midfi")]);
        assert_eq!(
            radios[1].stream,
            "http://b.example/live/fip-midfi.mp3?key=s3cret"
        );
        assert!(radios_of("").is_empty());
        assert!(radios_of("[]").is_empty());
        assert_eq!(radio_label("pas une adresse"), "Radio");
    }

    /// Streams named `live` or `stream`, or two of the same name: told
    /// apart by their sites.
    #[test]
    fn radios_of_the_same_name() {
        let base = r#"{"d0:01": "https://www.radio-a.example/live",
            "d0:02": "https://radio-b.example/stream.mp3",
            "d0:03": "https://c.example/jazz.mp3", "d0:04": "https://d.example/jazz.mp3",
            "d0:05": "https://e.example/fip-midfi.mp3"}"#;
        let labels: Vec<String> = radios_of(base)
            .into_iter()
            .map(|radio| radio.label)
            .collect();
        assert_eq!(
            labels,
            [
                "radio-a.example / live",
                "radio-b.example / stream",
                "c.example / jazz",
                "d.example / jazz",
                "fip-midfi",
            ]
        );
    }
}
