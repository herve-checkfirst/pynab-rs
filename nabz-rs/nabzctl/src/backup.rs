//! `nabzctl backup FILE`: the database, the folders written by the
//! services and the settings of the rabbit in one archive (see
//! [`crate::archive`]), while the services run. The archive holds secrets
//! (key and password of the interface, tokens of Telegram, Mastodon and
//! MQTT in the database, Wi-Fi password, key of the warren): written in mode 0600, beside
//! `FILE` under a temporary name, then renamed: never an archive half
//! written under its name, and an existing file is never replaced.
//!
//! The folder of `FILE` and every folder above it must be root's (or
//! shared but sticky, as /tmp): another user could otherwise swap the
//! private folder of the dump for a link while root writes there. What a
//! killed backup left there (`.nabzctl-*`) is removed by the next one.
//!
//! `nabzctl backup -`: the same archive on the standard output, never on
//! a terminal (the download of the System page of the web interface, by
//! sudo: its rule names exactly this command). Only the dump of the
//! database goes to the disk, in a private folder of [`STREAM_FOLDER`],
//! removed at the end, also when the reader goes away (the write fails:
//! Rust programs ignore SIGPIPE). Nothing is written to the standard
//! output before the dump is done: a failure before (lock, space,
//! database) leaves it empty.
//!
//! Once the lock is taken, Ctrl+C, SIGTERM (the web interface stops the
//! download) and SIGHUP do not kill nabzctl: the backup stops at its next
//! write, or at once during the dump (pg_dump stopped), and its temporary
//! files are removed. Only SIGKILL (or a power failure) leaves them: the
//! next backup removes them.
//!
//! Both take the lock of nabz-upgrade: one backup at a time, and none
//! during an upgrade or a restoration.

use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail, ensure};

use crate::archive::{self, Entry, Hashing, Manifest, SETTINGS, Version};
use crate::database;
use crate::files;
use crate::system::{self, System};

/// Room kept free beyond the archive (as installer-paquet.sh).
pub const MARGIN: u64 = 64 << 20;
/// The names that nabzctl gives to what it writes beside an archive.
const LEFTOVERS: &str = ".nabzctl-";
/// Where `backup -` keeps the dump while the archive goes out: root's
/// alone, on the disk (/tmp is in memory on DietPi).
pub const STREAM_FOLDER: &str = "/var/backups";

/// What a backup holds.
#[derive(Debug)]
pub struct Summary {
    /// Where the archive was written: its folder without links (`-`: the
    /// standard output).
    pub path: PathBuf,
    pub manifest: Manifest,
    /// The size of the archive.
    pub size: u64,
    /// What was not saved, and why (links…).
    pub skipped: Vec<String>,
    /// What an interrupted backup had left, removed.
    pub removed: Vec<String>,
}

/// Writes the backup to `output`, which must not exist. Its folder is
/// resolved first (links followed once), then checked, then used alone: a
/// link swapped meanwhile changes nothing.
pub fn backup(system: &System, output: &Path) -> Result<Summary> {
    system.require_root()?;
    let name = output
        .file_name()
        .with_context(|| format!("{}: not the name of a file", output.display()))?;
    let folder = match output.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let folder = folder
        .canonicalize()
        .with_context(|| format!("{}: no such folder", folder.display()))?;
    let output = &folder.join(name);
    ensure!(
        std::fs::symlink_metadata(output).is_err(),
        "{} already exists: give another name",
        output.display()
    );
    let _lock = crate::system::upgrade_lock(system)?;
    // From here on, a signal stops the backup cleanly (see the module).
    let interrupted = system::catch_signals()?;
    let dumped = dump(system, &folder, &interrupted)?;
    // The archive beside the dump, in the same folder: room for both.
    let mut need = dumped.size.saturating_add(MARGIN);
    for written in archive::saved_folders() {
        files::walk(&dumped.data_dir.join(written.path), &mut |found| {
            need = need.saturating_add(found.size);
            Ok(())
        })?;
    }
    check_space(system, &folder, need)?;

    let temporary = tempfile::Builder::new()
        .prefix(LEFTOVERS)
        .suffix(".partial")
        .tempfile_in(&folder)?;
    let mut writer = Writer::new(Interruptible {
        inner: BufWriter::new(temporary.as_file().try_clone()?),
        interrupted: &interrupted,
        count: 0,
    });
    let (manifest, skipped) = write_archive(system, &dumped, &mut writer)?;
    let file = writer
        .finish()?
        .inner
        .into_inner()
        .map_err(|error| error.into_error())?;
    file.sync_all()?;
    let size = temporary.as_file().metadata()?.len();
    temporary
        .persist_noclobber(output)
        .map_err(|error| error.error)
        .with_context(|| format!("renaming to {}", output.display()))?;
    files::sync_folder(&folder)?;
    Ok(Summary {
        path: output.clone(),
        manifest,
        size,
        skipped,
        removed: dumped.removed,
    })
}

