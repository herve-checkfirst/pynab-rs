//! The remote help (« Aide à distance », new in 1.15): what a person who
//! may restart the rabbit asks from afar, once the box of the warren row is
//! ticked on the rabbit (off by default): its upgrade (the same nabz-upgrade
//! as the System page) or the restart of one of its services. Nothing else:
//! no shell, no file, no setting.
//!
//! nabz runs without privileges (`NoNewPrivileges`): it writes the request,
//! one word, in [`REQUEST`]; `nabz-aide-distance.path` (systemd, root) sees
//! it and starts `nabz-aide-distance.service`, which first moves the file
//! out of the folder of nabz (into /run, root's), then reads the word,
//! checks it against the same list ([`Request::word`]), removes the file
//! and does it a few seconds later (the answer to the person leaves first).

use std::io::Write;
use std::path::Path;

/// A service of the rabbit the remote help may restart (a systemd unit,
/// `<word>.service`): `try-restart`, never started if it was stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Nabz,
    NabdRs,
    Nabweb,
    NabzBt,
}

impl Unit {
    pub const ALL: [Unit; 4] = [Unit::Nabz, Unit::NabdRs, Unit::Nabweb, Unit::NabzBt];

    /// Its unit, without `.service`.
    pub fn name(self) -> &'static str {
        match self {
            Unit::Nabz => "nabz",
            Unit::NabdRs => "nabd-rs",
            Unit::Nabweb => "nabweb",
            Unit::NabzBt => "nabz-bt",
        }
    }

    /// What it is, for the person who chooses (40 characters at most: a
    /// choice of a list).
    pub fn label(self) -> &'static str {
        match self {
            Unit::Nabz => "nabz (services : météo, Garenne…)",
            Unit::NabdRs => "nabd-rs (lumières, oreilles, sons)",
            Unit::Nabweb => "nabweb (l'interface web)",
            Unit::NabzBt => "nabz-bt (le Bluetooth)",
        }
    }
}

/// What the remote help does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    Upgrade,
    Restart(Unit),
}

impl Request {
    /// Its word: in the request file, in the script of root, in the table
    /// nabwarrend_help (migration 0018).
    pub fn word(self) -> &'static str {
        match self {
            Request::Upgrade => "upgrade",
            Request::Restart(unit) => unit.name(),
        }
    }
}

/// The request, in the folder of nabz under /run (`RuntimeDirectory=nabz`):
/// a tmpfs, no write on the SD card, never in a backup, gone at a restart.
pub const REQUEST: &str = "/run/nabz/aide-distance";

/// Writes `request` in `path` (a file made aside, then renamed: the script
/// of root never reads half a word).
pub fn write(path: &Path, request: Request) -> std::io::Result<()> {
    let aside = path.with_extension("nouveau");
    let mut file = std::fs::File::create(&aside)?;
    writeln!(file, "{}", request.word())?;
    file.sync_all()?;
    std::fs::rename(aside, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The script of root does what nabz asks, and nothing else: each word
    /// of nabz is in its list, its list has no other.
    #[test]
    fn the_script_of_root_knows_every_word() {
        let script = include_str!("../../paquet/nabz-aide-distance");
        let words: Vec<&str> = std::iter::once(Request::Upgrade)
            .chain(Unit::ALL.map(Request::Restart))
            .map(Request::word)
            .collect();
        let restarted = script
            .lines()
            .find_map(|line| {
                line.trim()
                    .strip_suffix(")")
                    .filter(|case| case.contains('|') && !case.contains(['$', ' ']))
            })
            .unwrap_or_default();
        assert_eq!(restarted.split('|').collect::<Vec<_>>(), words[1..]);
        assert!(script.lines().any(|line| line.trim() == "upgrade)"));
        assert!(script.contains(&format!("DEMANDE=${{RACINE:-}}{REQUEST}\n")));
        let path = include_str!("../../paquet/nabz-aide-distance.path");
        assert!(path.contains(&format!("PathExists={REQUEST}\n")));
        // Read by root at most 30 s (a FIFO does not hold the remote help).
        let service = include_str!("../../paquet/nabz-aide-distance.service");
        assert!(service.contains("TimeoutStartSec=30s\n"));
        // The same words as the table of the row.
        let migration = include_str!("../../nabweb-rs/migrations/0018_nostr_help.sql");
        assert!(migration.contains(&format!("'^({})$'", words.join("|"))));
    }

    #[test]
    fn request_written_whole() -> std::io::Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("aide-distance");
        write(&path, Request::Restart(Unit::NabdRs))?;
        assert_eq!(std::fs::read_to_string(&path)?, "nabd-rs\n");
        write(&path, Request::Upgrade)?;
        assert_eq!(std::fs::read_to_string(&path)?, "upgrade\n");
        assert!(!path.with_extension("nouveau").exists());
        Ok(())
    }
}
