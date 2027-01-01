//! The format of a backup: a tar archive compressed with gzip, written by
//! `nabzctl backup`, read by `nabzctl restore`.
//!
//! - `database/pynab.sql`: `pg_dump` of the database (plain SQL, without
//!   owners nor privileges);
//! - `data/<folder>/…`: the files of the folders written by the services
//!   ([`WRITTEN_FOLDERS`]), and nothing else of the data directory, each
//!   with its permissions;
//! - `settings/<name>`: the settings files ([`SETTINGS`]);
//! - `manifest.json`, last: the format and its version, the version of
//!   nabz, the date, the folders saved, and the size and SHA-256 of every
//!   file. Last, because the sums are known once the files are written.
//!
//! Only regular files, in GNU tar headers (a long name in a
//! `././@LongLink` member): no link, no folder, no device, no PAX header.
//! Every path is checked against this list before anything is restored
//! ([`Member::of`]); everything that comes from an archive is shown
//! sanitized ([`shown`]).

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Seek};
use std::path::PathBuf;

use anyhow::{Context, Result, bail, ensure};
use nabvoices::PIPER_DIR;
use nabweb_settings::Settings;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::files::MAX_DEPTH;
use crate::system::System;

pub const FORMAT: &str = "nabzctl-backup";
pub const FORMAT_VERSION: u32 = 1;
pub const MANIFEST: &str = "manifest.json";
pub const DATABASE: &str = "database/pynab.sql";
/// The longest manifest read.
const MAX_MANIFEST: u64 = 4 << 20;
/// The longest path in an archive.
const MAX_PATH: usize = 4096;
/// The longest settings file.
pub const MAX_SETTING: u64 = 64 << 10;

/// A folder of the data directory written by a service, and its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WrittenFolder {
    /// Its path in the data directory, and in `data/` of the archive.
    pub path: &'static str,
    pub owner: &'static str,
    /// Put in a backup. A folder that is not (made again by its service)
    /// is restored only if it was saved before ([`Self::restored`]).
    pub saved: bool,
}

/// The folders of the data directory written by the services, with their
/// owner: the only ones saved (the sounds and choreographies of the
/// services come with nabz), all but the voices prepared and the Piper
/// voice. The list of the
/// folders created with their owner at the end of installer-paquet.sh, and
/// the `ReadWritePaths` of nabz.service (test
/// `dossiers_ecrits_de_l_installation`).
pub const WRITTEN_FOLDERS: [WrittenFolder; 8] = [
    // Choreographies saved from the Choreographies page, and their usage.
    WrittenFolder {
        path: "nabchor/choreographies/nabchor",
        owner: "nabweb",
        saved: true,
    },
    WrittenFolder {
        path: "nabchor/etat",
        owner: "nabweb",
        saved: true,
    },
    // Tags remembered by the rabbit.
    WrittenFolder {
        path: "nabtags/etat",
        owner: "nabweb",
        saved: true,
    },
    // Messages received, voices prepared (made again by nabz from their
    // texts: not saved), episodes of the podcasts.
    WrittenFolder {
        path: "nabmessagesd/sounds/nabmessagesd/received",
        owner: "nabz",
        saved: true,
    },
    WrittenFolder {
        path: nabvoices::VOICES_DIR,
        owner: "nabz",
        saved: false,
    },
    WrittenFolder {
        path: "nabpodcastd/sounds/nabpodcastd/episodes",
        owner: "nabz",
        saved: true,
    },
    // The key of the rabbit in the warren (Nostr), made by nabz at the first
    // use: a secret, as the tokens in the database.
    WrittenFolder {
        path: "nabwarrend/etat",
        owner: "nabz",
        saved: true,
    },
    // The Piper voice of the language of the rabbit (1.23.0), downloaded
    // again by nabz: not saved.
    WrittenFolder {
        path: PIPER_DIR,
        owner: "nabz",
        saved: false,
    },
];

/// The written folders put in a backup.
pub fn saved_folders() -> impl Iterator<Item = &'static WrittenFolder> {
    WRITTEN_FOLDERS.iter().filter(|folder| folder.saved)
}

impl WrittenFolder {
    /// Taken from an archive that has it: a folder saved, or the voices
    /// prepared (saved up to 1.7). Never the Piper models: nabz-piper reads
    /// them, an archive from elsewhere would give it another one.
    pub fn restored(&self) -> bool {
        self.saved || self.path == nabvoices::VOICES_DIR
    }

