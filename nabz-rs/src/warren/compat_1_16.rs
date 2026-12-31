//! What a rabbit of 1.16.3 makes of the messages of 1.17: a frozen copy
//! of its decoding types (`State`, `WireMember`, `Pairing`, `Signal`, the
//! version), never changed afterwards, reading what 1.17 writes for it.
//! The only copy allowed: a template, not a second implementation.
//!
//! A rabbit of 1.16.3 must read the augmented `join` and `welcome` as
//! before (the fields added are ignored), the state of 1.17 as its own,
//! and drop `knock`, `crush`, `no`, `meadow` and `adieu`, as the
//! `rabbit_day` of 1.20 (unreadable: the event is refused, nothing else).

#![allow(
    dead_code,
    reason = "the frozen types are read by serde and compared only"
)]

use serde::Deserialize;

use super::protocol::{self, Pairing, Signal, State, Status, Tie, Why, WireMember as Member117};

/// 1.16.3: `protocol::WireMember`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireMember {
    key: String,
    name: String,
    present: bool,
    at: u64,
}

/// 1.16.3: `protocol::State`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct State116 {
    v: u8,
    ears: Option<[u8; 2]>,
    ears_at: u64,
    members: Vec<WireMember>,
}

/// 1.16.3: `protocol::Pairing`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Pairing116 {
    Join {
        key: String,
        name: String,
    },
    Welcome {
        to: String,
        from: String,
        members: Vec<WireMember>,
    },
    Full {
        to: String,
    },
}

/// 1.16.3: `protocol::Signal` (the offer is the same type in 1.17).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Signal116 {
    Wink,
    Thinking,
    Dance {
        choreography: nabchor::Choreography,
    },
    #[serde(untagged)]
    Offer(nabpresence::warren::Offer),
}

/// 1.16.3: `protocol::Versioned` and `from_json`.
#[derive(Debug, Deserialize)]
struct Versioned<T> {
    v: u8,
    #[serde(flatten)]
    body: T,
}

fn from_json_116<T: for<'de> Deserialize<'de>>(text: &str) -> Option<T> {
    let versioned: Versioned<T> = serde_json::from_str(text).ok()?;
    (versioned.v == 1).then_some(versioned.body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member() -> Member117 {
        Member117 {
            key: "a".repeat(64),
            name: "Anis".to_owned(),
            present: true,
            at: 1_800_000_000_000,
        }
    }

    fn as_116(member: &Member117) -> WireMember {
        WireMember {
            key: member.key.clone(),
            name: member.name.clone(),
            present: member.present,
            at: member.at,
        }
    }

    /// The augmented `join` and `welcome` of 1.17 are read by 1.16.3 as
    /// its own (docs/garenne.md, « Avec un lapin d'avant la 1.17 »).
    #[test]
    fn augmented_join_and_welcome_read() -> anyhow::Result<()> {
        let join = protocol::to_json(Pairing::Join {
            key: "b".repeat(64),
            name: "Bao".to_owned(),
            status: Some(Status::Grown),
            crushes_full: true,
        })?;
        assert_eq!(
            from_json_116::<Pairing116>(&join),
            Some(Pairing116::Join {
                key: "b".repeat(64),
                name: "Bao".to_owned()
            })
        );
        let welcome = protocol::to_json(Pairing::Welcome {
            to: "b".repeat(64),
            from: "a".repeat(64),
            members: vec![member()],
            tie: Some(Tie::Kit),
            family: Some("des Carottes".to_owned()),
            parents: vec!["a".repeat(64), "c".repeat(64)],
            grandparents: vec!["Noisette".to_owned()],
        })?;
        assert_eq!(
            from_json_116::<Pairing116>(&welcome),
            Some(Pairing116::Welcome {
                to: "b".repeat(64),
                from: "a".repeat(64),
                members: vec![as_116(&member())]
            })
        );
        let full = protocol::to_json(Pairing::Full { to: "b".repeat(64) })?;
        assert_eq!(
            from_json_116::<Pairing116>(&full),
            Some(Pairing116::Full { to: "b".repeat(64) })
        );
        Ok(())
    }

    /// `knock`, `crush` and `no` are unreadable for 1.16.3: dropped, the
    /// code expires.
    #[test]
    fn new_pairings_dropped() -> anyhow::Result<()> {
        for message in [
            Pairing::Knock {
                key: "b".repeat(64),
                name: "Bao".to_owned(),
                status: Status::Nest,
                crushes_full: false,
            },
            Pairing::Crush {
                to: "b".repeat(64),
                from: "a".repeat(64),
                name: "Anis".to_owned(),
                family: String::new(),
            },
            Pairing::No {
                to: "b".repeat(64),
                why: Why::Old,
            },
        ] {
            let clear = protocol::to_json(&message)?;
            assert_eq!(from_json_116::<Pairing116>(&clear), None, "{clear}");
        }
        Ok(())
    }

    /// The state of 1.17 is the state of 1.4.0: read strictly by 1.16.3.
    #[test]
    fn state_read() -> anyhow::Result<()> {
        let state = State {
            v: protocol::VERSION,
            ears: Some([4, 10]),
            ears_at: 7,
            members: vec![member()],
        };
        let read: State116 = serde_json::from_str(&serde_json::to_string(&state)?)?;
        assert_eq!(
            read,
            State116 {
                v: 1,
                ears: Some([4, 10]),
                ears_at: 7,
                members: vec![as_116(&member())]
            }
        );
        Ok(())
    }

    /// The signals of a crush are unreadable for 1.16.3 (never sent to
    /// it: a crush is of 1.17), as the greeting of the Rabbit Day (1.20);
    /// the others read as before.
    #[test]
    fn signals_of_crushes_dropped() -> anyhow::Result<()> {
        for signal in [Signal::Meadow, Signal::Adieu, Signal::RabbitDay] {
            let clear = signal.clear().ok_or_else(|| anyhow::anyhow!("clear"))?;
            assert_eq!(from_json_116::<Signal116>(&clear), None, "{clear}");
        }
        let wink = Signal::Wink
            .clear()
            .ok_or_else(|| anyhow::anyhow!("clear"))?;
        assert_eq!(from_json_116::<Signal116>(&wink), Some(Signal116::Wink));
        Ok(())
    }
}