/// `backup -`: the archive written to `output` (the standard output), the
/// dump kept meanwhile in [`STREAM_FOLDER`].
pub fn backup_to(system: &System, output: impl Write) -> Result<Summary> {
    system.require_root()?;
    let _lock = crate::system::upgrade_lock(system)?;
    let folder = system.path(STREAM_FOLDER);
    std::fs::create_dir_all(&folder).with_context(|| format!("creating {}", folder.display()))?;
    // From here on, a signal stops the backup cleanly (see the module).
    let interrupted = system::catch_signals()?;
    let dumped = dump(system, &folder, &interrupted)?;
    let mut writer = Writer::new(Interruptible {
        inner: output,
        interrupted: &interrupted,
        count: 0,
    });
    let (manifest, skipped) =
        write_archive(system, &dumped, &mut writer).context("writing the archive")?;
    let counted = writer.finish().context("writing the archive")?;
    Ok(Summary {
        path: PathBuf::from("-"),
        manifest,
        size: counted.count,
        skipped,
        removed: dumped.removed,
    })
}

/// The dump of the database, in a private folder that goes with it.
struct Dumped {
    /// Removed when dropped, the dump inside.
    _work: tempfile::TempDir,
    dump: PathBuf,
    size: u64,
    version: String,
    data_dir: PathBuf,
    removed: Vec<String>,
}

/// Checks `folder` and the written folders, removes the leftovers of an
/// interrupted backup, then dumps the database in a private folder of
/// `folder`, once there is room for it (the size of the database, more
/// than its dump in SQL, and [`MARGIN`]).
fn dump(system: &System, folder: &Path, interrupted: &AtomicBool) -> Result<Dumped> {
    check_folder(system, folder)?;
    let version = archive::installed_version(system)
        .filter(|version| Version::parse(version).is_some())
        .context("the version of nabz installed is unknown (/opt/nabz/VERSION)")?;
    let removed = files::remove_leftovers(system, folder, LEFTOVERS)?;
    let data_dir = system.path(&system.settings.data_dir);
    for written in archive::saved_folders() {
        let path = data_dir.join(written.path);
        if path.exists() {
            files::check_parents(system, &data_dir, &path, false)?;
        }
    }
    let database_size = database::size(system)?;
    check_space(system, folder, database_size.saturating_add(MARGIN))?;
    let work = tempfile::Builder::new()
        .prefix(LEFTOVERS)
        .tempdir_in(folder)
        .with_context(|| format!("creating a temporary folder in {}", folder.display()))?;
    let dump = work.path().join("pynab.sql");
    let dump_file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&dump)
        .with_context(|| format!("creating {}", dump.display()))?;
    database::dump(system, dump_file, interrupted)?;
    let size = std::fs::metadata(&dump)?.len();
    Ok(Dumped {
        _work: work,
        dump,
        size,
        version,
        data_dir,
        removed,
    })
}

