//! What nabz says and hears on MQTT, without the network: the topics, the
//! commands (a closed list, checked before anything reaches nabd), the
//! Home Assistant discovery and the publications of nabd's events.
//!
//! Under the base topic B (`nabz/<host name>-<6 hex>` unless set in the
//! card):
//! - `B/availability`: `online`, or `offline` (Last Will, or a clean
//!   disconnection), retained;
//! - `B/state`: the state of the rabbit (idle, asleep, playing…), retained;
//! - `B/sleep/state` and `B/ear_left/state`, `B/ear_right/state`, retained;
//! - `B/button/event`, `B/tag/event`: events, never retained (Home
//!   Assistant ignores a replayed event);
//! - `B/<command>/set`: the commands, the only topics nabz listens to. A
//!   command published retained runs once, when it is published (MQTT
//!   3.1.1 delivers it then without the retain flag); the broker's replays
//!   at the next connections carry the flag and are ignored.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::nabd::Event;

/// Longest payload of a command; longer ones are ignored (a text of
/// MAX_SAY characters takes up to 4 × 255 bytes).
pub const MAX_PAYLOAD: usize = 1024;
/// Longest text to say (the `text` entity of Home Assistant allows 255).
pub const MAX_SAY: usize = 255;
/// Highest position of an ear.
pub const EAR_MAX: u8 = 16;
/// Longest base topic and discovery prefix (columns of nabmqttd_config,
/// migration 0002_mqtt; the card checks the same bounds).
pub const MAX_BASE_TOPIC: usize = 128;
pub const MAX_DISCOVERY_PREFIX: usize = 64;
/// Events of the head button that Home Assistant sees (down and up are
/// not).
const BUTTON_EVENTS: [&str; 3] = ["click", "double_click", "click_and_hold"];

/// Which ear.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    const ALL: [Side; 2] = [Side::Left, Side::Right];

    /// Its key in the topics and the discovery.
    fn key(self) -> &'static str {
        match self {
            Side::Left => "ear_left",
            Side::Right => "ear_right",
        }
    }
}

/// A command received on `B/<name>/set`.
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
    /// Only if the card allows it.
    Reboot,
    /// Says this text (voice of the message server).
    Say(String),
    /// Plays the latest episode of the podcast of this name.
    Podcast(String),
}

/// A message to publish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Publication {
    pub topic: String,
    pub payload: String,
    pub retained: bool,
}

/// The topics of one rabbit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Topics {
    pub base: String,
    pub discovery_prefix: String,
    /// Identifier of the rabbit for Home Assistant (`nabz_<12 hex>`).
    pub device_id: String,
    /// Secret of the rabbit that the identifiers of the tags are derived
    /// from (their uid is never published).
    pub tag_salt: String,
}

/// A topic written by the user (base topic, discovery prefix): no
/// wildcard, no empty level, no leading or trailing `/`, no control
/// character, at most `max` bytes. The card checks the same rule
/// (nabweb-rs/src/pages/mqtt.rs).
pub fn valid_topic(topic: &str, max: usize) -> bool {
    !topic.is_empty()
        && topic.len() <= max
        && topic.split('/').all(|level| !level.is_empty())
        && !topic.contains(['+', '#'])
        && !topic.chars().any(char::is_control)
}

/// Hexadecimal SHA-256 of `parts`, cut to `length` characters.
pub fn digest(parts: &[&str], length: usize) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part.as_bytes());
        hasher.update([0]);
    }
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>()
        .chars()
        .take(length)
        .collect()
}

impl Topics {
    pub fn at(&self, path: &str) -> String {
        format!("{}/{path}", self.base)
    }

    pub fn availability(&self) -> String {
        self.at("availability")
    }

    /// What nabz subscribes to: its commands only (one level), never `#`.
    pub fn commands_filter(&self) -> String {
        self.at("+/set")
    }

    /// Home Assistant tells it restarted here: the discovery is sent again.
    pub fn ha_status(&self) -> String {
        format!("{}/status", self.discovery_prefix)
    }

