//! Why curl could not open a stream, as nabd-rs tells of it: the exit code
//! of curl in the `SoundError` answer of a sound ([`FIELD`], PROTOCOL.md),
//! written by nabd-rs, said in words by nabweb-rs and by the commands of
//! nabz (`/radio`). The one list of the codes that have words: the journal
//! of nabd-rs and the interface each match on [`CurlFailure`], so that a
//! code added here is said everywhere; [`radio_reason`], the words of the
//! Radios page and of `/radio`, in one place for both (translated here, not
//! in the `.po` of nabweb-rs), and [`radio_outcome`], how both read the
//! answer of nabd to a radio.
//!
//! ```json
//! {"type": "response", "status": "error", "class": "SoundError", "curl": 56}
//! ```

/// The field of the exit code of curl in the answer of a sound.
pub const FIELD: &str = "curl";

/// nabd answers a message only when it ends, which a radio never does:
/// after this wait, the radio is considered started (the Radios page,
/// `/radio`), longer than `STREAM_RESOLVE` of nabd-rs (hw/sound.rs) and the
/// connection to the server that follows.
pub const RADIO_WAIT: std::time::Duration = std::time::Duration::from_secs(8);

/// What nabd answered to a radio within [`RADIO_WAIT`] (its `status`, and
/// [`FIELD`] for a failure), as the Radios page and `/radio` read it, each
/// in its own words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadioOutcome {
    /// `ok`: the stream ended by itself; the radio did play.
    Plays,
    /// `canceled`: stopped before the end of the wait (another radio, a
    /// press on its head, bedtime).
    Stopped,
    /// curl could not open the stream: its exit code.
    Curl(i64),
    /// Any other refusal (a malformed packet…).
    Refused,
}

/// The [`RadioOutcome`] of `answer`, a `response` of nabd.
pub fn radio_outcome(answer: &serde_json::Value) -> RadioOutcome {
    match answer["status"].as_str() {
        Some("ok") => RadioOutcome::Plays,
        Some("canceled") => RadioOutcome::Stopped,
        _ => match answer[FIELD].as_i64() {
            Some(code) => RadioOutcome::Curl(code),
            None => RadioOutcome::Refused,
        },
    }
}

/// An exit code of curl that has words; the others are said as a server
/// out of reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurlFailure {
    /// 6: the name of the server not found (nabd-rs gives it too when it
    /// cannot resolve the name itself).
    Unresolved,
    /// 7: the server refuses the connection.
    Refused,
    /// 22: the server answers with an HTTP error (`-f`).
    Http,
    /// 28: the server does not answer in time.
    TimedOut,
    /// 35 (the handshake) or 60 (the certificate): the secure connection
    /// refused.
    Tls,
    /// 52: the server sent nothing.
    Empty,
    /// 56: the server cut the connection.
    Cut,
}

impl CurlFailure {
    /// The failure of the exit code `code` of curl; `None`: a code without
    /// words of its own.
    pub fn of_code(code: i64) -> Option<CurlFailure> {
        Some(match code {
            6 => CurlFailure::Unresolved,
            7 => CurlFailure::Refused,
            22 => CurlFailure::Http,
            28 => CurlFailure::TimedOut,
            35 | 60 => CurlFailure::Tls,
            52 => CurlFailure::Empty,
            56 => CurlFailure::Cut,
            _ => return None,
        })
    }

    /// Does the failure of the exit code `code` point to the address of
    /// the radio (its server not found, or no longer broadcasting it
    /// there)? What to do is then to check it.
    pub fn address_suspect(code: i64) -> bool {
        matches!(
            CurlFailure::of_code(code),
            Some(CurlFailure::Unresolved | CurlFailure::Http)
        )
    }
}

