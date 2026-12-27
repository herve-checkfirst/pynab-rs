//! The third-party applications installed from an address in the
//! interface (origin "external", docs/applications-tierces.md): their
//! paths and settings, the format of a publication, and its verification,
//! shared by nabweb-rs (which downloads and shows it: `crate::fetch`,
//! `pages/externes.rs`) and the tool that installs it as root
//! (`crate::appli_tool`), which admits it again before writing anything
//! ([`admit`]).
//!
//! A publication is a folder at an `https://` address with four files:
//! - `SHA256SUMS`: one line, `<sha256>  <name>-<version>.tar.gz`;
//! - `SHA256SUMS.sig`: the 64 bytes of its Ed25519 signature (the format
//!   of the releases of nabz, `crate::signature`);
//! - `auteur.pub`: the public key of the author, PEM;
//! - the archive: a gzip tar holding one folder `<name>/` with
//!   `manifeste.json` (a service without web page: a page would be served
//!   on the origin of the interface, `crate::applis`), the program
//!   `nabz-<name>` (static ARMv6 ELF), and regular files or folders only.
//!
//! The key is trusted on first use: kept at the installation
//! (`<keys>/<name>.pub`), an update signed by another key is refused.
//! Uninstalling forgets it but keeps its fingerprint
//! (`<keys>/<name>.oubliee`): a new installation under the same name with
//! another key is shown with a strong warning.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::io::Read;
use std::path::{Component, Path};

use sha2::{Digest, Sha256};

use crate::applis::{AppliName, MANIFEST, MAX_MANIFEST_BYTES, Manifest};
use crate::signature::{self, SignatureError};

/// The files of a publication, next to its archive.
pub const SUMS: &str = "SHA256SUMS";
pub const SUMS_SIGNATURE: &str = "SHA256SUMS.sig";
pub const AUTHOR_KEY: &str = "auteur.pub";

/// Largest archive (gzip), and largest content once unpacked.
pub const MAX_ARCHIVE: usize = 16 << 20;
pub const MAX_UNPACKED: usize = 32 << 20;
/// Largest `SHA256SUMS`, signature, key.
pub const MAX_SMALL: usize = 4096;
/// Most entries in an archive, deepest path, longest path component (and
/// longest name of the archive in `SHA256SUMS`).
pub const MAX_ENTRIES: usize = 256;
pub const MAX_DEPTH: usize = 8;
pub const MAX_COMPONENT: usize = 100;
/// Longest address of a publication.
pub const MAX_SOURCE: usize = 500;

/// Where the applications installed from an address, and what goes with
/// them, are on the rabbit (in nabweb-settings, shared with the settings).
pub use nabweb_settings::ExternalPaths;

/// The settings of the installation from an address: both off by default.
/// The same names everywhere: file, tool, log, form, code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Settings {
    /// `install_from_address`: installing from an address is allowed.
    pub install_from_address: bool,
    /// `private_addresses`: addresses of the local network are allowed
    /// (never those of the rabbit itself nor the link-local ones).
    pub private_addresses: bool,
}

/// A setting, as the tool receives it and the file and the log write it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    InstallFromAddress,
    PrivateAddresses,
}

impl Setting {
    pub const ALL: [Setting; 2] = [Setting::InstallFromAddress, Setting::PrivateAddresses];

    /// Its key in the file, its word for the tool.
    pub fn key(self) -> &'static str {
        match self {
            Setting::InstallFromAddress => "install_from_address",
            Setting::PrivateAddresses => "private_addresses",
        }
    }

    pub fn parse(word: &str) -> Option<Setting> {
        Setting::ALL
            .into_iter()
            .find(|setting| setting.key() == word)
    }
}

/// `yes` or `no`, as `/etc/nabz/upgrade.conf` writes its values.
pub fn yes_no(on: bool) -> &'static str {
    if on { "yes" } else { "no" }
}

impl Settings {
    pub fn get(self, setting: Setting) -> bool {
        match setting {
            Setting::InstallFromAddress => self.install_from_address,
            Setting::PrivateAddresses => self.private_addresses,
        }
    }

    pub fn set(&mut self, setting: Setting, on: bool) {
        match setting {
            Setting::InstallFromAddress => self.install_from_address = on,
            Setting::PrivateAddresses => self.private_addresses = on,
        }
    }

    /// `key=yes` lines (the format of `/etc/nabz/upgrade.conf`); anything
    /// else is off. The last line of a key wins.
    pub fn parse(text: &str) -> Settings {
        let mut settings = Settings::default();
        for line in text.lines() {
            if let Some((key, value)) = line.split_once('=')
                && let Some(setting) = Setting::parse(key.trim())
            {
                settings.set(setting, value.trim() == "yes");
            }
        }
        settings
    }

    /// The file: absent or unreadable, everything off.
    pub fn read(path: &Path) -> Settings {
        std::fs::read_to_string(path)
            .map(|text| Settings::parse(&text))
            .unwrap_or_default()
    }

    pub fn render(self) -> String {
        let mut text = String::from(
            "# Applications installées depuis une adresse (page Connexions de l'interface) ;\n\
             # écrit par nabweb-appli, voir docs/applications-tierces.md.\n",
        );
        for setting in Setting::ALL {
            let _ = writeln!(text, "{}={}", setting.key(), yes_no(self.get(setting)));
        }
        text
    }
}

/// The public key of an author (Ed25519).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuthorKey(pub [u8; 32]);

impl AuthorKey {
    pub fn from_pem(pem: &[u8]) -> Result<AuthorKey, SignatureError> {
        let pem = std::str::from_utf8(pem).map_err(|_| SignatureError::Pem)?;
        signature::public_key(pem).map(AuthorKey)
    }

    /// Its fingerprint, shown to the user: SHA-256 of its 32 bytes, in
    /// groups of four hexadecimal digits.
    pub fn fingerprint(&self) -> String {
        let digest = Sha256::digest(self.0);
        let mut print = String::with_capacity(digest.len() * 2 + digest.len() / 2);
        for (index, pair) in digest.chunks(2).enumerate() {
            if index > 0 {
                print.push(' ');
            }
            for byte in pair {
                let _ = write!(print, "{byte:02x}");
            }
        }
        print
    }
}

