//! Files that nabweb-rs writes for the other programs of the rabbit (saved
//! choreographies, remembered tags): whole or not at all.

use std::io::ErrorKind;
use std::path::PathBuf;

/// Writes `bytes` next to `path`, syncs it to the card, renames it, then
/// syncs the folder: after a power cut, the old file or the new one.
pub async fn write_whole(path: PathBuf, bytes: Vec<u8>) -> std::io::Result<()> {
    tokio::task::spawn_blocking(move || {
        use std::io::Write;
        let folder = path.parent().ok_or(ErrorKind::InvalidInput)?;
        let name = path.file_name().ok_or(ErrorKind::InvalidInput)?;
        let temporary = folder.join(format!(".{}.nouveau", name.to_string_lossy()));
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        std::fs::rename(&temporary, &path)?;
        std::fs::File::open(folder)?.sync_all()
    })
    .await
    .map_err(std::io::Error::other)?
}
