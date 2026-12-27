//! Files read and written as root in folders that services can change.
//!
//! The written folders belong to nabweb or nabz: one of them could put a
//! link there to make root read another file (`/etc/shadow` into a backup,
//! then into a folder of nabweb at the restoration). Their files are opened
//! one folder after the other (`openat`), each name looked at first
//! without following it (`statat`), then opened without following a link
//! (`O_NOFOLLOW`) and checked to be the same file: a link, a device, a
//! pipe, a socket or a file with several names (hard link) is skipped and
//! reported. The folders above them, and those of the settings files, must
//! belong to root and be writable by root only ([`check_parents`]).
//!
//! A restoration writes each folder or file beside its place
//! (`<name>.nabzctl-new`, root's alone while it is written), then swaps it
//! with the one in place, kept as `<name>.nabzctl-old` until the end
//! ([`Swap`]): never a folder half written in place, and the old one comes
//! back if anything fails. What is removed is first renamed
//! `<name>.nabzctl-discard`: a removal cut half way never leaves a half
//! folder under a name that means something.

use std::ffi::OsStr;
use std::fs::File;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use rustix::fd::OwnedFd;
use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags};

use crate::system::{System, root_alone};

/// Deepest folder walked in a written folder, and restored in one.
pub const MAX_DEPTH: usize = 16;

/// A regular file found in a written folder, opened.
pub struct Found {
    /// Its path in the written folder.
    pub relative: PathBuf,
    pub file: File,
    pub size: u64,
    /// Its permissions (`rwx` bits).
    pub mode: u32,
}

/// Walks the written folder `folder` (absent: nothing), the names in
/// order, and hands every regular file to `visit`; returns what was
/// skipped, and why.
pub fn walk(folder: &Path, visit: &mut dyn FnMut(Found) -> Result<()>) -> Result<Vec<String>> {
    let mut skipped = Vec::new();
    let opened = rustix::fs::open(
        folder,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    );
    match opened {
        Ok(directory) => walk_in(&directory, Path::new(""), 0, visit, &mut skipped)?,
        Err(rustix::io::Errno::NOENT) => {}
        Err(error) => bail!("{}: not a folder ({error})", folder.display()),
    }
    Ok(skipped)
}

fn walk_in(
    directory: &OwnedFd,
    relative: &Path,
    depth: usize,
    visit: &mut dyn FnMut(Found) -> Result<()>,
    skipped: &mut Vec<String>,
) -> Result<()> {
    let mut names = Vec::new();
    for entry in Dir::read_from(directory).context("reading a folder")? {
        let entry = entry.context("reading a folder")?;
        let name = entry.file_name().to_owned();
        if name.as_bytes() != b"." && name.as_bytes() != b".." {
            names.push(name);
        }
    }
    names.sort();
    for name in names {
        let path = relative.join(OsStr::from_bytes(name.as_bytes()));
        let shown = path.display().to_string();
        if std::str::from_utf8(name.as_bytes()).is_err() {
            skipped.push(format!("{shown} (name not in UTF-8)"));
            continue;
        }
        let stat = match rustix::fs::statat(directory, name.as_c_str(), AtFlags::SYMLINK_NOFOLLOW) {
            Ok(stat) => stat,
            // Removed meanwhile: as if never there.
            Err(rustix::io::Errno::NOENT) => continue,
            Err(error) => bail!("{shown}: {error}"),
        };
        let reason = match FileType::from_raw_mode(stat.st_mode) {
            FileType::Directory if depth >= MAX_DEPTH => format!("deeper than {MAX_DEPTH}"),
            FileType::Directory | FileType::RegularFile => {
                let directory_wanted = FileType::from_raw_mode(stat.st_mode) == FileType::Directory;
                let mut flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
                flags |= if directory_wanted {
                    OFlags::DIRECTORY
                } else {
                    // Never blocks, even if a pipe took its place.
                    OFlags::NONBLOCK
                };
                let fd = match rustix::fs::openat(directory, name.as_c_str(), flags, Mode::empty())
                {
                    Ok(fd) => fd,
                    Err(rustix::io::Errno::NOENT) => continue,
                    Err(rustix::io::Errno::LOOP | rustix::io::Errno::NOTDIR) => {
                        skipped.push(format!("{shown} (changed while being saved)"));
                        continue;
                    }
                    Err(error) => bail!("{shown}: {error}"),
                };
                let opened = rustix::fs::fstat(&fd).with_context(|| shown.clone())?;
                if (opened.st_dev, opened.st_ino) != (stat.st_dev, stat.st_ino) {
                    skipped.push(format!("{shown} (changed while being saved)"));
                    continue;
                }
                if directory_wanted {
                    walk_in(&fd, &path, depth + 1, visit, skipped)?;
                    continue;
                }
                if opened.st_nlink != 1 {
                    "several names: hard link".to_owned()
                } else {
                    visit(Found {
                        relative: path,
                        file: File::from(fd),
                        size: u64::try_from(opened.st_size).unwrap_or(0),
                        mode: opened.st_mode & 0o777,
                    })?;
                    continue;
                }
            }
            FileType::Symlink => "symbolic link".to_owned(),
            _ => "neither a file nor a folder".to_owned(),
        };
        skipped.push(format!("{shown} ({reason})"));
    }
    Ok(())
}

