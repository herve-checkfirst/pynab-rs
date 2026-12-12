//! The key of the rabbit on Nostr: one for every service, made at the
//! first use in a file of nabz alone (0600), never in the logs nor in the
//! database, saved by nabzctl. Its folder keeps the name it had in 1.4.0,
//! when the warren was alone to use it.

use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use anyhow::{Context, Result};
use nostr::prelude::*;
use zeroize::Zeroizing;

/// The folder of the key in the data directory (written by nabz only,
/// saved by nabzctl).
pub const KEY_DIR: &str = "nabwarrend/etat";
const KEY_FILE: &str = "nostr.key";

/// Two services at their first start make one key, not two.
static MAKING: Mutex<()> = Mutex::new(());

/// The key of the rabbit in `folder`, made at the first use: a file of
/// nabz alone (0600), written beside under a name of its own then linked,
/// never replaced: a key made meanwhile by another process is read and
/// kept. Blocking (a file on the SD card, synced).
pub fn load_or_create(folder: &Path) -> Result<Keys> {
    let _making = MAKING.lock().unwrap_or_else(PoisonError::into_inner);
    match read(folder)? {
        Some(keys) => Ok(keys),
        None => install(folder, Keys::generate()),
    }
}

/// Writes `keys` in `folder` unless a key is there: then that one.
fn install(folder: &Path, keys: Keys) -> Result<Keys> {
    let path = folder.join(KEY_FILE);
    let fresh = folder.join(format!(
        "{KEY_FILE}.{}.{:016x}.new",
        std::process::id(),
        fastrand::u64(..)
    ));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&fresh)
        .with_context(|| format!("creating {KEY_FILE}"))?;
    let written = file
        .write_all(Zeroizing::new(keys.secret_key().to_secret_hex()).as_bytes())
        .and_then(|()| file.write_all(b"\n"))
        .and_then(|()| file.sync_all())
        // Never over a key that appeared meanwhile.
        .and_then(|()| std::fs::hard_link(&fresh, &path));
    let _ = std::fs::remove_file(&fresh);
    match written {
        Ok(()) => Ok(keys),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            read(folder)?.with_context(|| format!("{KEY_FILE} gone"))
        }
        Err(error) => Err(error).with_context(|| format!("writing {KEY_FILE}")),
    }
}

/// The key of `folder`, if made (a link is not followed).
fn read(folder: &Path) -> Result<Option<Keys>> {
    match std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .open(folder.join(KEY_FILE))
    {
        Ok(file) => {
            let mut text = Zeroizing::new(String::new());
            file.take(256).read_to_string(&mut text)?;
            // Never the content in the error.
            Keys::parse(text.trim())
                .map(Some)
                .map_err(|_| anyhow::anyhow!("{KEY_FILE}: not a key"))
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).context(KEY_FILE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_made_once_then_read() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir()?;
        let made = load_or_create(folder.path())?;
        let path = folder.path().join(KEY_FILE);
        assert_eq!(
            std::fs::metadata(&path)?.permissions().mode() & 0o777,
            0o600
        );
        let read = load_or_create(folder.path())?;
        assert_eq!(made.public_key(), read.public_key());
        assert_eq!(std::fs::read_dir(folder.path())?.count(), 1);
        // A damaged key is refused, never replaced (the family knows it).
        std::fs::write(&path, "abîmée")?;
        let error = load_or_create(folder.path()).err().map(|e| e.to_string());
        assert_eq!(error.as_deref(), Some("nostr.key: not a key"));
        // A link is not followed.
        std::fs::remove_file(&path)?;
        std::os::unix::fs::symlink("/etc/hostname", &path)?;
        assert!(load_or_create(folder.path()).is_err());
        Ok(())
    }

    /// Two services ask the key at their first start, at once: one key.
    #[test]
    fn two_services_at_once_make_one_key() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().to_owned();
        let threads: Vec<_> = (0..8)
            .map(|_| {
                let path = path.clone();
                std::thread::spawn(move || load_or_create(&path).map(|keys| keys.public_key()))
            })
            .collect();
        let mut keys = std::collections::BTreeSet::new();
        for thread in threads {
            let key = thread.join().map_err(|_| anyhow::anyhow!("thread"))??;
            keys.insert(key);
        }
        assert_eq!(keys.len(), 1);
        Ok(())
    }

    /// A key made by another process between the look and the link: read
    /// and kept, never replaced.
    #[test]
    fn key_made_meanwhile_is_kept() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let other = Keys::generate();
        // The other process linked its key once this one looked: the link
        // fails, the key on the card is the one kept.
        let path = folder.path().join(KEY_FILE);
        std::fs::write(&path, format!("{}\n", other.secret_key().to_secret_hex()))?;
        let kept = install(folder.path(), Keys::generate())?;
        assert_eq!(kept.public_key(), other.public_key());
        assert_eq!(std::fs::read_dir(folder.path())?.count(), 1);
        Ok(())
    }
}
