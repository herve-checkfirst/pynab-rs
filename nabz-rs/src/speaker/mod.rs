//! The Bluetooth speaker (new in 1.15, issue #4): a phone plays its music
//! through the rabbit. Turned on in the Services page (off by default),
//! which starts bluetoothd and BlueALSA in units of nabz
//! (`nabz-enceinte-bluetoothd.service`, `nabz-enceinte-bluealsa.service`);
//! this service follows them on the system bus, and does nothing while
//! they are not there. See docs/enceinte-bluetooth.md, and
//! docs/dev/enceinte-bluetooth.md for the design.
//!
//! - The music goes through nabd-rs, as a radio: a message whose sound is
//!   `bluetooth:RATE:CHANNELS:PCM` (PROTOCOL.md); what happens then (who
//!   holds the rabbit, pause, bedtime, the night, the pairing window) is
//!   [`logic`], the D-Bus around it [`bus`].
//! - The pairing window is opened by the card (it makes the adapter
//!   discoverable and pairable); this service shows it (the bottom LED
//!   blue), accepts the first phone (the agent of [`bus`]), says it with a
//!   sound, closes the window, and asks nabz-bt to hide the rabbit again
//!   (`hide`: connectable only, read back), after every window and whenever
//!   BlueZ comes.
//! - Privacy: the name a phone gives is never read here (the card reads it
//!   to show it, without keeping it); nothing of a phone (name, address,
//!   object path) is ever logged.

pub mod bus;
pub mod logic;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::Result;
use nabchor::Choreography;
use nabchor::chor::{Leds, Light, Step};
use nabpresence::protocol::{Answer, SOCKET, SPEAKER_ON};
use serde_json::{Value, json};
use tokio::sync::{Notify, watch};
use tokio::time::Instant;
use tokio_postgres::Client;

use crate::nabd::{Event as NabdEvent, Nabd};
use crate::services::expires_in;
use bus::Bus;
use logic::{Action, Event, Speaker, bluetooth_name};

/// What the clock and the speaker tell each other: the clock rings at
/// bedtime (the music stops); the speaker says when it woke the rabbit at
/// night for a phone (the clock then neither puts it back to sleep nor
/// takes it for a change asked by someone else, until the music ends), and
/// when that music ends (the clock decides again at once: asleep if it is
/// still the night).
#[derive(Debug, Default)]
pub struct Bedtime {
    rung: Notify,
    night: AtomicBool,
    night_over: Notify,
}

impl Bedtime {
    /// The clock puts the rabbit to sleep now.
    pub fn ring(&self) {
        self.rung.notify_one();
    }

    /// Whether the rabbit is awake for a phone at night.
    pub fn night(&self) -> bool {
        self.night.load(Ordering::SeqCst)
    }

    /// The music of the night is over (the clock waits for it).
    pub async fn night_over(&self) {
        self.night_over.notified().await;
    }

    fn set_night(&self, night: bool) {
        if self.night.swap(night, Ordering::SeqCst) && !night {
            self.night_over.notify_one();
        }
    }

    async fn rung(&self) {
        self.rung.notified().await;
    }

    /// A bedtime rung while nobody listened (the service stopped, or
    /// waiting for the bus) forgotten: it would stop the first music of
    /// the new run.
    async fn forget_ring(&self) {
        let _ = tokio::time::timeout(Duration::ZERO, self.rung()).await;
    }
}

/// The sound that says a phone is paired (the one of the ears' marriage).
const PAIRED_SOUND: &str = "nabmastodond/communion.wav";
/// The blue of the bottom LED while the window is open.
const WINDOW_BLUE: Light = Light::Colour(0, 0x40, 0xff);
/// nabz-bt is asked to hide the rabbit this many times at most, this far
/// apart, until it says so.
const HIDE_TRIES: u32 = 3;
const HIDE_RETRY: Duration = Duration::from_secs(2);
/// The system bus is looked for again this often while it is not there.
const BUS_RETRY: Duration = Duration::from_secs(60);