/// At least `need` bytes free in `folder`, or an error that says so.
fn check_space(system: &System, folder: &Path, need: u64) -> Result<()> {
    let free = (system.free_space)(folder)?;
    if free < need {
        bail!(
            "not enough free space in {}: {} MiB needed, {} MiB free",
            folder.display(),
            need >> 20,
            free >> 20
        );
    }
    Ok(())
}

/// The archive: the dump, the written folders, the settings, then the
/// manifest; and what was skipped (links…).
fn write_archive<W: Write>(
    system: &System,
    dumped: &Dumped,
    writer: &mut Writer<W>,
) -> Result<(Manifest, Vec<String>)> {
    let mut entries = Vec::new();
    let mut skipped = Vec::new();
    let opened = File::open(&dumped.dump)?;
    entries.push(writer.append(archive::DATABASE, dumped.size, 0o600, opened)?);
    let mut directories = Vec::new();
    for written in archive::saved_folders() {
        let path = dumped.data_dir.join(written.path);
        if !path.is_dir() {
            continue;
        }
        let prefix = written.archived();
        directories.push(prefix.clone());
        let skipped_here = files::walk(&path, &mut |found| {
            let name = format!("{prefix}/{}", found.relative.display());
            entries.push(writer.append(&name, found.size, found.mode, found.file)?);
            Ok(())
        })?;
        skipped.extend(
            skipped_here
                .into_iter()
                .map(|reason| format!("{prefix}/{reason}")),
        );
    }
    for setting in &SETTINGS {
        let path = setting.path_on(system);
        let parent = path.parent().context("settings file without folder")?;
        if !parent.exists() {
            continue;
        }
        files::check_parents(system, parent, &path, false)?;
        if let Some((file, size)) = files::open_setting(&path)? {
            entries.push(writer.append(&setting.archived(), size, setting.mode, file)?);
        }
    }
    let manifest = Manifest {
        format: archive::FORMAT.to_owned(),
        format_version: archive::FORMAT_VERSION,
        nabz_version: dumped.version.clone(),
        created: jiff::Timestamp::now()
            .strftime("%Y-%m-%dT%H:%M:%SZ")
            .to_string(),
        directories,
        files: entries,
    };
    let text = serde_json::to_vec_pretty(&manifest)?;
    writer.append(archive::MANIFEST, text.len() as u64, 0o600, &text[..])?;
    Ok((manifest, skipped))
}

/// `folder` (without links) and every folder above it: owned by root (or
/// the user of a dry run), and writable by root alone or sticky (/tmp).
fn check_folder(system: &System, folder: &Path) -> Result<()> {
    for ancestor in folder.ancestors() {
        let metadata = std::fs::symlink_metadata(ancestor)?;
        let owned = metadata.uid() == 0 || metadata.uid() == system.superuser();
        let closed = metadata.mode() & 0o022 == 0 || metadata.mode() & 0o1000 != 0;
        ensure!(
            metadata.is_dir() && owned && closed,
            "{}: another user than root can change it: write the backup in a folder of root (/root, /var/backups)",
            ancestor.display()
        );
    }
    Ok(())
}

/// What goes through to `inner`, counted (the size of an archive sent
/// away); every write fails once `interrupted` is set (a signal).
struct Interruptible<'a, W> {
    inner: W,
    interrupted: &'a AtomicBool,
    count: u64,
}

impl<W: Write> Write for Interruptible<'_, W> {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        // Not ErrorKind::Interrupted: write_all would try again.
        if self.interrupted.load(Ordering::SeqCst) {
            return Err(std::io::Error::other("interrupted"));
        }
        let written = self.inner.write(buffer)?;
        self.count += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// The archive being written: tar in gzip.
struct Writer<W: Write> {
    builder: tar::Builder<flate2::write::GzEncoder<W>>,
    mtime: u64,
}

impl<W: Write> Writer<W> {
    fn new(output: W) -> Writer<W> {
        let gzip = flate2::write::GzEncoder::new(output, flate2::Compression::default());
        let mtime = jiff::Timestamp::now().as_second().try_into().unwrap_or(0);
        Writer {
            builder: tar::Builder::new(gzip),
            mtime,
        }
    }