/// Opens a settings file without following a link; `None` if absent.
pub fn open_setting(path: &Path) -> Result<Option<(File, u64)>> {
    match rustix::fs::open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => {
            let stat = rustix::fs::fstat(&fd)?;
            if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
                bail!("{}: not a regular file", path.display());
            }
            Ok(Some((
                File::from(fd),
                u64::try_from(stat.st_size).unwrap_or(0),
            )))
        }
        Err(rustix::io::Errno::NOENT) => Ok(None),
        Err(rustix::io::Errno::LOOP) => bail!("{}: a symbolic link, refused", path.display()),
        Err(error) => bail!("{}: {error}", path.display()),
    }
}

/// The folders from `top` (included) down to the parent of `path`: each a
/// real folder (no link), of root alone ([`root_alone`]); the missing ones
/// are created (0755) if `create`.
pub fn check_parents(system: &System, top: &Path, path: &Path, create: bool) -> Result<()> {
    let parent = path.parent().context("path without folder")?;
    let below = parent.strip_prefix(top).unwrap_or(Path::new(""));
    let mut current = top.to_path_buf();
    let mut folders = vec![current.clone()];
    for name in below.components() {
        current.push(name);
        folders.push(current.clone());
    }
    for folder in folders {
        let metadata = match std::fs::symlink_metadata(&folder) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && create => {
                create_folder(&folder, 0o755)?;
                std::fs::symlink_metadata(&folder)?
            }
            other => other.with_context(|| format!("{}: missing", folder.display()))?,
        };
        if !metadata.is_dir() || !root_alone(system, &metadata) {
            bail!(
                "{}: not a folder of root alone (a link, another owner, or writable by others): refused",
                folder.display()
            );
        }
    }
    Ok(())
}

/// Creates the folder `path` with `mode`, whatever the umask.
pub fn create_folder(path: &Path, mode: u32) -> Result<()> {
    std::fs::DirBuilder::new()
        .mode(mode)
        .create(path)
        .with_context(|| format!("creating {}", path.display()))?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .with_context(|| format!("{}: setting its mode", path.display()))
}

/// A file or folder written beside its place, then swapped with the one in
/// place. Names beside `<target>`:
///
/// - `.nabzctl-new`: the new one, being written;
/// - `.nabzctl-old`: the one that was in place, until the end;
/// - `.nabzctl-absent`: an empty file, there was nothing in place;
/// - `.nabzctl-discard`: what is being removed.
#[derive(Debug)]
pub struct Swap {
    pub target: PathBuf,
    pub new: PathBuf,
    pub old: PathBuf,
    absent: PathBuf,
    discard: PathBuf,
    swapped: bool,
}

