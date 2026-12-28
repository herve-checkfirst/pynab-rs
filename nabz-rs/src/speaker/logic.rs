//! What the speaker does, without D-Bus nor nabd (pure: tested with time
//! given): the events of BlueALSA, BlueZ, nabd and the clock in, the
//! actions out ([`Speaker::on`]).
//!
//! - The first phone whose PCM runs holds the rabbit, until its PCM stops
//!   for [`PAUSE_GRACE`], goes away, or nabd ends its message; another
//!   phone that starts meanwhile is ignored (it plays on itself), and plays
//!   on the rabbit when it starts again later.
//! - A message stopped by someone (a click on the head, Stop of the Rabbit
//!   page) pauses the phone too (AVRCP).
//! - The bedtime of the clock stops the music (the phone paused, the
//!   message cancelled), then the rabbit falls asleep. Asleep, a phone that
//!   starts to play is heard all the same (someone in bed): the rabbit is
//!   woken for it, and the clock is told; after it, the clock puts it back
//!   to sleep if it is still the night (never the speaker: a music that
//!   ends after the wake-up time leaves the rabbit awake).
//! - The pairing window (opened by the card, through BlueZ): the bottom LED
//!   blue while it lasts, [`WINDOW`] at most; the first phone paired is
//!   trusted, a sound says it, the window closes. After every window, and
//!   when BlueZ comes, the rabbit is hidden again (nabz-bt `hide`).

use std::collections::BTreeMap;
use std::time::Duration;

use tokio::time::Instant;

/// A phone whose PCM stops running this long has paused: its message is
/// cancelled, so that the queue of nabd goes on (the decoder of nabd-rs
/// would end by itself after its own silence, a few seconds later).
pub const PAUSE_GRACE: Duration = Duration::from_secs(5);
/// The pairing window (opened by the card of nabweb-rs).
pub const WINDOW: Duration = Duration::from_secs(nabpresence::protocol::SPEAKER_WINDOW_S);
/// The phones paired at most (decision 8): a fifth one is refused.
pub const MAX_PHONES: usize = nabpresence::protocol::SPEAKER_PHONES;

/// A PCM of BlueALSA a phone plays to (an A2DP sink, S16_LE), as nabd-rs
/// takes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pcm {
    /// The object path of the phone in BlueZ (its address is in it: never
    /// logged).
    pub device: String,
    pub running: bool,
    pub rate: u32,
    pub channels: u8,
}

impl Pcm {
    /// The resource of nabd-rs for the PCM at `path` (PROTOCOL.md).
    pub fn resource(&self, path: &str) -> String {
        nabclient::phone::resource(self.rate, self.channels, path)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A PCM appeared, or one known changed.
    Pcm {
        path: String,
        pcm: Pcm,
    },
    /// The `Running` of a known PCM.
    Running {
        path: String,
        running: bool,
    },
    PcmRemoved {
        path: String,
    },
    /// BlueALSA came on the bus: the loop reads its PCMs (nothing to do
    /// here).
    BluealsaHere,
    /// BlueALSA left the bus: its PCMs with it.
    BluealsaGone,
    /// BlueZ came on the bus (started, or started again).
    BluezHere,
    BluezGone,
    /// The answer of nabd to a packet of the speaker.
    Response {
        request_id: String,
        status: String,
    },
    /// The state of the rabbit: asleep or not ("playing" is not asleep).
    Asleep(bool),
    /// The clock puts the rabbit to sleep (its schedule, or asked).
    Bedtime,
    /// The adapter became discoverable (the card opened the window) or
    /// stopped being so.
    Discoverable(bool),
    /// A phone was paired.
    Paired {
        device: String,
    },
    /// The time of [`Speaker::next_deadline`] came.
    Tick,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// The message of the music of a phone.
    Play {
        request_id: String,
        resource: String,
    },
    Cancel {
        request_id: String,
    },
    /// The phone paused (AVRCP).
    Pause {
        device: String,
    },
    /// The rabbit woken for a phone (asleep), and the clock told to let it
    /// be until [`Action::Night`] false.
    Wake,
    /// The rabbit is awake for a phone at night: the clock neither puts it
    /// to sleep nor takes it for a change of someone else. False: the music
    /// is over, the clock decides again (asleep if it is still the night).
    Night(bool),
    /// The bottom LED blue for the window (a command of nabd).
    ShowWindow {
        request_id: String,
    },
    /// Neither discoverable nor pairable (BlueZ).
    ClosePairing,
    /// Connectable only, read back (nabz-bt `hide`). `speaker_off`:
    /// bluetoothd is gone, nabz-bt must see the speaker off first (it then
    /// makes the rabbit unreachable, not only invisible).
    Hide {
        speaker_off: bool,
    },
    /// The phone paired is trusted: it reconnects without asking the agent.
    Trust {
        device: String,
    },
    /// The sound that says a phone is paired.
    PairedSound,
}

/// The phone that holds the rabbit.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Playing {
    path: String,
    device: String,
    request_id: String,
    /// Since when its PCM no longer runs.
    paused_since: Option<Instant>,
    /// The speaker cancelled its message itself: no pause to ask of the
    /// phone when nabd says "canceled".
    cancelled: bool,
    /// The rabbit was woken for it.
    night: bool,
}

