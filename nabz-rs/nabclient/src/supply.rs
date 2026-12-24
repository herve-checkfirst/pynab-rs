//! The supply voltage as nabd-rs tells of it, in `hardware.supply` of its
//! `gestalt` answer: written by nabd-rs, read by the System page of nabweb-rs
//! and by /etat of nabz (one shape, in one place).
//!
//! ```json
//! "supply": {"low_now": false, "drops": 3, "last_drop_ago": 7500, "watched_for": 18000}
//! ```
//!
//! Pynab's nabd and a nabd-rs without the sensor (off a Raspberry Pi, or
//! while the sensor cannot be read) send no `supply`.

use serde_json::{Value, json};

/// What nabd-rs knows of the supply since it watches it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Supply {
    /// The voltage is too low now.
    pub low_now: bool,
    /// Drops seen: a drop counts once, however long it lasts (and drops less
    /// than about 2 s apart count as one: the kernel's alarm covers 2 s).
    pub drops: u64,
    /// How long ago the last drop started, in seconds (`None`: no drop). A
    /// duration, not a date: the Pi has no clock of its own, and a drop at
    /// boot comes before the network sets the time.
    pub last_drop_ago_s: Option<u64>,
    /// For how long the supply is watched, in seconds: the drops are those of
    /// that time (since nabd-rs started, or found the sensor).
    pub watched_for_s: u64,
}

impl Supply {
    /// For `hardware.supply` of `gestalt`.
    pub fn to_json(&self) -> Value {
        json!({
            "low_now": self.low_now,
            "drops": self.drops,
            "last_drop_ago": self.last_drop_ago_s,
            "watched_for": self.watched_for_s,
        })
    }

    /// `hardware.supply` of a `gestalt` answer; `None` without it, or when it
    /// does not hold together (no count, drops without the age of the last
    /// one): odd values are not shown as a supply that never dropped.
    pub fn of_gestalt(gestalt: &Value) -> Option<Supply> {
        let supply = &gestalt["hardware"]["supply"];
        let drops = supply["drops"].as_u64()?;
        let last_drop_ago_s = supply["last_drop_ago"].as_u64();
        if drops > 0 && last_drop_ago_s.is_none() {
            return None;
        }
        Some(Supply {
            low_now: supply["low_now"].as_bool()?,
            drops,
            last_drop_ago_s,
            watched_for_s: supply["watched_for"].as_u64()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        let supply = Supply {
            low_now: false,
            drops: 3,
            last_drop_ago_s: Some(7_500),
            watched_for_s: 18_000,
        };
        assert_eq!(
            supply.to_json(),
            json!({"low_now": false, "drops": 3, "last_drop_ago": 7_500, "watched_for": 18_000})
        );
        let gestalt = json!({"type": "response", "hardware": {"supply": supply.to_json()}});
        assert_eq!(Supply::of_gestalt(&gestalt), Some(supply));
        assert_eq!(
            Supply::default().to_json(),
            json!({"low_now": false, "drops": 0, "last_drop_ago": null, "watched_for": 0})
        );
    }

    #[test]
    fn without_supply_nothing_is_known() {
        // Pynab's nabd, or nabd-rs off a Raspberry Pi.
        assert_eq!(Supply::of_gestalt(&json!({"hardware": {}})), None);
        assert_eq!(Supply::of_gestalt(&json!({"type": "response"})), None);
    }

    /// Odd values are not trusted: never a supply that "never dropped".
    #[test]
    fn odd_values_say_nothing() {
        let of = |supply: Value| Supply::of_gestalt(&json!({"hardware": {"supply": supply}}));
        assert_eq!(
            of(json!({"low_now": false, "drops": -2, "last_drop_ago": null, "watched_for": 60})),
            None
        );
        assert_eq!(
            of(json!({"low_now": false, "last_drop_ago": null, "watched_for": 60})),
            None
        );
        assert_eq!(
            of(json!({"low_now": false, "drops": 2, "last_drop_ago": "hier", "watched_for": 60})),
            None
        );
        assert_eq!(
            of(json!({"low_now": "oui", "drops": 0, "last_drop_ago": null, "watched_for": 60})),
            None
        );
        assert_eq!(
            of(json!({"low_now": false, "drops": 0, "last_drop_ago": null})),
            None
        );
    }
}