impl Swap {
    pub fn new(target: PathBuf) -> Swap {
        let beside = |suffix: &str| {
            let mut name = target.file_name().unwrap_or_default().to_os_string();
            name.push(suffix);
            target.with_file_name(name)
        };
        Swap {
            new: beside(".nabzctl-new"),
            old: beside(".nabzctl-old"),
            absent: beside(".nabzctl-absent"),
            discard: beside(".nabzctl-discard"),
            target,
            swapped: false,
        }
    }

    fn folder(&self) -> &Path {
        self.target.parent().unwrap_or(Path::new("/"))
    }

    /// Puts in order what an interrupted restoration left: what was being
    /// written or removed goes; then, `back` (the restoration was cut after
    /// the swap, as its witness says), the old one comes back, or
    /// what was put where nothing was goes; otherwise (it ended), the old
    /// one goes. Returns what was done. Its folder must be checked first
    /// ([`check_parents`]): what is beside is not looked at otherwise.
    pub fn recover(&self, back: bool) -> Result<Vec<String>> {
        let mut done = Vec::new();
        for leftover in [&self.new, &self.discard] {
            if exists(leftover) {
                remove(leftover)?;
                done.push(format!("removed {}", leftover.display()));
            }
        }
        if exists(&self.old) {
            if back || !exists(&self.target) {
                self.replace(&self.old)?;
                done.push(format!("put back {}", self.target.display()));
            } else {
                self.discard(&self.old)?;
                done.push(format!("removed {}", self.old.display()));
            }
        } else if exists(&self.absent) && back && exists(&self.target) {
            self.discard(&self.target)?;
            done.push(format!("removed {} (absent before)", self.target.display()));
        }
        if exists(&self.absent) {
            remove(&self.absent)?;
        }
        Ok(done)
    }

    /// The new one in place, the old one kept beside (or the mark that
    /// there was none).
    pub fn swap(&mut self) -> Result<()> {
        if exists(&self.target) {
            std::fs::rename(&self.target, &self.old)
                .with_context(|| format!("renaming {}", self.target.display()))?;
        } else {
            File::create(&self.absent)
                .with_context(|| format!("creating {}", self.absent.display()))?;
            sync_folder(self.folder())?;
        }
        self.swapped = true;
        std::fs::rename(&self.new, &self.target)
            .with_context(|| format!("renaming {}", self.new.display()))?;
        sync_folder(self.folder())
    }

    /// Back as before: the new one removed, the old one in place again.
    pub fn undo(&mut self) -> Result<()> {
        if !self.swapped {
            return remove(&self.new);
        }
        self.recover(true)?;
        self.swapped = false;
        Ok(())
    }

    /// The old one removed: the new one stays.
    pub fn commit(&mut self) -> Result<()> {
        self.recover(false).map(|_| ())
    }

    /// `path` removed: renamed `.nabzctl-discard` first.
    fn discard(&self, path: &Path) -> Result<()> {
        std::fs::rename(path, &self.discard)
            .with_context(|| format!("renaming {}", path.display()))?;
        sync_folder(self.folder())?;
        remove(&self.discard)
    }

    /// `from` in place of the target, the target removed.
    fn replace(&self, from: &Path) -> Result<()> {
        if exists(&self.target) {
            std::fs::rename(&self.target, &self.discard)
                .with_context(|| format!("renaming {}", self.target.display()))?;
        }
        std::fs::rename(from, &self.target)
            .with_context(|| format!("putting back {}", self.target.display()))?;
        sync_folder(self.folder())?;
        remove(&self.discard)
    }
}

fn exists(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// Removes a file or a folder (without following links), if it exists.
pub fn remove(path: &Path) -> Result<()> {
    let result = match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => Err(error),
        Ok(metadata) if metadata.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
    };
    result.with_context(|| format!("removing {}", path.display()))
}

/// Removes what nabzctl left in `folder` (names starting with `prefix`,
/// owned by root), and returns their names.
pub fn remove_leftovers(system: &System, folder: &Path, prefix: &str) -> Result<Vec<String>> {
    let mut removed = Vec::new();
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Ok(removed);
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with(prefix) {
            continue;
        }
        let path = entry.path();
        if std::fs::symlink_metadata(&path)?.uid() == system.superuser() {
            remove(&path)?;
            removed.push(path.display().to_string());
        }
    }
    Ok(removed)
}