/// The key kept for `name`: none, or an error if its file cannot be read
/// or is not a key (then nothing is installed under that name).
pub fn kept_key(paths: &ExternalPaths, name: &AppliName) -> Result<Option<AuthorKey>, String> {
    let path = paths.key(name);
    match std::fs::read(&path) {
        Ok(pem) => AuthorKey::from_pem(&pem)
            .map(Some)
            .map_err(|error| format!("{}: {error}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

/// The fingerprint of the key forgotten when `name` was uninstalled, if
/// any.
pub fn forgotten_fingerprint(paths: &ExternalPaths, name: &AppliName) -> Option<String> {
    let text = std::fs::read_to_string(paths.forgotten(name)).ok()?;
    let print = text.trim();
    (!print.is_empty() && print.len() <= 100).then(|| print.to_owned())
}

/// The SHA-256 of an archive, as `SHA256SUMS` gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArchiveSum(pub [u8; 32]);

/// The name of an archive, as `SHA256SUMS` gives it: `[A-Za-z0-9._+-]`,
/// ending in `.tar.gz`, not starting with a dot, MAX_COMPONENT at most.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveName(String);

impl ArchiveName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A byte allowed in a path of an archive or in the name of an archive.
fn safe_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"._+-".contains(&byte)
}

/// The four files of a publication, as downloaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Publication {
    pub sums: Vec<u8>,
    pub signature: Vec<u8>,
    pub key: Vec<u8>,
    pub archive: Vec<u8>,
}

/// Why a publication is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// `SHA256SUMS` is not one line `<sha256>  <archive>.tar.gz`.
    Sums,
    /// `auteur.pub` is not an Ed25519 public key.
    Key(SignatureError),
    /// The signature of `SHA256SUMS` by `auteur.pub` is invalid.
    Signature(SignatureError),
    /// The application is installed with another key (the fingerprints of
    /// the known key and of the new one).
    KeyChanged { known: String, new: String },
    /// The key kept for the application cannot be read.
    KeptKey(String),
    /// The archive does not match its sum.
    ArchiveSum,
    /// Larger than allowed (the limit, in bytes).
    TooLarge(usize),
    /// Not a gzip tar, a damaged one, or one of too many entries.
    Archive(String),
    /// An entry that is not a plain file or folder at a safe path.
    Entry { path: String, reason: &'static str },
    /// The archive does not hold one folder named after a valid name.
    Layout(String),
    /// `<name>-<version>.tar.gz` expected.
    ArchiveName { expected: String },
    /// The manifest is missing or invalid.
    Manifest(String),
    /// The manifest asks for a web page: only for the applications
    /// delivered with nabz (`Manifest::check_external`).
    WebPage(&'static str),
    /// The program `nabz-<name>` is missing.
    Program(String),
    /// The program is not for the rabbit (static, ARMv6 or earlier).
    NotArm(&'static str),
    /// nabz delivers an application of this name.
    Delivered(AppliName),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::Sums => write!(
                f,
                "{SUMS}: one line \"<sha256>  <archive>.tar.gz\" expected"
            ),
            Refusal::Key(error) => write!(f, "{AUTHOR_KEY}: {error}"),
            Refusal::Signature(error) => write!(f, "{SUMS_SIGNATURE}: {error}"),
            Refusal::KeyChanged { known, new } => write!(
                f,
                "signed by another key ({new}) than the one of the installed application ({known})"
            ),
            Refusal::KeptKey(error) => write!(f, "kept key: {error}"),
            Refusal::ArchiveSum => write!(f, "the archive does not match {SUMS}"),
            Refusal::TooLarge(limit) => write!(f, "larger than {limit} bytes"),
            Refusal::Archive(error) => write!(f, "archive: {error}"),
            Refusal::Entry { path, reason } => write!(f, "archive: {path:?}: {reason}"),
            Refusal::Layout(error) => write!(f, "archive: {error}"),
            Refusal::ArchiveName { expected } => {
                write!(f, "{SUMS}: the archive must be named {expected}")
            }
            Refusal::Manifest(error) => write!(f, "{MANIFEST}: {error}"),
            Refusal::WebPage(error) => write!(f, "{MANIFEST}: {error}"),
            Refusal::Program(program) => write!(f, "archive: no program {program}"),
            Refusal::NotArm(reason) => write!(f, "program: {reason}"),
            Refusal::Delivered(name) => {
                write!(
                    f,
                    "{name}: an application of this name is delivered with nabz"
                )
            }
        }
    }
}

impl std::error::Error for Refusal {}

/// The archive named by `SHA256SUMS`, and its sum.
pub fn parse_sums(sums: &[u8]) -> Result<(ArchiveSum, ArchiveName), Refusal> {
    let text = std::str::from_utf8(sums).map_err(|_| Refusal::Sums)?;
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    let line = lines.next().ok_or(Refusal::Sums)?;
    if lines.next().is_some() {
        return Err(Refusal::Sums);
    }
    let (hex, file) = line.split_once("  ").ok_or(Refusal::Sums)?;
    let mut sum = [0u8; 32];
    if hex.len() != 64 {
        return Err(Refusal::Sums);
    }
    for (index, byte) in sum.iter_mut().enumerate() {
        let pair = hex.get(index * 2..index * 2 + 2).ok_or(Refusal::Sums)?;
        *byte = u8::from_str_radix(pair, 16).map_err(|_| Refusal::Sums)?;
    }
    let file = file.trim_end_matches('\r');
    if file.len() > MAX_COMPONENT
        || !file.ends_with(".tar.gz")
        || file.starts_with('.')
        || !file.bytes().all(safe_byte)
    {
        return Err(Refusal::Sums);
    }
    Ok((ArchiveSum(sum), ArchiveName(file.to_owned())))
}

/// Checks the signature of `SHA256SUMS` by the key of the publication:
/// the key, and the archive named.
pub fn verify_signature(
    publication: &Publication,
) -> Result<(AuthorKey, ArchiveSum, ArchiveName), Refusal> {
    let key = AuthorKey::from_pem(&publication.key).map_err(Refusal::Key)?;
    signature::verify(&key.0, &publication.sums, &publication.signature)
        .map_err(Refusal::Signature)?;
    let (sum, archive) = parse_sums(&publication.sums)?;
    Ok((key, sum, archive))
}

/// A file of the archive, relative to the folder of the application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub path: String,
    pub data: Vec<u8>,
}

/// A publication that passed every check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub name: AppliName,
    pub manifest: Manifest,
    pub key: AuthorKey,
    /// The folders, relative to the folder of the application, parents
    /// first.
    pub folders: Vec<String>,
    /// The files, by path; the program is one of them.
    pub files: Vec<File>,
}

impl Checked {
    /// Bytes once installed.
    pub fn size(&self) -> usize {
        self.files.iter().map(|file| file.data.len()).sum()
    }
}

/// Everything a publication must be before anything is written: the
/// signature by its key, the sum of the archive, its entries (plain files
/// and folders at safe paths, in one folder named after the application),
/// its manifest (a service without web page), and its program (static
/// ARMv6 ELF).
pub fn verify(publication: &Publication) -> Result<Checked, Refusal> {
    for (part, limit) in [
        (&publication.sums, MAX_SMALL),
        (&publication.signature, MAX_SMALL),
        (&publication.key, MAX_SMALL),
        (&publication.archive, MAX_ARCHIVE),
    ] {
        if part.len() > limit {
            return Err(Refusal::TooLarge(limit));
        }
    }
    let (key, sum, archive_name) = verify_signature(publication)?;
    if Sha256::digest(&publication.archive).as_slice() != sum.0 {
        return Err(Refusal::ArchiveSum);
    }
    let entries = unpack(&publication.archive)?;
    let (name, folders, files) = layout(entries)?;
    let manifest_file = files
        .iter()
        .find(|file| file.path == MANIFEST)
        .ok_or_else(|| Refusal::Manifest("missing".to_owned()))?;
    if manifest_file.data.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(Refusal::Manifest("too large".to_owned()));
    }
    let text = std::str::from_utf8(&manifest_file.data)
        .map_err(|_| Refusal::Manifest("not UTF-8".to_owned()))?;
    let manifest = Manifest::parse(text).map_err(Refusal::Manifest)?;
    manifest.check_external().map_err(Refusal::WebPage)?;
    let expected = format!("{name}-{}.tar.gz", manifest.version);
    if archive_name.as_str() != expected {
        return Err(Refusal::ArchiveName { expected });
    }
    let program = name.program();
    let binary = files
        .iter()
        .find(|file| file.path == program)
        .ok_or_else(|| Refusal::Program(program.clone()))?;
    arm_elf(&binary.data).map_err(Refusal::NotArm)?;
    Ok(Checked {
        name,
        manifest,
        key,
        folders,
        files,
    })
}

/// What the key of a publication is to the rabbit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyHistory {
    /// The key kept at the first installation: an update.
    Kept,
    /// No key kept, none forgotten: a first installation.
    New,
    /// The key of an application uninstalled under this name.
    Forgotten,
    /// Another key than the one of an application uninstalled under this
    /// name (its fingerprint): perhaps not the same author.
    OtherThanForgotten(String),
}

/// A publication admitted for installation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Admitted {
    pub checked: Checked,
    pub history: KeyHistory,
}

/// A publication verified ([`verify`]) and allowed on this rabbit: its
/// name not taken by an application delivered with nabz (`nabz` folder),
/// its key the one kept for that name, if one is (read once). The same
/// judgement in nabweb-rs (confirmation) and in the tool (installation).
pub fn admit(
    publication: &Publication,
    nabz: &Path,
    paths: &ExternalPaths,
) -> Result<Admitted, Refusal> {
    let checked = verify(publication)?;
    if crate::applis::delivered_by_nabz(nabz, &checked.name) {
        return Err(Refusal::Delivered(checked.name));
    }
    let history = match kept_key(paths, &checked.name).map_err(Refusal::KeptKey)? {
        Some(known) if known == checked.key => KeyHistory::Kept,
        Some(known) => {
            return Err(Refusal::KeyChanged {
                known: known.fingerprint(),
                new: checked.key.fingerprint(),
            });
        }
        None => match forgotten_fingerprint(paths, &checked.name) {
            None => KeyHistory::New,
            Some(print) if print == checked.key.fingerprint() => KeyHistory::Forgotten,
            Some(print) => KeyHistory::OtherThanForgotten(print),
        },
    };
    Ok(Admitted { checked, history })
}

/// Whether version `new` comes after `installed`, if both are versions
/// `MAJOR.MINOR.PATCH[-PRERELEASE][+BUILD]` (semantic versioning: a
/// pre-release comes before its release, the build is ignored); `None`
/// when one of them is not.
pub fn is_newer(new: &str, installed: &str) -> Option<bool> {
    Some(semver(new)? > semver(installed)?)
}

/// A pre-release identifier: numbers before words, as semver orders them.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Identifier<'a> {
    Number(u64),
    Word(&'a str),
}

/// A version for ordering: the three numbers, then whether it is a release
/// (after its pre-releases), then the pre-release identifiers.
type Ordered<'a> = ([u64; 3], bool, Vec<Identifier<'a>>);