/// The pairing window.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Window {
    /// The command of the blue LED.
    request_id: String,
    /// The window is closed then, if BlueZ did not.
    closes_at: Option<Instant>,
}

/// The state of the speaker.
#[derive(Debug, Default)]
pub struct Speaker {
    pcms: BTreeMap<String, Pcm>,
    playing: Option<Playing>,
    window: Option<Window>,
    asleep: bool,
    /// What tells this run of the service from the previous ones in the
    /// request_id (a packet of before may still wait in nabd's queue).
    launch: u64,
    /// The number of the last packet (its request_id).
    packets: u64,
}

/// The prefix of the request_id of the packets of the speaker.
pub const REQUEST_PREFIX: &str = "enceinte-";

impl Speaker {
    /// A speaker for the run `launch` of the service (the milliseconds of
    /// its start).
    pub fn new(launch: u64) -> Speaker {
        Speaker {
            launch,
            ..Speaker::default()
        }
    }

    fn next_id(&mut self, kind: &str) -> String {
        self.packets += 1;
        format!("{REQUEST_PREFIX}{}-{kind}-{}", self.launch, self.packets)
    }

    /// When [`Event::Tick`] is due: the end of the grace of a phone paused,
    /// or the end of the window; None while nothing waits (no wake-up).
    pub fn next_deadline(&self) -> Option<Instant> {
        let paused = self
            .playing
            .as_ref()
            .filter(|playing| !playing.cancelled)
            .and_then(|playing| playing.paused_since)
            .map(|since| since + PAUSE_GRACE);
        let window = self.window.as_ref().and_then(|window| window.closes_at);
        paused.into_iter().chain(window).min()
    }

    /// Whether a phone holds the rabbit.
    #[cfg(test)]
    fn playing(&self) -> bool {
        self.playing.is_some()
    }

