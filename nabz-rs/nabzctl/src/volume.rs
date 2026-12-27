//! The volume of the speaker, as the Services page of nabweb-rs sets it:
//! through `nabz-volume`, the tool of tagtagtag-mixerd (see
//! [`nabweb_settings::volume`]). mixerd owns the levels of the sound card
//! and puts its own back as soon as they change: `amixer` would be undone
//! at once. Its settings file (`mixer.conf`) is not written here: nabd-rs
//! writes the keys of the microphone there (Micro page), and two writers
//! would lose each other's changes; the bounds of the volume that
//! pynab_cli's `tagtagtag-sound -m/-M` changed there are left to it.
//!
//! The tool runs as root: it must belong to root and be writable by root
//! only, its folder too (the rule installer-paquet.sh applies before
//! allowing it to nabweb).

use std::path::Path;
use std::process::Stdio;

use anyhow::{Context, Result, bail};
use nabweb_settings::volume::{self, MAX};

use crate::system::{System, root_alone};

/// The volume now (0 to [`MAX`]), or after setting it to `level`.
pub fn volume(system: &System, level: Option<u8>) -> Result<u8> {
    if level.is_some_and(|level| level > MAX) {
        bail!("volume: 0 to {MAX}");
    }
    let tool = system.path(volume::TOOL);
    check_tool(system, &tool)?;
    let mut command = system.command(&[tool.display().to_string()])?;
    command.args(level.map(|level| level.to_string()));
    let output = command
        .stderr(Stdio::inherit())
        .output()
        .with_context(|| format!("running {}", tool.display()))?;
    if !output.status.success() {
        bail!("{} failed ({})", tool.display(), output.status);
    }
    let printed = String::from_utf8_lossy(&output.stdout);
    volume::parse(&printed).with_context(|| {
        format!(
            "{} printed {:?}, not a volume",
            tool.display(),
            printed.trim()
        )
    })
}

/// The tool and its folder: no link, of root alone (the user of a dry
/// run).
fn check_tool(system: &System, tool: &Path) -> Result<()> {
    let folder = tool.parent().context("tool without folder")?;
    for path in [tool, folder] {
        let metadata = std::fs::symlink_metadata(path).with_context(|| {
            format!("{}: missing (tagtagtag-mixerd installed?)", path.display())
        })?;
        if metadata.file_type().is_symlink() || !root_alone(system, &metadata) {
            bail!(
                "{} refused: a link, or writable by another user than root",
                path.display()
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn tool(root: &Path, script: &str, mode: u32) -> Result<()> {
        let folder = root.join("usr/local/sbin");
        std::fs::create_dir_all(&folder)?;
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755))?;
        let path = folder.join("nabz-volume");
        std::fs::write(&path, script)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode))?;
        Ok(())
    }

    #[test]
    fn lire_et_regler() -> Result<()> {
        let folder = crate::system::test_folder()?;
        let system = System::dry_run(folder.path());
        assert!(volume(&system, None).is_err(), "no tool");
        tool(folder.path(), "#!/bin/sh\necho \"${1:-35}\"\n", 0o755)?;
        assert_eq!(volume(&system, None)?, 35);
        assert_eq!(volume(&system, Some(80))?, 80);
        assert!(volume(&system, Some(MAX + 1)).is_err());
        tool(folder.path(), "#!/bin/sh\necho beaucoup\n", 0o755)?;
        assert!(volume(&system, None).is_err());
        tool(folder.path(), "#!/bin/sh\nexit 1\n", 0o755)?;
        assert!(volume(&system, None).is_err());
        Ok(())
    }

    #[test]
    fn outil_modifiable_par_d_autres_refuse() -> Result<()> {
        let folder = crate::system::test_folder()?;
        let system = System::dry_run(folder.path());
        tool(folder.path(), "#!/bin/sh\necho 35\n", 0o777)?;
        let error = volume(&system, None).err().map(|e| e.to_string());
        assert!(error.is_some_and(|error| error.contains("writable by another user")));
        Ok(())
    }
}