    /// Its name in the archive and in the manifest.
    pub fn archived(&self) -> String {
        format!("data/{}", self.path)
    }
}

/// A settings file: its name in the archive, where it is, its owner and
/// mode, and what its content must look like.
#[derive(Debug, Clone, Copy)]
pub struct Setting {
    pub name: &'static str,
    /// Its path on the rabbit, from the settings of nabweb-rs.
    pub path: fn(&Settings) -> PathBuf,
    pub user: &'static str,
    pub group: &'static str,
    pub mode: u32,
    /// Refuses a content that the program reading it would not take.
    pub check: fn(&str) -> Result<()>,
}

/// The settings needed by a complete restoration, besides the database
/// (where the services keep theirs, Telegram, Mastodon and MQTT included).
pub const SETTINGS: [Setting; 7] = [
    // Key of the sessions of the interface, and its password, where
    // nabweb-rs reads them.
    Setting {
        name: "secret_key",
        path: |settings| settings.secret_key_file.clone(),
        user: "root",
        group: "nabweb",
        mode: 0o640,
        check: check_secret_key,
    },
    Setting {
        name: "nabweb-password",
        path: |settings| settings.password_file.clone(),
        user: "root",
        group: "nabweb",
        mode: 0o640,
        check: check_password,
    },
    // Access point of nabz-wifi (with its password), and the identifier of
    // the rabbit that names it (the paths of nabz-wifi/src/config.rs).
    Setting {
        name: "nabz-wifi.conf",
        path: |_| PathBuf::from("/etc/nabz-wifi.conf"),
        user: "root",
        group: "root",
        mode: 0o600,
        check: |text| check_lines(text, ':'),
    },
    Setting {
        name: "wifi.json",
        path: |_| PathBuf::from("/var/lib/nabz/wifi.json"),
        user: "root",
        group: "root",
        mode: 0o644,
        check: check_json,
    },
    // Channel of the microphone, bass and treble, written by nabd-rs
    // (absent from the archives before 1.9.3: a restore then keeps the
    // files of the rabbit; nabd-rs is restarted after any restore).
    Setting {
        name: "micro.json",
        path: |_| PathBuf::from("/var/lib/nabz/micro.json"),
        user: "root",
        group: "root",
        mode: 0o644,
        check: check_json,
    },
    Setting {
        name: "tone.json",
        path: |_| PathBuf::from("/var/lib/nabz/tone.json"),
        user: "root",
        group: "root",
        mode: 0o644,
        check: check_json,
    },
    // Source of the upgrades (nabz-upgrade).
    Setting {
        name: "upgrade.conf",
        path: |_| PathBuf::from("/etc/nabz/upgrade.conf"),
        user: "root",
        group: "root",
        mode: 0o644,
        check: |text| check_lines(text, '='),
    },
];

impl Setting {
    /// Its path on the rabbit (under the prefix of a dry run).
    pub fn path_on(&self, system: &System) -> PathBuf {
        system.path((self.path)(&system.settings))
    }

    /// Its name in the archive.
    pub fn archived(&self) -> String {
        format!("settings/{}", self.name)
    }

    /// Is nabz-wifi reading it (restarted when it is restored)?
    pub fn of_wifi(&self) -> bool {
        matches!(self.name, "nabz-wifi.conf" | "wifi.json")
    }
}

/// One line of printable ASCII (a trailing end of line allowed).
fn check_secret_key(text: &str) -> Result<()> {
    let key = text.strip_suffix('\n').unwrap_or(text);
    ensure!(
        !key.is_empty() && key.len() <= 1024 && key.bytes().all(|b| b.is_ascii_graphic()),
        "not a secret key (one line of printable characters)"
    );
    Ok(())
}

/// The Argon2 hash written by nabweb-rs (`$argon2…`, one line).
fn check_password(text: &str) -> Result<()> {
    let hash = text.strip_suffix('\n').unwrap_or(text);
    ensure!(
        hash.starts_with("$argon2")
            && hash.len() <= 512
            && hash.bytes().all(|b| b.is_ascii_graphic()),
        "not the Argon2 hash of a password"
    );
    Ok(())
}

