//! Why curl could not open a stream, as nabd-rs tells of it: the exit code
//! of curl in the `SoundError` answer of a sound ([`FIELD`], PROTOCOL.md),
//! written by nabd-rs, said in words by nabweb-rs. The one list of the
//! codes that have words: the journal of nabd-rs and the interface each
//! match on [`CurlFailure`], so that a code added here is said everywhere.
//!
//! ```json
//! {"type": "response", "status": "error", "class": "SoundError", "curl": 56}
//! ```

/// The field of the exit code of curl in the answer of a sound.
pub const FIELD: &str = "curl";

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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes() {
        assert_eq!(CurlFailure::of_code(6), Some(CurlFailure::Unresolved));
        assert_eq!(CurlFailure::of_code(35), CurlFailure::of_code(60));
        assert_eq!(CurlFailure::of_code(56), Some(CurlFailure::Cut));
        for other in [-1, 0, 3, 23, 99, i64::MAX] {
            assert_eq!(CurlFailure::of_code(other), None, "{other}");
        }
    }
}
