//! The services of nabz, in their order of start: nabd-rs first (the others
//! talk to it), nabz-bt if its socket is installed (the Bluetooth of the
//! welcome by phone, which nabz asks), nabz, the web interface (its socket, which starts nabweb-rs
//! at the first request), NabBlockly if its unit is installed, the
//! third-party applications (their socket), nabz-wifi last if its unit is
//! installed, as nabz-upgrade restarts it last (stopped, it leaves the
//! network as it is). Installed is not enabled: nabz-wifi is installed by
//! every package but enabled only once the switch from comitup is made
//! (`bascule.sh activer`); `start` starts only what is enabled. Never the
//! units of pynab, masked by the installation: the list is fixed, plus the
//! units found on disk for NabBlockly and the applications.
//!
//! `start` starts what is enabled (what runs at boot), `stop` stops what is
//! active, `restart` stops what is active and starts it again, with what
//! is enabled.

use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

use crate::system::System;

/// A service, by its name (that of `nabzctl logs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Service {
    /// Started and stopped by its unit `<name>.service`.
    Unit(String),
    /// Started by its socket `<name>.socket`, which starts `<name>.service`
    /// at the first connection.
    Socket(String),
}

impl Service {
    pub fn name(&self) -> &str {
        match self {
            Service::Unit(name) | Service::Socket(name) => name,
        }
    }

    /// The unit started.
    pub fn start_unit(&self) -> String {
        match self {
            Service::Unit(name) => format!("{name}.service"),
            Service::Socket(name) => format!("{name}.socket"),
        }
    }

    /// The units stopped, in that order: a socket before its service,
    /// otherwise a connection would start the service again.
    pub fn units(&self) -> Vec<String> {
        match self {
            Service::Unit(name) => vec![format!("{name}.service")],
            Service::Socket(name) => vec![format!("{name}.socket"), format!("{name}.service")],
        }
    }
}

/// The name of nabz-wifi (left running by a restoration: the network stays).
pub const WIFI: &str = "nabz-wifi";
/// The name of nabz-bt (socket and service: the welcome by phone).
pub const BLUETOOTH: &str = "nabz-bt";

/// The services of the rabbit, in their order of start.
pub fn services(system: &System) -> Vec<Service> {
    let installed = |unit: &str| {
        ["/etc/systemd/system", "/lib/systemd/system"]
            .iter()
            .any(|folder| system.path(Path::new(folder).join(unit)).is_file())
    };
    let mut services = vec![Service::Unit("nabd-rs".to_owned())];
    // The Bluetooth daemon of the welcome by phone, before nabz which asks
    // it; installed by every package, its socket enabled only once Bluetooth
    // is set up (activer-bluetooth.sh).
    if installed("nabz-bt.socket") {
        services.push(Service::Socket(BLUETOOTH.to_owned()));
    }
    services.push(Service::Unit("nabz".to_owned()));
    services.push(Service::Socket("nabweb".to_owned()));
    if installed("nabblockly.service") {
        services.push(Service::Unit("nabblockly".to_owned()));
    }
    services.extend(applications(system).into_iter().map(Service::Socket));
    if installed("nabz-wifi.service") {
        services.push(Service::Unit(WIFI.to_owned()));
    }
    services
}

/// The third-party applications installed, found by their socket
/// `nabz-appli-<name>.socket`, the name as the contract wants it
/// (`[a-z][a-z0-9-]{0,30}`, docs/applications-tierces.md). nabz-upgrade
/// looks for their `.service` instead: it only restarts the program, where
/// nabzctl starts and stops the pair, the socket first.
fn applications(system: &System) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(system.path("/etc/systemd/system")) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter_map(|file| {
            let name = file.strip_prefix("nabz-appli-")?.strip_suffix(".socket")?;
            let valid = name.len() <= 31
                && name.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
                && name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
            valid.then(|| format!("nabz-appli-{name}"))
        })
        .collect();
    names.sort();
    names
}

fn systemctl(system: &System, arguments: &[&str]) -> Result<Command> {
    let mut command = system.command(&system.programs.systemctl)?;
    command.args(arguments);
    Ok(command)
}

/// What systemd says of a unit.
#[derive(Debug, Clone, PartialEq, Eq)]
struct UnitState {
    /// `LoadState=not-found`: no such unit (stopped, as far as we care).
    found: bool,
    /// `ActiveState`: `active`, `activating`, `deactivating`, `inactive`,
    /// `failed`…
    active: String,
}

impl UnitState {
    /// Anything other than inactive or failed: running, starting or
    /// stopping.
    fn is_active(&self) -> bool {
        self.found && !matches!(self.active.as_str(), "inactive" | "failed")
    }
}