/// Lines `key<separator> value`, blank lines and `#` comments.
fn check_lines(text: &str, separator: char) -> Result<()> {
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let key = line.split(separator).next().unwrap_or_default().trim();
        ensure!(
            line.contains(separator)
                && !key.is_empty()
                && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                && !line.chars().any(|c| c.is_control() && c != '\t'),
            "line {}: not \"key{separator} value\"",
            index + 1
        );
    }
    Ok(())
}

fn check_json(text: &str) -> Result<()> {
    serde_json::from_str::<serde_json::Value>(text).context("not JSON")?;
    Ok(())
}

/// A file of the archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

/// The last file of the archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub format: String,
    pub format_version: u32,
    /// Digits and dots, and maybe a simple suffix (`1.1.0`, `1.1.0-rc1`).
    pub nabz_version: String,
    /// UTC, RFC 3339.
    pub created: String,
    /// The written folders saved (`data/<folder>`), each replaced by its
    /// saved content at a restoration, even empty.
    pub directories: Vec<String>,
    pub files: Vec<Entry>,
}

impl Manifest {
    /// The settings of the backup.
    pub fn settings(&self) -> impl Iterator<Item = &'static Setting> + '_ {
        SETTINGS.iter().filter(|setting| {
            let archived = setting.archived();
            self.files.iter().any(|entry| entry.path == archived)
        })
    }

    /// The written folders of the backup.
    pub fn folders(&self) -> impl Iterator<Item = &'static WrittenFolder> + '_ {
        WRITTEN_FOLDERS
            .iter()
            .filter(|folder| self.directories.contains(&folder.archived()))
    }

    /// The size of the files of the archive, `keep` choosing them by path.
    pub fn size(&self, keep: impl Fn(&str) -> bool) -> u64 {
        self.files
            .iter()
            .filter(|entry| keep(&entry.path))
            .fold(0, |total, entry| total.saturating_add(entry.size))
    }
}

/// What a path of the archive is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Member {
    Manifest,
    Database,
    /// A file of the written folder `folder`, at `relative`.
    Data {
        folder: &'static WrittenFolder,
        relative: PathBuf,
    },
    Setting(&'static Setting),
}

impl PartialEq for Setting {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl Eq for Setting {}

impl Member {
    /// What `path` is; an error for anything else (absolute, `..`, `.`,
    /// empty or control characters in a name, deeper than a walk goes,
    /// unknown place).
    pub fn of(path: &str) -> Result<Member> {
        let names: Vec<&str> = path.split('/').collect();
        let valid = |name: &str| {
            !name.is_empty()
                && name != "."
                && name != ".."
                && name.len() <= 255
                && !name.chars().any(char::is_control)
        };
        if path.len() > MAX_PATH || !names.iter().all(|name| valid(name)) {
            bail!("path refused: {}", shown(path));
        }
        match names.as_slice() {
            [single] if *single == MANIFEST => return Ok(Member::Manifest),
            ["database", "pynab.sql"] => return Ok(Member::Database),
            ["settings", name] => {
                if let Some(setting) = SETTINGS.iter().find(|setting| setting.name == *name) {
                    return Ok(Member::Setting(setting));
                }
            }
            ["data", rest @ ..] => {
                for folder in &WRITTEN_FOLDERS {
                    let parts: Vec<&str> = folder.path.split('/').collect();
                    if rest.len() > parts.len() && rest[..parts.len()] == parts[..] {
                        let relative = &rest[parts.len()..];
                        // A file at the depth MAX_DEPTH, as the walk saves.
                        ensure!(
                            relative.len() <= MAX_DEPTH + 1,
                            "path refused: {} (deeper than {MAX_DEPTH})",
                            shown(path)
                        );
                        return Ok(Member::Data {
                            folder,
                            relative: relative.iter().collect(),
                        });
                    }
                }
            }
            _ => {}
        }
        bail!("path refused: {} (not a file of a backup)", shown(path))
    }
}

/// A text of an archive as it can be shown: control characters dropped,
/// cut after 200 characters.
pub fn shown(text: &str) -> String {
    let clean: String = text.chars().filter(|c| !c.is_control()).collect();
    match clean.char_indices().nth(200) {
        Some((cut, _)) => format!("{:?}…", &clean[..cut]),
        None => format!("{clean:?}"),
    }
}

/// The SHA-256 of what passes through, in hexadecimal.
pub struct Hashing<R> {
    inner: R,
    hasher: Sha256,
    pub size: u64,
}

impl<R: Read> Hashing<R> {
    pub fn new(inner: R) -> Self {
        Hashing {
            inner,
            hasher: Sha256::new(),
            size: 0,
        }
    }