fn semver(version: &str) -> Option<Ordered<'_>> {
    let version = version.split_once('+').map_or(version, |(core, _)| core);
    let (core, pre) = match version.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (version, None),
    };
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let mut numbers = [0u64; 3];
    let mut parts = core.split('.');
    for number in &mut numbers {
        let part = parts.next().filter(|part| digits(part))?;
        *number = part.parse().ok()?;
    }
    if parts.next().is_some() {
        return None;
    }
    let identifiers = match pre {
        None => Vec::new(),
        Some(pre) => pre
            .split('.')
            .map(|part| {
                if part.is_empty() {
                    None
                } else if digits(part) {
                    part.parse().ok().map(Identifier::Number)
                } else {
                    Some(Identifier::Word(part))
                }
            })
            .collect::<Option<_>>()?,
    };
    Some((numbers, pre.is_none(), identifiers))
}

/// An entry of the archive: its path, and its content if it is a file.
type Entry = (String, Option<Vec<u8>>);

/// A reader that fails past `left` bytes, and says so in `exceeded`: the
/// tar is read as it is unpacked, never whole in memory.
struct Bounded<'a, R> {
    inner: R,
    left: u64,
    exceeded: &'a std::cell::Cell<bool>,
}

impl<R: Read> Read for Bounded<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.left == 0 {
            // One byte more says whether there is more.
            let mut probe = [0u8];
            if self.inner.read(&mut probe)? == 0 {
                return Ok(0);
            }
            self.exceeded.set(true);
            return Err(std::io::Error::other("too large once unpacked"));
        }
        let wanted = buffer
            .len()
            .min(usize::try_from(self.left).unwrap_or(usize::MAX));
        let read = self.inner.read(&mut buffer[..wanted])?;
        self.left -= read as u64;
        Ok(read)
    }
}

/// The entries of a gzip tar (every gzip member: an archive in several
/// members is read whole): plain files and folders only, at safe relative
/// paths, within the limits. The global pax headers are skipped.
fn unpack(archive: &[u8]) -> Result<Vec<Entry>, Refusal> {
    let exceeded = std::cell::Cell::new(false);
    let reader = Bounded {
        inner: flate2::read::MultiGzDecoder::new(archive),
        left: MAX_UNPACKED as u64,
        exceeded: &exceeded,
    };
    let failed = |error: std::io::Error| {
        if exceeded.get() {
            Refusal::TooLarge(MAX_UNPACKED)
        } else {
            Refusal::Archive(error.to_string())
        }
    };
    let mut archive = tar::Archive::new(reader);
    let entries = archive.entries().map_err(failed)?;
    let mut result = Vec::new();
    let mut total = 0usize;
    for entry in entries {
        let mut entry = entry.map_err(failed)?;
        let kind = entry.header().entry_type();
        if kind == tar::EntryType::XGlobalHeader {
            continue;
        }
        if result.len() >= MAX_ENTRIES {
            return Err(Refusal::Archive(format!("more than {MAX_ENTRIES} entries")));
        }
        let raw_path = entry.path_bytes().into_owned();
        let refused = |reason| Refusal::Entry {
            path: String::from_utf8_lossy(&raw_path).into_owned(),
            reason,
        };
        let path = safe_path(&raw_path).map_err(refused)?;
        if kind.is_dir() {
            result.push((path, None));
        } else if kind.is_file() {
            let size = usize::try_from(entry.size())
                .ok()
                .filter(|size| {
                    total
                        .checked_add(*size)
                        .is_some_and(|sum| sum <= MAX_UNPACKED)
                })
                .ok_or(Refusal::TooLarge(MAX_UNPACKED))?;
            total += size;
            let mut data = Vec::with_capacity(size);
            entry
                .by_ref()
                .take(size as u64)
                .read_to_end(&mut data)
                .map_err(failed)?;
            result.push((path, Some(data)));
        } else if kind.is_symlink() || kind.is_hard_link() {
            return Err(refused("a link"));
        } else {
            return Err(refused("neither a file nor a folder"));
        }
    }
    Ok(result)
}

/// A relative path of normal components of `[A-Za-z0-9._+-]`, none
/// starting with a dot, of MAX_COMPONENT bytes at most, at most MAX_DEPTH
/// deep; a final `/` (folder) is dropped.
fn safe_path(raw: &[u8]) -> Result<String, &'static str> {
    let text = std::str::from_utf8(raw).map_err(|_| "not UTF-8")?;
    let text = text.strip_suffix('/').unwrap_or(text);
    if text.is_empty() || text.starts_with('/') {
        return Err("an absolute or empty path");
    }
    let mut depth = 0;
    for component in Path::new(text).components() {
        let Component::Normal(part) = component else {
            return Err("a path with \"..\" or \".\"");
        };
        let part = part.to_str().ok_or("not UTF-8")?;
        if part.is_empty() || part.len() > MAX_COMPONENT || part.starts_with('.') {
            return Err("a hidden or too long name");
        }
        if !part.bytes().all(safe_byte) {
            return Err("characters other than letters, digits, \".\", \"_\", \"+\", \"-\"");
        }
        depth += 1;
    }
    // `Path::components` drops "." and doubled slashes: the path must be
    // written as it is read.
    if depth > MAX_DEPTH || text.split('/').count() != depth {
        return Err("a path with \"..\", \".\", \"//\" or too deep");
    }
    Ok(text.to_owned())
}

/// The name of the application (the one folder of the archive), its
/// folders and its files, relative to that folder; duplicates and files
/// where a folder is refused.
fn layout(entries: Vec<Entry>) -> Result<(AppliName, Vec<String>, Vec<File>), Refusal> {
    let top = entries
        .first()
        .and_then(|(path, _)| path.split('/').next())
        .ok_or_else(|| Refusal::Layout("empty".to_owned()))?
        .to_owned();
    let name = AppliName::parse(&top).ok_or_else(|| {
        Refusal::Layout(format!(
            "{top:?} is not a valid name ([a-z][a-z0-9-]{{0,30}})"
        ))
    })?;
    let prefix = format!("{top}/");
    let mut folders = BTreeSet::new();
    let mut files: Vec<File> = Vec::new();
    let mut seen = BTreeSet::new();
    for (path, data) in entries {
        if !seen.insert(path.clone()) {
            return Err(Refusal::Entry {
                path,
                reason: "twice in the archive",
            });
        }
        if path == top {
            if data.is_some() {
                return Err(Refusal::Layout(format!("{top} is a file, not a folder")));
            }
            continue;
        }
        let Some(relative) = path.strip_prefix(&prefix) else {
            return Err(Refusal::Layout(format!(
                "{path:?} is outside the folder {top}/"
            )));
        };
        // Every parent is a folder: "a" and "a/b" for "a/b/c".
        folders.extend(
            relative
                .match_indices('/')
                .map(|(end, _)| relative[..end].to_owned()),
        );
        match data {
            Some(data) => files.push(File {
                path: relative.to_owned(),
                data,
            }),
            None => {
                folders.insert(relative.to_owned());
            }
        }
    }
    if let Some(file) = files.iter().find(|file| folders.contains(&file.path)) {
        return Err(Refusal::Entry {
            path: format!("{top}/{}", file.path),
            reason: "a file and a folder",
        });
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    // Sorted: a parent comes before its children.
    Ok((name, folders.into_iter().collect(), files))
}

const ELF_MAGIC: &[u8; 4] = b"\x7fELF";
const ELF_HEADER: usize = 52;
const EM_ARM: u16 = 40;
const ET_EXEC: u16 = 2;
const ET_DYN: u16 = 3;
/// `e_flags`: the EABI version (bits 24 to 31). Hard or soft float alike:
/// a static program carries its own libraries, so its float ABI meets no
/// other code (the rabbit's armhf libraries are never loaded).
const EF_ARM_EABI_VERSION_5: u32 = 5;
/// A program header asking for a dynamic loader.
const PT_INTERP: u32 = 3;
const SHT_ARM_ATTRIBUTES: u32 = 0x7000_0003;
const SECTION_HEADER: usize = 40;
const PROGRAM_HEADER: usize = 32;
/// `Tag_File`, `Tag_CPU_arch` and `Tag_compatibility` of the ARM EABI
/// attributes.
const TAG_FILE: u8 = 1;
const TAG_CPU_ARCH: u64 = 6;
const TAG_COMPATIBILITY: u64 = 32;
/// Values of `Tag_CPU_arch` the Pi Zero W (ARM1176JZF-S, ARMv6KZ) runs:
/// up to ARMv6, ARMv6KZ and ARMv6K; not ARMv6T2 (Thumb-2) nor anything
/// from ARMv7 on (Cortex-M included).
const CPU_ARCH_V6: u64 = 6;
const CPU_ARCH_V6KZ: u64 = 7;
const CPU_ARCH_V6K: u64 = 9;

fn u16_at(data: &[u8], offset: usize) -> Option<u16> {
    let end = offset.checked_add(2)?;
    Some(u16::from_le_bytes(data.get(offset..end)?.try_into().ok()?))
}

fn u32_at(data: &[u8], offset: usize) -> Option<u32> {
    let end = offset.checked_add(4)?;
    Some(u32::from_le_bytes(data.get(offset..end)?.try_into().ok()?))
}

fn usize_at(data: &[u8], offset: usize) -> Option<usize> {
    usize::try_from(u32_at(data, offset)?).ok()
}

/// A program the rabbit can run: a 32-bit little-endian ARM ELF
/// executable of the EABI 5, static (no dynamic loader: the libraries of
/// the rabbit are not part of the contract), with hard or soft float,
/// whose section `.ARM.attributes` (kept by `strip`) says ARMv6 or earlier.
pub fn arm_elf(data: &[u8]) -> Result<(), &'static str> {
    if data.len() < ELF_HEADER || data.get(..4) != Some(ELF_MAGIC.as_slice()) {
        return Err("not an ELF program");
    }
    if data.get(4..6) != Some([1, 1].as_slice()) {
        return Err("not a 32-bit little-endian program (64-bit, or x86?)");
    }
    if u16_at(data, 18) != Some(EM_ARM) {
        return Err("not an ARM program (x86?)");
    }
    if !matches!(u16_at(data, 16), Some(ET_EXEC | ET_DYN)) {
        return Err("not an executable");
    }
    let flags = u32_at(data, 36).ok_or("truncated")?;
    if flags >> 24 != EF_ARM_EABI_VERSION_5 {
        return Err("not of the ARM EABI 5");
    }
    if dynamic(data).ok_or("damaged program headers")? {
        return Err("a dynamic program: static (musl) expected");
    }
    match cpu_arch(data).ok_or("no ARM attributes (.ARM.attributes), or damaged ones")? {
        0..=CPU_ARCH_V6 | CPU_ARCH_V6KZ | CPU_ARCH_V6K => Ok(()),
        _ => Err("built for ARMv6T2, ARMv7 or later, not for ARMv6"),
    }
}