/// The message of the music of a phone: no jingle, the streaming
/// choreography (that of every message), no expiration: it waits in nabd's
/// queue until the rabbit is free, and is cancelled if the phone stops
/// meanwhile.
pub fn music_packet(request_id: &str, resource: &str) -> Value {
    json!({
        "type": "message",
        "request_id": request_id,
        "body": [{"audio": [resource]}],
    })
}

/// The bottom LED blue for the pairing window: a choreography without
/// sound, as long as the window.
pub fn window_packet(request_id: &str) -> Result<Value> {
    let tempo_ms = 2500;
    let ticks = u8::try_from(logic::WINDOW.as_millis() / tempo_ms)?;
    let choreography = Choreography {
        tempo_ms: u16::try_from(tempo_ms)?,
        steps: vec![Step {
            ticks,
            leds: Leds {
                bottom: Some(WINDOW_BLUE),
                ..Leds::default()
            },
            ears: Default::default(),
        }],
    };
    Ok(json!({
        "type": "command",
        "request_id": request_id,
        "sequence": [{"choreography": choreography.data_uri()?}],
        "expiration": expires_in(1),
    }))
}

fn paired_packet() -> Value {
    json!({
        "type": "command",
        "sequence": [{"audio": [PAIRED_SOUND]}],
        "expiration": expires_in(2),
    })
}

/// The name of the rabbit for the phones.
async fn name(db: &Client) -> String {
    bluetooth_name(&crate::db::enrolment(db).await.rabbit_name)
}

/// Hides the rabbit (nabz-bt), tried again a few times: the fault measured
/// on the rabbit (still visible once bluetoothd said it was not) must not
/// stay. Each try after a short wait: once bluetoothd is gone, systemd
/// removes [`nabpresence::protocol::SPEAKER_ON`] only after it, and
/// nabz-bt must then make the rabbit unreachable, not only invisible. In
/// a task: the loop goes on meanwhile.
///
/// `speaker_off`: bluetoothd is gone; nabz-bt is asked only once it sees
/// the speaker off too (it would hide the rabbit for a speaker on).
fn hide(speaker_off: bool) {
    tokio::spawn(async move {
        for _ in 0..HIDE_TRIES {
            tokio::time::sleep(HIDE_RETRY).await;
            if speaker_off && Path::new(SPEAKER_ON).exists() {
                continue;
            }
            match crate::presence::client::hide(Path::new(SOCKET)).await {
                Ok(Answer::Hidden) => return,
                Ok(answer) => tracing::warn!(?answer, "speaker: the rabbit not hidden yet"),
                Err(problem) => tracing::warn!(?problem, "speaker: nabz-bt not reached"),
            }
        }
        tracing::error!("speaker: the rabbit could not be hidden from the devices around");
    });
}

/// Does one action.
async fn act(action: Action, nabd: &Nabd, bus: &Bus, bedtime: &Bedtime) -> Result<()> {
    let logged = |result: Result<()>, what: &str| {
        if let Err(error) = result {
            tracing::warn!("speaker: {what}: {error:#}");
        }
    };
    match action {
        Action::Play {
            request_id,
            resource,
        } => {
            tracing::info!("speaker: a phone plays");
            nabd.send(&music_packet(&request_id, &resource)).await?;
        }
        Action::Cancel { request_id } => {
            nabd.send(&json!({"type": "cancel", "request_id": request_id}))
                .await?;
        }
        Action::Pause { device } => logged(bus.pause(&device).await, "pause of the phone"),
        Action::Wake => nabd.send(&crate::actions::sleep_packet(false)).await?,
        Action::Night(night) => bedtime.set_night(night),
        Action::ShowWindow { request_id } => nabd.send(&window_packet(&request_id)?).await?,
        Action::ClosePairing => logged(bus.close_pairing().await, "closing the pairing"),
        Action::Hide { speaker_off } => hide(speaker_off),
        Action::Trust { device } => {
            tracing::info!("speaker: a phone paired");
            logged(bus.trust(&device).await, "trusting the phone");
        }
        Action::PairedSound => nabd.send(&paired_packet()).await?,
    }
    Ok(())
}

