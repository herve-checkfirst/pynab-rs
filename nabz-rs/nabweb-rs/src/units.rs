//! State of a systemd unit, read without privilege (`systemctl show`), for
//! the cards that start and stop one: nabblockly and the third-party
//! applications. Starting and stopping go through `sudo -n`
//! (`crate::commands`); one action at a time (`App::unit_actions`).

use std::time::Duration;

use crate::commands::output_of;

const READ_WAIT: Duration = Duration::from_secs(10);

/// What systemd says of a unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    /// No such unit: not installed on this rabbit.
    Missing,
    Installed {
        running: bool,
        /// Started at boot.
        enabled: bool,
    },
    /// systemctl did not answer, or the unit cannot be used (masked…).
    Unknown,
}

impl Unit {
    /// Offered unless running and enabled (starting also enables).
    pub fn can_start(self) -> bool {
        matches!(self, Unit::Installed { running, enabled } if !(running && enabled))
    }

    /// Offered if running or enabled (stopping also disables).
    pub fn can_stop(self) -> bool {
        matches!(self, Unit::Installed { running, enabled } if running || enabled)
    }

    pub fn can_restart(self) -> bool {
        matches!(self, Unit::Installed { running: true, .. })
    }

    /// Installed and running (the summary line of a card).
    pub fn is_running(self) -> bool {
        matches!(self, Unit::Installed { running: true, .. })
    }

    /// Installed, its state read.
    pub fn is_installed(self) -> bool {
        matches!(self, Unit::Installed { .. })
    }
}

/// Output of `systemctl show --property=LoadState --property=ActiveState
/// --property=UnitFileState` (pure: tested without systemd). Running is
/// `active` (or `reloading`): a unit that fails and restarts again and
/// again (`activating`) is not running. Enabled is what `is-enabled`
/// answers for a unit with an `[Install]` section, the test of nabz-wifi.
pub fn parse_show(show: &str) -> Unit {
    let value = |key: &str| {
        show.lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
            .map(str::trim)
            .unwrap_or_default()
    };
    match value("LoadState") {
        "not-found" => Unit::Missing,
        "loaded" => Unit::Installed {
            running: matches!(value("ActiveState"), "active" | "reloading"),
            enabled: value("UnitFileState") == "enabled",
        },
        _ => Unit::Unknown,
    }
}

/// The state of `unit`, asked to `systemctl`. A unit generated from a SysV
/// script (Dropbear on the rabbit: `UnitFileState=generated`) is enabled
/// if `systemctl is-enabled` says so (through `systemd-sysv-install`).
pub async fn unit_state(systemctl: &std::path::Path, unit: &str) -> Unit {
    let systemctl = systemctl.to_string_lossy();
    let show = output_of(
        &[
            &systemctl,
            "show",
            "--property=LoadState",
            "--property=ActiveState",
            "--property=UnitFileState",
            unit,
        ],
        READ_WAIT,
    )
    .await;
    match parse_show(&show) {
        Unit::Installed { running, .. } if is_generated(&show) => {
            let answer = output_of(&[&systemctl, "is-enabled", unit], READ_WAIT).await;
            Unit::Installed {
                running,
                enabled: answer == "enabled",
            }
        }
        state => state,
    }
}

/// Whether the output of `systemctl show` is of a generated unit.
fn is_generated(show: &str) -> bool {
    show.lines()
        .any(|line| line.trim() == "UnitFileState=generated")
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const RUNNING: &str = "LoadState=loaded\nActiveState=active\nUnitFileState=enabled\n";
    pub const STOPPED: &str = "LoadState=loaded\nActiveState=inactive\nUnitFileState=disabled\n";
    /// Stopped by nabz-wifi in access point mode: still enabled.
    pub const STOPPED_ENABLED: &str =
        "LoadState=loaded\nActiveState=inactive\nUnitFileState=enabled\n";
    /// What systemd answers for a unit that does not exist.
    pub const MISSING: &str = "LoadState=not-found\nActiveState=inactive\nUnitFileState=\n";

    #[test]
    fn etat_de_l_unite() {
        let installed = |running, enabled| Unit::Installed { running, enabled };
        assert_eq!(parse_show(RUNNING), installed(true, true));
        assert_eq!(parse_show(STOPPED), installed(false, false));
        assert_eq!(parse_show(STOPPED_ENABLED), installed(false, true));
        assert_eq!(parse_show(MISSING), Unit::Missing);
        // Any order of the properties.
        assert_eq!(
            parse_show("UnitFileState=disabled\nActiveState=active\nLoadState=loaded\n"),
            installed(true, false)
        );
        // Restarting again and again after failures, or failed.
        assert_eq!(
            parse_show("LoadState=loaded\nActiveState=activating\nUnitFileState=enabled\n"),
            installed(false, true)
        );
        assert_eq!(
            parse_show("LoadState=loaded\nActiveState=failed\nUnitFileState=enabled\n"),
            installed(false, true)
        );
        assert_eq!(
            parse_show("LoadState=masked\nActiveState=inactive\nUnitFileState=masked\n"),
            Unit::Unknown
        );
        assert_eq!(parse_show(""), Unit::Unknown, "no answer of systemctl");
        // A SysV script (Dropbear on the rabbit): is-enabled decides.
        let generated = "LoadState=loaded\nActiveState=active\nUnitFileState=generated\n";
        assert_eq!(parse_show(generated), installed(true, false));
        assert!(is_generated(generated) && !is_generated(RUNNING));
    }

    #[test]
    fn actions_proposees() {
        let installed = |running, enabled| Unit::Installed { running, enabled };
        let offered = |unit: Unit| (unit.can_start(), unit.can_stop(), unit.can_restart());
        assert_eq!(offered(installed(false, false)), (true, false, false));
        assert_eq!(offered(installed(true, true)), (false, true, true));
        assert_eq!(offered(installed(false, true)), (true, true, false));
        assert_eq!(offered(installed(true, false)), (true, true, true));
        assert_eq!(offered(Unit::Missing), (false, false, false));
        assert_eq!(offered(Unit::Unknown), (false, false, false));
    }
}