/// Why the rabbit could not play a radio, for a novice, in French or in
/// English, from the exit code `code` of curl; an unknown one as a server
/// out of reach. The cause only, with no « you » (the page says « vous »,
/// the commands « tu »): each adds what to do.
pub fn radio_reason(code: i64, french: bool) -> &'static str {
    let (english, french_text) = match CurlFailure::of_code(code) {
        Some(CurlFailure::Unresolved) => (
            "The rabbit cannot find the server of this radio: its address may be wrong, or the \
             rabbit is not connected to the Internet.",
            "Le lapin ne trouve pas le serveur de cette radio : son adresse est peut-être fausse, \
             ou le lapin n'est pas relié à Internet.",
        ),
        Some(CurlFailure::Refused) => (
            "The server of this radio refuses the connection.",
            "Le serveur de cette radio refuse la connexion.",
        ),
        Some(CurlFailure::Http) => (
            "The server of this radio no longer broadcasts it at this address: it may have changed.",
            "Le serveur de cette radio ne la diffuse plus à cette adresse : elle a peut-être changé.",
        ),
        Some(CurlFailure::TimedOut) => (
            "The server of this radio does not answer.",
            "Le serveur de cette radio ne répond pas.",
        ),
        Some(CurlFailure::Tls) => (
            "The secure connection with the server of this radio was refused.",
            "La connexion sécurisée avec le serveur de cette radio a été refusée.",
        ),
        Some(CurlFailure::Empty) => (
            "The server of this radio sent nothing.",
            "Le serveur de cette radio n'a rien envoyé.",
        ),
        Some(CurlFailure::Cut) => (
            "The server of this radio cut the connection.",
            "Le serveur de cette radio a coupé la connexion.",
        ),
        None => (
            "The rabbit cannot reach the server of this radio.",
            "Le lapin n'arrive pas à joindre le serveur de cette radio.",
        ),
    };
    if french { french_text } else { english }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each status of the answer of nabd to a radio, and a failure with
    /// or without the exit code of curl.
    #[test]
    fn radio_outcomes() {
        use serde_json::json;
        assert_eq!(radio_outcome(&json!({"status": "ok"})), RadioOutcome::Plays);
        assert_eq!(
            radio_outcome(&json!({"status": "canceled"})),
            RadioOutcome::Stopped
        );
        let failed = json!({"status": "error", "class": "SoundError", "curl": 56});
        assert_eq!(radio_outcome(&failed), RadioOutcome::Curl(56));
        for refused in [
            json!({"status": "error", "class": "MalformedPacket"}),
            json!({"status": "expired"}),
            json!({"status": "error", "curl": "56"}),
            json!({}),
        ] {
            assert_eq!(radio_outcome(&refused), RadioOutcome::Refused, "{refused}");
        }
    }

    #[test]
    fn codes() {
        assert_eq!(CurlFailure::of_code(6), Some(CurlFailure::Unresolved));
        assert_eq!(CurlFailure::of_code(35), CurlFailure::of_code(60));
        assert_eq!(CurlFailure::of_code(56), Some(CurlFailure::Cut));
        for other in [-1, 0, 3, 23, 99, i64::MAX] {
            assert_eq!(CurlFailure::of_code(other), None, "{other}");
            assert!(!CurlFailure::address_suspect(other), "{other}");
        }
        for code in [6, 22] {
            assert!(CurlFailure::address_suspect(code), "{code}");
        }
        for code in [7, 28, 35, 52, 56, 60] {
            assert!(!CurlFailure::address_suspect(code), "{code}");
        }
    }

    /// Each code in words in both languages, a sentence each; the codes
    /// without words of their own, as a server out of reach.
    #[test]
    fn radio_reasons() {
        let unknown = radio_reason(0, true);
        for code in [6, 7, 22, 28, 35, 52, 56, 60] {
            for french in [true, false] {
                let reason = radio_reason(code, french);
                assert!(reason.ends_with('.'), "{code} {reason}");
                assert_ne!(reason, radio_reason(0, french), "{code}");
            }
            assert_ne!(radio_reason(code, true), radio_reason(code, false));
        }
        assert_eq!(radio_reason(35, true), radio_reason(60, true));
        for other in [-1, 3, 99] {
            assert_eq!(radio_reason(other, true), unknown);
        }
        assert_eq!(
            radio_reason(56, true),
            "Le serveur de cette radio a coupé la connexion."
        );
    }
}
