//! Driving the rabbit from outside: the commands of MQTT (Home Assistant)
//! and of the HTTP address of the automations (n8n, Node-RED…), one closed
//! list, read and performed the same way whatever the channel.
//!
//! - [`parse`]: a command from its name and its value as text (the payload
//!   of `B/<name>/set` on MQTT, the `command` and `value` of a request on
//!   HTTP); None if it is not one. Nothing is ever relayed to nabd as it
//!   came.
//! - [`Control::perform`]: does it, or says why not ([`Refusal`]).
//!
//! The logs name the command only, never its value (a text to say).

use std::sync::Arc;

use serde_json::json;
use tokio::sync::watch;
use tokio_postgres::Client;

use crate::actions::{PodcastRefusal, WeatherRefusal};
use crate::choreographies::Library;
use crate::messages::Speaker;
use crate::nabd::Nabd;

/// Longest text to say (the `text` entity of Home Assistant allows 255).
pub const MAX_SAY: usize = 255;
/// Highest position of an ear.
pub const EAR_MAX: u8 = 16;
/// What a command asks is done within this many minutes, or never.
const EXPIRATION_MINUTES: i64 = 10;

/// Which ear.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub const ALL: [Side; 2] = [Side::Left, Side::Right];

    /// Its name as a command (and in the topics of MQTT).
    pub fn key(self) -> &'static str {
        match self {
            Side::Left => "ear_left",
            Side::Right => "ear_right",
        }
    }
}

/// A command, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// ON: sleep now; OFF: wake up now.
    Sleep(bool),
    Ear(Side, u8),
    /// Plays the saved choreography of this name.
    Choreography(String),
    Taichi,
    Mood,
    Weather,
    /// Only if the channel allows it.
    Reboot,
    /// Says this text (voice of the message server).
    Say(String),
    /// Plays the latest episode of the podcast of this name.
    Podcast(String),
}

/// The names of the commands, as [`parse`] reads them.
pub const NAMES: [&str; 10] = [
    "sleep",
    "ear_left",
    "ear_right",
    "choreography",
    "taichi",
    "mood",
    "weather",
    "reboot",
    "say",
    "podcast",
];

impl Command {
    /// Its name, the only part logged.
    pub fn name(&self) -> &'static str {
        match self {
            Command::Sleep(_) => "sleep",
            Command::Ear(side, _) => side.key(),
            Command::Choreography(_) => "choreography",
            Command::Taichi => "taichi",
            Command::Mood => "mood",
            Command::Weather => "weather",
            Command::Reboot => "reboot",
            Command::Say(_) => "say",
            Command::Podcast(_) => "podcast",
        }
    }

    /// Why nabd cannot do it now, in its `state`: the ears move in the
    /// idle state only; what plays would wait asleep until it expires,
    /// unplayed (as `commands::Command::needs_awake`).
    fn refused_in(&self, state: Option<&str>) -> Option<Refusal> {
        match self {
            Command::Ear(..) if state != Some("idle") => Some(Refusal::NotIdle),
            Command::Choreography(_)
            | Command::Taichi
            | Command::Mood
            | Command::Weather
            | Command::Podcast(_)
                if state == Some("asleep") =>
            {
                Some(Refusal::Asleep)
            }
            _ => None,
        }
    }
}

/// The command `name` with this value (trimmed): `ON` or `OFF` for sleep,
/// 0 to 16 for an ear, `PRESS` for a button (tai chi, mood, weather,
/// reboot), a name for a choreography or a podcast, a text to say.
pub fn parse(name: &str, value: &str) -> Option<Command> {
    let text = value.trim();
    let press = text == "PRESS";
    if let Some(side) = Side::ALL.into_iter().find(|side| side.key() == name) {
        return ear(text).map(|position| Command::Ear(side, position));
    }
    match name {
        "sleep" => match text {
            "ON" => Some(Command::Sleep(true)),
            "OFF" => Some(Command::Sleep(false)),
            _ => None,
        },
        "choreography" => nabchor::valid_name(text).then(|| Command::Choreography(text.to_owned())),
        "taichi" if press => Some(Command::Taichi),
        "mood" if press => Some(Command::Mood),
        "weather" if press => Some(Command::Weather),
        "reboot" if press => Some(Command::Reboot),
        "say" => sayable(text).map(Command::Say),
        "podcast" => nabtags::valid_podcast_name(text).then(|| Command::Podcast(text.to_owned())),
        _ => None,
    }
}

/// An ear position: an integer 0-16 (Home Assistant may write `8.0`).
fn ear(text: &str) -> Option<u8> {
    let value: f64 = text.parse().ok()?;
    let in_range = value.fract() == 0.0 && (0.0..=f64::from(EAR_MAX)).contains(&value);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    in_range.then_some(value as u8)
}