/// Whether a program header asks for a dynamic loader (`PT_INTERP`);
/// `None` if they do not fit in the file.
fn dynamic(data: &[u8]) -> Option<bool> {
    let offset = usize_at(data, 28)?;
    let entry_size = usize::from(u16_at(data, 42)?);
    let count = usize::from(u16_at(data, 44)?);
    if count == 0 {
        return Some(false);
    }
    if entry_size < PROGRAM_HEADER {
        return None;
    }
    for index in 0..count {
        let header = offset.checked_add(index.checked_mul(entry_size)?)?;
        if u32_at(data, header)? == PT_INTERP {
            return Some(true);
        }
    }
    Some(false)
}

/// `Tag_CPU_arch` of the section `.ARM.attributes`; `None` if there is no
/// such section or it is damaged.
fn cpu_arch(data: &[u8]) -> Option<u64> {
    let section_offset = usize_at(data, 32)?;
    let entry_size = usize::from(u16_at(data, 46)?);
    let count = usize::from(u16_at(data, 48)?);
    if entry_size < SECTION_HEADER {
        return None;
    }
    let attributes = (0..count).find_map(|index| {
        let header = section_offset.checked_add(index.checked_mul(entry_size)?)?;
        if u32_at(data, header.checked_add(4)?)? != SHT_ARM_ATTRIBUTES {
            return None;
        }
        let offset = usize_at(data, header.checked_add(16)?)?;
        let size = usize_at(data, header.checked_add(20)?)?;
        data.get(offset..offset.checked_add(size)?)
    })?;
    // Format "A", then subsections: length, vendor "aeabi\0", then tags.
    let mut rest = attributes.strip_prefix(b"A")?;
    while rest.len() >= 4 {
        let length = usize_at(rest, 0)?;
        let subsection = rest.get(4..length)?;
        rest = rest.get(length..)?;
        let Some(tags) = subsection.strip_prefix(b"aeabi\0") else {
            continue;
        };
        // Tag_File, its length, then the attributes of the file.
        let (&tag, tags) = tags.split_first()?;
        if tag != TAG_FILE {
            continue;
        }
        let mut attributes = tags.get(4..)?;
        while !attributes.is_empty() {
            let (tag, after) = uleb128(attributes)?;
            attributes = after;
            // Strings: CPU_raw_name (4), CPU_name (5), 67, and the odd tags
            // from 32, as the EABI says; Tag_compatibility is a number,
            // then a string.
            let string = matches!(tag, 4 | 5 | 67) || (tag > TAG_COMPATIBILITY && tag % 2 == 1);
            if tag == TAG_COMPATIBILITY {
                attributes = uleb128(attributes)?.1;
            }
            if string || tag == TAG_COMPATIBILITY {
                let end = attributes.iter().position(|&byte| byte == 0)?;
                attributes = attributes.get(end.checked_add(1)?..)?;
            } else {
                let (value, after) = uleb128(attributes)?;
                if tag == TAG_CPU_ARCH {
                    return Some(value);
                }
                attributes = after;
            }
        }
    }
    None
}

/// An unsigned LEB128 number and what follows it.
fn uleb128(data: &[u8]) -> Option<(u64, &[u8])> {
    let mut value = 0u64;
    for (index, &byte) in data.iter().enumerate().take(10) {
        value |= u64::from(byte & 0x7f).checked_shl(7 * u32::try_from(index).ok()?)?;
        if byte & 0x80 == 0 {
            return data.get(index + 1..).map(|rest| (value, rest));
        }
    }
    None
}

/// The publication handed to the tool on its standard input, after the
/// line of the request: the address it comes from, then each file, as a
/// line with its length and the bytes. In pieces, the archive moved, not
/// copied: they are written one after the other.
pub fn encode(source: &str, publication: Publication) -> Vec<Vec<u8>> {
    let Publication {
        sums,
        signature,
        key,
        archive,
    } = publication;
    let mut head = Vec::with_capacity(source.len() + sums.len() + signature.len() + key.len() + 64);
    for part in [source.as_bytes(), &sums, &signature, &key] {
        head.extend_from_slice(format!("{}\n", part.len()).as_bytes());
        head.extend_from_slice(part);
    }
    head.extend_from_slice(format!("{}\n", archive.len()).as_bytes());
    vec![head, archive]
}

/// What [`encode`] wrote: the address and the publication, each part
/// within its limit.
pub fn decode(input: &mut dyn Read) -> std::io::Result<(String, Publication)> {
    let invalid =
        |what: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, what.to_owned());
    let mut part = |limit: usize| -> std::io::Result<Vec<u8>> {
        let mut digits = Vec::new();
        loop {
            let mut byte = [0u8];
            input.read_exact(&mut byte)?;
            match byte[0] {
                b'\n' => break,
                digit @ b'0'..=b'9' if digits.len() < 9 => digits.push(digit),
                _ => return Err(invalid("length of a part")),
            }
        }
        let length: usize = std::str::from_utf8(&digits)
            .ok()
            .and_then(|digits| digits.parse().ok())
            .ok_or_else(|| invalid("length of a part"))?;
        if length > limit {
            return Err(invalid("part too large"));
        }
        let mut data = vec![0u8; length];
        input.read_exact(&mut data)?;
        Ok(data)
    };
    let source = String::from_utf8(part(MAX_SOURCE)?).map_err(|_| invalid("address"))?;
    let publication = Publication {
        sums: part(MAX_SMALL)?,
        signature: part(MAX_SMALL)?,
        key: part(MAX_SMALL)?,
        archive: part(MAX_ARCHIVE)?,
    };
    let mut rest = [0u8];
    if input.read(&mut rest)? != 0 {
        return Err(invalid("more after the archive"));
    }
    Ok((source, publication))
}

