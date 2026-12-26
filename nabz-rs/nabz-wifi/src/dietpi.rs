//! The Wi-Fi networks of DietPi (`dietpi-wifi.txt`): nabz does not read
//! them (the image leaves the network of DietPi off; NetworkManager has the
//! Wi-Fi), but someone may have typed the box and its password in the file
//! of the card, which keeps them in clear. The hand-over empties them.
//!
//! The format is the one of `dietpi-wifidb` (DietPi), a file that bash
//! reads (`. dietpi-wifi.db`): one slot `N` per network, lines such as
//! `aWIFI_SSID[N]='…'`, `aWIFI_KEY[N]='…'`, and for WPA-EAP
//! `aWIFI_IDENTITY[N]` and `aWIFI_PASSWORD[N]`. A slot without SSID is an
//! empty slot for DietPi. Those four values are emptied (`''`), the line
//! kept: the file stays as DietPi writes it, its comments, the other
//! settings of the slots (`aWIFI_KEYMGR`…) and its line ends included. A
//! value spread over several lines (a quote opened, a `\` at the end) is
//! removed with its continuation lines.

use std::path::Path;

use anyhow::Result;

use crate::replace::Replacement;

/// The file of the card (`/boot`, FAT), and where DietPi moves it once it
/// has applied it (`dietpi-wifidb`, at its first boot with Wi-Fi on).
pub const FILES: [&str; 2] = ["/boot/dietpi-wifi.txt", "/var/lib/dietpi/dietpi-wifi.db"];

/// The values that name a network or hold its secret.
const SECRETS: [&[u8]; 4] = [
    b"aWIFI_SSID",
    b"aWIFI_KEY",
    b"aWIFI_IDENTITY",
    b"aWIFI_PASSWORD",
];

/// Where the value starts, after `aWIFI_…[N]=`, when `line` gives one of
/// [`SECRETS`] (spaces before it allowed, `N` digits only).
fn secret_value(line: &[u8]) -> Option<usize> {
    let start = line.iter().position(|byte| !matches!(byte, b' ' | b'\t'))?;
    SECRETS.iter().find_map(|name| {
        let after = line[start..].strip_prefix(*name)?.strip_prefix(b"[")?;
        let digits = after
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        after[digits..].strip_prefix(b"]=").filter(|_| digits > 0)?;
        Some(start + name.len() + 1 + digits + 2)
    })
}

/// How a value of bash goes on at the end of a line.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Quoting {
    /// The value is over.
    Over,
    /// Inside `'…'`.
    Single,
    /// Inside `"…"`.
    Double,
    /// After a `\` at the end of the line, outside quotes.
    Continued,
}

/// Where a value is at the end of `bytes` (a line without its end), read
/// as bash does from `quoting`: quotes, `\` escapes, a comment (`#` at the
/// start of a word, outside quotes) ends the line.
fn quoting_after(bytes: &[u8], mut quoting: Quoting) -> Quoting {
    if quoting == Quoting::Continued {
        quoting = Quoting::Over;
    }
    let mut escaped = false;
    // A value, or the line it goes on: never the start of a word.
    let mut word_start = false;
    for &byte in bytes {
        if escaped {
            escaped = false;
            word_start = false;
            continue;
        }
        match (quoting, byte) {
            (Quoting::Single, b'\'') | (Quoting::Double, b'"') => quoting = Quoting::Over,
            (Quoting::Single, _) => {}
            (Quoting::Double | Quoting::Over | Quoting::Continued, b'\\') => escaped = true,
            (Quoting::Double, _) => {}
            (Quoting::Over | Quoting::Continued, b'\'') => quoting = Quoting::Single,
            (Quoting::Over | Quoting::Continued, b'"') => quoting = Quoting::Double,
            (Quoting::Over | Quoting::Continued, b'#') if word_start => break,
            (Quoting::Over | Quoting::Continued, _) => {}
        }
        word_start = quoting == Quoting::Over && matches!(byte, b' ' | b'\t' | b';');
    }
    if escaped && quoting == Quoting::Over {
        Quoting::Continued
    } else {
        quoting
    }
}

/// `line` split into its text and its end (`\r\n`, `\n` or nothing).
fn split_end(line: &[u8]) -> (&[u8], &[u8]) {
    let length = line.len()
        - if line.ends_with(b"\r\n") {
            2
        } else {
            usize::from(line.ends_with(b"\n"))
        };
    line.split_at(length)
}

/// `content` with its networks emptied; `None` when none was set.
pub fn without_networks(content: &[u8]) -> Option<Vec<u8>> {
    let mut kept = Vec::with_capacity(content.len());
    let mut changed = false;
    // Inside a secret value spread over several lines.
    let mut skipping = Quoting::Over;
    for line in content.split_inclusive(|&byte| byte == b'\n') {
        let (text, end) = split_end(line);
        if skipping != Quoting::Over {
            skipping = quoting_after(text, skipping);
            if skipping == Quoting::Over {
                kept.extend_from_slice(end);
            }
            continue;
        }
        let Some(value_start) = secret_value(text) else {
            kept.extend_from_slice(line);
            continue;
        };
        let value = &text[value_start..];
        if matches!(value.trim_ascii_end(), b"" | b"''" | b"\"\"") {
            kept.extend_from_slice(line);
            continue;
        }
        changed = true;
        kept.extend_from_slice(&text[..value_start]);
        kept.extend_from_slice(b"''");
        skipping = quoting_after(value, Quoting::Over);
        if skipping == Quoting::Over {
            kept.extend_from_slice(end);
        }
    }
    if skipping != Quoting::Over {
        // The value runs to the end of the file: the line is ended.
        kept.push(b'\n');
    }
    changed.then_some(kept)
}