/// A text to say: 1 to MAX_SAY characters, without control characters.
fn sayable(text: &str) -> Option<String> {
    let length = text.chars().count();
    ((1..=MAX_SAY).contains(&length) && !text.chars().any(char::is_control))
        .then(|| text.to_owned())
}

/// Why a command was not done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// nabd moves the ears in the idle state only.
    NotIdle,
    /// The rabbit sleeps: what it would play is not.
    Asleep,
    /// No saved choreography of this name.
    NoChoreography,
    /// The channel does not allow the reboot.
    RebootNotAllowed,
    Podcast(PodcastRefusal),
    Weather(WeatherRefusal),
    /// Too many texts already wait to be said.
    SayQueueFull,
    /// nabd could not be told.
    Nabd,
}

impl Refusal {
    /// Its code in the answers of the HTTP address.
    pub fn code(self) -> &'static str {
        match self {
            Refusal::NotIdle => "not_idle",
            Refusal::Asleep => "asleep",
            Refusal::NoChoreography => "unknown_choreography",
            Refusal::RebootNotAllowed => "reboot_not_allowed",
            Refusal::Podcast(PodcastRefusal::Unknown) => "unknown_podcast",
            Refusal::Podcast(PodcastRefusal::NotDownloaded) => "podcast_not_downloaded",
            Refusal::Weather(WeatherRefusal::NoPlace) => "no_weather_place",
            Refusal::Podcast(PodcastRefusal::Unreadable)
            | Refusal::Weather(WeatherRefusal::Unreadable) => "settings_unreadable",
            Refusal::SayQueueFull => "busy",
            Refusal::Nabd => "rabbit_unavailable",
        }
    }
}

/// What the commands need of the rabbit. Cheap to clone.
#[derive(Clone)]
pub struct Control {
    pub db: Arc<Client>,
    pub nabd: Arc<Nabd>,
    pub state: watch::Receiver<Option<String>>,
    /// Rung by the sleep: the music of a phone stops (the Bluetooth speaker).
    pub bedtime: Arc<crate::speaker::Bedtime>,
    /// The texts to say, one after the other (shared by every channel).
    pub speaker: Speaker,
}

