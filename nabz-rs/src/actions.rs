//! What the rabbit can be asked to do from outside (Telegram, Nostr, MQTT,
//! the NFC tags, the gestures): the packets for nabd and the settings they change, in one
//! place, so that every channel does the same thing (pynab #453).

use serde_json::{Value, json};
use tokio_postgres::Client;

use crate::choreographies::{self, Library, Usage};
use crate::nabd::Nabd;

/// Sleep or wake up now, whatever the schedule of the clock says: the
/// override holds until the next scheduled change, as the sleep tag.
async fn override_schedule(db: &Client, asleep: bool) {
    if let Err(error) = crate::services::clock::set_override(db, Some(asleep)).await {
        tracing::error!(%error, "clock override");
    }
}

/// Sleep (true) or wake up now, the same on every channel (Telegram,
/// Nostr, MQTT, the address of the automations): the override of the
/// schedule, and at sleep the music of a phone stopped at once (the
/// Bluetooth speaker), as the voice and the Clock tag do. The packet to
/// send to nabd.
pub async fn sleep_now(db: &Client, bedtime: &crate::speaker::Bedtime, asleep: bool) -> Value {
    override_schedule(db, asleep).await;
    if asleep {
        bedtime.ring();
    }
    sleep_packet(asleep)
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

/// A radio of the list (the Radio card of the Services page, table
/// nabradio_station): its id, its name and its stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Radio {
    pub id: i32,
    pub name: String,
    pub stream: String,
}

/// The radios of the list: the favourites first (the star of the card,
/// 1.16), then in the order they were added. The first is the radio of the
/// voice and of the gesture « radio ».
pub async fn radios(db: &Client) -> Result<Vec<Radio>, tokio_postgres::Error> {
    let rows = db
        .query(
            "SELECT id, name, url FROM nabradio_station ORDER BY favorite DESC, id",
            &[],
        )
        .await
        .inspect_err(|error| tracing::warn!(%error, "reading the radios"))?;
    rows.iter()
        .map(|row| {
            Ok(Radio {
                id: row.try_get(0)?,
                name: row.try_get(1)?,
                stream: row.try_get(2)?,
            })
        })
        .collect()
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

/// The room said by the rabbit: its temperature, then the word of the air
/// if its voice is ready; the sound of a refusal without a sensor or a
/// measure (the action `climate` of a gesture; the button of the Rabbit
/// page in nabweb-rs builds the same packet, `nabclient::climate::
/// announcement`). The board corrected by the database (the default
/// settings if it cannot be read).
pub async fn say_climate(db: &Client, nabd: &Nabd) {
    use crate::climate;
    let expiration = crate::services::expires_in(nabclient::climate::SAID_WITHIN_MINUTES);
    let measured = climate::ask(crate::nabd::ADDRESS).await;
    let packet = match measured.reading() {
        Some(reading) => {
            let settings = climate::settings(db).await.unwrap_or_else(|error| {
                tracing::warn!(%error, "room: reading nabd_climate");
                climate::Settings::default()
            });
            climate::announcement(
                reading.board,
                &settings,
                climate::speech(db).await,
                &climate::voices(),
                &expiration,
            )
        }
        None => abort_packet(&expiration),
    };
    if let Err(error) = nabd.send(&packet).await {
        tracing::warn!(error = format!("{error:#}"), "room not said");
    }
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

    /// The radios of the list, in the order they were added; the
    /// favourites first, in that order too.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn radios_postgres() -> anyhow::Result<()> {
        let db = crate::testdb::scratch_database("nabz_test_radios").await?;
        assert_eq!(radios(&db).await?, []);
        db.batch_execute(
            "INSERT INTO nabradio_station (name, url) VALUES \
             ('Jazz', 'https://jazz.example/live.mp3'), ('FIP', 'https://fip.example/fip.mp3')",
        )
        .await?;
        let names: Vec<String> = radios(&db)
            .await?
            .into_iter()
            .map(|radio| radio.name)
            .collect();
        assert_eq!(names, ["Jazz", "FIP"]);
        db.batch_execute(
            "INSERT INTO nabradio_station (name, url, favorite) VALUES \
             ('Rock', 'https://rock.example/live.mp3', true); \
             UPDATE nabradio_station SET favorite = true WHERE name = 'FIP'",
        )
        .await?;
        let names: Vec<String> = radios(&db)
            .await?
            .into_iter()
            .map(|radio| radio.name)
            .collect();
        assert_eq!(names, ["FIP", "Rock", "Jazz"]);
        Ok(())
    }
}
