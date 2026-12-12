//! The files that nabd-rs writes as root: its settings (micro.json,
//! tone.json in /var/lib/nabz) and mixerd's mixer.conf. Each is written at
//! once (a temporary file, synced, then renamed or linked), so that a power
//! cut leaves the old file or the new one, never half of it.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result};

/// How `write_file` puts the file in place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placing {
    /// Over the file, if any.
    Replace,
    /// Only if there is no file (the copy before the first change).
    IfAbsent,
}

/// Numbers the temporary files of this process.
static TEMPORARY: AtomicU64 = AtomicU64::new(0);

/// Writes a file at once, as root: a new temporary file of a unique name
/// in its folder (never a file or a link already there), synced, then
/// renamed over the file (`Replace`, its permissions kept) or linked to it
/// only if there is none (`IfAbsent`: false if there was one), and the
/// folder synced.
pub fn write_file(path: &Path, contents: &[u8], placing: Placing) -> Result<bool> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let folder = match path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    };
    let name = path
        .file_name()
        .with_context(|| format!("no file name in {}", path.display()))?;
    let mut temporary = std::ffi::OsString::from(".");
    temporary.push(name);
    temporary.push(format!(
        ".{}.{}",
        std::process::id(),
        TEMPORARY.fetch_add(1, Ordering::Relaxed)
    ));
    let temporary = folder.join(temporary);
    let placed = (|| -> Result<bool> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o644)
            .open(&temporary)
            .with_context(|| format!("creating {}", temporary.display()))?;
        file.write_all(contents)
            .and_then(|()| file.sync_all())
            .with_context(|| format!("writing {}", temporary.display()))?;
        match placing {
            Placing::Replace => {
                if let Ok(metadata) = std::fs::metadata(path) {
                    std::fs::set_permissions(&temporary, metadata.permissions())
                        .with_context(|| format!("permissions of {}", temporary.display()))?;
                }
                std::fs::rename(&temporary, path)
                    .with_context(|| format!("replacing {}", path.display()))?;
                Ok(true)
            }
            Placing::IfAbsent => match std::fs::hard_link(&temporary, path) {
                Ok(()) => Ok(true),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
                Err(error) => Err(error).with_context(|| format!("making {}", path.display())),
            },
        }
    })();
    // Gone after a rename; left after a link or a failure.
    if let Err(error) = std::fs::remove_file(&temporary)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(%error, file = %temporary.display(), "temporary file left");
    }
    let placed = placed?;
    std::fs::File::open(folder)
        .and_then(|folder| folder.sync_all())
        .with_context(|| format!("syncing {}", folder.display()))?;
    Ok(placed)
}

/// Keeps a setting of nabd-rs in `path` (micro.json, tone.json): its
/// folder made if needed, the file replaced at once. Blocks (fsync).
pub fn keep_setting(path: &Path, contents: &[u8]) -> Result<()> {
    make_folder(path)?;
    write_file(path, contents, Placing::Replace)?;
    Ok(())
}

/// Makes the folder of `path` (/var/lib/nabz for the settings), mode 0755,
/// if needed.
fn make_folder(path: &Path) -> Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    match path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o755)
            .create(folder)
            .with_context(|| format!("making {}", folder.display())),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_written_at_once() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("mixer.conf");
        // The copy: made once, never replaced.
        assert!(write_file(&path, b"a=1\n", Placing::IfAbsent)?);
        assert!(!write_file(&path, b"a=2\n", Placing::IfAbsent)?);
        assert_eq!(std::fs::read_to_string(&path)?, "a=1\n");
        // Replaced, its permissions kept.
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        assert!(write_file(&path, b"a=3\n", Placing::Replace)?);
        assert_eq!(std::fs::read_to_string(&path)?, "a=3\n");
        assert_eq!(
            std::fs::metadata(&path)?.permissions().mode() & 0o777,
            0o600
        );
        // No temporary file left.
        assert_eq!(std::fs::read_dir(folder.path())?.count(), 1);
        // The folder of micro.json, made in 0755.
        let settings = folder.path().join("nabz/micro.json");
        make_folder(&settings)?;
        let mode = std::fs::metadata(folder.path().join("nabz"))?
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o755);
        assert!(write_file(&settings, b"{}", Placing::Replace)?);
        assert_eq!(
            std::fs::metadata(&settings)?.permissions().mode() & 0o777,
            0o644
        );
        Ok(())
    }
}