impl Control {
    /// Does `command`, coming from `channel` (for the logs); the reboot
    /// only if `allow_reboot`.
    pub async fn perform(
        &self,
        channel: &str,
        command: Command,
        allow_reboot: bool,
    ) -> Result<(), Refusal> {
        let name = command.name();
        tracing::info!(channel, command = name, "command");
        let refused = |refusal: Refusal| {
            tracing::warn!(
                channel,
                command = name,
                refusal = refusal.code(),
                "command refused"
            );
            refusal
        };
        if let Some(refusal) = command.refused_in(self.state.borrow().as_deref()) {
            return Err(refused(refusal));
        }
        let expiration = crate::services::expires_in(EXPIRATION_MINUTES);
        let library = Library::default();
        let packet = match command {
            Command::Sleep(asleep) => {
                crate::actions::sleep_now(&self.db, &self.bedtime, asleep).await
            }
            Command::Ear(side, position) => match side {
                Side::Left => json!({"type": "ears", "left": position}),
                Side::Right => json!({"type": "ears", "right": position}),
            },
            Command::Choreography(name) => crate::actions::dance(&library, &name, &expiration)
                .await
                .ok_or_else(|| refused(Refusal::NoChoreography))?,
            Command::Taichi => crate::actions::taichi(&library, &expiration).await,
            Command::Mood => crate::actions::mood(&library, &expiration).await,
            Command::Weather => {
                return crate::actions::say_weather(&self.db, &self.nabd)
                    .await
                    .map_err(|refusal| refused(Refusal::Weather(refusal)));
            }
            Command::Reboot if allow_reboot => crate::actions::shutdown_packet("reboot"),
            Command::Reboot => return Err(refused(Refusal::RebootNotAllowed)),
            Command::Podcast(name) => crate::actions::podcast_named(&self.db, &name, &expiration)
                .await
                .map_err(|refusal| refused(Refusal::Podcast(refusal)))?,
            Command::Say(text) => {
                // After the texts waiting; beyond them, not said.
                return self
                    .speaker
                    .say(text)
                    .map_err(|_| refused(Refusal::SayQueueFull));
            }
        };
        self.nabd.send(&packet).await.map_err(|error| {
            tracing::error!(%error, channel, "sending to nabd");
            Refusal::Nabd
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands() {
        assert_eq!(parse("sleep", "ON"), Some(Command::Sleep(true)));
        assert_eq!(parse("sleep", "OFF"), Some(Command::Sleep(false)));
        assert_eq!(
            parse("choreography", "fete"),
            Some(Command::Choreography("fete".to_owned()))
        );
        assert_eq!(parse("taichi", "PRESS"), Some(Command::Taichi));
        assert_eq!(parse("mood", "PRESS"), Some(Command::Mood));
        assert_eq!(parse("weather", "PRESS"), Some(Command::Weather));
        assert_eq!(parse("reboot", "PRESS"), Some(Command::Reboot));
        assert_eq!(
            parse("say", " Bonjour Léa ! "),
            Some(Command::Say("Bonjour Léa !".to_owned()))
        );
        assert_eq!(
            parse("podcast", "Pompon"),
            Some(Command::Podcast("Pompon".to_owned()))
        );
        // 255 characters of 3 bytes: a text that Home Assistant allows.
        let long = "漢".repeat(MAX_SAY);
        assert_eq!(parse("say", &long), Some(Command::Say(long.clone())));
        assert_eq!(parse("say", &"a".repeat(MAX_SAY + 1)), None);
    }

    /// The positions of the ears, as Home Assistant or a person writes them.
    #[test]
    fn ear_positions() {
        for (value, position) in [
            ("8", 8),
            ("8.0", 8),
            (" 8 ", 8),
            ("+8", 8),
            ("1e1", 10),
            ("-0", 0),
            ("16", 16),
        ] {
            assert_eq!(
                parse("ear_left", value),
                Some(Command::Ear(Side::Left, position)),
                "{value}"
            );
        }
        for value in [
            "17",
            "-1",
            "8.5",
            "NaN",
            "inf",
            "0x8",
            "",
            "1e-400x",
            "16.0000001",
        ] {
            assert_eq!(parse("ear_left", value), None, "{value}");
        }
        assert_eq!(parse("ear_right", "3"), Some(Command::Ear(Side::Right, 3)));
    }

    #[test]
    fn refused_commands() {
        for (name, value) in [
            ("sleep", "on"),
            ("choreography", "../x"),
            ("choreography", ""),
            ("taichi", "press"),
            ("reboot", ""),
            ("say", ""),
            ("say", "a\nb"),
            ("podcast", ""),
            ("shutdown", "PRESS"),
            ("raw", r#"{"type":"shutdown"}"#),
            ("", "ON"),
        ] {
            assert_eq!(parse(name, value), None, "{name} {value}");
        }
    }

    /// Every name of the list is a command, and every command is named so.
    #[test]
    fn names() {
        for name in NAMES {
            let value = match name {
                "sleep" => "ON",
                "ear_left" | "ear_right" => "3",
                "choreography" | "podcast" | "say" => "fete",
                _ => "PRESS",
            };
            let command = parse(name, value);
            assert_eq!(command.as_ref().map(Command::name), Some(name), "{name}");
        }
    }

    /// Asleep, what plays is refused before anything is sent; the sleep,
    /// the wake-up, a text to say (it waits for the rabbit) are not. The
    /// ears move when idle only.
    #[test]
    fn refused_by_the_state() -> anyhow::Result<()> {
        for (name, value) in [
            ("choreography", "fete"),
            ("taichi", "PRESS"),
            ("mood", "PRESS"),
            ("weather", "PRESS"),
            ("podcast", "Pompon"),
        ] {
            let command = parse(name, value).ok_or_else(|| anyhow::anyhow!("{name}"))?;
            assert_eq!(
                command.refused_in(Some("asleep")),
                Some(Refusal::Asleep),
                "{name}"
            );
            assert_eq!(command.refused_in(Some("idle")), None, "{name}");
            assert_eq!(command.refused_in(Some("playing")), None, "{name}");
        }
        for (name, value) in [
            ("sleep", "ON"),
            ("sleep", "OFF"),
            ("say", "Bonjour"),
            ("reboot", "PRESS"),
        ] {
            let command = parse(name, value).ok_or_else(|| anyhow::anyhow!("{name}"))?;
            assert_eq!(command.refused_in(Some("asleep")), None, "{name} {value}");
        }
        let ear = Command::Ear(Side::Left, 3);
        assert_eq!(ear.refused_in(Some("idle")), None);
        for state in [Some("asleep"), Some("playing"), None] {
            assert_eq!(ear.refused_in(state), Some(Refusal::NotIdle), "{state:?}");
        }
        Ok(())
    }

    /// Every refusal has a code of its own.
    #[test]
    fn refusal_codes() {
        let all = [
            Refusal::NotIdle,
            Refusal::Asleep,
            Refusal::NoChoreography,
            Refusal::RebootNotAllowed,
            Refusal::Podcast(PodcastRefusal::Unknown),
            Refusal::Podcast(PodcastRefusal::NotDownloaded),
            Refusal::Weather(WeatherRefusal::NoPlace),
            Refusal::SayQueueFull,
            Refusal::Nabd,
        ];
        let mut codes: Vec<&str> = all.into_iter().map(Refusal::code).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), all.len());
    }
}