    pub fn sha256(self) -> String {
        self.hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

impl<R: Read> Read for Hashing<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buffer)?;
        let bytes = buffer
            .get(..read)
            .ok_or_else(|| io::Error::other("read too long"))?;
        self.hasher.update(bytes);
        self.size = self.size.saturating_add(bytes.len() as u64);
        Ok(read)
    }
}

/// At most `limit` bytes: an error beyond (a gzip bomb, an archive longer
/// than its manifest says).
struct Limited<R> {
    inner: R,
    left: u64,
}

impl<R: Read> Read for Limited<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buffer)?;
        self.left = self
            .left
            .checked_sub(read as u64)
            .ok_or_else(|| io::Error::other("the archive is longer than allowed"))?;
        Ok(read)
    }
}

/// Counts what is read, for the progress of a long read.
struct CountingReader<R> {
    inner: R,
    count: std::rc::Rc<std::cell::Cell<u64>>,
}

impl<R: Read> Read for CountingReader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buffer)?;
        self.count.set(self.count.get().saturating_add(read as u64));
        Ok(read)
    }
}

/// What a file holds, recognised by its first bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A backup of nabzctl (gzip).
    Backup,
    /// A plain SQL dump of PostgreSQL (`backup_pynab_db` of pynab_cli,
    /// `pg_dump pynab`).
    SqlDump,
}

const DUMP_MARK: &str = "-- PostgreSQL database dump";

pub fn kind(file: &File) -> Result<Kind> {
    let mut start = Vec::new();
    from_start(file)?.take(8192).read_to_end(&mut start)?;
    if start.starts_with(&[0x1f, 0x8b]) {
        // A dump compressed with gzip (`pg_dump | gzip`) is no backup: no
        // tar header (`ustar` at 257).
        let mut decompressed = Vec::new();
        let _ = flate2::read::GzDecoder::new(&start[..])
            .take(8192)
            .read_to_end(&mut decompressed);
        let tar = decompressed.get(257..262) == Some(&b"ustar"[..]);
        if !tar && String::from_utf8_lossy(&decompressed).contains(DUMP_MARK) {
            bail!("a SQL dump compressed with gzip: decompress it first (gunzip)");
        }
        return Ok(Kind::Backup);
    }
    if String::from_utf8_lossy(&start).contains(DUMP_MARK) {
        return Ok(Kind::SqlDump);
    }
    bail!("neither a backup of nabzctl nor a SQL dump of PostgreSQL")
}

/// `file` read from its start: the same file for every pass, even if its
/// name is given to another meanwhile.
pub fn from_start(file: &File) -> Result<File> {
    let mut file = file.try_clone()?;
    file.rewind()?;
    Ok(file)
}

