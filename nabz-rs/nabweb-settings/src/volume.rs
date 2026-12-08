//! The volume of the speaker (0 to [`MAX`]), read and set by the tool of
//! tagtagtag-mixerd, outside of this repository (pynab: nabweb/nabz.py):
//! `nabz-volume` prints the volume, `nabz-volume N` sets it (kept after a
//! reboot). mixerd keeps the levels of the sound card itself: a direct
//! change of the mixer would be undone at once. Shared by the Services
//! page of nabweb-rs and `nabzctl volume`.

/// The tool, run as root (`sudo` for nabweb, see nabweb-volume.sudoers).
pub const TOOL: &str = "/usr/local/sbin/nabz-volume";

/// The highest volume.
pub const MAX: u8 = 100;

/// The volume printed by the tool: 0 to [`MAX`], nothing else.
pub fn parse(output: &str) -> Option<u8> {
    let digits = output.trim();
    if digits.is_empty() || digits.len() > 3 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok().filter(|volume| *volume <= MAX)
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn volumes() {
        assert_eq!(parse("42\n"), Some(42));
        assert_eq!(parse(" 100 "), Some(100));
        assert_eq!(parse("101"), None);
        assert_eq!(parse("0042"), None);
        assert_eq!(parse("-1"), None);
        assert_eq!(parse(""), None);
    }
}
