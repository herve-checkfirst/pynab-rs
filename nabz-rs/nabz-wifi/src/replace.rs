//! A file rewritten in place, for the hand-over (`wpa`, `dietpi`), in two
//! steps: [`prepare`] reads it and makes the new content, changing
//! nothing, so that every file is read before anything is forgotten; then
//! [`Replacement::commit`] writes the new content beside it, synced, and
//! renames it over it, so that a cut leaves the old file or the new one,
//! never half of one. Worked on as bytes: a file edited on another computer
//! may be neither UTF-8 nor ended by `\n` alone.
//!
//! The owner and the mode of the old file are kept when the file system
//! allows it. On FAT (`/boot`), they mean nothing and changing them may
//! fail: the new file then stays as it was created, root's and `0600`,
//! which is never wider than before.

use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, fchown};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// Never follow a symbolic link: the hand-over runs as root.
fn no_follow() -> i32 {
    rustix::fs::OFlags::NOFOLLOW.bits() as i32
}

/// The new content, written beside `path` before taking its place.
fn beside(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".nabz-new");
    PathBuf::from(name)
}

/// A file read, and its new content, not yet written.
#[derive(Debug)]
pub struct Replacement {
    path: PathBuf,
    content: Vec<u8>,
    metadata: std::fs::Metadata,
}

/// Reads `path` and what `edit` makes of it, changing nothing: `None` if
/// `path` does not exist or `edit` leaves it as it is (`None` too). A
/// symbolic link is refused.
pub fn prepare(
    path: &Path,
    edit: impl FnOnce(&[u8]) -> Option<Vec<u8>>,
) -> Result<Option<Replacement>> {
    let shown = path.display();
    let mut file = match OpenOptions::new()
        .read(true)
        .custom_flags(no_follow())
        .open(path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("opening {shown}")),
    };
    let metadata = file
        .metadata()
        .with_context(|| format!("reading {shown}"))?;
    let mut content = Vec::new();
    file.read_to_end(&mut content)
        .with_context(|| format!("reading {shown}"))?;
    Ok(edit(&content).map(|content| Replacement {
        path: path.to_owned(),
        content,
        metadata,
    }))
}

impl Replacement {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The new content in place of the old one.
    pub fn commit(self) -> Result<()> {
        let new = beside(&self.path);
        // Left by a cut during an earlier hand-over: never followed.
        match std::fs::remove_file(&new) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                return Err(error).with_context(|| format!("removing {}", new.display()));
            }
            _ => {}
        }
        let written = write_new(&new, &self.content, &self.metadata);
        if written.is_err() {
            let _ = std::fs::remove_file(&new);
        }
        written?;
        std::fs::rename(&new, &self.path)
            .with_context(|| format!("replacing {}", self.path.display()))?;
        if let Some(folder) = self.path.parent() {
            File::open(folder)
                .and_then(|folder| folder.sync_all())
                .with_context(|| format!("syncing {}", folder.display()))?;
        }
        Ok(())
    }
}

/// [`prepare`] then [`Replacement::commit`] (tests): `false` if nothing
/// was to change.
#[cfg(test)]
pub fn replace(path: &Path, edit: impl FnOnce(&[u8]) -> Option<Vec<u8>>) -> Result<bool> {
    match prepare(path, edit)? {
        Some(replacement) => replacement.commit().map(|()| true),
        None => Ok(false),
    }
}

/// `new`, created (never an existing file) with `content`, then given the
/// owner and the mode of `metadata` if the file system allows it; synced.
fn write_new(new: &Path, content: &[u8], metadata: &std::fs::Metadata) -> Result<()> {
    let shown = new.display();
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(no_follow())
        .open(new)
        .with_context(|| format!("creating {shown}"))?;
    keep_owner_and_mode(&file, new, metadata.uid(), metadata.gid(), metadata.mode());
    file.write_all(content)
        .and_then(|()| file.sync_all())
        .with_context(|| format!("writing {shown}"))
}

/// The owner and the mode given to `file`, or a warning: on FAT they fail,
/// and the file keeps its creation's (root's, `0600`).
fn keep_owner_and_mode(file: &File, path: &Path, uid: u32, gid: u32, mode: u32) {
    if let Err(error) = fchown(file, Some(uid), Some(gid)) {
        tracing::warn!(file = %path.display(), "owner not kept ({error}): the new file stays root's");
    }
    if let Err(error) = file.set_permissions(std::fs::Permissions::from_mode(mode & 0o7777)) {
        tracing::warn!(file = %path.display(), "mode not kept ({error}): the new file stays 0600");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn upper(content: &[u8]) -> Option<Vec<u8>> {
        (content != content.to_ascii_uppercase()).then(|| content.to_ascii_uppercase())
    }

    #[test]
    fn in_place_with_its_mode() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("file.conf");
        assert!(!replace(&path, upper)?, "absent: nothing to do");

        std::fs::write(&path, b"abc\r\n\xff\n")?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640))?;
        // Left by a cut: replaced, never followed.
        let elsewhere = directory.path().join("elsewhere");
        std::os::unix::fs::symlink(&elsewhere, beside(&path))?;
        assert!(replace(&path, upper)?);
        assert_eq!(std::fs::read(&path)?, b"ABC\r\n\xff\n");
        assert_eq!(std::fs::metadata(&path)?.mode() & 0o7777, 0o640);
        assert!(!beside(&path).exists() && !elsewhere.exists());
        assert!(!replace(&path, upper)?, "nothing more to change");

        // Prepared: nothing written until the commit.
        std::fs::write(&path, b"abc")?;
        let prepared = prepare(&path, upper)?.context("a change")?;
        assert_eq!(std::fs::read(&path)?, b"abc");
        prepared.commit()?;
        assert_eq!(std::fs::read(&path)?, b"ABC");

        let link = directory.path().join("link.conf");
        std::os::unix::fs::symlink(&path, &link)?;
        assert!(replace(&link, upper).is_err(), "a symbolic link is refused");
        Ok(())
    }

    /// As on FAT: an owner or a mode that cannot be given is only a
    /// warning, and the file keeps its own.
    #[test]
    fn owner_and_mode_refused() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("file");
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)?;
        let unknown = u32::MAX - 1;
        keep_owner_and_mode(&file, &path, unknown, unknown, 0o600);
        assert_eq!(std::fs::metadata(&path)?.mode() & 0o7777, 0o600);
        Ok(())
    }
}