/// The files of a backup read in order, each checked ([`Member::of`],
/// regular file, once only) and handed to `file` with its path, its mode
/// and its content; the manifest, last, is checked against what was read. At most
/// `limit` bytes once decompressed. `file` reads what it wants of the
/// content: the rest is read here, for the sums. `progress` gets the
/// compressed bytes read so far.
pub fn read(
    backup: &File,
    limit: u64,
    progress: &mut dyn FnMut(u64),
    mut file: impl FnMut(&Member, &str, u32, &mut dyn Read) -> Result<()>,
) -> Result<Manifest> {
    let count = std::rc::Rc::new(std::cell::Cell::new(0));
    let counting = CountingReader {
        inner: from_start(backup)?,
        count: count.clone(),
    };
    let decompressed = Limited {
        inner: flate2::read::GzDecoder::new(io::BufReader::new(counting)),
        left: limit,
    };
    let mut archive = tar::Archive::new(decompressed);
    let mut read: BTreeMap<String, Entry> = BTreeMap::new();
    let mut manifest = None;
    let mut long_name: Option<String> = None;
    for entry in archive.entries().context("reading the archive")?.raw(true) {
        let mut entry = entry.context("reading the archive")?;
        progress(count.get());
        let kind = entry.header().entry_type();
        if kind.is_gnu_longname() {
            ensure!(long_name.is_none(), "two long names in a row");
            let mut name = Vec::new();
            (&mut entry)
                .take(MAX_PATH as u64 + 2)
                .read_to_end(&mut name)
                .context("reading the archive")?;
            ensure!(name.len() <= MAX_PATH + 1, "path refused: too long");
            let name = name.strip_suffix(b"\0").unwrap_or(&name);
            long_name = Some(
                String::from_utf8(name.to_vec())
                    .map_err(|_| anyhow::anyhow!("path refused: not UTF-8"))?,
            );
            continue;
        }
        let path = match long_name.take() {
            Some(path) => path,
            None => String::from_utf8(entry.path_bytes().into_owned())
                .map_err(|_| anyhow::anyhow!("path refused: not UTF-8"))?,
        };
        ensure!(
            manifest.is_none(),
            "{}: after the manifest, which must be last",
            shown(&path)
        );
        let member = Member::of(&path)?;
        if !kind.is_file() {
            bail!("{} refused: not a regular file ({kind:?})", shown(&path));
        }
        if member == Member::Manifest {
            let mut text = String::new();
            (&mut entry)
                .take(MAX_MANIFEST + 1)
                .read_to_string(&mut text)
                .context("reading the manifest")?;
            ensure!(text.len() as u64 <= MAX_MANIFEST, "manifest too long");
            manifest = Some(serde_json::from_str::<Manifest>(&text).context("invalid manifest")?);
            continue;
        }
        let mode = entry.header().mode().unwrap_or(0o644);
        let mut hashing = Hashing::new(&mut entry);
        file(&member, &path, mode, &mut hashing).with_context(|| shown(&path))?;
        io::copy(&mut hashing, &mut io::sink()).context("reading the archive")?;
        let size = hashing.size;
        let sha256 = hashing.sha256();
        if read
            .insert(
                path.clone(),
                Entry {
                    path: path.clone(),
                    size,
                    sha256,
                },
            )
            .is_some()
        {
            bail!("{}: twice in the archive", shown(&path));
        }
    }
    ensure!(long_name.is_none(), "a long name without its file");
    // The rest of the gzip stream (the end of the tar, its padding), read
    // for its CRC: a byte damaged there is noticed too.
    io::copy(&mut archive.into_inner(), &mut io::sink()).context("reading the archive")?;
    progress(count.get());
    let manifest = manifest.context("no manifest: not a complete backup of nabzctl")?;
    check(&manifest, &read)?;
    Ok(manifest)
}

/// The manifest describes exactly the files read, in a known format.
fn check(manifest: &Manifest, read: &BTreeMap<String, Entry>) -> Result<()> {
    ensure!(
        manifest.format == FORMAT,
        "unknown format {} (expected {FORMAT})",
        shown(&manifest.format)
    );
    ensure!(
        manifest.format_version == FORMAT_VERSION,
        "version {} of the format: this nabzctl reads version {FORMAT_VERSION}",
        manifest.format_version
    );
    ensure!(
        Version::parse(&manifest.nabz_version).is_some(),
        "version of nabz {}: not a version",
        shown(&manifest.nabz_version)
    );
    ensure!(
        manifest.created.parse::<jiff::Timestamp>().is_ok(),
        "date {}: not a date (RFC 3339)",
        shown(&manifest.created)
    );
    let mut listed = BTreeMap::new();
    for entry in &manifest.files {
        Member::of(&entry.path)?;
        if listed.insert(entry.path.clone(), entry.clone()).is_some() {
            bail!("{}: twice in the manifest", shown(&entry.path));
        }
    }
    for (path, entry) in read {
        match listed.get(path) {
            Some(expected) if expected == entry => {}
            Some(_) => bail!(
                "{}: damaged (size or SHA-256 differs from the manifest)",
                shown(path)
            ),
            None => bail!("{}: not in the manifest", shown(path)),
        }
    }
    if let Some(missing) = listed.keys().find(|path| !read.contains_key(*path)) {
        bail!(
            "{}: in the manifest, missing from the archive",
            shown(missing)
        );
    }
    ensure!(read.contains_key(DATABASE), "no database ({DATABASE})");
    for directory in &manifest.directories {
        ensure!(
            WRITTEN_FOLDERS
                .iter()
                .any(|folder| folder.restored() && folder.archived() == *directory),
            "unknown folder {}",
            shown(directory)
        );
    }
    for path in read.keys() {
        if let Member::Data { folder, .. } = Member::of(path)? {
            ensure!(
                manifest.directories.contains(&folder.archived()),
                "{}: its folder is not in the manifest",
                shown(path)
            );
        }
    }
    Ok(())
}