    /// What to do on `event` at `now`.
    pub fn on(&mut self, event: Event, now: Instant) -> Vec<Action> {
        match event {
            Event::Pcm { path, pcm } => {
                let running = pcm.running;
                self.pcms.insert(path.clone(), pcm);
                self.running(path, running, now)
            }
            Event::Running { path, running } => match self.pcms.get_mut(&path) {
                Some(pcm) => {
                    pcm.running = running;
                    self.running(path, running, now)
                }
                None => Vec::new(),
            },
            Event::PcmRemoved { path } => {
                self.pcms.remove(&path);
                self.stop_if(|playing| playing.path == path)
            }
            Event::BluealsaHere => Vec::new(),
            Event::BluealsaGone => {
                self.pcms.clear();
                self.stop_if(|_| true)
            }
            Event::BluezHere => vec![Action::ClosePairing, HIDE],
            Event::BluezGone => {
                let mut actions = self.close_window();
                actions.push(Action::Hide { speaker_off: true });
                actions
            }
            Event::Response { request_id, status } => self.response(&request_id, &status),
            Event::Asleep(asleep) => {
                self.asleep = asleep;
                Vec::new()
            }
            Event::Bedtime => match self.playing.as_mut() {
                Some(playing) if !playing.cancelled => {
                    playing.cancelled = true;
                    vec![
                        Action::Pause {
                            device: playing.device.clone(),
                        },
                        Action::Cancel {
                            request_id: playing.request_id.clone(),
                        },
                    ]
                }
                _ => Vec::new(),
            },
            Event::Discoverable(true) if self.window.is_none() => {
                let request_id = self.next_id("fenetre");
                self.window = Some(Window {
                    request_id: request_id.clone(),
                    closes_at: Some(now + WINDOW),
                });
                vec![Action::ShowWindow { request_id }]
            }
            Event::Discoverable(true) => Vec::new(),
            Event::Discoverable(false) => {
                let mut actions = self.close_window();
                actions.push(Action::ClosePairing);
                actions.push(HIDE);
                actions
            }
            Event::Paired { device } if self.window.is_some() => {
                vec![
                    Action::Trust { device },
                    Action::PairedSound,
                    Action::ClosePairing,
                ]
            }
            Event::Paired { .. } => Vec::new(),
            Event::Tick => self.tick(now),
        }
    }

    /// A PCM runs, or stops running.
    fn running(&mut self, path: String, running: bool, now: Instant) -> Vec<Action> {
        if let Some(playing) = self.playing.as_mut() {
            if playing.path == path {
                if running {
                    playing.paused_since = None;
                } else if playing.paused_since.is_none() {
                    playing.paused_since = Some(now);
                }
            }
            // Another phone: the first one keeps the rabbit.
            return Vec::new();
        }
        if !running {
            return Vec::new();
        }
        let Some(pcm) = self.pcms.get(&path).cloned() else {
            return Vec::new();
        };
        let request_id = self.next_id("musique");
        let night = self.asleep;
        let mut actions = Vec::new();
        if night {
            actions.extend([Action::Night(true), Action::Wake]);
        }
        actions.push(Action::Play {
            request_id: request_id.clone(),
            resource: pcm.resource(&path),
        });
        self.playing = Some(Playing {
            path,
            device: pcm.device,
            request_id,
            paused_since: None,
            cancelled: false,
            night,
        });
        actions
    }

    /// The message of the phone playing cancelled, if `which` it is.
    fn stop_if(&mut self, which: impl Fn(&Playing) -> bool) -> Vec<Action> {
        match self.playing.as_mut() {
            Some(playing) if which(playing) && !playing.cancelled => {
                playing.cancelled = true;
                vec![Action::Cancel {
                    request_id: playing.request_id.clone(),
                }]
            }
            _ => Vec::new(),
        }
    }

    fn response(&mut self, request_id: &str, status: &str) -> Vec<Action> {
        if let Some(window) = &self.window
            && window.request_id == request_id
        {
            // The blue LED stopped by a click on the head: the window with it.
            return if status == "canceled" {
                vec![Action::ClosePairing]
            } else {
                Vec::new()
            };
        }
        let Some(playing) = self
            .playing
            .take_if(|playing| playing.request_id == request_id)
        else {
            return Vec::new();
        };
        let mut actions = Vec::new();
        if status == "canceled" && !playing.cancelled {
            // Stopped on the rabbit: stopped on the phone too.
            actions.push(Action::Pause {
                device: playing.device,
            });
        }
        if playing.night {
            actions.push(Action::Night(false));
        }
        actions
    }

    fn close_window(&mut self) -> Vec<Action> {
        match self.window.take() {
            Some(window) => vec![Action::Cancel {
                request_id: window.request_id,
            }],
            None => Vec::new(),
        }
    }

