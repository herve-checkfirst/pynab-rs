//! Configuration of nabd in the pynab database, a single row each: the
//! locale (table nabd_config; pynab: nabd/i18n.py) and the colour of the
//! heartbeat (table nabd_heartbeat, nabz 1.9.1: migration 0010 of
//! nabweb-rs), the actions of the gestures (table nabd_gesture, nabz 1.12:
//! migration 0013) and the correction of the room (table nabd_climate, nabz
//! 1.12: migration 0014) and how the gestures are recognised (table
//! nabd_gesture_tuning, nabz 1.14: migration 0016). Each is a slot of the `config-update` packet of
//! nabd ([`Slot`]), read by [`read`].

use anyhow::{Context, Result};
use nabclient::climate::Correction;
use nabclient::colours::{DEFAULT_HEARTBEAT, Rgb, parse_heartbeat};
use nabclient::gestures::Tuning;

/// A connection that does not come within 3 s fails: the reads at start try
/// again later, a `config-update` keeps what it knows.
const POSTGRES: &str = "host=/var/run/postgresql user=pynab dbname=pynab connect_timeout=3";
pub const DEFAULT_LOCALE: &str = "fr_FR";

/// A setting of nabd, by the slot of its `config-update`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Locale,
    Heartbeat,
    Gestures,
    Climate,
    GestureTuning,
}

impl Slot {
    pub const ALL: [Slot; 5] = [
        Slot::Locale,
        Slot::Heartbeat,
        Slot::Gestures,
        Slot::Climate,
        Slot::GestureTuning,
    ];

    /// The slot of this name in a `config-update`.
    pub fn of(name: &str) -> Option<Slot> {
        Slot::ALL.into_iter().find(|slot| slot.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            Slot::Locale => "locale",
            Slot::Heartbeat => "heartbeat",
            Slot::Gestures => "gestures",
            Slot::Climate => "climate",
            Slot::GestureTuning => "gesture_tuning",
        }
    }
}

/// A setting read.
#[derive(Debug, Clone, PartialEq)]
pub enum Setting {
    Locale(String),
    Heartbeat(Rgb),
    Gestures(Vec<(String, String)>),
    Climate(Correction),
    GestureTuning(Tuning),
}

/// Reads the setting of `slot`.
pub async fn read(slot: Slot) -> Result<Setting> {
    Ok(match slot {
        Slot::Locale => Setting::Locale(locale().await?),
        Slot::Heartbeat => Setting::Heartbeat(heartbeat().await?),
        Slot::Gestures => Setting::Gestures(gestures().await?),
        Slot::Climate => Setting::Climate(climate().await?),
        Slot::GestureTuning => Setting::GestureTuning(gesture_tuning().await?),
    })
}

async fn locale() -> Result<String> {
    Ok(text("SELECT locale FROM nabd_config LIMIT 1")
        .await?
        .unwrap_or_else(|| DEFAULT_LOCALE.to_owned()))
}

/// The colour of the heartbeat; an error without its table (a database
/// not migrated yet) or for a value that is not `#rrggbb`.
async fn heartbeat() -> Result<Rgb> {
    let text = text("SELECT colour::text FROM nabd_heartbeat LIMIT 1")
        .await?
        .unwrap_or_else(|| DEFAULT_HEARTBEAT.to_owned());
    parse_heartbeat(&text).with_context(|| format!("heartbeat {text:?}: not #rrggbb"))
}

/// The action chosen for each gesture that does something: (gesture,
/// action), as nabweb-rs wrote them; an error without the table (a
/// database not migrated yet).
async fn gestures() -> Result<Vec<(String, String)>> {
    rows("SELECT gesture, action FROM nabd_gesture")
        .await?
        .iter()
        .map(|row| Ok((row.try_get(0)?, row.try_get(1)?)))
        .collect()
}

/// The correction of the room (NULL, or no row: the default); an error
/// without the table (a database not migrated yet).
async fn climate() -> Result<Correction> {
    let rows =
        rows("SELECT temperature_offset, humidity_offset FROM nabd_climate WHERE id = 1").await?;
    Ok(match rows.first() {
        Some(row) => Correction::of_columns(row.try_get(0)?, row.try_get(1)?),
        None => Correction::default(),
    })
}

/// How the gestures are recognised (no row: the setting of origin); an
/// error without the table (a database not migrated yet).
async fn gesture_tuning() -> Result<Tuning> {
    let rows = rows("SELECT tilt, tap, swap_sides FROM nabd_gesture_tuning WHERE id = 1").await?;
    Ok(match rows.first() {
        Some(row) => Tuning::of_columns(row.try_get(0)?, row.try_get(1)?, row.try_get(2)?),
        None => Tuning::default(),
    })
}

/// The text that `query` selects; None without a row.
async fn text(query: &str) -> Result<Option<String>> {
    rows(query)
        .await?
        .first()
        .map(|row| row.try_get(0))
        .transpose()
        .map_err(Into::into)
}

/// The rows that `query` selects, on a connection of its own, closed once
/// read (nabd reads its settings rarely: at start, at a `config-update`).
async fn rows(query: &str) -> Result<Vec<tokio_postgres::Row>> {
    let (client, connection) = tokio_postgres::connect(POSTGRES, tokio_postgres::NoTls)
        .await
        .context("connection to PostgreSQL")?;
    let connection = tokio::spawn(connection);
    let rows = client.query(query, &[]).await;
    drop(client);
    let _ = connection.await;
    Ok(rows?)
}