    pub fn discovery(&self) -> String {
        format!("{}/device/{}/config", self.discovery_prefix, self.device_id)
    }

    fn publication(&self, path: &str, payload: String, retained: bool) -> Publication {
        Publication {
            topic: self.at(path),
            payload,
            retained,
        }
    }

    /// The identifier of a tag on MQTT: derived from its uid and the
    /// rabbit's secret, stable for Home Assistant's automations, but never
    /// the uid itself (a badge put on the nose could be cloned from it).
    pub fn tag_id(&self, uid: &str) -> String {
        digest(&["nabz-tag", &self.tag_salt, uid], 16)
    }

    /// The command of a message, if it is one: its topic is `B/<name>/set`,
    /// it is not a retained one (replayed by the broker: a command must not
    /// run again at each connection), and its payload is valid.
    pub fn command(&self, topic: &str, payload: &[u8], retained: bool) -> Option<Command> {
        if retained || payload.len() > MAX_PAYLOAD {
            return None;
        }
        let name = topic
            .strip_prefix(&self.base)?
            .strip_prefix('/')?
            .strip_suffix("/set")?;
        let text = std::str::from_utf8(payload).ok()?.trim();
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
            "choreography" => {
                nabchor::valid_name(text).then(|| Command::Choreography(text.to_owned()))
            }
            "taichi" if press => Some(Command::Taichi),
            "mood" if press => Some(Command::Mood),
            "weather" if press => Some(Command::Weather),
            "reboot" if press => Some(Command::Reboot),
            "say" => sayable(text).map(Command::Say),
            "podcast" => {
                nabtags::valid_podcast_name(text).then(|| Command::Podcast(text.to_owned()))
            }
            _ => None,
        }
    }

    /// The device and its entities for Home Assistant (device discovery,
    /// one retained message). `choreographies` and `podcasts`: the names of
    /// the saved choreographies and of the podcasts with an episode, the
    /// options of their selects (none: no select); `reboot`: the card
    /// allows the reboot.
    pub fn discovery_config(
        &self,
        name: &str,
        version: &str,
        choreographies: &[String],
        podcasts: &[String],
        reboot: bool,
    ) -> Value {
        let id = &self.device_id;
        let mut components = serde_json::Map::new();
        // `Value::Null`: the entity is removed (Home Assistant removes an
        // entity left out only when it comes with its platform alone).
        let mut add = |key: &str, platform: &str, mut component: Value| {
            if component.is_null() {
                components.insert(key.to_owned(), json!({ "p": platform }));
                return;
            }
            component["p"] = json!(platform);
            component["unique_id"] = json!(format!("{id}_{key}"));
            component["def_ent_id"] = json!(format!("{platform}.{id}_{key}"));
            components.insert(key.to_owned(), component);
        };
        add(
            "state",
            "sensor",
            json!({"name": "État", "stat_t": self.at("state"), "device_class": "enum",
                   "options": ["idle", "asleep", "playing", "interactive", "recording"],
                   "icon": "mdi:rabbit"}),
        );
        add(
            "sleep",
            "switch",
            json!({"name": "Sommeil", "cmd_t": self.at("sleep/set"),
                   "stat_t": self.at("sleep/state"), "icon": "mdi:sleep"}),
        );
        for (side, label) in Side::ALL
            .into_iter()
            .zip(["Oreille gauche", "Oreille droite"])
        {
            let key = side.key();
            add(
                key,
                "number",
                json!({"name": label, "min": 0, "max": EAR_MAX, "step": 1, "mode": "slider",
                       "cmd_t": self.at(&format!("{key}/set")),
                       "stat_t": self.at(&format!("{key}/state")), "icon": "mdi:rabbit-variant"}),
            );
        }
        for (key, label, icon, options) in [
            (
                "choreography",
                "Chorégraphie",
                "mdi:dance-ballroom",
                choreographies,
            ),
            ("podcast", "Podcast", "mdi:podcast", podcasts),
        ] {
            // A select without options is removed.
            let select = if options.is_empty() {
                Value::Null
            } else {
                json!({"name": label, "cmd_t": self.at(&format!("{key}/set")),
                       "options": options, "optimistic": true, "icon": icon})
            };
            add(key, "select", select);
        }
        for (key, label, icon) in [
            ("taichi", "Tai chi", "mdi:yoga"),
            ("mood", "Humeur", "mdi:dice-multiple"),
            ("weather", "Météo", "mdi:weather-partly-cloudy"),
        ] {
            add(
                key,
                "button",
                json!({"name": label, "cmd_t": self.at(&format!("{key}/set")),
                       "payload_press": "PRESS", "icon": icon}),
            );
        }
        if !reboot {
            add("reboot", "button", Value::Null);
        } else {
            add(
                "reboot",
                "button",
                json!({"name": "Redémarrer", "cmd_t": self.at("reboot/set"),
                       "payload_press": "PRESS", "device_class": "restart",
                       "entity_category": "config"}),
            );
        }
        add(
            "say",
            "text",
            json!({"name": "Dire", "cmd_t": self.at("say/set"), "max": MAX_SAY,
                   "mode": "text", "icon": "mdi:message-text"}),
        );
        add(
            "button",
            "event",
            json!({"name": "Bouton", "stat_t": self.at("button/event"),
                   "device_class": "button", "event_types": BUTTON_EVENTS}),
        );
        add(
            "tag",
            "event",
            json!({"name": "Tag NFC", "stat_t": self.at("tag/event"),
                   "event_types": ["detected"], "icon": "mdi:nfc-variant"}),
        );
        json!({
            "dev": {"ids": [id], "name": name, "mf": "Violet", "mdl": "Nabaztag:tag", "sw": version},
            "o": {"name": "nabz", "sw": version, "url": "https://github.com/herve-checkfirst/pynab-rs"},
            "avty_t": self.availability(),
            "cmps": Value::Object(components),
        })
    }

    /// The state of an ear, retained.
    pub fn ear_state(&self, side: Side, position: u8) -> Publication {
        self.publication(&format!("{}/state", side.key()), position.to_string(), true)
    }

    /// What an event of nabd becomes on MQTT.
    pub fn publications(&self, event: &Event) -> Vec<Publication> {
        match event {
            Event::State(state) => vec![
                self.publication("state", state.clone(), true),
                self.publication(
                    "sleep/state",
                    if state == "asleep" { "ON" } else { "OFF" }.to_owned(),
                    true,
                ),
            ],
            Event::Ears { left, right } => [(Side::Left, *left), (Side::Right, *right)]
                .into_iter()
                .filter_map(|(side, position)| {
                    u8::try_from(position)
                        .ok()
                        .map(|position| self.ear_state(side, position))
                })
                .collect(),
            Event::Button(kind) if BUTTON_EVENTS.contains(&kind.as_str()) => {
                vec![self.publication(
                    "button/event",
                    json!({"event_type": kind}).to_string(),
                    false,
                )]
            }
            Event::Rfid { app, uid, .. } => {
                vec![
                    self.publication(
                        "tag/event",
                        json!({"event_type": "detected", "tag": self.tag_id(uid), "app": app})
                            .to_string(),
                        false,
                    ),
                ]
            }
            _ => Vec::new(),
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn topics() -> Topics {
        Topics {
            base: "nabz/lapin".to_owned(),
            discovery_prefix: "homeassistant".to_owned(),
            device_id: "nabz_0123456789ab".to_owned(),
            tag_salt: "sel".to_owned(),
        }
    }

    #[test]
    fn commands() {
        let t = topics();
        let command = |topic: &str, payload: &str| t.command(topic, payload.as_bytes(), false);
        assert_eq!(
            command("nabz/lapin/sleep/set", "ON"),
            Some(Command::Sleep(true))
        );
        assert_eq!(
            command("nabz/lapin/sleep/set", "OFF"),
            Some(Command::Sleep(false))
        );
        assert_eq!(
            command("nabz/lapin/choreography/set", "fete"),
            Some(Command::Choreography("fete".to_owned()))
        );
        assert_eq!(
            command("nabz/lapin/taichi/set", "PRESS"),
            Some(Command::Taichi)
        );
        assert_eq!(
            command("nabz/lapin/reboot/set", "PRESS"),
            Some(Command::Reboot)
        );
        assert_eq!(
            command("nabz/lapin/say/set", " Bonjour Léa ! "),
            Some(Command::Say("Bonjour Léa !".to_owned()))
        );
        // 255 characters of 3 bytes: a text that Home Assistant allows.
        let long = "漢".repeat(MAX_SAY);
        assert_eq!(
            command("nabz/lapin/say/set", &long),
            Some(Command::Say(long.clone()))
        );
    }

    /// The positions of the ears, as Home Assistant or a person writes them.
    #[test]
    fn ear_positions() {
        let t = topics();
        let ear = |payload: &str| t.command("nabz/lapin/ear_left/set", payload.as_bytes(), false);
        for (payload, position) in [
            ("8", 8),
            ("8.0", 8),
            (" 8 ", 8),
            ("+8", 8),
            ("1e1", 10),
            ("-0", 0),
            ("16", 16),
        ] {
            assert_eq!(
                ear(payload),
                Some(Command::Ear(Side::Left, position)),
                "{payload}"
            );
        }
        for payload in [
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
            assert_eq!(ear(payload), None, "{payload}");
        }
        assert_eq!(
            t.command("nabz/lapin/ear_right/set", b"3", false),
            Some(Command::Ear(Side::Right, 3))
        );
    }

    #[test]
    fn refused_commands() {
        let t = topics();
        let command = |topic: &str, payload: &str| t.command(topic, payload.as_bytes(), false);
        for (topic, payload) in [
            ("nabz/lapin/sleep/set", "on"),
            ("nabz/lapin/choreography/set", "../x"),
            ("nabz/lapin/choreography/set", ""),
            ("nabz/lapin/taichi/set", "press"),
            ("nabz/lapin/reboot/set", ""),
            ("nabz/lapin/say/set", ""),
            ("nabz/lapin/say/set", "a\nb"),
            ("nabz/lapin/podcast/set", ""),
            ("nabz/lapin/shutdown/set", "PRESS"),
            ("nabz/lapin/raw/set", r#"{"type":"shutdown"}"#),
            ("nabz/lapin/sleep", "ON"),
            ("nabz/lapin/x/sleep/set", "ON"),
            ("nabz/lapine/sleep/set", "ON"),
            ("autre/sleep/set", "ON"),
        ] {
            assert_eq!(command(topic, payload), None, "{topic} {payload}");
        }
        let long = "a".repeat(MAX_SAY + 1);
        assert_eq!(command("nabz/lapin/say/set", &long), None);
        assert_eq!(
            t.command("nabz/lapin/sleep/set", &[0xff, 0xfe], false),
            None
        );
        assert_eq!(
            t.command("nabz/lapin/sleep/set", &vec![b' '; MAX_PAYLOAD + 1], false),
            None
        );
        // A retained command is never run (replayed at each connection).
        assert_eq!(t.command("nabz/lapin/sleep/set", b"ON", true), None);
    }

    #[test]
    fn topics_written_by_the_user() {
        assert!(valid_topic("nabz/lapin", MAX_BASE_TOPIC));
        assert!(valid_topic("maison/salon/nabaztag", MAX_BASE_TOPIC));
        for topic in [
            "",
            "/nabz",
            "nabz/",
            "nabz//x",
            "nabz/#",
            "nabz/+/x",
            "a\nb",
            "a\0b",
            &"a".repeat(129),
        ] {
            assert!(!valid_topic(topic, MAX_BASE_TOPIC), "{topic:?}");
        }
        assert!(valid_topic(&"a".repeat(64), MAX_DISCOVERY_PREFIX));
        assert!(!valid_topic(&"a".repeat(65), MAX_DISCOVERY_PREFIX));
    }

    #[test]
    fn discovery() {
        let t = topics();
        assert_eq!(
            t.discovery(),
            "homeassistant/device/nabz_0123456789ab/config"
        );
        assert_eq!(t.commands_filter(), "nabz/lapin/+/set");
        let config = t.discovery_config(
            "Pompon",
            "0.1.2",
            &["fete".to_owned()],
            &["Pompon".to_owned()],
            true,
        );
        assert_eq!(config["dev"]["ids"], json!(["nabz_0123456789ab"]));
        assert_eq!(config["avty_t"], "nabz/lapin/availability");
        let components = config["cmps"].as_object().map(serde_json::Map::len);
        assert_eq!(components, Some(13));
        assert_eq!(config["cmps"]["podcast"]["options"], json!(["Pompon"]));
        assert_eq!(config["cmps"]["choreography"]["options"], json!(["fete"]));
        assert_eq!(
            config["cmps"]["sleep"]["unique_id"],
            "nabz_0123456789ab_sleep"
        );
        assert_eq!(
            config["cmps"]["sleep"]["def_ent_id"],
            "switch.nabz_0123456789ab_sleep"
        );
        // Every command topic of the discovery is one that `command` reads.
        for component in config["cmps"]
            .as_object()
            .into_iter()
            .flat_map(|c| c.values())
        {
            if let Some(topic) = component["cmd_t"].as_str() {
                assert!(
                    topic.starts_with("nabz/lapin/") && topic.ends_with("/set"),
                    "{topic}"
                );
            }
        }
        // No choreography saved: no select (Home Assistant refuses one
        // without options); the reboot not allowed: no button. Both sent
        // with their platform alone, which removes them from Home Assistant.
        let bare = t.discovery_config("Pompon", "0.1.2", &[], &[], false);
        assert_eq!(bare["cmps"]["choreography"], json!({"p": "select"}));
        assert_eq!(bare["cmps"]["reboot"], json!({"p": "button"}));
        assert_eq!(bare["cmps"]["podcast"], json!({"p": "select"}));
        assert_eq!(bare["cmps"].as_object().map(serde_json::Map::len), Some(13));
    }

    #[test]
    fn publications() {
        let t = topics();
        let published = |topic: &str, payload: &str, retained: bool| Publication {
            topic: topic.to_owned(),
            payload: payload.to_owned(),
            retained,
        };
        assert_eq!(
            t.publications(&Event::State("asleep".to_owned())),
            vec![
                published("nabz/lapin/state", "asleep", true),
                published("nabz/lapin/sleep/state", "ON", true),
            ]
        );
        assert_eq!(
            t.publications(&Event::Ears { left: 3, right: 12 }),
            vec![t.ear_state(Side::Left, 3), t.ear_state(Side::Right, 12)]
        );
        assert_eq!(
            t.ear_state(Side::Left, 10),
            published("nabz/lapin/ear_left/state", "10", true)
        );
        assert_eq!(
            t.publications(&Event::Button("click".to_owned())),
            vec![published(
                "nabz/lapin/button/event",
                r#"{"event_type":"click"}"#,
                false
            )]
        );
        // down/up: not events of Home Assistant.
        assert!(t.publications(&Event::Button("down".to_owned())).is_empty());
        let tag = t.publications(&Event::Rfid {
            app: "nabradio".to_owned(),
            uid: "d0:02".to_owned(),
            data: Some("secret".to_owned()),
        });
        // Neither the data of the tag (a webhook URL, a key…) nor its uid.
        let payload: Value = serde_json::from_str(&tag[0].payload).unwrap_or_default();
        assert_eq!(
            payload,
            json!({"event_type": "detected", "tag": t.tag_id("d0:02"), "app": "nabradio"})
        );
        assert!(!tag[0].payload.contains("d0:02") && !tag[0].payload.contains("secret"));
        assert!(!tag[0].retained);
        // Stable for a tag, different for another tag or another rabbit.
        assert_eq!(t.tag_id("d0:02").len(), 16);
        assert_eq!(t.tag_id("d0:02"), t.tag_id("d0:02"));
        assert_ne!(t.tag_id("d0:02"), t.tag_id("d0:03"));
        let other = Topics {
            tag_salt: "autre".to_owned(),
            ..topics()
        };
        assert_ne!(t.tag_id("d0:02"), other.tag_id("d0:02"));
    }
}
