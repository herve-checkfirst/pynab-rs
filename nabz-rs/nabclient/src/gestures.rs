//! The gestures of the accelerometer and what they can be set to do
//! (PROTOCOL.md, `gesture_event`): shared by nabd-rs, which does the action
//! chosen for a gesture, and nabweb-rs, whose Rabbit page chooses it. Kept
//! in the table `nabd_gesture` (migration 0013 of nabweb-rs): one row per
//! gesture that does something. How readily they are recognised, their
//! [`Tuning`], is kept in `nabd_gesture_tuning` (migration 0016, nabz 1.14).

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
/// plus `climate` and [`EARS_HOME`]. The gesture does what the word said
/// would do: nabd-rs sends the services the same `asr_event` (for
/// `climate`, the intent [`crate::climate::INTENT`], answered by nabz). A
/// new action is a new name here, its intent in nabd-rs (`voice.rs`) and
/// its label in nabweb-rs; it need not be a word of the voice model.
pub const ACTIONS: [&str; 11] = [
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
    EARS_HOME,
];

/// The action done by nabd-rs itself, without `asr_event` (nabz 1.14): the
/// ears find their position again, as when the rabbit starts.
pub const EARS_HOME: &str = "ears_home";

/// The packet that does what the action [`EARS_HOME`] does, asked by the
/// bots (`/recaler`, PROTOCOL.md): its type, of the same name.
pub const EARS_HOME_PACKET: &str = EARS_HOME;

/// The gesture of this name, as `'static`.
pub fn gesture(name: &str) -> Option<&'static str> {
    GESTURES.into_iter().find(|known| *known == name)
}

/// The action of this name, as `'static`.
pub fn action(name: &str) -> Option<&'static str> {
    ACTIONS.into_iter().find(|known| *known == name)
}

/// How readily the rabbit recognises a kind of gesture, chosen on the
/// Rabbit page: nabd-rs gives each level its thresholds (`hw/accel.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sensitivity {
    /// A firmer gesture is needed: against gestures seen but not made.
    Low,
    /// The thresholds measured on a rabbit.
    #[default]
    Normal,
    /// A lighter gesture is enough: against gestures made but missed.
    High,
}

impl Sensitivity {
    pub const ALL: [Sensitivity; 3] = [Sensitivity::Low, Sensitivity::Normal, Sensitivity::High];

    /// Its name, in the table.
    pub fn name(self) -> &'static str {
        match self {
            Sensitivity::Low => "low",
            Sensitivity::Normal => "normal",
            Sensitivity::High => "high",
        }
    }

    /// The level of this name.
    pub fn parse(name: &str) -> Option<Sensitivity> {
        Sensitivity::ALL
            .into_iter()
            .find(|level| level.name() == name)
    }

    /// The level of this name; an unknown one (written by a newer version):
    /// normal.
    pub fn of_name(name: &str) -> Sensitivity {
        Sensitivity::parse(name).unwrap_or_default()
    }
}

/// How the gestures are recognised (table `nabd_gesture_tuning`); the
/// default is the setting of origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Tuning {
    pub tilt: Sensitivity,
    pub tap: Sensitivity,
    /// `tilt_left` and `tilt_right` swapped, for a board mounted the other
    /// way round.
    pub swap_sides: bool,
}

impl Tuning {
    /// From the columns of `nabd_gesture_tuning`.
    pub fn of_columns(tilt: &str, tap: &str, swap_sides: bool) -> Tuning {
        Tuning {
            tilt: Sensitivity::of_name(tilt),
            tap: Sensitivity::of_name(tap),
            swap_sides,
        }
    }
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

    #[test]
    fn tuning() {
        for level in Sensitivity::ALL {
            assert_eq!(Sensitivity::of_name(level.name()), level);
        }
        assert_eq!(Sensitivity::parse("extreme"), None);
        assert_eq!(Sensitivity::of_name("extreme"), Sensitivity::Normal);
        assert_eq!(Sensitivity::of_name("High"), Sensitivity::Normal);
        assert_eq!(
            Tuning::of_columns("normal", "normal", false),
            Tuning::default()
        );
        assert_eq!(
            Tuning::of_columns("low", "high", true),
            Tuning {
                tilt: Sensitivity::Low,
                tap: Sensitivity::High,
                swap_sides: true
            }
        );
    }
}