/// Writes the renames in `folder` to the disk.
pub fn sync_folder(folder: &Path) -> Result<()> {
    File::open(folder)
        .and_then(|folder| folder.sync_all())
        .with_context(|| format!("syncing {}", folder.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    /// The files found (path and content), and what was skipped.
    type Walked = (Vec<(String, String)>, Vec<String>);

    fn found(folder: &Path) -> Result<Walked> {
        let mut files = Vec::new();
        let skipped = walk(folder, &mut |mut found| {
            let mut text = String::new();
            found.file.read_to_string(&mut text)?;
            files.push((found.relative.display().to_string(), text));
            Ok(())
        })?;
        Ok((files, skipped))
    }

    /// Links, hard links, pipes and sockets are skipped: never followed,
    /// never an error.
    #[test]
    fn parcours_sans_suivre_les_liens() -> Result<()> {
        let root = crate::system::test_folder()?;
        let folder = root.path().join("etat");
        std::fs::create_dir_all(folder.join("sous/dossier"))?;
        std::fs::write(folder.join("tags.json"), "{}")?;
        std::fs::write(folder.join("sous/dossier/b.chor"), "b")?;
        std::fs::write(root.path().join("secret"), "secret")?;
        std::os::unix::fs::symlink(root.path().join("secret"), folder.join("lien"))?;
        std::os::unix::fs::symlink(root.path(), folder.join("dossier-lien"))?;
        std::fs::hard_link(root.path().join("secret"), folder.join("dur"))?;
        rustix::fs::mknodat(
            rustix::fs::CWD,
            folder.join("tube"),
            FileType::Fifo,
            Mode::from_raw_mode(0o644),
            0,
        )?;
        let _socket = std::os::unix::net::UnixListener::bind(folder.join("prise"))?;
        let (files, skipped) = found(&folder)?;
        assert_eq!(
            files,
            [
                ("sous/dossier/b.chor".to_owned(), "b".to_owned()),
                ("tags.json".to_owned(), "{}".to_owned())
            ]
        );
        assert_eq!(
            skipped,
            [
                "dossier-lien (symbolic link)",
                "dur (several names: hard link)",
                "lien (symbolic link)",
                "prise (neither a file nor a folder)",
                "tube (neither a file nor a folder)"
            ]
        );
        // The written folder itself a link: refused; absent: empty.
        std::os::unix::fs::symlink(&folder, root.path().join("lien-etat"))?;
        assert!(found(&root.path().join("lien-etat")).is_err());
        assert!(found(&root.path().join("absent"))?.0.is_empty());
        Ok(())
    }

    #[test]
    fn profondeur_bornee() -> Result<()> {
        let root = crate::system::test_folder()?;
        let mut deep = root.path().join("etat");
        for level in 0..=MAX_DEPTH {
            deep.push(format!("n{level}"));
        }
        std::fs::create_dir_all(&deep)?;
        std::fs::write(deep.join("f"), "x")?;
        let (files, skipped) = found(&root.path().join("etat"))?;
        assert!(files.is_empty());
        assert_eq!(skipped.len(), 1);
        assert!(skipped[0].ends_with(&format!("(deeper than {MAX_DEPTH})")));
        Ok(())
    }

    #[test]
    fn dossiers_parents() -> Result<()> {
        let root = crate::system::test_folder()?;
        let system = System::dry_run(root.path());
        let top = root.path().join("donnees");
        create_folder(&top, 0o755)?;
        let target = top.join("nabchor/etat");
        assert!(check_parents(&system, &top, &target, false).is_err());
        check_parents(&system, &top, &target, true)?;
        let created = std::fs::metadata(top.join("nabchor"))?;
        assert!(created.is_dir());
        assert_eq!(created.mode() & 0o777, 0o755);
        std::fs::create_dir(root.path().join("ailleurs"))?;
        std::os::unix::fs::symlink(root.path().join("ailleurs"), top.join("nabtags"))?;
        assert!(check_parents(&system, &top, &top.join("nabtags/etat"), true).is_err());
        // Writable by others: refused.
        std::fs::set_permissions(top.join("nabchor"), std::fs::Permissions::from_mode(0o777))?;
        assert!(check_parents(&system, &top, &target, true).is_err());
        Ok(())
    }

    #[test]
    fn echange_et_retour() -> Result<()> {
        let root = crate::system::test_folder()?;
        let target = root.path().join("etat");
        std::fs::create_dir(&target)?;
        std::fs::write(target.join("a"), "ancien")?;
        let mut swap = Swap::new(target.clone());
        std::fs::create_dir(&swap.new)?;
        std::fs::write(swap.new.join("a"), "nouveau")?;
        swap.swap()?;
        assert_eq!(std::fs::read_to_string(target.join("a"))?, "nouveau");
        swap.undo()?;
        assert_eq!(std::fs::read_to_string(target.join("a"))?, "ancien");
        assert!(!swap.old.exists() && !swap.new.exists());

        // Nothing in place before: undone, nothing in place again.
        let mut fresh = Swap::new(root.path().join("neuf"));
        std::fs::write(&fresh.new, "x")?;
        fresh.swap()?;
        assert!(fresh.absent.exists());
        fresh.undo()?;
        assert!(!fresh.target.exists() && !fresh.absent.exists());
        // Committed: it stays, nothing beside.
        std::fs::write(&fresh.new, "x")?;
        fresh.swap()?;
        fresh.commit()?;
        assert_eq!(std::fs::read_to_string(&fresh.target)?, "x");
        assert!(!fresh.absent.exists());
        Ok(())
    }

    /// After a power cut: the witness decides the direction, never the
    /// presence of the target alone.
    #[test]
    fn reprise_apres_coupure() -> Result<()> {
        let root = crate::system::test_folder()?;
        let swap = Swap::new(root.path().join("etat"));
        let content = |path: &Path| std::fs::read_to_string(path.join("f")).ok();
        let make = |path: &Path, text: &str| -> Result<()> {
            std::fs::create_dir_all(path)?;
            std::fs::write(path.join("f"), text)?;
            Ok(())
        };
        // Cut between the two renames of the swap: back.
        make(&swap.old, "ancien")?;
        make(&swap.new, "nouveau")?;
        assert!(!swap.recover(true)?.is_empty());
        assert_eq!(content(&swap.target).as_deref(), Some("ancien"));
        assert!(!swap.old.exists() && !swap.new.exists());
        // Cut after the swap, the restoration not ended: back, though the
        // target exists.
        std::fs::rename(&swap.target, &swap.old)?;
        make(&swap.target, "nouveau")?;
        swap.recover(true)?;
        assert_eq!(content(&swap.target).as_deref(), Some("ancien"));
        // Cut during the removal of the old one, the restoration ended:
        // forward.
        make(&swap.old, "vieux")?;
        swap.recover(false)?;
        assert_eq!(content(&swap.target).as_deref(), Some("ancien"));
        assert!(!swap.old.exists());
        // Cut during a removal (of the undo or of the commit): the half
        // removed folder goes, whatever the direction.
        make(&swap.discard, "moitié")?;
        swap.recover(true)?;
        assert!(!swap.discard.exists());
        assert_eq!(content(&swap.target).as_deref(), Some("ancien"));
        // Put where nothing was, the restoration not ended: removed.
        File::create(&swap.absent)?;
        swap.recover(true)?;
        assert!(!swap.target.exists() && !swap.absent.exists());
        assert!(swap.recover(true)?.is_empty());
        Ok(())
    }

    #[test]
    fn restes_retires() -> Result<()> {
        let root = crate::system::test_folder()?;
        let system = System::dry_run(root.path());
        std::fs::create_dir(root.path().join(".nabzctl-abc"))?;
        std::fs::write(root.path().join(".nabzctl-def.partial"), "x")?;
        std::fs::write(root.path().join("sauvegarde.tar.gz"), "x")?;
        let mut removed = remove_leftovers(&system, root.path(), ".nabzctl-")?;
        removed.sort();
        assert_eq!(removed.len(), 2);
        assert!(root.path().join("sauvegarde.tar.gz").exists());
        Ok(())
    }
}
