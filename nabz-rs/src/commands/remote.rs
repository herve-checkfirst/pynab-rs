//! The remote help (« Aide à distance », new in 1.15): what a person who
//! may restart the rabbit asks from afar, once the box of the warren row is
//! ticked on the rabbit (off by default): its upgrade (the same nabz-upgrade
//! as the System page), the restart of one of its services, or its last
//! errors (1.19, [`super::journal`]). Nothing else: no shell, no file, no
//! setting.
//!
//! nabz runs without privileges (`NoNewPrivileges`): it writes the request,
//! one word, in [`REQUEST`]; `nabz-aide-distance.path` (systemd, root) sees
//! it and starts `nabz-aide-distance.service`, which first moves the file
//! out of the folder of nabz (into /run, root's), then reads the word,
//! checks it against the same list ([`Request::word`]), removes the file
//! and does it a few seconds later (the answer to the person leaves first).
//! The last errors are read by root at once, into [`JOURNAL`], which nabz
//! reads back ([`answer`]).

use std::io::Write;
use std::path::Path;
use std::time::{Duration, SystemTime};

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

    /// The unit of this name (the data of a Telegram button).
    pub fn from_name(name: &str) -> Option<Unit> {
        Unit::ALL.into_iter().find(|unit| unit.name() == name)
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
    /// The last warnings and errors of the services, sent back to the
    /// person (`/journal`).
    Journal,
}

impl Request {
    /// Its word: in the request file, in the script of root, in the table
    /// nabwarrend_help (migration 0018).
    pub fn word(self) -> &'static str {
        match self {
            Request::Upgrade => "upgrade",
            Request::Restart(unit) => unit.name(),
            Request::Journal => "journal",
        }
    }
}

/// The request, in the folder of nabz under /run (`RuntimeDirectory=nabz`):
/// a tmpfs, no write on the SD card, never in a backup, gone at a restart.
pub const REQUEST: &str = "/run/nabz/aide-distance";

/// The answer of root to [`Request::Journal`], in /run: owned by root,
/// readable by the group nabz, never written by nabz. « ok » or « échec »,
/// then the entries of journalctl, one JSON object per line, bounded by
/// root.
pub const JOURNAL: &str = "/run/nabz-aide-distance.journal";

/// What nabz reads of [`JOURNAL`] at most (root writes 32 KiB at most).
const JOURNAL_MAX: u64 = 64 * 1024;

/// How long nabz waits for the answer of root: longer than root may take
/// (`TimeoutStartSec=15s` of nabz-aide-distance.service; journalctl on a
/// Pi Zero, a few seconds), so that a late answer is never taken for the
/// next one.
pub const JOURNAL_PATIENCE: Duration = Duration::from_secs(20);

/// How often nabz looks for the answer of root.
const ANSWER_POLL: Duration = Duration::from_millis(250);
/// How far ahead of the clock of nabz an answer may be dated: beyond, it
/// was written before the clock went back, for an earlier request.
const AHEAD_AT_MOST: Duration = Duration::from_secs(5);

