//! The networks of the own files of wpa_supplicant, left by an installation
//! of pynab on Raspberry Pi OS (dhcpcd and wpa_supplicant, before nabz):
//! nabz does not read them (NetworkManager drives wpa_supplicant over
//! D-Bus), but they keep the Wi-Fi passwords in clear on the card. The
//! hand-over removes their `network={…}` and `cred={…}` blocks, and keeps
//! the rest (`country=`, `ctrl_interface=`…) for a card taken back to
//! dhcpcd.
//!
//! The blocks are found as wpa_supplicant reads them (`wpa_config_read`):
//! a line, its leading and trailing spaces and its comment (`#` outside
//! quotes) left out, is `network={` or `cred={`; the block ends at the next
//! line that is `}` alone (`wpa_config_read_network`: a line `}x` is an
//! error of the block for wpa_supplicant, not its end). A block without its
//! end runs to the end of the file: it is removed all the same.

use std::path::Path;

use anyhow::Result;

use crate::replace::Replacement;

/// The files of wpa_supplicant that may hold networks: the one of dhcpcd,
/// and the one of `wpa_supplicant@wlan0.service`.
pub const FILES: [&str; 2] = [
    "/etc/wpa_supplicant/wpa_supplicant.conf",
    "/etc/wpa_supplicant/wpa_supplicant-wlan0.conf",
];

/// The first lines of the blocks that hold a network or its password.
const BLOCK_STARTS: [&[u8]; 2] = [b"network={", b"cred={"];

/// `line` as wpa_supplicant compares it: without its leading and trailing
/// spaces, nor its comment (a `#` outside double quotes).
fn logical(line: &[u8]) -> &[u8] {
    let mut quoted = false;
    let mut end = line.len();
    for (index, byte) in line.iter().enumerate() {
        match byte {
            b'"' => quoted = !quoted,
            b'#' if !quoted => {
                end = index;
                break;
            }
            _ => {}
        }
    }
    line[..end].trim_ascii()
}

/// `content` without its network blocks; `None` when it has none.
pub fn without_networks(content: &[u8]) -> Option<Vec<u8>> {
    let mut kept = Vec::with_capacity(content.len());
    let mut in_block = false;
    let mut removed = false;
    for line in content.split_inclusive(|&byte| byte == b'\n') {
        let logical = logical(line);
        if in_block {
            in_block = logical != b"}";
        } else if BLOCK_STARTS.contains(&logical) {
            in_block = true;
            removed = true;
        } else {
            kept.extend_from_slice(line);
        }
    }
    removed.then_some(kept)
}

/// `path` read, and its content without its network blocks, not yet written
/// (`replace::prepare`): `None` if it does not exist or holds no network.
pub fn prepare(path: &Path) -> Result<Option<Replacement>> {
    crate::replace::prepare(path, without_networks)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str = "ctrl_interface=DIR=/var/run/wpa_supplicant GROUP=netdev\n\
                          update_config=1\n\
                          country=FR\n";

    fn without(text: &str) -> Option<String> {
        without_networks(text.as_bytes()).map(|kept| String::from_utf8_lossy(&kept).into_owned())
    }

    #[test]
    fn only_the_blocks_go() {
        let text = format!(
            "{HEADER}\n\
             network={{\n\
             \tssid=\"Maison-Alice\"\n\
             \tpsk=\"un mot }} # de passe\"\n\
             \t# }} not the end: a comment\n\
             }}\n\
             # kept\n  network={{ # the second one\n\
             ssid=\"Bureau-Bob\"\n\
             key_mgmt=NONE\n\
             \t}}\n\
             cred={{\n\
             password=\"secret\"\n\
             }}\n\
             p2p_disabled=1\n"
        );
        assert_eq!(
            without(&text).as_deref(),
            Some(format!("{HEADER}\n# kept\np2p_disabled=1\n").as_str())
        );
    }

    #[test]
    fn nothing_to_remove() {
        assert_eq!(without(HEADER), None);
        assert_eq!(without(""), None);
        // Not a block: a value, or a commented block.
        assert_eq!(without("ssid=\"network={\"\n#network={\n"), None);
    }

    /// Only `}` alone ends a block: what follows `}x` is still in it.
    #[test]
    fn only_a_lone_brace_ends_a_block() {
        assert_eq!(
            without("network={\n}x\npsk=\"secret\"\n}\n").as_deref(),
            Some("")
        );
    }

    #[test]
    fn a_block_without_its_end() {
        let text = format!("{HEADER}network={{\nssid=\"Maison-Alice\"\npsk=\"cut");
        assert_eq!(without(&text).as_deref(), Some(HEADER));
    }

    /// Edited on another computer: `\r\n`, and an SSID that is not UTF-8.
    #[test]
    fn crlf_and_not_utf8() {
        let content = b"country=FR\r\nnetwork={\r\n\tssid=\"caf\xe9\"\r\n}\r\nupdate_config=1\r\n";
        assert_eq!(
            without_networks(content).as_deref(),
            Some(&b"country=FR\r\nupdate_config=1\r\n"[..])
        );
    }

    fn forget(path: &Path) -> Result<bool> {
        crate::replace::replace(path, without_networks)
    }

    #[test]
    fn the_file_forgotten() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("wpa_supplicant.conf");
        assert!(!forget(&path)?, "absent: nothing to do");
        std::fs::write(&path, format!("{HEADER}network={{\npsk=\"x\"\n}}\n"))?;
        assert!(forget(&path)?);
        assert_eq!(std::fs::read_to_string(&path)?, HEADER);
        assert!(!forget(&path)?, "done once: nothing more");
        Ok(())
    }
}
