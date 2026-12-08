//! Where the third-party applications installed from an address are
//! kept, shared by nabweb-rs and its root tool (`appli-tool`).

use std::path::PathBuf;

/// Where the applications installed from an address, and what goes with
/// them, are on the rabbit (the tool and nabweb-rs use the same paths;
/// tests move them).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalPaths {
    /// The applications, `<name>/`, the temporary folders of the tool
    /// (`.<name>.nouveau`, `.ancien`, `.supprime`) and its lock `.verrou`.
    pub applis: PathBuf,
    /// The keys of their authors, `<name>.pub`, and the fingerprints of the
    /// keys forgotten at an uninstallation, `<name>.oubliee`.
    pub keys: PathBuf,
    /// The settings of the installation from an address
    /// (`externes::Settings` of nabweb-rs), written by the tool, read by nabweb-rs.
    pub settings: PathBuf,
    /// The log of the tool `nabweb-appli` (applications and SSH).
    pub log: PathBuf,
}

impl Default for ExternalPaths {
    fn default() -> Self {
        ExternalPaths {
            applis: PathBuf::from("/opt/nabz-applis"),
            keys: PathBuf::from("/etc/nabz/applis-cles"),
            settings: PathBuf::from("/etc/nabz/applis-externes.conf"),
            log: PathBuf::from("/var/lib/nabz/nabweb-appli.log"),
        }
    }
}

impl ExternalPaths {
    /// The key kept for `name`.
    pub fn key(&self, name: impl std::fmt::Display) -> PathBuf {
        self.keys.join(format!("{name}.pub"))
    }

    /// The fingerprint of the key forgotten when `name` was uninstalled.
    pub fn forgotten(&self, name: impl std::fmt::Display) -> PathBuf {
        self.keys.join(format!("{name}.oubliee"))
    }

    /// The lock held by the tool while it changes the applications, and
    /// by `nabz-upgrade` during an upgrade.
    pub fn lock(&self) -> PathBuf {
        self.applis.join(".verrou")
    }
}