/// The events of BlueZ coming: set up (agent, name), then the event.
async fn bluez_here(bus: &Bus, db: &Client) -> Vec<Event> {
    if let Err(error) = bus.set_up(&name(db).await).await {
        tracing::warn!("speaker: BlueZ not set up: {error:#}");
    }
    vec![Event::BluezHere]
}

/// What BlueALSA has now (at the start, or when it comes).
async fn bluealsa_here(bus: &Bus) -> Vec<Event> {
    let pcms = bus.pcms().await.unwrap_or_else(|error| {
        tracing::warn!("speaker: PCMs of BlueALSA not read: {error:#}");
        Vec::new()
    });
    for pcm in &pcms {
        pcm_here(bus, pcm).await;
    }
    pcms
}

/// A PCM of a phone came: the volume of the phone applied to it.
async fn pcm_here(bus: &Bus, event: &Event) {
    if let Event::Pcm { path, .. } = event
        && let Err(error) = bus.soft_volume(path).await
    {
        tracing::warn!("speaker: volume of the phone not applied: {error:#}");
    }
}

/// Waits until `deadline`, forever without one.
async fn until(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

/// The run of the service: the milliseconds of its start.
fn launch() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

/// Follows BlueZ and BlueALSA until nabd goes away (an error of the bus
/// stops the service: it is started again later, `services::supervise`).
///
/// Connected to the system bus even with the speaker off (one connection,
/// idle): it speaks to BlueZ and BlueALSA only while they are there, and
/// sees them come.
pub async fn run(
    db: Arc<Client>,
    nabd: Arc<Nabd>,
    state: watch::Receiver<Option<String>>,
    bedtime: Arc<Bedtime>,
    mut reload: watch::Receiver<()>,
) -> Result<()> {
    // A new run: nothing of the previous one (stopped, maybe, during a
    // music of the night: the clock takes the rabbit back).
    bedtime.set_night(false);
    // No system bus (a system without D-Bus, a test container): the speaker
    // cannot be on; waited for quietly, not a failure of the service.
    let bus = loop {
        match Bus::connect().await {
            Ok(bus) => break bus,
            Err(error) => {
                tracing::debug!("speaker: no system D-Bus: {error:#}");
                tokio::time::sleep(BUS_RETRY).await;
            }
        }
    };
    bus.serve_agent().await?;
    let mut signals = bus.signals().await?;
    let mut events = nabd.events();
    let mut speaker = Speaker::new(launch());
    let asleep = state.borrow().as_deref() == Some("asleep");
    let mut pending = vec![Event::Asleep(asleep)];
    if bus.present(bus::BLUEZ).await {
        pending.extend(bluez_here(&bus, &db).await);
    }
    if bus.present(bus::BLUEALSA).await {
        pending.extend(bluealsa_here(&bus).await);
    }
    bedtime.forget_ring().await;
    loop {
        for event in pending.drain(..) {
            for action in speaker.on(event, Instant::now()) {
                act(action, &nabd, &bus, &bedtime).await?;
            }
        }
        tokio::select! {
            () = until(speaker.next_deadline()) => pending.push(Event::Tick),
            () = bedtime.rung() => pending.push(Event::Bedtime),
            changed = reload.changed() => {
                changed?;
                if bus.present(bus::BLUEZ).await
                    && let Err(error) = bus.set_name(&name(&db).await).await
                {
                    tracing::warn!("speaker: name not given: {error:#}");
                }
            }
            signal = bus::next_events(&mut signals) => {
                let Some(found) = signal else {
                    anyhow::bail!("end of the D-Bus signals");
                };
                for event in found {
                    match event {
                        Event::BluezHere => pending.extend(bluez_here(&bus, &db).await),
                        // Its PCMs: no signal says them otherwise.
                        Event::BluealsaHere => pending.extend(bluealsa_here(&bus).await),
                        other => {
                            pcm_here(&bus, &other).await;
                            pending.push(other);
                        }
                    }
                }
            }
            event = crate::nabd::next_event(&mut events) => match event {
                None => return Ok(()),
                Some(NabdEvent::State(state)) => pending.push(Event::Asleep(state == "asleep")),
                Some(NabdEvent::Response { request_id, status, .. })
                    if request_id.starts_with(logic::REQUEST_PREFIX) =>
                {
                    pending.push(Event::Response { request_id, status });
                }
                Some(_) => {}
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paquets() -> Result<()> {
        let music = music_packet("enceinte-musique-1", "bluetooth:44100:2:/org/bluealsa/x");
        assert_eq!(music["type"], "message");
        assert_eq!(
            music["body"][0]["audio"][0],
            "bluetooth:44100:2:/org/bluealsa/x"
        );
        // No jingle, no expiration: cancelled when the phone stops.
        assert!(music.get("signature").is_none() && music.get("expiration").is_none());
        let window = window_packet("enceinte-fenetre-1")?;
        let choreography = window["sequence"][0]["choreography"]
            .as_str()
            .unwrap_or_default();
        assert!(choreography.starts_with("data:application/x-nabaztag-mtl-choreography;base64,"));
        assert!(window["sequence"][0].get("audio").is_none());
        assert!(window["expiration"].is_string());
        assert_eq!(paired_packet()["sequence"][0]["audio"][0], PAIRED_SOUND);
        Ok(())
    }

    /// The blue LED lasts the window (two minutes, within the five of a
    /// choreography).
    #[test]
    fn la_led_dure_la_fenetre() {
        let ticks = u64::try_from(logic::WINDOW.as_millis() / 2500).unwrap_or(0);
        assert_eq!(ticks * 2500, 120_000);
        assert!(ticks <= u64::from(u8::MAX));
    }

    /// The sound of the pairing is one of the data of nabz.
    #[test]
    fn le_son_existe() {
        let sound = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../donnees/nabmastodond/sounds")
            .join(PAIRED_SOUND);
        assert!(sound.is_file(), "{}", sound.display());
    }

    /// Waits `future` a little: whether it ended.
    async fn ends(future: impl std::future::Future<Output = ()>) -> bool {
        tokio::time::timeout(Duration::from_millis(100), future)
            .await
            .is_ok()
    }

    #[tokio::test]
    async fn coucher_sonne_une_fois() {
        let bedtime = Bedtime::default();
        bedtime.ring();
        // Kept until the speaker listens (it may be busy).
        assert!(ends(bedtime.rung()).await);
        assert!(!ends(bedtime.rung()).await);
        assert!(!bedtime.night());
        bedtime.set_night(true);
        assert!(bedtime.night());
    }

    /// A bedtime rung while the service was stopped is forgotten by the
    /// new run: its first music is not stopped.
    #[tokio::test]
    async fn coucher_ancien_oublie() {
        let bedtime = Bedtime::default();
        bedtime.ring();
        bedtime.forget_ring().await;
        assert!(!ends(bedtime.rung()).await);
        // Nothing rung: nothing waited for.
        bedtime.forget_ring().await;
    }

    /// The night over (the music ended, or the service started again during
    /// it): the flag down, and the clock told once; nothing told when there
    /// was no night.
    #[tokio::test]
    async fn nuit_remise_a_zero_au_demarrage() {
        let bedtime = Bedtime::default();
        bedtime.set_night(false);
        assert!(!ends(bedtime.night_over()).await);
        bedtime.set_night(true);
        assert!(!ends(bedtime.night_over()).await);
        // What `run` does first.
        bedtime.set_night(false);
        assert!(!bedtime.night());
        assert!(ends(bedtime.night_over()).await);
        assert!(!ends(bedtime.night_over()).await);
    }
}