/// A version of nabz: numbers separated by dots, and maybe a suffix
/// (`-rc1`: letters, digits and dots).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub numbers: Vec<u64>,
    pub suffix: Option<String>,
}

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        if text.is_empty() || text.len() > 32 {
            return None;
        }
        let (numbers, suffix) = match text.split_once('-') {
            Some((numbers, suffix)) => (numbers, Some(suffix)),
            None => (text, None),
        };
        let numbers: Vec<u64> = numbers
            .split('.')
            .map(|part| {
                (!part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
                    .then(|| part.parse().ok())
                    .flatten()
            })
            .collect::<Option<_>>()?;
        if let Some(suffix) = suffix
            && (suffix.is_empty()
                || !suffix
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'.'))
        {
            return None;
        }
        Some(Version {
            numbers,
            suffix: suffix.map(str::to_owned),
        })
    }
}

/// The version of nabz installed (`/opt/nabz/VERSION`), as written there.
pub fn installed_version(system: &System) -> Option<String> {
    std::fs::read_to_string(system.path(&system.settings.version_file))
        .ok()
        .map(|text| text.trim().to_owned())
        .filter(|version| !version.is_empty())
}

/// Reads a whole settings file of the archive (at most [`MAX_SETTING`]
/// bytes) and checks its content.
pub fn read_setting(setting: &Setting, content: &mut dyn Read) -> Result<String> {
    let mut text = String::new();
    content
        .take(MAX_SETTING + 1)
        .read_to_string(&mut text)
        .context("not a text in UTF-8")?;
    ensure!(
        text.len() as u64 <= MAX_SETTING,
        "longer than {MAX_SETTING} bytes"
    );
    (setting.check)(&text)?;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chemins() {
        assert_eq!(Member::of("manifest.json").ok(), Some(Member::Manifest));
        assert_eq!(
            Member::of("database/pynab.sql").ok(),
            Some(Member::Database)
        );
        assert_eq!(
            Member::of("settings/secret_key").ok(),
            Some(Member::Setting(&SETTINGS[0]))
        );
        assert_eq!(
            Member::of("data/nabtags/etat/tags.json").ok(),
            Some(Member::Data {
                folder: &WRITTEN_FOLDERS[2],
                relative: PathBuf::from("tags.json")
            })
        );
        assert_eq!(
            Member::of("data/nabpodcastd/sounds/nabpodcastd/episodes/Émission du jour/1.mp3").ok(),
            Some(Member::Data {
                folder: &WRITTEN_FOLDERS[5],
                relative: PathBuf::from("Émission du jour/1.mp3")
            })
        );
        let deep = format!("data/nabtags/etat/{}f", "d/".repeat(MAX_DEPTH));
        assert!(Member::of(&deep).is_ok());
        let deeper = format!("data/nabtags/etat/{}f", "d/".repeat(MAX_DEPTH + 1));
        assert!(Member::of(&deeper).is_err());
        for refused in [
            "",
            "/etc/passwd",
            "data/nabtags/etat/../../../etc/passwd",
            "data/nabtags/etat/./tags.json",
            "data//nabtags/etat/x",
            "data/nabtags/etat",
            "data/nabtags/etat/",
            "data/nabtags/x",
            "data/nabd/sounds/x.mp3",
            "settings/shadow",
            "settings/secret_key/x",
            "database/autre.sql",
            "data/nabtags/etat/a\nb",
            "./manifest.json",
        ] {
            assert!(Member::of(refused).is_err(), "{refused:?} accepted");
        }
    }

    #[test]
    fn affichage_assaini() {
        assert_eq!(shown("a\u{1b}[31mb\nc"), "\"a[31mbc\"");
        let long = shown(&"é".repeat(300));
        assert_eq!(long.chars().count(), 200 + 3);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn sommes() -> Result<()> {
        let mut hashing = Hashing::new(&b"abc"[..]);
        io::copy(&mut hashing, &mut io::sink())?;
        assert_eq!(hashing.size, 3);
        assert_eq!(
            hashing.sha256(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        Ok(())
    }

    /// A reader that claims more than the buffer: an error, not a panic.
    #[test]
    fn lecteur_menteur() {
        struct Liar;
        impl Read for Liar {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Ok(usize::MAX)
            }
        }
        let mut buffer = [0u8; 4];
        assert!(Hashing::new(Liar).read(&mut buffer).is_err());
    }

    #[test]
    fn reglages_aux_chemins_de_nabweb() {
        let system = System::dry_run(std::path::Path::new("/r"));
        let paths: Vec<PathBuf> = SETTINGS
            .iter()
            .map(|setting| setting.path_on(&system))
            .collect();
        assert_eq!(
            paths,
            [
                "/r/etc/pynab/secret_key",
                "/r/etc/pynab/nabweb-password",
                "/r/etc/nabz-wifi.conf",
                "/r/var/lib/nabz/wifi.json",
                "/r/var/lib/nabz/micro.json",
                "/r/var/lib/nabz/tone.json",
                "/r/etc/nabz/upgrade.conf"
            ]
            .map(PathBuf::from)
        );
    }

    #[test]
    fn contenus_des_reglages() {
        let check = |name: &str, text: &str| {
            SETTINGS
                .iter()
                .find(|setting| setting.name == name)
                .map(|setting| read_setting(setting, &mut text.as_bytes()).is_ok())
        };
        assert_eq!(check("secret_key", "Zm9vYmFy+/abc\n"), Some(true));
        assert_eq!(check("secret_key", ""), Some(false));
        assert_eq!(check("secret_key", "deux\nlignes\n"), Some(false));
        assert_eq!(
            check(
                "nabweb-password",
                "$argon2id$v=19$m=19456,t=2,p=1$c2Vs$aGFjaA\n"
            ),
            Some(true)
        );
        assert_eq!(check("nabweb-password", "motdepasse\n"), Some(false));
        assert_eq!(
            check(
                "nabz-wifi.conf",
                "# commentaire\nap_name: Nabaztag-<nnn>\n\nap_password: essai\n"
            ),
            Some(true)
        );
        assert_eq!(check("nabz-wifi.conf", "ap_name Nabaztag\n"), Some(false));
        assert_eq!(check("nabz-wifi.conf", "ap\u{1b}: x\n"), Some(false));
        assert_eq!(check("wifi.json", "{\"id\": \"1234\"}"), Some(true));
        assert_eq!(check("wifi.json", "{"), Some(false));
        assert_eq!(check("micro.json", "{\"channel\": 0}"), Some(true));
        assert_eq!(check("micro.json", ""), Some(false));
        assert_eq!(
            check("tone.json", "{\"bass\": 2, \"treble\": -1}"),
            Some(true)
        );
        assert_eq!(check("tone.json", "pas du JSON"), Some(false));
        assert_eq!(
            check("upgrade.conf", "releases_url = https://exemple.org/r\n"),
            Some(true)
        );
        assert_eq!(check("upgrade.conf", "n'importe quoi\n"), Some(false));
        let long = "a".repeat(MAX_SETTING as usize + 1);
        assert_eq!(check("secret_key", &long), Some(false));
    }

    #[test]
    fn versions() {
        let parsed = |text: &str| Version::parse(text).map(|v| (v.numbers, v.suffix));
        assert_eq!(parsed("1.1.0"), Some((vec![1, 1, 0], None)));
        assert_eq!(
            parsed("1.1.0-rc1"),
            Some((vec![1, 1, 0], Some("rc1".to_owned())))
        );
        for refused in [
            "",
            "1..0",
            "v1.0",
            "1.0-",
            "1.0-a b",
            "1.0.0\u{1b}[2J",
            "unknown",
        ] {
            assert_eq!(parsed(refused), None, "{refused:?}");
        }
    }

    #[test]
    fn dump_compresse() -> Result<()> {
        use std::io::Write;
        let folder = crate::system::test_folder()?;
        let path = folder.path().join("pynab.sql.gz");
        let mut gzip =
            flate2::write::GzEncoder::new(File::create(&path)?, flate2::Compression::fast());
        gzip.write_all(b"--\n-- PostgreSQL database dump\n--\n")?;
        gzip.finish()?;
        let error = kind(&File::open(&path)?).err().map(|e| e.to_string());
        assert!(error.is_some_and(|error| error.contains("decompress it first")));
        Ok(())
    }

    /// The voices prepared (nabz makes them again from their texts, in the
    /// database) and the Piper voice (downloaded again) are not saved, every
    /// other written folder is.
    #[test]
    fn voix_preparees_pas_sauvegardees() {
        let saved: Vec<&str> = saved_folders().map(|folder| folder.path).collect();
        assert_eq!(saved.len(), WRITTEN_FOLDERS.len() - 2);
        assert!(!saved.contains(&nabvoices::VOICES_DIR));
        assert!(!saved.contains(&PIPER_DIR));
        // Still a written folder: restored from an archive of 1.7 that has it.
        assert!(
            Member::of(&format!(
                "data/{}/aa082c56eabbd094.mp3",
                nabvoices::VOICES_DIR
            ))
            .is_ok()
        );
    }

    /// An archive that holds the Piper models is refused; one of 1.7 with
    /// the voices prepared is not.
    #[test]
    fn modeles_piper_jamais_restaures() {
        let manifest = |folder: &str| Manifest {
            format: FORMAT.to_owned(),
            format_version: FORMAT_VERSION,
            nabz_version: "1.23.0".to_owned(),
            created: "2027-01-01T00:00:00Z".to_owned(),
            directories: vec![format!("data/{folder}")],
            files: Vec::new(),
        };
        let database = Entry {
            path: DATABASE.to_owned(),
            size: 1,
            sha256: "0".repeat(64),
        };
        let read = BTreeMap::from([(DATABASE.to_owned(), database.clone())]);
        let with = |folder| Manifest {
            files: vec![database.clone()],
            ..manifest(folder)
        };
        let refused = check(&with(PIPER_DIR), &read);
        assert!(
            refused
                .as_ref()
                .is_err_and(|error| error.to_string().contains("unknown folder")),
            "{refused:?}"
        );
        assert!(check(&with(nabvoices::VOICES_DIR), &read).is_ok());
        assert!(check(&with("nabtags/etat"), &read).is_ok());
    }

    /// The written folders are those that installer-paquet.sh creates with
    /// another owner than root (its final loop, `chemin:propriétaire`), and
    /// those of nabz are the `ReadWritePaths` of nabz.service.
    #[test]
    fn dossiers_ecrits_de_l_installation() -> Result<()> {
        let nabz_rs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let script = std::fs::read_to_string(nabz_rs.join("paquet/installer-paquet.sh"))?;
        let start = script
            .find("for dossier in nabmessagesd:root")
            .context("final loop of installer-paquet.sh")?;
        let list = &script[start + "for dossier in".len()..];
        let list = &list[..list.find("; do").context("end of the loop")?];
        let mut installed: Vec<(String, String)> = list
            .split_whitespace()
            .filter(|word| *word != "\\")
            .filter_map(|word| word.split_once(':'))
            .filter(|(_, owner)| *owner != "root")
            .map(|(path, owner)| (path.to_owned(), owner.to_owned()))
            .collect();
        installed.sort();
        let mut written: Vec<(String, String)> = WRITTEN_FOLDERS
            .iter()
            .map(|folder| (folder.path.to_owned(), folder.owner.to_owned()))
            .collect();
        written.sort();
        assert_eq!(installed, written);

        let unit = std::fs::read_to_string(nabz_rs.join("nabz.service"))?;
        let mut paths: Vec<&str> = unit
            .lines()
            .filter_map(|line| line.strip_prefix("ReadWritePaths="))
            .map(|path| path.trim_start_matches('-'))
            .filter_map(|path| path.strip_prefix("/opt/nabz/donnees/"))
            .collect();
        paths.sort();
        let mut of_nabz: Vec<&str> = WRITTEN_FOLDERS
            .iter()
            .filter(|folder| folder.owner == "nabz")
            .map(|folder| folder.path)
            .collect();
        of_nabz.sort();
        assert_eq!(paths, of_nabz);
        Ok(())
    }
}
