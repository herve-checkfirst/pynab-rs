//! The gestures of the accelerometer and what they can be set to do
//! (PROTOCOL.md, `gesture_event`): shared by nabd-rs, which does the action
//! chosen for a gesture, and nabweb-rs, whose Rabbit page chooses it. Kept
//! in the table `nabd_gesture` (migration 0013 of nabweb-rs): one row per
//! gesture that does something.

/// The gestures sent to the services, by their name in `gesture_event`.
pub const GESTURES: [&str; 6] = [
    "tilt_left",
    "tilt_right",
    "tilt_forward",
    "tilt_back",
    "tap",
    "double_tap",
];

/// What a gesture can do: the classes of the voice model (`kws/README.md`),
/// plus `climate`. The gesture does what the word said would do: nabd-rs
/// sends the services the same `asr_event` (for `climate`, the intent
/// [`crate::climate::INTENT`], answered by nabz). A new action is a new name
/// here, its intent in nabd-rs (`voice.rs`) and its label in nabweb-rs; it
/// need not be a word of the voice model.
pub const ACTIONS: [&str; 10] = [
    "heure",
    "meteo",
    "meteo_demain",
    "pollution",
    "radio",
    "surprise",
    "taichi",
    "dodo",
    "dis_moi",
    // Not a word of the voice model: the room, said by nabz (nabz 1.12).
    "climate",
];

/// The gesture of this name, as `'static`.
pub fn gesture(name: &str) -> Option<&'static str> {
    GESTURES.into_iter().find(|known| *known == name)
}

/// The action of this name, as `'static`.
pub fn action(name: &str) -> Option<&'static str> {
    ACTIONS.into_iter().find(|known| *known == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(gesture("tap"), Some("tap"));
        assert_eq!(gesture("tilt"), None);
        assert_eq!(action("meteo_demain"), Some("meteo_demain"));
        assert_eq!(action(""), None);
        assert_eq!(action("autre"), None);
        // The column of the table: varchar(20), `^[a-z_]{1,20}$`.
        for name in GESTURES.iter().chain(&ACTIONS) {
            assert!(
                (1..=20).contains(&name.len())
                    && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
                "{name}"
            );
        }
    }
}