    /// Adds the `size` bytes of `content` at `path`, with the permissions
    /// `mode` (`rwx` bits, at most 0755); an error if the file changed size
    /// meanwhile (the archive is then dropped).
    fn append(
        &mut self,
        path: &str,
        size: u64,
        mode: u32,
        mut content: impl Read,
    ) -> Result<Entry> {
        let mut header = tar::Header::new_gnu();
        header.set_size(size);
        header.set_mode(mode & 0o755);
        header.set_mtime(self.mtime);
        header.set_entry_type(tar::EntryType::Regular);
        let mut hashing = Hashing::new((&mut content).take(size));
        self.builder
            .append_data(&mut header, path, &mut hashing)
            .with_context(|| format!("adding {path}"))?;
        let read = hashing.size;
        let sha256 = hashing.sha256();
        let mut more = [0u8; 1];
        ensure!(
            read == size && content.read(&mut more)? == 0,
            "{path}: changed while being saved, try again"
        );
        Ok(Entry {
            path: path.to_owned(),
            size,
            sha256,
        })
    }

    /// The end of the archive; what it was written to, flushed.
    fn finish(self) -> Result<W> {
        let gzip = self.builder.into_inner()?;
        let mut output = gzip.finish()?;
        output.flush()?;
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A file that grows while it is saved is noticed.
    #[test]
    fn fichier_qui_grossit() -> Result<()> {
        let folder = crate::system::test_folder()?;
        let mut writer = Writer::new(File::create(folder.path().join("a.tar.gz"))?);
        assert!(writer.append("x", 3, 0o644, &b"abc"[..]).is_ok());
        let error = writer
            .append("y", 3, 0o644, &b"abcd"[..])
            .err()
            .map(|e| e.to_string());
        assert!(error.is_some_and(|error| error.contains("changed while being saved")));
        let error = writer
            .append("z", 3, 0o644, &b"ab"[..])
            .err()
            .map(|e| e.to_string());
        assert!(error.is_some_and(|error| error.contains("changed while being saved")));
        Ok(())
    }

    /// The archive sent away is counted as it goes.
    #[test]
    fn archive_comptee() -> Result<()> {
        let interrupted = AtomicBool::new(false);
        let mut writer = Writer::new(Interruptible {
            inner: Vec::new(),
            interrupted: &interrupted,
            count: 0,
        });
        writer.append("x", 3, 0o644, &b"abc"[..])?;
        let counted = writer.finish()?;
        assert_eq!(counted.count, counted.inner.len() as u64);
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(&counted.inner[..]));
        let mut names = Vec::new();
        for entry in archive.entries()? {
            names.push(entry?.path()?.display().to_string());
        }
        assert_eq!(names, ["x"]);
        Ok(())
    }

    /// The flag set (a signal), the next write fails: the archive stops.
    #[test]
    fn archive_interrompue() {
        let interrupted = AtomicBool::new(false);
        let mut writer = Interruptible {
            inner: Vec::new(),
            interrupted: &interrupted,
            count: 0,
        };
        assert!(writer.write_all(b"abc").is_ok());
        interrupted.store(true, Ordering::SeqCst);
        assert!(writer.write_all(b"def").is_err());
        assert_eq!(writer.inner, b"abc");
    }

    /// A folder writable by others is refused, unless sticky.
    #[test]
    fn dossier_de_la_sauvegarde() -> Result<()> {
        let folder = crate::system::test_folder()?;
        let system = System::dry_run(folder.path());
        let open = folder.path().join("ouvert");
        std::fs::create_dir(&open)?;
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o777))?;
        assert!(check_folder(&system, &open).is_err());
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o1777))?;
        check_folder(&system, &open)?;
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o755))?;
        check_folder(&system, &open)?;
        // A link checked as itself: refused (backup resolves it first).
        let link = folder.path().join("lien");
        std::os::unix::fs::symlink(&open, &link)?;
        assert!(check_folder(&system, &link).is_err());
        Ok(())
    }
}