fn state(system: &System, unit: &str) -> Result<UnitState> {
    let output = systemctl(system, &["show", "--property=LoadState,ActiveState", unit])?
        .stderr(Stdio::null())
        .output()
        .with_context(|| format!("systemctl show {unit}"))?;
    if !output.status.success() {
        bail!("systemctl show {unit} failed ({})", output.status);
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let property = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
            .unwrap_or_default()
            .to_owned()
    };
    Ok(UnitState {
        found: property("LoadState") != "not-found",
        active: property("ActiveState"),
    })
}

/// `systemctl is-enabled --quiet <unit>`.
fn is_enabled(system: &System, unit: &str) -> Result<bool> {
    Ok(systemctl(system, &["is-enabled", "--quiet", unit])?
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .with_context(|| format!("systemctl is-enabled {unit}"))?
        .success())
}

/// What `systemctl is-enabled` answers (enabled, disabled, static…).
fn enablement(system: &System, unit: &str) -> Result<String> {
    let output = systemctl(system, &["is-enabled", unit])?
        .stderr(Stdio::null())
        .output()
        .with_context(|| format!("systemctl is-enabled {unit}"))?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    Ok(if text.is_empty() {
        "-".to_owned()
    } else {
        text
    })
}

fn run(system: &System, action: &str, unit: &str) -> Result<()> {
    let status = systemctl(system, &[action, unit])?
        .status()
        .with_context(|| format!("systemctl {action} {unit}"))?;
    if !status.success() {
        bail!("systemctl {action} {unit} failed ({status})");
    }
    Ok(())
}

/// `journalctl` for the units of the service `name` (see [`services`]), or
/// of every service: the last `lines` lines, then the new ones with
/// `follow`. Not in a session of its own: nabzctl hands its place to it
/// (`exec`), and Ctrl+C stops it.
pub fn logs(system: &System, name: Option<&str>, lines: u32, follow: bool) -> Result<Command> {
    let all = services(system);
    let chosen: Vec<&Service> = match name {
        None => all.iter().collect(),
        Some(name) => {
            let Some(service) = all.iter().find(|service| service.name() == name) else {
                bail!("unknown service {name:?}: {}", names(&all));
            };
            vec![service]
        }
    };
    let mut command = system.program(&system.programs.journalctl)?;
    command.args(["--no-pager", "-n", &lines.to_string()]);
    if follow {
        command.arg("-f");
    }
    for unit in chosen.iter().flat_map(|service| service.units()) {
        command.args(["-u", &unit]);
    }
    Ok(command)
}

/// One line per unit: its name, its state (active, inactive, failed…),
/// whether it starts at boot (enabled, disabled…).
pub fn status(system: &System) -> Result<Vec<String>> {
    let mut lines = Vec::new();
    for service in services(system) {
        for unit in service.units() {
            let state = state(system, &unit)?;
            let shown = if state.found {
                state.active.as_str()
            } else {
                "not-found"
            };
            lines.push(format!(
                "{unit:<28} {shown:<12} {}",
                enablement(system, &unit)?
            ));
        }
    }
    Ok(lines)
}

/// The services among `services` that have an active unit.
pub fn active(system: &System, services: &[Service]) -> Result<Vec<Service>> {
    let mut active = Vec::new();
    for service in services {
        for unit in service.units() {
            if state(system, &unit)?.is_active() {
                active.push(service.clone());
                break;
            }
        }
    }
    Ok(active)
}

/// Stops `services`, the last first; every unit is tried, a unit that does
/// not exist counts as stopped. Then checks that they stopped: a unit
/// still active is an error that names it, with the failures of
/// `systemctl stop` (the caller starts the services again).
pub fn stop(system: &System, services: &[Service]) -> Result<()> {
    let mut failures = Vec::new();
    let units: Vec<String> = services.iter().rev().flat_map(Service::units).collect();
    for unit in &units {
        if let Err(error) = run(system, "stop", unit) {
            failures.push(format!("{error:#}"));
        }
    }
    let mut still = Vec::new();
    for unit in &units {
        match state(system, unit) {
            Ok(state) if !state.is_active() => {}
            Ok(_) => still.push(unit.as_str()),
            Err(error) => failures.push(format!("{error:#}")),
        }
    }
    if still.is_empty() {
        return Ok(());
    }
    still.reverse();
    let mut message = format!("still active after systemctl stop: {}", still.join(", "));
    if !failures.is_empty() {
        message.push_str(&format!(" ({})", failures.join("; ")));
    }
    bail!("{message}")
}

/// Starts `services` in their order; every one is tried, the failures are
/// reported together.
pub fn start(system: &System, services: &[Service]) -> Result<()> {
    let failures: Vec<String> = services
        .iter()
        .filter_map(|service| run(system, "start", &service.start_unit()).err())
        .map(|error| format!("{error:#}"))
        .collect();
    if !failures.is_empty() {
        bail!("{}", failures.join("; "));
    }
    Ok(())
}