    fn tick(&mut self, now: Instant) -> Vec<Action> {
        let mut actions = Vec::new();
        if let Some(playing) = self.playing.as_mut()
            && !playing.cancelled
            && playing
                .paused_since
                .is_some_and(|since| now.duration_since(since) >= PAUSE_GRACE)
        {
            playing.cancelled = true;
            actions.push(Action::Cancel {
                request_id: playing.request_id.clone(),
            });
        }
        if let Some(window) = self.window.as_mut()
            && window.closes_at.is_some_and(|at| now >= at)
        {
            // Once: BlueZ then says the adapter is no longer discoverable.
            window.closes_at = None;
            actions.push(Action::ClosePairing);
        }
        actions
    }
}

/// The rabbit hidden after a window, or when BlueZ comes.
const HIDE: Action = Action::Hide { speaker_off: false };

/// Whether a phone may pair now: the window is open (the adapter both
/// pairable and discoverable, as the card opens it: pairable alone is a
/// window half opened, or half closed) and fewer than [`MAX_PHONES`] are
/// paired.
pub fn pairing_allowed(pairable: bool, discoverable: bool, paired: usize) -> bool {
    pairable && discoverable && paired < MAX_PHONES
}

/// The name the phones see: the rabbit's (Messages card), « Nabaztag »
/// without one (decision 5).
pub fn bluetooth_name(rabbit_name: &str) -> String {
    match rabbit_name.trim() {
        "" => "Nabaztag".to_owned(),
        name => name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALICE: &str = "/org/bluealsa/hci0/dev_00_00_5E_00_53_01/a2dpsnk/source";
    const BRUNO: &str = "/org/bluealsa/hci0/dev_00_00_5E_00_53_02/a2dpsnk/source";

    fn pcm(device: &str, running: bool) -> Pcm {
        Pcm {
            device: format!("/org/bluez/hci0/{device}"),
            running,
            rate: 44_100,
            channels: 2,
        }
    }

    fn added(path: &str, running: bool) -> Event {
        let device = if path == ALICE {
            "dev_00_00_5E_00_53_01"
        } else {
            "dev_00_00_5E_00_53_02"
        };
        Event::Pcm {
            path: path.to_owned(),
            pcm: pcm(device, running),
        }
    }

    fn running(path: &str, running: bool) -> Event {
        Event::Running {
            path: path.to_owned(),
            running,
        }
    }

    fn response(request_id: &str, status: &str) -> Event {
        Event::Response {
            request_id: request_id.to_owned(),
            status: status.to_owned(),
        }
    }

    fn cancel(request_id: &str) -> Action {
        Action::Cancel {
            request_id: request_id.to_owned(),
        }
    }

    fn play(request_id: &str, path: &str) -> Action {
        Action::Play {
            request_id: request_id.to_owned(),
            resource: format!("bluetooth:44100:2:{path}"),
        }
    }

    fn pause_alice() -> Action {
        Action::Pause {
            device: "/org/bluez/hci0/dev_00_00_5E_00_53_01".to_owned(),
        }
    }

    /// A phone connected plays nothing until its PCM runs; then a message
    /// at the format of the PCM; its end frees the rabbit.
    #[test]
    fn un_telephone_joue() {
        let now = Instant::now();
        let mut speaker = Speaker::default();
        assert_eq!(speaker.on(added(ALICE, false), now), []);
        assert_eq!(
            speaker.on(running(ALICE, true), now),
            [play("enceinte-0-musique-1", ALICE)]
        );
        // Running again (a signal repeated): nothing more.
        assert_eq!(speaker.on(running(ALICE, true), now), []);
        assert_eq!(speaker.on(response("enceinte-0-musique-1", "ok"), now), []);
        assert!(!speaker.playing());
        // Unknown PCM: ignored.
        assert_eq!(speaker.on(running(BRUNO, true), now), []);
    }

    /// Paused: cancelled after the grace, not before; back within it,
    /// nothing; the next play is a new message.
    #[test]
    fn pause_du_telephone() {
        let start = Instant::now();
        let mut speaker = Speaker::default();
        speaker.on(added(ALICE, true), start);
        speaker.on(running(ALICE, false), start);
        assert_eq!(speaker.on(Event::Tick, start + Duration::from_secs(3)), []);
        speaker.on(running(ALICE, true), start + Duration::from_secs(4));
        assert_eq!(speaker.on(Event::Tick, start + Duration::from_secs(9)), []);
        speaker.on(running(ALICE, false), start + Duration::from_secs(10));
        assert_eq!(
            speaker.on(Event::Tick, start + Duration::from_secs(15)),
            [cancel("enceinte-0-musique-1")]
        );
        // Once only.
        assert_eq!(speaker.on(Event::Tick, start + Duration::from_secs(16)), []);
        // Cancelled by the speaker: no pause asked of the phone.
        assert_eq!(
            speaker.on(response("enceinte-0-musique-1", "canceled"), start),
            []
        );
        assert_eq!(
            speaker.on(running(ALICE, true), start + Duration::from_secs(20)),
            [play("enceinte-0-musique-2", ALICE)]
        );
    }

    /// Two phones: the first that plays keeps the rabbit; the second plays
    /// on the rabbit only when it starts again after.
    #[test]
    fn le_premier_garde_le_lapin() {
        let now = Instant::now();
        let mut speaker = Speaker::default();
        speaker.on(added(ALICE, true), now);
        assert_eq!(speaker.on(added(BRUNO, true), now), []);
        assert_eq!(speaker.on(running(BRUNO, false), now), []);
        // Bruno's pause never cancels Alice's music.
        assert_eq!(speaker.on(Event::Tick, now + PAUSE_GRACE * 2), []);
        speaker.on(response("enceinte-0-musique-1", "ok"), now);
        assert_eq!(
            speaker.on(running(BRUNO, true), now),
            [play("enceinte-0-musique-2", BRUNO)]
        );
    }

    /// The phone gone (out of range, its PCM removed), or BlueALSA gone:
    /// cancelled at once.
    #[test]
    fn telephone_parti() {
        let now = Instant::now();
        let mut speaker = Speaker::default();
        speaker.on(added(ALICE, true), now);
        assert_eq!(
            speaker.on(
                Event::PcmRemoved {
                    path: BRUNO.to_owned()
                },
                now
            ),
            []
        );
        assert_eq!(
            speaker.on(
                Event::PcmRemoved {
                    path: ALICE.to_owned()
                },
                now
            ),
            [cancel("enceinte-0-musique-1")]
        );
        speaker.on(response("enceinte-0-musique-1", "canceled"), now);
        speaker.on(added(ALICE, true), now);
        assert_eq!(
            speaker.on(Event::BluealsaGone, now),
            [cancel("enceinte-0-musique-2")]
        );
        // Its PCMs forgotten: a Running of before is ignored.
        speaker.on(response("enceinte-0-musique-2", "ok"), now);
        assert_eq!(speaker.on(running(ALICE, true), now), []);
    }

    /// Stopped on the rabbit (head, Stop): the phone is paused too.
    #[test]
    fn arret_sur_le_lapin_met_le_telephone_en_pause() {
        let now = Instant::now();
        let mut speaker = Speaker::default();
        speaker.on(added(ALICE, true), now);
        assert_eq!(
            speaker.on(response("enceinte-0-musique-1", "canceled"), now),
            [pause_alice()]
        );
        assert!(!speaker.playing());
    }

    /// The bedtime during the music: the phone paused, the message
    /// cancelled (then the clock's sleep follows in nabd's queue); once.
    #[test]
    fn coucher_pendant_la_musique() {
        let now = Instant::now();
        let mut speaker = Speaker::default();
        assert_eq!(speaker.on(Event::Bedtime, now), []);
        speaker.on(added(ALICE, true), now);
        assert_eq!(
            speaker.on(Event::Bedtime, now),
            [pause_alice(), cancel("enceinte-0-musique-1")]
        );
        assert_eq!(speaker.on(Event::Bedtime, now), []);
        // nabd's answer: no second pause, no sleep (the clock's).
        assert_eq!(
            speaker.on(response("enceinte-0-musique-1", "canceled"), now),
            []
        );
    }

    /// Asleep, a phone that starts (someone in bed): the rabbit woken, the
    /// clock told, the music played; after it, the clock decides again
    /// (never a sleep of the speaker: the music may end after the wake-up
    /// time).
    #[test]
    fn relance_la_nuit() {
        let now = Instant::now();
        let mut speaker = Speaker::default();
        speaker.on(Event::Asleep(true), now);
        assert_eq!(
            speaker.on(added(ALICE, true), now),
            [
                Action::Night(true),
                Action::Wake,
                play("enceinte-0-musique-1", ALICE)
            ]
        );
        // Awake (and playing) while the music lasts.
        speaker.on(Event::Asleep(false), now);
        assert_eq!(
            speaker.on(response("enceinte-0-musique-1", "ok"), now),
            [Action::Night(false)]
        );
        // Stopped by a click at night: paused, back to sleep too.
        speaker.on(Event::Asleep(true), now);
        speaker.on(running(ALICE, false), now);
        speaker.on(running(ALICE, true), now);
        assert_eq!(
            speaker.on(response("enceinte-0-musique-2", "canceled"), now),
            [pause_alice(), Action::Night(false)]
        );
        // Awake: no wake, no sleep.
        speaker.on(Event::Asleep(false), now);
        speaker.on(running(ALICE, false), now);
        assert_eq!(
            speaker.on(running(ALICE, true), now),
            [play("enceinte-0-musique-3", ALICE)]
        );
        assert_eq!(speaker.on(response("enceinte-0-musique-3", "ok"), now), []);
    }

    /// The window: the blue LED, closed after a phone paired (trusted, a
    /// sound); the rabbit hidden again once BlueZ says it closed.
    #[test]
    fn fenetre_d_appairage() {
        let now = Instant::now();
        let mut speaker = Speaker::default();
        let shown = Action::ShowWindow {
            request_id: "enceinte-0-fenetre-1".to_owned(),
        };
        assert_eq!(speaker.on(Event::Discoverable(true), now), [shown]);
        assert_eq!(speaker.on(Event::Discoverable(true), now), []);
        let alice = "/org/bluez/hci0/dev_00_00_5E_00_53_01".to_owned();
        assert_eq!(
            speaker.on(
                Event::Paired {
                    device: alice.clone()
                },
                now
            ),
            [
                Action::Trust { device: alice },
                Action::PairedSound,
                Action::ClosePairing
            ]
        );
        assert_eq!(
            speaker.on(Event::Discoverable(false), now),
            [cancel("enceinte-0-fenetre-1"), Action::ClosePairing, HIDE]
        );
        // Paired outside a window (never through the agent): not trusted.
        assert_eq!(
            speaker.on(
                Event::Paired {
                    device: "/org/bluez/hci0/dev_00_00_5E_00_53_02".to_owned()
                },
                now
            ),
            []
        );
        // Not discoverable without a window (BlueZ started, the ISCAN of the
        // fault measured): hidden all the same.
        assert_eq!(
            speaker.on(Event::Discoverable(false), now),
            [Action::ClosePairing, HIDE]
        );
    }

    /// Nobody paired: closed after the window by nabz if BlueZ did not;
    /// once. A click on the head stops the blue LED: the window with it.
    #[test]
    fn fenetre_refermee_seule() {
        let start = Instant::now();
        let mut speaker = Speaker::default();
        speaker.on(Event::Discoverable(true), start);
        assert_eq!(
            speaker.on(Event::Tick, start + WINDOW - Duration::from_secs(1)),
            []
        );
        assert_eq!(
            speaker.on(Event::Tick, start + WINDOW),
            [Action::ClosePairing]
        );
        assert_eq!(speaker.on(Event::Tick, start + WINDOW * 2), []);
        speaker.on(Event::Discoverable(false), start + WINDOW);
        speaker.on(Event::Discoverable(true), start + WINDOW * 3);
        assert_eq!(
            speaker.on(response("enceinte-0-fenetre-2", "canceled"), start),
            [Action::ClosePairing]
        );
        // The blue LED played to its end: nothing.
        assert_eq!(
            speaker.on(response("enceinte-0-fenetre-2", "ok"), start),
            []
        );
    }

    /// BlueZ (re)started: the window closed and the rabbit hidden; gone:
    /// the window forgotten, hidden (nabz-bt then writes no scan at all).
    #[test]
    fn bluez_va_et_vient() {
        let now = Instant::now();
        let mut speaker = Speaker::default();
        assert_eq!(
            speaker.on(Event::BluezHere, now),
            [Action::ClosePairing, HIDE]
        );
        speaker.on(Event::Discoverable(true), now);
        assert_eq!(
            speaker.on(Event::BluezGone, now),
            [
                cancel("enceinte-0-fenetre-1"),
                Action::Hide { speaker_off: true }
            ]
        );
        assert_eq!(
            speaker.on(Event::BluezGone, now),
            [Action::Hide { speaker_off: true }]
        );
    }

    /// The fifth phone is refused, and none outside a window.
    #[test]
    fn cinquieme_telephone_refuse() {
        assert!(pairing_allowed(true, true, 0));
        assert!(pairing_allowed(true, true, MAX_PHONES - 1));
        assert!(!pairing_allowed(true, true, MAX_PHONES));
        assert!(!pairing_allowed(true, true, MAX_PHONES + 1));
        assert!(!pairing_allowed(false, true, 0));
        // Pairable without the window (Discoverable refused, or closed
        // first): refused too.
        assert!(!pairing_allowed(true, false, 0));
    }

    /// No wake-up while nothing waits; the end of the grace of a pause, the
    /// end of the window, the nearest of both.
    #[test]
    fn prochaine_echeance() {
        let start = Instant::now();
        let mut speaker = Speaker::default();
        assert_eq!(speaker.next_deadline(), None);
        speaker.on(added(ALICE, true), start);
        // Playing: nothing to wait for.
        assert_eq!(speaker.next_deadline(), None);
        speaker.on(running(ALICE, false), start);
        assert_eq!(speaker.next_deadline(), Some(start + PAUSE_GRACE));
        speaker.on(Event::Discoverable(true), start);
        assert_eq!(speaker.next_deadline(), Some(start + PAUSE_GRACE));
        speaker.on(Event::Tick, start + PAUSE_GRACE);
        // Cancelled: only the window is left.
        assert_eq!(speaker.next_deadline(), Some(start + WINDOW));
        speaker.on(Event::Tick, start + WINDOW);
        assert_eq!(speaker.next_deadline(), None);
    }

    /// Two runs of the service (restarted by `supervise`) never give the same
    /// request_id: a packet of before still in nabd's queue is not taken for
    /// one of now.
    #[test]
    fn request_id_uniques_entre_lancements() {
        let now = Instant::now();
        let mut first = Speaker::new(1);
        let mut second = Speaker::new(2);
        let id = |actions: Vec<Action>| match actions.as_slice() {
            [Action::Play { request_id, .. }] => request_id.clone(),
            other => format!("{other:?}"),
        };
        let before = id(first.on(added(ALICE, true), now));
        let after = id(second.on(added(ALICE, true), now));
        assert!(before.starts_with(REQUEST_PREFIX), "{before}");
        assert_ne!(before, after);
        // The answer to the packet of before changes nothing now.
        assert_eq!(second.on(response(&before, "canceled"), now), []);
        assert!(second.playing());
    }

    #[test]
    fn nom_bluetooth() {
        assert_eq!(bluetooth_name(""), "Nabaztag");
        assert_eq!(bluetooth_name("  "), "Nabaztag");
        assert_eq!(bluetooth_name(" Lapinou "), "Lapinou");
    }

    /// The answers of others (another service's request_id) change nothing.
    #[test]
    fn reponses_des_autres() {
        let now = Instant::now();
        let mut speaker = Speaker::default();
        speaker.on(added(ALICE, true), now);
        assert_eq!(speaker.on(response("radio", "canceled"), now), []);
        assert!(speaker.playing());
    }
}
