//! The announcement of the hour (pynab: nabclockd): the signature of the
//! clock, then a recording of the hour, the one of the Nabaztag of origin
//! (`1.mp3`, the hour alone in every language) or one at random, as pynab.

use serde_json::{Value, json};

/// The hour told at `hour`:`minute`: the next one from 55 on (« quelle
/// heure est-il ? » at 13:58 says two o'clock).
pub fn announced_hour(hour: i8, minute: i8) -> i8 {
    if minute < 55 { hour } else { (hour + 1) % 24 }
}

/// The message that tells `hour` (0 to 23), by `expiration` at the latest:
/// the hour alone if `simple`, else any recording of the hour (a short
/// remark with it, or the hour alone). The hour alone falls back on any
/// recording if a language had no `1.mp3`. The chime and « quelle heure
/// est-il ? » (nabz), and the button of the Clock card (nabweb-rs).
pub fn announcement(hour: i8, simple: bool, expiration: &str) -> Value {
    let any = format!("nabclockd/{hour}/*.mp3");
    let recording = if simple {
        format!("nabclockd/{hour}/1.mp3;{any}")
    } else {
        any
    };
    json!({
        "type": "message",
        "signature": {"audio": ["nabclockd/signature.mp3"]},
        "body": [{"audio": [recording]}],
        "expiration": expiration,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hour_told() {
        assert_eq!(announced_hour(13, 54), 13);
        assert_eq!(announced_hour(13, 55), 14);
        assert_eq!(announced_hour(23, 58), 0);
    }

    #[test]
    fn the_hour_alone_or_any_recording() {
        let audio = |packet: Value| packet["body"][0]["audio"][0].clone();
        assert_eq!(
            audio(announcement(0, true, "e")),
            "nabclockd/0/1.mp3;nabclockd/0/*.mp3"
        );
        assert_eq!(audio(announcement(23, false, "e")), "nabclockd/23/*.mp3");
        let packet = announcement(9, false, "2026-12-30T10:00:00Z");
        assert_eq!(packet["signature"]["audio"][0], "nabclockd/signature.mp3");
        assert_eq!(packet["expiration"], "2026-12-30T10:00:00Z");
        assert_eq!(packet["type"], "message");
    }

    /// Every language has the hour alone, for every hour.
    #[test]
    fn every_language_has_the_hour_alone() -> std::io::Result<()> {
        let sounds =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../donnees/nabclockd/sounds");
        let mut languages = 0;
        for language in std::fs::read_dir(sounds)? {
            let folder = language?.path().join("nabclockd");
            if !folder.is_dir() {
                continue;
            }
            languages += 1;
            for hour in 0..24 {
                let alone = folder.join(format!("{hour}/1.mp3"));
                assert!(alone.is_file(), "{}", alone.display());
            }
        }
        assert_eq!(languages, 8);
        Ok(())
    }
}
