//! The log of the tool `nabweb-appli` (`ExternalPaths::log`, written by
//! `crate::appli_tool`), as the cards show it: its last lines, read from
//! its end only. The tool writes in English, as the rest of the code; the
//! cards translate what happened (the first word of each line), and show
//! the details as written (names, versions, addresses, fingerprints,
//! reasons): a translation of every line would follow every message of the
//! tool, and the details are technical anyway.

use std::io::{Read, Seek};
use std::path::Path;

use crate::i18n::Lang;

/// Bytes read from the end of the log: more than the lines shown.
const READ_FROM_END: u64 = 16 * 1024;

/// What a line of the log tells, its first word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Installed,
    Updated,
    Uninstalled,
    Started,
    Stopped,
    Recovered,
    Refused,
    Setting,
    Ssh,
}

impl Event {
    fn parse(word: &str) -> Option<Event> {
        Some(match word {
            "installed" => Event::Installed,
            "updated" => Event::Updated,
            "uninstalled" => Event::Uninstalled,
            "started" => Event::Started,
            "stopped" => Event::Stopped,
            "recovered" => Event::Recovered,
            "refused" => Event::Refused,
            "setting" => Event::Setting,
            "ssh" => Event::Ssh,
            _ => return None,
        })
    }

    fn label(self, lang: Lang) -> &'static str {
        let msgid = match self {
            Event::Installed => "Installed",
            Event::Updated => "Updated",
            Event::Uninstalled => "Uninstalled",
            Event::Started => "Started",
            Event::Stopped => "Stopped",
            Event::Recovered => "Repaired",
            Event::Refused => "Refused",
            Event::Setting => "Setting",
            Event::Ssh => "SSH",
        };
        lang.pgettext("log of the tool", msgid)
    }
}

/// A line of the log, as shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// `YYYY-MM-DD HH:MM:SS`.
    pub when: String,
    /// The event, translated.
    pub event: &'static str,
    pub detail: String,
}

/// Whether a line is about SSH (its own event, or a refused `ssh` request).
pub fn about_ssh(event: Event, detail: &str) -> bool {
    event == Event::Ssh || (event == Event::Refused && detail.starts_with("ssh "))
}

/// The last `count` lines of the log at `path` that `wanted` keeps, oldest
/// first; none if it cannot be read.
pub fn tail(
    path: &Path,
    lang: Lang,
    count: usize,
    wanted: impl Fn(Event, &str) -> bool,
) -> Vec<Line> {
    let mut text = Vec::new();
    let read = std::fs::File::open(path).and_then(|mut file| {
        let length = file.metadata()?.len();
        let start = length.saturating_sub(READ_FROM_END);
        file.seek(std::io::SeekFrom::Start(start))?;
        file.read_to_end(&mut text)?;
        // From the middle of a line: that line is dropped.
        if start > 0 {
            let first = text
                .iter()
                .position(|&byte| byte == b'\n')
                .map_or(0, |end| end + 1);
            text.drain(..first);
        }
        Ok(())
    });
    if read.is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&text);
    let mut lines: Vec<Line> = text
        .lines()
        .filter_map(|line| {
            let when = line.get(..19)?;
            let (word, detail) = line
                .get(20..)?
                .split_once(' ')
                .unwrap_or((line.get(20..)?, ""));
            let event = Event::parse(word)?;
            wanted(event, detail).then(|| Line {
                when: when.to_owned(),
                event: event.label(lang),
                detail: detail.to_owned(),
            })
        })
        .collect();
    let skip = lines.len().saturating_sub(count);
    lines.drain(..skip);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fin_du_journal() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("nabweb-appli.log");
        let mut text = String::new();
        for index in 0..2000 {
            text.push_str(&format!("2026-12-08 10:00:00 started clignote {index}\n"));
        }
        text.push_str("2026-12-08 10:00:01 ssh on dropbear.service\n");
        text.push_str("2026-12-08 10:00:02 refused ssh off: no SSH server found\n");
        text.push_str("2026-12-08 10:00:03 setting install_from_address=yes\n");
        text.push_str("not a line of the tool\n");
        std::fs::write(&path, text)?;
        let applis = tail(&path, Lang::French, 3, |event, detail| {
            !about_ssh(event, detail)
        });
        assert_eq!(
            applis,
            [
                Line {
                    when: "2026-12-08 10:00:00".to_owned(),
                    event: Lang::French.pgettext("log of the tool", "Started"),
                    detail: "clignote 1998".to_owned()
                },
                Line {
                    when: "2026-12-08 10:00:00".to_owned(),
                    event: Lang::French.pgettext("log of the tool", "Started"),
                    detail: "clignote 1999".to_owned()
                },
                Line {
                    when: "2026-12-08 10:00:03".to_owned(),
                    event: Lang::French.pgettext("log of the tool", "Setting"),
                    detail: "install_from_address=yes".to_owned()
                },
            ]
        );
        let ssh = tail(&path, Lang::English, 10, about_ssh);
        assert_eq!(ssh.len(), 2);
        assert_eq!(ssh[1].event, "Refused");
        assert!(
            tail(
                &directory.path().join("absent"),
                Lang::English,
                10,
                |_, _| true
            )
            .is_empty()
        );
        Ok(())
    }
}