/// `path` read, and its content with its networks emptied, not yet written
/// (`replace::prepare`): `None` if it does not exist or holds no network.
pub fn prepare(path: &Path) -> Result<Option<Replacement>> {
    crate::replace::prepare(path, without_networks)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn without(text: &str) -> Option<String> {
        without_networks(text.as_bytes()).map(|kept| String::from_utf8_lossy(&kept).into_owned())
    }

    /// A slot as `dietpi-wifidb` writes it, and an empty one.
    const SLOTS: &str = "#---------------------------------------------------------------\n\
# Entry 0\n\
# - WiFi SSID: required, case sensitive\n\
aWIFI_SSID[0]='Maison-Alice'\n\
# - WiFi key: If no key/open, leave this blank\n\
aWIFI_KEY[0]='l'\\''exemple # pas un commentaire'\n\
aWIFI_KEYMGR[0]='WPA-PSK'\n\
aWIFI_PROTO[0]=''\n\
aWIFI_IDENTITY[0]='alice'\n\
aWIFI_PASSWORD[0]=\"un \\\"mot\\\" de passe\"\n\
aWIFI_CERT[0]=''\n\
# Entry 1\n\
aWIFI_SSID[1]=''\n\
aWIFI_KEY[1]=''\n\
aWIFI_KEYMGR[1]='WPA-PSK'\n";

    #[test]
    fn the_networks_emptied() {
        assert_eq!(
            without(SLOTS).as_deref(),
            Some(
                "#---------------------------------------------------------------\n\
# Entry 0\n\
# - WiFi SSID: required, case sensitive\n\
aWIFI_SSID[0]=''\n\
# - WiFi key: If no key/open, leave this blank\n\
aWIFI_KEY[0]=''\n\
aWIFI_KEYMGR[0]='WPA-PSK'\n\
aWIFI_PROTO[0]=''\n\
aWIFI_IDENTITY[0]=''\n\
aWIFI_PASSWORD[0]=''\n\
aWIFI_CERT[0]=''\n\
# Entry 1\n\
aWIFI_SSID[1]=''\n\
aWIFI_KEY[1]=''\n\
aWIFI_KEYMGR[1]='WPA-PSK'\n"
            )
        );
    }

    #[test]
    fn nothing_to_empty() {
        assert_eq!(without(""), None);
        assert_eq!(
            without("aWIFI_SSID[0]=''\naWIFI_KEY[0]=\"\"\naWIFI_KEY[1]=\n"),
            None
        );
        // Not a value of a slot: another name, no digits, a comment.
        assert_eq!(
            without("aWIFI_KEYMGR[0]='WPA-PSK'\naWIFI_SSID[$i]='x'\n# aWIFI_KEY[0]='x'\n"),
            None
        );
    }

    /// Spaces before, a value without quotes and its comment, `\r\n`, a
    /// value that is not UTF-8.
    #[test]
    fn other_writings() {
        assert_eq!(
            without_networks(b"  aWIFI_SSID[0]=Maison # box\r\n\taWIFI_KEY[12]='caf\xe9'\r\nX=1")
                .as_deref(),
            Some(&b"  aWIFI_SSID[0]=''\r\n\taWIFI_KEY[12]=''\r\nX=1"[..])
        );
    }

    /// A value spread over lines goes with them; what follows stays.
    #[test]
    fn over_several_lines() {
        assert_eq!(
            without("aWIFI_KEY[0]='first\nsecond'\naWIFI_KEYMGR[0]='WPA-PSK'\n").as_deref(),
            Some("aWIFI_KEY[0]=''\naWIFI_KEYMGR[0]='WPA-PSK'\n")
        );
        assert_eq!(
            without("aWIFI_KEY[0]=abc\\\ndef\nX=1\n").as_deref(),
            Some("aWIFI_KEY[0]=''\nX=1\n")
        );
        assert_eq!(
            without("aWIFI_PASSWORD[0]=\"open\nto the end").as_deref(),
            Some("aWIFI_PASSWORD[0]=''\n")
        );
    }

    fn forget(path: &Path) -> Result<bool> {
        crate::replace::replace(path, without_networks)
    }

    #[test]
    fn the_file_forgotten() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("dietpi-wifi.txt");
        assert!(!forget(&path)?, "absent: nothing to do");
        std::fs::write(&path, SLOTS)?;
        assert!(forget(&path)?);
        assert!(!std::fs::read_to_string(&path)?.contains("Maison-Alice"));
        assert!(!forget(&path)?, "done once: nothing more");
        Ok(())
    }
}