/// `nabweb-rs verify-appli FOLDER`: the publication in FOLDER verified
/// as the rabbit does (without known key), and what would be installed,
/// with the unit nabz would write.
pub fn verify_folder(folder: &Path) -> anyhow::Result<()> {
    use anyhow::Context;
    let read = |name: &str, limit: usize| -> anyhow::Result<Vec<u8>> {
        let path = folder.join(name);
        let mut content = Vec::new();
        std::fs::File::open(&path)
            .and_then(|file| file.take(limit as u64 + 1).read_to_end(&mut content))
            .with_context(|| path.display().to_string())?;
        anyhow::ensure!(content.len() <= limit, "{}: too large", path.display());
        Ok(content)
    };
    let mut publication = Publication {
        sums: read(SUMS, MAX_SMALL)?,
        signature: read(SUMS_SIGNATURE, MAX_SMALL)?,
        key: read(AUTHOR_KEY, MAX_SMALL)?,
        archive: Vec::new(),
    };
    let (_, archive) = parse_sums(&publication.sums)?;
    publication.archive = read(archive.as_str(), MAX_ARCHIVE)?;
    let checked = verify(&publication)?;
    let manifest = &checked.manifest;
    let mut out = String::new();
    let _ = writeln!(out, "name: {}", checked.name);
    let _ = writeln!(out, "version: {}", manifest.version);
    let _ = writeln!(out, "type: {}", crate::applis::kind_label(manifest.kind));
    let _ = writeln!(out, "title: {} / {}", manifest.title.fr, manifest.title.en);
    let _ = writeln!(out, "author: {}", manifest.author.as_deref().unwrap_or("-"));
    let _ = writeln!(
        out,
        "homepage: {}",
        manifest.homepage.as_deref().unwrap_or("-")
    );
    let _ = writeln!(out, "fingerprint: {}", checked.key.fingerprint());
    let _ = writeln!(out, "files ({} bytes):", checked.size());
    for file in &checked.files {
        let _ = writeln!(
            out,
            "  {}/{} ({} bytes)",
            checked.name,
            file.path,
            file.data.len()
        );
    }
    let external = ExternalPaths::default();
    let unit = crate::applis::external_unit(&external.applis, &checked.name);
    let _ = write!(out, "\n{}\n{unit}", checked.name.service_unit());
    std::io::Write::write_all(&mut std::io::stdout().lock(), out.as_bytes())?;
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Signs with Ed25519 (ring, already in the binary).
    pub struct Author {
        pair: ring::signature::Ed25519KeyPair,
    }

    impl Author {
        /// A key drawn from `seed`: the tests are the same every time.
        pub fn new(seed: u8) -> anyhow::Result<Author> {
            let pair = ring::signature::Ed25519KeyPair::from_seed_unchecked(&[seed; 32])
                .map_err(|_| anyhow::anyhow!("key"))?;
            Ok(Author { pair })
        }

        pub fn public(&self) -> AuthorKey {
            use ring::signature::KeyPair;
            let mut key = [0u8; 32];
            key.copy_from_slice(self.pair.public_key().as_ref());
            AuthorKey(key)
        }

        pub fn pem(&self) -> String {
            use base64::Engine;
            let der: Vec<u8> = [
                0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
            ]
            .iter()
            .chain(&self.public().0)
            .copied()
            .collect();
            let body = base64::engine::general_purpose::STANDARD.encode(der);
            format!("-----BEGIN PUBLIC KEY-----\n{body}\n-----END PUBLIC KEY-----\n")
        }

        /// A publication of `archive`, named `archive_name`.
        pub fn publish(&self, archive_name: &str, archive: Vec<u8>) -> Publication {
            let sum: String = Sha256::digest(&archive)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            let sums = format!("{sum}  {archive_name}\n").into_bytes();
            Publication {
                signature: self.pair.sign(&sums).as_ref().to_vec(),
                sums,
                key: self.pem().into_bytes(),
                archive,
            }
        }
    }

    /// `e_flags` of the float ABI (hard: armhf; soft: armel).
    const EF_ARM_ABI_FLOAT_HARD: u32 = 0x400;
    const EF_ARM_ABI_FLOAT_SOFT: u32 = 0x200;

    /// The beginning of an ARMv6 program: ELF header (32-bit, little
    /// endian, EM_ARM, EABI 5, hard float, no program header: static),
    /// and a section `.ARM.attributes` with `Tag_CPU_arch` = `arch` (6:
    /// ARMv6, 10: ARMv7).
    pub fn arm_program(arch: u8) -> Vec<u8> {
        let mut elf = vec![0u8; ELF_HEADER];
        elf[..4].copy_from_slice(ELF_MAGIC);
        elf[4] = 1; // 32-bit
        elf[5] = 1; // little endian
        elf[6] = 1;
        elf[16..18].copy_from_slice(&ET_EXEC.to_le_bytes());
        elf[18..20].copy_from_slice(&EM_ARM.to_le_bytes());
        let flags = (EF_ARM_EABI_VERSION_5 << 24) | EF_ARM_ABI_FLOAT_HARD;
        elf[36..40].copy_from_slice(&flags.to_le_bytes());
        // Attributes, as GCC writes them: Tag_CPU_name "6KZ", Tag_CPU_arch.
        let mut tags = vec![5];
        tags.extend_from_slice(b"6KZ\0");
        tags.extend_from_slice(&[6, arch, 8, 1]);
        let mut file_tags = vec![TAG_FILE];
        file_tags.extend_from_slice(&u32::try_from(tags.len() + 5).unwrap_or(0).to_le_bytes());
        file_tags.extend_from_slice(&tags);
        let mut subsection = b"aeabi\0".to_vec();
        subsection.extend_from_slice(&file_tags);
        let mut attributes = b"A".to_vec();
        attributes.extend_from_slice(
            &u32::try_from(subsection.len() + 4)
                .unwrap_or(0)
                .to_le_bytes(),
        );
        attributes.extend_from_slice(&subsection);
        let attributes_offset = elf.len();
        elf.extend_from_slice(&attributes);
        // Section headers: a null one, then the attributes.
        let headers = elf.len();
        elf.extend_from_slice(&[0u8; SECTION_HEADER]);
        let mut header = [0u8; SECTION_HEADER];
        header[4..8].copy_from_slice(&SHT_ARM_ATTRIBUTES.to_le_bytes());
        header[16..20]
            .copy_from_slice(&u32::try_from(attributes_offset).unwrap_or(0).to_le_bytes());
        header[20..24].copy_from_slice(&u32::try_from(attributes.len()).unwrap_or(0).to_le_bytes());
        elf.extend_from_slice(&header);
        elf[32..36].copy_from_slice(&u32::try_from(headers).unwrap_or(0).to_le_bytes());
        elf[46..48].copy_from_slice(&40u16.to_le_bytes());
        elf[48..50].copy_from_slice(&2u16.to_le_bytes());
        elf
    }

    /// `arm_program(6)` with a program header of type `kind` (`PT_INTERP`:
    /// a dynamic program).
    fn with_program_header(kind: u32) -> Vec<u8> {
        let mut elf = arm_program(6);
        let offset = elf.len();
        let mut header = [0u8; PROGRAM_HEADER];
        header[..4].copy_from_slice(&kind.to_le_bytes());
        elf.extend_from_slice(&header);
        elf[28..32].copy_from_slice(&u32::try_from(offset).unwrap_or(0).to_le_bytes());
        elf[42..44].copy_from_slice(&32u16.to_le_bytes());
        elf[44..46].copy_from_slice(&1u16.to_le_bytes());
        elf
    }

    /// A file of a test archive: path, content, kind.
    #[derive(Debug, Clone, Copy)]
    pub enum Item<'a> {
        File(&'a str, &'a [u8]),
        Folder(&'a str),
        Link(&'a str, &'a str),
        HardLink(&'a str, &'a str),
        Fifo(&'a str),
        /// A global pax header (ignored by the rabbit).
        PaxGlobal,
        /// Written byte for byte in the header (paths tar refuses to set).
        RawFile(&'a [u8], &'a [u8]),
    }

    /// A tar of `items`, in this order.
    pub fn tar(items: &[Item<'_>]) -> anyhow::Result<Vec<u8>> {
        let mut builder = tar::Builder::new(Vec::new());
        for item in items {
            let mut header = tar::Header::new_gnu();
            header.set_mode(0o644);
            header.set_mtime(0);
            match *item {
                Item::File(path, data) => {
                    header.set_size(data.len() as u64);
                    header.set_entry_type(tar::EntryType::Regular);
                    builder.append_data(&mut header, path, data)?;
                }
                Item::Folder(path) => {
                    header.set_size(0);
                    header.set_entry_type(tar::EntryType::Directory);
                    builder.append_data(&mut header, path, std::io::empty())?;
                }
                Item::Link(path, target) | Item::HardLink(path, target) => {
                    header.set_size(0);
                    header.set_entry_type(if matches!(item, Item::Link(..)) {
                        tar::EntryType::Symlink
                    } else {
                        tar::EntryType::Link
                    });
                    builder.append_link(&mut header, path, target)?;
                }
                Item::Fifo(path) => {
                    header.set_size(0);
                    header.set_entry_type(tar::EntryType::Fifo);
                    builder.append_data(&mut header, path, std::io::empty())?;
                }
                Item::PaxGlobal => {
                    let record = b"20 comment=nabz-ok\n";
                    let mut header = tar::Header::new_ustar();
                    header.set_path("pax_global_header")?;
                    header.set_size(record.len() as u64);
                    header.set_entry_type(tar::EntryType::XGlobalHeader);
                    header.set_mode(0o644);
                    header.set_cksum();
                    builder.append(&header, record.as_slice())?;
                }
                Item::RawFile(path, data) => {
                    header.set_size(data.len() as u64);
                    header.set_entry_type(tar::EntryType::Regular);
                    let name = &mut header.as_old_mut().name;
                    name[..path.len()].copy_from_slice(path);
                    header.set_cksum();
                    builder.append(&header, data)?;
                }
            }
        }
        Ok(builder.into_inner()?)
    }

    pub fn gzip(data: &[u8]) -> anyhow::Result<Vec<u8>> {
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut gzip, data)?;
        Ok(gzip.finish()?)
    }

    /// A gzip tar of `items`, in this order.
    pub fn archive(items: &[Item<'_>]) -> anyhow::Result<Vec<u8>> {
        gzip(&tar(items)?)
    }

    /// The manifest of the example service, `nabz-rs/exemples/clignote`, at
    /// the version 1.0.0 that the tests give to its publications (whatever
    /// the version of the example).
    pub fn example_manifest() -> anyhow::Result<String> {
        let text = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../exemples/clignote/manifeste.json"),
        )?;
        let manifest: serde_json::Value = serde_json::from_str(&text)?;
        let version = manifest["version"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("no version in the manifest of the example"))?;
        Ok(text.replace(&format!("\"{version}\""), "\"1.0.0\""))
    }

    /// A publication of the example service at `version`, signed by
    /// `author`, with `extra` items after its files.
    pub fn example_version(
        author: &Author,
        version: &str,
        extra: &[Item<'_>],
    ) -> anyhow::Result<Publication> {
        let manifest = example_manifest()?.replace("\"1.0.0\"", &format!("\"{version}\""));
        let program = arm_program(6);
        let mut items = vec![
            Item::Folder("clignote/"),
            Item::File("clignote/manifeste.json", manifest.as_bytes()),
            Item::File("clignote/nabz-clignote", &program),
            Item::File("clignote/LISEZMOI", b"Clignote."),
        ];
        items.extend_from_slice(extra);
        Ok(author.publish(&format!("clignote-{version}.tar.gz"), archive(&items)?))
    }

    /// A publication of the example service (its version, 1.0.0), signed
    /// by `author`, with `extra` items after its files.
    pub fn example(author: &Author, extra: &[Item<'_>]) -> anyhow::Result<Publication> {
        example_version(author, "1.0.0", extra)
    }

    /// The paths of the applications installed from an address, in
    /// `directory`.
    pub fn paths_in(directory: &Path) -> ExternalPaths {
        ExternalPaths {
            applis: directory.join("externes"),
            keys: directory.join("cles"),
            settings: directory.join("applis-externes.conf"),
            log: directory.join("nabweb-appli.log"),
        }
    }

    #[test]
    fn reglages() {
        assert_eq!(Settings::parse(""), Settings::default());
        let both = Settings {
            install_from_address: true,
            private_addresses: true,
        };
        assert_eq!(Settings::parse(&both.render()), both);
        assert!(
            both.render()
                .contains("\ninstall_from_address=yes\nprivate_addresses=yes\n")
        );
        assert_eq!(
            Settings::parse(&Settings::default().render()),
            Settings::default()
        );
        assert_eq!(
            Settings::parse("install_from_address = yes\nprivate_addresses=YES\noui=yes\n"),
            Settings {
                install_from_address: true,
                private_addresses: false
            }
        );
        assert_eq!(
            Settings::parse("install_from_address=yes\ninstall_from_address=no\n"),
            Settings::default(),
            "the last line wins"
        );
        assert_eq!(
            Settings::read(Path::new("/nonexistent")),
            Settings::default()
        );
        for setting in Setting::ALL {
            assert_eq!(Setting::parse(setting.key()), Some(setting));
        }
        assert_eq!(Setting::parse("external"), None);
    }

    #[test]
    fn empreinte() -> anyhow::Result<()> {
        let print = Author::new(1)?.public().fingerprint();
        assert_eq!(print.len(), 16 * 4 + 15);
        assert_ne!(print, Author::new(2)?.public().fingerprint());
        // SHA-256 of 32 zero bytes.
        assert!(
            AuthorKey([0; 32])
                .fingerprint()
                .starts_with("6668 7aad f862 bd77 6c8f")
        );
        Ok(())
    }

    #[test]
    fn publication_de_l_exemple() -> anyhow::Result<()> {
        let author = Author::new(7)?;
        let checked = verify(&example(&author, &[])?)?;
        assert_eq!(checked.name.as_str(), "clignote");
        assert_eq!(checked.manifest.kind, crate::applis::Kind::Service);
        assert_eq!(checked.key, author.public());
        let paths: Vec<&str> = checked
            .files
            .iter()
            .map(|file| file.path.as_str())
            .collect();
        assert_eq!(paths, ["LISEZMOI", "manifeste.json", "nabz-clignote"]);
        assert!(checked.folders.is_empty());
        Ok(())
    }

    /// The same judgement for nabweb-rs and the tool: a name of nabz, the
    /// key kept, the key forgotten at an uninstallation.
    #[test]
    fn admission() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let nabz = directory.path().join("nabz");
        let paths = paths_in(directory.path());
        std::fs::create_dir_all(&paths.keys)?;
        let author = Author::new(7)?;
        let publication = example(&author, &[])?;
        let admitted = admit(&publication, &nabz, &paths)?;
        assert_eq!(admitted.history, KeyHistory::New);
        let name = admitted.checked.name.clone();
        // The key kept: an update; another one: refused.
        std::fs::write(paths.key(&name), author.pem())?;
        assert_eq!(
            admit(&publication, &nabz, &paths)?.history,
            KeyHistory::Kept
        );
        let impostor = example(&Author::new(8)?, &[])?;
        assert!(matches!(
            admit(&impostor, &nabz, &paths),
            Err(Refusal::KeyChanged { .. })
        ));
        // A kept key that cannot be read: refused, nothing trusted.
        std::fs::write(paths.key(&name), "not a key")?;
        assert!(matches!(
            admit(&publication, &nabz, &paths),
            Err(Refusal::KeptKey(_))
        ));
        // Forgotten: the same key, or another one (a strong warning).
        std::fs::remove_file(paths.key(&name))?;
        std::fs::write(paths.forgotten(&name), author.public().fingerprint())?;
        assert_eq!(
            admit(&publication, &nabz, &paths)?.history,
            KeyHistory::Forgotten
        );
        assert_eq!(
            admit(&impostor, &nabz, &paths)?.history,
            KeyHistory::OtherThanForgotten(author.public().fingerprint())
        );
        // A name nabz delivers.
        std::fs::create_dir_all(nabz.join("clignote"))?;
        assert_eq!(
            admit(&publication, &nabz, &paths),
            Err(Refusal::Delivered(name))
        );
        Ok(())
    }

    #[test]
    fn versions() {
        for (new, installed) in [
            ("1.0.1", "1.0.0"),
            ("1.1.0", "1.0.9"),
            ("2.0.0", "1.99.99"),
            ("1.0.10", "1.0.9"),
            ("1.0.0", "1.0.0-rc.1"),
            ("1.0.0-rc.2", "1.0.0-rc.1"),
            ("1.0.0-rc.10", "1.0.0-rc.9"),
            ("1.0.0-beta", "1.0.0-alpha"),
            ("1.0.0-alpha.beta", "1.0.0-alpha.1"),
        ] {
            assert_eq!(is_newer(new, installed), Some(true), "{new} > {installed}");
            assert_eq!(is_newer(installed, new), Some(false), "{installed} < {new}");
        }
        assert_eq!(is_newer("1.0.0", "1.0.0"), Some(false));
        assert_eq!(is_newer("1.0.0+b", "1.0.0+a"), Some(false), "build ignored");
        for (new, installed) in [
            ("1.0", "1.0.0"),
            ("1.0.0", "v1"),
            ("1.0.0.0", "1.0.0"),
            ("1.0.0-", "1.0.0"),
            ("a.b.c", "1.0.0"),
        ] {
            assert_eq!(is_newer(new, installed), None, "{new} {installed}");
        }
    }

    #[test]
    fn signatures_refusees() -> anyhow::Result<()> {
        let author = Author::new(7)?;
        let good = example(&author, &[])?;
        // Not signed, signed by another key, signature of something else.
        let unsigned = Publication {
            signature: Vec::new(),
            ..good.clone()
        };
        assert_eq!(
            verify(&unsigned),
            Err(Refusal::Signature(SignatureError::Length(0)))
        );
        let other = Author::new(8)?.publish("x.tar.gz", Vec::new());
        let badly_signed = Publication {
            signature: other.signature.clone(),
            ..good.clone()
        };
        assert_eq!(
            verify(&badly_signed),
            Err(Refusal::Signature(SignatureError::Invalid))
        );
        // No key, or not an Ed25519 one.
        let without_key = Publication {
            key: b"not a key".to_vec(),
            ..good.clone()
        };
        assert_eq!(verify(&without_key), Err(Refusal::Key(SignatureError::Pem)));
        // The archive changed after the signature.
        let mut changed = good.clone();
        if let Some(last) = changed.archive.last_mut() {
            *last ^= 1;
        }
        assert_eq!(verify(&changed), Err(Refusal::ArchiveSum));
        Ok(())
    }

    #[test]
    fn sommes() {
        let sum = "ab".repeat(32);
        assert!(parse_sums(format!("{sum}  clignote-1.0.0.tar.gz\n").as_bytes()).is_ok());
        // The longest name allowed, and one more byte.
        let longest = format!("{}.tar.gz", "a".repeat(MAX_COMPONENT - 7));
        assert!(parse_sums(format!("{sum}  {longest}\n").as_bytes()).is_ok());
        for sums in [
            String::new(),
            format!("{sum} clignote-1.0.0.tar.gz\n"),
            format!("{sum}  clignote-1.0.0.zip\n"),
            format!("{sum}  ../clignote-1.0.0.tar.gz\n"),
            format!("{sum}  .tar.gz\n"),
            format!("{sum}  a b.tar.gz\n"),
            format!("{sum}  a{longest}\n"),
            format!("{}  clignote-1.0.0.tar.gz\n", "zz".repeat(32)),
            format!("{sum}  a.tar.gz\n{sum}  b.tar.gz\n"),
        ] {
            assert_eq!(parse_sums(sums.as_bytes()), Err(Refusal::Sums), "{sums:?}");
        }
    }

    /// A publication whose manifest asks for a web page (a page, the kind
    /// of a manifest without `type`, or a service with `"web": true`) is
    /// refused: verified, admitted (nabweb-rs and the tool alike).
    #[test]
    fn pages_web_refusees() -> anyhow::Result<()> {
        let author = Author::new(7)?;
        let directory = tempfile::tempdir()?;
        let paths = paths_in(directory.path());
        let manifest = example_manifest()?;
        let service = r#""type": "service""#;
        assert!(manifest.contains(service));
        for changed in [
            manifest.replace(service, r#""type": "page""#),
            manifest.replace(&format!("{service},"), ""),
            manifest.replace(service, r#""type": "service", "web": true"#),
        ] {
            let publication = author.publish(
                "clignote-1.0.0.tar.gz",
                archive(&[
                    Item::File("clignote/manifeste.json", changed.as_bytes()),
                    Item::File("clignote/nabz-clignote", &arm_program(6)),
                ])?,
            );
            assert!(
                matches!(verify(&publication), Err(Refusal::WebPage(_))),
                "{changed}"
            );
            assert!(
                matches!(
                    admit(&publication, &directory.path().join("nabz"), &paths),
                    Err(Refusal::WebPage(_))
                ),
                "{changed}"
            );
        }
        Ok(())
    }

    /// Paths and entries an archive must not hold.
    #[test]
    fn archives_hostiles() -> anyhow::Result<()> {
        let author = Author::new(7)?;
        let refused = |extra: &[Item<'_>]| -> anyhow::Result<Refusal> {
            match verify(&example(&author, extra)?) {
                Ok(_) => anyhow::bail!("accepted"),
                Err(refusal) => Ok(refusal),
            }
        };
        let entry = |refusal: Refusal| matches!(refusal, Refusal::Entry { .. });
        assert!(entry(refused(&[Item::Link(
            "clignote/lien",
            "/etc/shadow"
        )])?));
        assert!(entry(refused(&[Item::HardLink(
            "clignote/dur",
            "/etc/shadow"
        )])?));
        assert!(entry(refused(&[Item::Fifo("clignote/tube")])?));
        for path in [
            b"clignote/../../etc/passwd".as_slice(),
            b"/etc/passwd",
            b"clignote/./x",
            b"clignote//x",
            b"clignote/.cache",
            b"clignote/a b",
            b"clignote/\xff",
        ] {
            assert!(entry(refused(&[Item::RawFile(path, b"x")])?), "{path:?}");
        }
        assert!(entry(refused(&[Item::File(
            "clignote/LISEZMOI",
            b"twice"
        )])?));
        // A file where a folder is (here, a parent of another path).
        assert!(entry(refused(&[Item::File("clignote/LISEZMOI/x", b"x")])?));
        // Outside the folder of the application.
        assert!(matches!(
            refused(&[Item::File("autre/x", b"x")])?,
            Refusal::Layout(_)
        ));
        assert!(
            verify(&example(
                &author,
                &[Item::File("clignote/share/sons/a.mp3", b"x")]
            )?)
            .is_ok()
        );
        // A global pax header (git archive writes one): ignored.
        assert!(verify(&example(&author, &[Item::PaxGlobal])?).is_ok());
        Ok(())
    }

    /// The limits, at their bounds: entries, depth, length of a name.
    #[test]
    fn limites_des_archives() -> anyhow::Result<()> {
        let author = Author::new(7)?;
        // The example has 4 entries.
        let names: Vec<String> = (0..MAX_ENTRIES - 3)
            .map(|n| format!("clignote/f{n}"))
            .collect();
        let files = |count: usize| -> Vec<Item<'_>> {
            names[..count]
                .iter()
                .map(|name| Item::File(name, b""))
                .collect()
        };
        assert!(verify(&example(&author, &files(MAX_ENTRIES - 4))?).is_ok());
        assert!(matches!(
            verify(&example(&author, &files(MAX_ENTRIES - 3))?),
            Err(Refusal::Archive(_))
        ));
        // 8 deep (the folder of the application included), then 9.
        let deep = |levels: usize| format!("clignote/{}x", "d/".repeat(levels - 2));
        let eight = deep(MAX_DEPTH);
        let nine = deep(MAX_DEPTH + 1);
        assert!(verify(&example(&author, &[Item::File(&eight, b"x")])?).is_ok());
        assert!(matches!(
            verify(&example(&author, &[Item::File(&nine, b"x")])?),
            Err(Refusal::Entry { .. })
        ));
        // A component of 100 bytes, then 101.
        let long = format!("clignote/{}", "c".repeat(MAX_COMPONENT));
        let longer = format!("clignote/{}", "c".repeat(MAX_COMPONENT + 1));
        assert!(verify(&example(&author, &[Item::File(&long, b"x")])?).is_ok());
        assert!(matches!(
            verify(&example(&author, &[Item::File(&longer, b"x")])?),
            Err(Refusal::Entry { .. })
        ));
        Ok(())
    }

    #[test]
    fn contenus_refuses() -> anyhow::Result<()> {
        let author = Author::new(7)?;
        let manifest = example_manifest()?;
        let program = arm_program(6);
        let publish =
            |name: &str, items: &[Item<'_>]| -> anyhow::Result<Result<Checked, Refusal>> {
                Ok(verify(&author.publish(name, archive(items)?)))
            };
        let name = "clignote-1.0.0.tar.gz";
        // No manifest, an invalid one, no program, an x86 one, an ARMv7
        // one.
        let without_manifest = publish(name, &[Item::File("clignote/nabz-clignote", &program)])?;
        assert!(matches!(without_manifest, Err(Refusal::Manifest(_))));
        let invalid = publish(
            name,
            &[
                Item::File("clignote/manifeste.json", b"{\"type\": \"service\"}"),
                Item::File("clignote/nabz-clignote", &program),
            ],
        )?;
        assert!(matches!(invalid, Err(Refusal::Manifest(_))));
        let without_program = publish(
            name,
            &[Item::File("clignote/manifeste.json", manifest.as_bytes())],
        )?;
        assert_eq!(
            without_program,
            Err(Refusal::Program("nabz-clignote".to_owned()))
        );
        let mut x86 = program.clone();
        x86[4] = 2; // 64-bit
        x86[18..20].copy_from_slice(&62u16.to_le_bytes());
        let with = |binary: &[u8]| -> anyhow::Result<Result<Checked, Refusal>> {
            publish(
                name,
                &[
                    Item::File("clignote/manifeste.json", manifest.as_bytes()),
                    Item::File("clignote/nabz-clignote", binary),
                ],
            )
        };
        assert!(matches!(with(&x86)?, Err(Refusal::NotArm(_))));
        assert!(matches!(with(&arm_program(10))?, Err(Refusal::NotArm(_))));
        assert!(matches!(
            with(b"#!/bin/sh\necho\n")?,
            Err(Refusal::NotArm(_))
        ));
        assert!(with(&program)?.is_ok());
        // A name that is not valid, or that the archive does not match.
        let renamed = manifest.replace("clignote", "Clignote");
        let invalid_name = publish(
            "Clignote-1.0.0.tar.gz",
            &[Item::File("Clignote/manifeste.json", renamed.as_bytes())],
        )?;
        assert!(matches!(invalid_name, Err(Refusal::Layout(_))));
        let other_version = publish(
            "clignote-9.9.9.tar.gz",
            &[
                Item::File("clignote/manifeste.json", manifest.as_bytes()),
                Item::File("clignote/nabz-clignote", &program),
            ],
        )?;
        assert!(matches!(other_version, Err(Refusal::ArchiveName { .. })));
        // Not a gzip, and a gzip bomb.
        let not_gzip = author.publish(name, b"not a gzip".to_vec());
        assert!(matches!(verify(&not_gzip), Err(Refusal::Archive(_))));
        // Zeros: the end of an empty tar, the rest never unpacked.
        let zeros = vec![0u8; MAX_UNPACKED + 1024];
        let compressed = |data: &[u8]| -> anyhow::Result<Vec<u8>> {
            let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
            std::io::Write::write_all(&mut gzip, data)?;
            Ok(gzip.finish()?)
        };
        assert_eq!(
            verify(&author.publish(name, compressed(&zeros)?)),
            Err(Refusal::Layout("empty".to_owned()))
        );
        // A pax header that tar would read whole, beyond the limit: the
        // unpacking stops there.
        let mut pax = tar::Header::new_ustar();
        pax.set_path("PaxHeaders/x")?;
        pax.set_size(zeros.len() as u64);
        pax.set_entry_type(tar::EntryType::XHeader);
        pax.set_cksum();
        let mut bomb_tar = pax.as_bytes().to_vec();
        bomb_tar.extend_from_slice(&zeros);
        let bomb = author.publish(name, compressed(&bomb_tar)?);
        assert!(bomb.archive.len() < MAX_ARCHIVE);
        assert_eq!(verify(&bomb), Err(Refusal::TooLarge(MAX_UNPACKED)));
        // A file announcing more than the limit.
        let big = vec![0u8; MAX_UNPACKED + 1];
        let announced = author.publish(name, archive(&[Item::File("clignote/gros", &big)])?);
        assert_eq!(verify(&announced), Err(Refusal::TooLarge(MAX_UNPACKED)));
        // An archive of the largest size read (then judged by its sum),
        // and one byte more.
        let largest = Publication {
            archive: vec![0; MAX_ARCHIVE],
            ..author.publish(name, Vec::new())
        };
        assert_eq!(verify(&largest), Err(Refusal::ArchiveSum));
        let large = Publication {
            archive: vec![0; MAX_ARCHIVE + 1],
            ..author.publish(name, Vec::new())
        };
        assert_eq!(verify(&large), Err(Refusal::TooLarge(MAX_ARCHIVE)));
        Ok(())
    }

    /// An archive in two gzip members (`cat a.gz b.gz`) is read whole: the
    /// second member is not dropped in silence.
    #[test]
    fn archive_en_plusieurs_membres() -> anyhow::Result<()> {
        let author = Author::new(7)?;
        let manifest = example_manifest()?;
        let program = arm_program(6);
        let tar = tar(&[
            Item::Folder("clignote/"),
            Item::File("clignote/manifeste.json", manifest.as_bytes()),
            Item::File("clignote/nabz-clignote", &program),
        ])?;
        let (first, second) = tar.split_at(512);
        let mut members = gzip(first)?;
        members.extend_from_slice(&gzip(second)?);
        let checked = verify(&author.publish("clignote-1.0.0.tar.gz", members))?;
        assert_eq!(checked.files.len(), 2);
        Ok(())
    }

    #[test]
    fn programmes_elf() {
        assert_eq!(arm_elf(&arm_program(6)), Ok(()));
        // ARMv6KZ (the Pi Zero), ARMv6K, earlier ones: accepted; v6T2, v7,
        // v8, Cortex-M: refused.
        for arch in [0, 1, 5, 7, 9] {
            assert_eq!(arm_elf(&arm_program(arch)), Ok(()), "{arch}");
        }
        for arch in [8, 10, 11, 12, 13, 14, 20] {
            assert!(arm_elf(&arm_program(arch)).is_err(), "{arch}");
        }
        // Without attributes (headers only): refused (an ARMv7 program
        // without them would pass).
        let mut header_only = arm_program(6);
        header_only.truncate(ELF_HEADER);
        header_only[32..36].copy_from_slice(&0u32.to_le_bytes());
        header_only[48..50].copy_from_slice(&0u16.to_le_bytes());
        assert!(arm_elf(&header_only).is_err());
        // Static and soft float (the flag, or none, as older toolchains
        // write), ARMv4T and ARMv6: accepted; soft float and dynamic:
        // refused as dynamic.
        let soft_float = |mut elf: Vec<u8>, flag: u32| {
            let flags = (EF_ARM_EABI_VERSION_5 << 24) | flag;
            elf[36..40].copy_from_slice(&flags.to_le_bytes());
            elf
        };
        for flag in [EF_ARM_ABI_FLOAT_SOFT, 0] {
            for arch in [2, 6] {
                assert_eq!(arm_elf(&soft_float(arm_program(arch), flag)), Ok(()));
            }
            assert_eq!(
                arm_elf(&soft_float(with_program_header(PT_INTERP), flag)),
                Err("a dynamic program: static (musl) expected")
            );
            assert!(arm_elf(&soft_float(arm_program(10), flag)).is_err());
        }
        // Old EABI, not an executable, big endian.
        let mut old_abi = arm_program(6);
        old_abi[39] = 4;
        assert!(arm_elf(&old_abi).is_err());
        let mut object = arm_program(6);
        object[16] = 1;
        assert!(arm_elf(&object).is_err());
        let mut big_endian = arm_program(6);
        big_endian[5] = 2;
        assert!(arm_elf(&big_endian).is_err());
        assert!(arm_elf(b"\x7fELF").is_err());
        assert!(arm_elf(&[]).is_err());
        // Dynamic (PT_INTERP): refused; another program header: accepted.
        assert_eq!(
            arm_elf(&with_program_header(PT_INTERP)),
            Err("a dynamic program: static (musl) expected")
        );
        assert_eq!(arm_elf(&with_program_header(1)), Ok(()));
        // Headers pointing out of the file, or at the end of the address
        // space: refused, no panic, no overflow.
        for offset in [u32::MAX, u32::MAX - 8, u32::MAX - 39] {
            let mut broken = arm_program(6);
            broken[32..36].copy_from_slice(&offset.to_le_bytes());
            assert!(arm_elf(&broken).is_err(), "e_shoff {offset}");
            let mut broken = with_program_header(1);
            broken[28..32].copy_from_slice(&offset.to_le_bytes());
            assert!(arm_elf(&broken).is_err(), "e_phoff {offset}");
        }
        let mut huge = arm_program(6);
        huge[48..50].copy_from_slice(&u16::MAX.to_le_bytes());
        assert_eq!(arm_elf(&huge), Ok(()), "the attributes still found");
        let mut short_entries = arm_program(6);
        short_entries[46..48].copy_from_slice(&8u16.to_le_bytes());
        assert!(arm_elf(&short_entries).is_err());
        // A LEB128 too long to be a number.
        assert_eq!(uleb128(&[0xff; 12]), None);
        assert_eq!(uleb128(&[0x80, 0x01, 9]), Some((128, [9].as_slice())));
    }

    #[test]
    fn entree_de_l_outil() -> anyhow::Result<()> {
        let author = Author::new(7)?;
        let publication = example(&author, &[])?;
        let source = "https://potager.example/clignote/";
        let bytes = encode(source, publication.clone()).concat();
        let (read_source, read) = decode(&mut bytes.as_slice())?;
        assert_eq!((read_source.as_str(), &read), (source, &publication));
        // Truncated, longer, or a length beyond the limit.
        assert!(decode(&mut &bytes[..bytes.len() - 1]).is_err());
        let mut longer = bytes.clone();
        longer.push(b'x');
        assert!(decode(&mut longer.as_slice()).is_err());
        assert!(decode(&mut "501\n".as_bytes()).is_err());
        assert!(decode(&mut "-1\n".as_bytes()).is_err());
        // Nine digits are read (then the part is too large), ten are not.
        let nine = decode(&mut "999999999\n".as_bytes());
        assert!(nine.is_err_and(|error| error.to_string() == "part too large"));
        let ten = decode(&mut "1000000000\n".as_bytes());
        assert!(ten.is_err_and(|error| error.to_string() == "length of a part"));
        // The archive, exactly at its limit: read.
        let at_limit = Publication {
            archive: vec![0; MAX_ARCHIVE],
            ..publication.clone()
        };
        let bytes = encode(source, at_limit).concat();
        assert_eq!(decode(&mut bytes.as_slice())?.1.archive.len(), MAX_ARCHIVE);
        Ok(())
    }
}