/// The answer of root in `path`, once it is dated from `asked` on (an
/// older one answered an earlier request), within `patience`; its first
/// line left out. Err: no answer in time, unreadable, or root failed.
pub async fn answer(path: &Path, asked: SystemTime, patience: Duration) -> std::io::Result<String> {
    use tokio::io::AsyncReadExt;
    let deadline = tokio::time::Instant::now() + patience;
    loop {
        let fresh = tokio::fs::metadata(path)
            .await
            .and_then(|metadata| metadata.modified())
            .is_ok_and(|modified| {
                modified >= asked && modified <= SystemTime::now() + AHEAD_AT_MOST
            });
        if fresh {
            match tokio::fs::File::open(path).await {
                Ok(file) => {
                    let mut bytes = Vec::new();
                    file.take(JOURNAL_MAX).read_to_end(&mut bytes).await?;
                    // The bound of root may cut a character: its line is
                    // left out.
                    let text = String::from_utf8_lossy(&bytes);
                    return match text.split_once('\n') {
                        Some(("ok", entries)) => Ok(entries.to_owned()),
                        _ => Err(std::io::Error::other(
                            "journalctl failed (journal of nabz-aide-distance)",
                        )),
                    };
                }
                // Removed meanwhile (root removes the old answer first):
                // waited for.
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        tokio::time::sleep(ANSWER_POLL).await;
    }
}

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
        assert!(script.lines().any(|line| line.trim() == "journal)"));
        assert!(script.contains(&format!("JOURNAL=${{RACINE:-}}{JOURNAL}\n")));
        // As many lines as the answer shows.
        let lines = super::super::journal::MAX_LINES;
        assert!(script.contains(&format!(" --lines={lines} ")));
        assert!(script.contains(&format!("DEMANDE=${{RACINE:-}}{REQUEST}\n")));
        let path = include_str!("../../paquet/nabz-aide-distance.path");
        assert!(path.contains(&format!("PathExists={REQUEST}\n")));
        // Read by root at most 15 s (a FIFO does not hold the remote help),
        // less than nabz waits for the journal.
        let service = include_str!("../../paquet/nabz-aide-distance.service");
        assert!(service.contains("TimeoutStartSec=15s\n"));
        assert!(JOURNAL_PATIENCE > Duration::from_secs(15));
        // The same words as the table of the row.
        let migration = include_str!("../../nabweb-rs/migrations/0025_remote_journal.sql");
        let every = [words.join("|").as_str(), Request::Journal.word()].join("|");
        assert!(migration.contains(&format!("'^({every})$'")));
    }

    #[tokio::test]
    async fn answer_of_root_only_when_newer() -> std::io::Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("journal");
        let quick = Duration::from_millis(300);
        // None yet.
        let asked = SystemTime::now();
        let none = answer(&path, asked, quick).await;
        assert_eq!(
            none.map_err(|error| error.kind()),
            Err(std::io::ErrorKind::TimedOut)
        );
        // The answer of an earlier request.
        std::fs::write(&path, "ok\n{\"MESSAGE\":\"old\"}\n")?;
        let earlier = asked - Duration::from_secs(60);
        std::fs::File::options()
            .write(true)
            .open(&path)?
            .set_modified(earlier)?;
        assert!(answer(&path, asked, quick).await.is_err());
        // Dated an hour ahead: written before the clock went back.
        std::fs::File::options()
            .write(true)
            .open(&path)?
            .set_modified(asked + Duration::from_secs(3600))?;
        let ahead = answer(&path, asked, quick).await;
        assert_eq!(
            ahead.map_err(|error| error.kind()),
            Err(std::io::ErrorKind::TimedOut)
        );
        // Its own: the entries, without the first line.
        std::fs::write(&path, "ok\n{\"MESSAGE\":\"new\"}\n")?;
        assert_eq!(
            answer(&path, asked, quick).await?,
            "{\"MESSAGE\":\"new\"}\n"
        );
        std::fs::write(&path, "ok\n")?;
        assert_eq!(answer(&path, asked, quick).await?, "");
        // Root failed, or wrote nothing sensible.
        for failed in ["échec\n", "", "ok", "{\"MESSAGE\":\"x\"}\n"] {
            std::fs::write(&path, failed)?;
            assert!(answer(&path, asked, quick).await.is_err(), "{failed:?}");
        }
        Ok(())
    }

    #[test]
    fn request_written_whole() -> std::io::Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("aide-distance");
        write(&path, Request::Restart(Unit::NabdRs))?;
        assert_eq!(std::fs::read_to_string(&path)?, "nabd-rs\n");
        write(&path, Request::Upgrade)?;
        assert_eq!(std::fs::read_to_string(&path)?, "upgrade\n");
        write(&path, Request::Journal)?;
        assert_eq!(std::fs::read_to_string(&path)?, "journal\n");
        assert!(!path.with_extension("nouveau").exists());
        Ok(())
    }
}