/// Starts `services` in their order without waiting for them
/// (`--no-block`): for a start from a unit that they are ordered after.
pub fn start_without_waiting(system: &System, services: &[Service]) -> Result<()> {
    for service in services {
        let status = systemctl(system, &["start", "--no-block", &service.start_unit()])?
            .status()
            .context("systemctl start")?;
        if !status.success() {
            bail!("systemctl start {} failed ({status})", service.start_unit());
        }
    }
    Ok(())
}

/// The services among `services` that start at boot.
pub fn enabled(system: &System, services: &[Service]) -> Result<Vec<Service>> {
    let mut enabled = Vec::new();
    for service in services {
        if is_enabled(system, &service.start_unit())? {
            enabled.push(service.clone());
        }
    }
    Ok(enabled)
}

/// The services of `all` that are in `running` or start at boot, in the
/// order of `all`: what is started again after a stop (a service stopped
/// by an interrupted restoration starts again too, if it is enabled).
pub fn again(system: &System, all: &[Service], running: &[Service]) -> Result<Vec<Service>> {
    let enabled = enabled(system, all)?;
    Ok(all
        .iter()
        .filter(|service| running.contains(service) || enabled.contains(service))
        .cloned()
        .collect())
}

/// The names of the services, for the messages.
pub fn names(services: &[Service]) -> String {
    if services.is_empty() {
        return "none".to_owned();
    }
    services
        .iter()
        .map(Service::name)
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// The fake programs of the tests (tests/faux).
    pub fn fake(program: &str) -> String {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/faux")
            .join(program)
            .display()
            .to_string()
    }

    /// The fake systemctl (tests/faux/systemctl) on the units of `root`.
    pub fn fake_systemctl(root: &Path) -> Result<Vec<String>> {
        std::fs::create_dir_all(root.join("actifs"))?;
        std::fs::create_dir_all(root.join("actives"))?;
        Ok(vec![fake("systemctl"), root.display().to_string()])
    }

    pub fn calls(root: &Path) -> Vec<String> {
        std::fs::read_to_string(root.join("appels"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    pub fn set(root: &Path, folder: &str, units: &[&str]) -> Result<()> {
        for unit in units {
            std::fs::write(root.join(folder).join(unit), "")?;
        }
        Ok(())
    }

    fn rabbit() -> Result<(tempfile::TempDir, System)> {
        let folder = tempfile::tempdir()?;
        let root = folder.path();
        let mut system = System::dry_run(root);
        system.programs.systemctl = fake_systemctl(root)?;
        let units = root.join("etc/systemd/system");
        std::fs::create_dir_all(&units)?;
        for unit in [
            "nabz-appli-sudoku.socket",
            "nabz-appli-sudoku.service",
            "nabz-appli-Pirate.socket",
            "nabz-appli-x;y.socket",
            "nabz-wifi.service",
        ] {
            std::fs::write(units.join(unit), "")?;
        }
        std::fs::create_dir_all(root.join("lib/systemd/system"))?;
        std::fs::write(root.join("lib/systemd/system/nabblockly.service"), "")?;
        // Masked units of pynab: never touched.
        std::fs::write(root.join("lib/systemd/system/nabd.service"), "")?;
        Ok((folder, system))
    }

    fn named(services: &[Service]) -> Vec<&str> {
        services.iter().map(Service::name).collect()
    }

    #[test]
    fn liste_et_ordre() -> Result<()> {
        let (_folder, system) = rabbit()?;
        assert_eq!(
            named(&services(&system)),
            [
                "nabd-rs",
                "nabz",
                "nabweb",
                "nabblockly",
                "nabz-appli-sudoku",
                "nabz-wifi"
            ]
        );
        let without = System::dry_run(Path::new("/nonexistent"));
        assert_eq!(named(&services(&without)), ["nabd-rs", "nabz", "nabweb"]);
        Ok(())
    }

    /// nabz-bt (the welcome by phone) when its socket is installed: before
    /// nabz, which asks it; stopped socket first.
    #[test]
    fn nabz_bt_si_installe() -> Result<()> {
        let (folder, system) = rabbit()?;
        let root = folder.path();
        std::fs::write(root.join("etc/systemd/system/nabz-bt.socket"), "")?;
        let all = services(&system);
        assert_eq!(&named(&all)[..3], ["nabd-rs", "nabz-bt", "nabz"]);
        set(root, "actifs", &["nabz-bt.service"])?;
        let stopped = active(&system, &all)?;
        assert_eq!(names(&stopped), "nabz-bt");
        stop(&system, &stopped)?;
        assert_eq!(calls(root), ["stop nabz-bt.socket", "stop nabz-bt.service"]);
        Ok(())
    }

    /// stop: the active ones, the last first, sockets before their
    /// service; started again: those stopped and those enabled, in order.
    #[test]
    fn arret_et_relance() -> Result<()> {
        let (folder, system) = rabbit()?;
        let root = folder.path();
        set(
            root,
            "actifs",
            &[
                "nabd-rs.service",
                "nabz.service",
                "nabweb.socket",
                "nabz-appli-sudoku.service",
            ],
        )?;
        set(
            root,
            "actives",
            &[
                "nabd-rs.service",
                "nabz.service",
                "nabweb.socket",
                "nabz-wifi.service",
            ],
        )?;
        let all = services(&system);
        let stopped = active(&system, &all)?;
        assert_eq!(names(&stopped), "nabd-rs, nabz, nabweb, nabz-appli-sudoku");
        stop(&system, &stopped)?;
        assert_eq!(
            calls(root),
            [
                "stop nabz-appli-sudoku.socket",
                "stop nabz-appli-sudoku.service",
                "stop nabweb.socket",
                "stop nabweb.service",
                "stop nabz.service",
                "stop nabd-rs.service"
            ]
        );
        std::fs::remove_file(root.join("appels"))?;
        start(&system, &again(&system, &all, &stopped)?)?;
        assert_eq!(
            calls(root),
            [
                "start nabd-rs.service",
                "start nabz.service",
                "start nabweb.socket",
                "start nabz-appli-sudoku.socket",
                "start nabz-wifi.service"
            ]
        );
        Ok(())
    }

    /// Every unit is tried; one that does not stop is named, with the
    /// failures; one that does not exist counts as stopped.
    #[test]
    fn service_qui_ne_s_arrete_pas() -> Result<()> {
        let (folder, system) = rabbit()?;
        let root = folder.path();
        set(root, "actifs", &["nabd-rs.service", "nabz.service"])?;
        std::fs::write(root.join("tenaces"), "nabz.service\n")?;
        std::fs::write(root.join("absentes"), "nabweb.service\n")?;
        let all = services(&system);
        let error = stop(&system, &all).err().map(|e| e.to_string());
        assert_eq!(
            error.as_deref(),
            Some(
                "still active after systemctl stop: nabz.service (systemctl stop nabweb.service failed (exit status: 5))"
            )
        );
        assert!(calls(root).contains(&"stop nabd-rs.service".to_owned()));
        assert!(!root.join("actifs/nabd-rs.service").exists());
        // Absent, it is not an error once nothing stays active.
        std::fs::remove_file(root.join("tenaces"))?;
        stop(&system, &all)?;
        Ok(())
    }

    /// Activating counts as active; failed does not.
    #[test]
    fn etats_actifs() {
        let unit = |found: bool, active: &str| UnitState {
            found,
            active: active.to_owned(),
        };
        assert!(unit(true, "active").is_active());
        assert!(unit(true, "activating").is_active());
        assert!(unit(true, "deactivating").is_active());
        assert!(unit(true, "reloading").is_active());
        assert!(!unit(true, "inactive").is_active());
        assert!(!unit(true, "failed").is_active());
        assert!(!unit(false, "active").is_active());
    }

    #[test]
    fn journaux() -> Result<()> {
        let (_folder, mut system) = rabbit()?;
        system.programs.journalctl = vec!["faux-journalctl".to_owned()];
        let arguments = |command: Command| -> Vec<String> {
            command
                .get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect()
        };
        let command = logs(&system, Some("nabweb"), 50, true)?;
        assert_eq!(command.get_program(), "faux-journalctl");
        assert_eq!(
            arguments(command),
            [
                "--no-pager",
                "-n",
                "50",
                "-f",
                "-u",
                "nabweb.socket",
                "-u",
                "nabweb.service"
            ]
        );
        assert_eq!(arguments(logs(&system, None, 10, false)?).len(), 3 + 2 * 8);
        let error = logs(&system, Some("nabd"), 10, false)
            .err()
            .map(|e| e.to_string());
        assert_eq!(
            error.as_deref(),
            Some(
                "unknown service \"nabd\": nabd-rs, nabz, nabweb, nabblockly, nabz-appli-sudoku, nabz-wifi"
            )
        );
        Ok(())
    }

    #[test]
    fn etat() -> Result<()> {
        let (folder, system) = rabbit()?;
        set(folder.path(), "actifs", &["nabz.service"])?;
        set(folder.path(), "actives", &["nabz.service"])?;
        std::fs::write(folder.path().join("absentes"), "nabd-rs.service\n")?;
        let lines = status(&system)?;
        assert_eq!(lines.len(), 8);
        assert!(lines[0].starts_with("nabd-rs.service") && lines[0].contains("not-found"));
        assert!(lines[1].starts_with("nabz.service") && lines[1].ends_with("active       enabled"));
        assert!(lines[2].contains("inactive") && lines[2].ends_with("disabled"));
        Ok(())
    }
}
