//! `nabweb-rs appli-tool ACTION [ARGUMENT]`: what the interface may do as
//! root for the third-party applications and for SSH. Run by the tool
//! `nabweb-appli` (sudo, one rule without argument), which reads the
//! request on its standard input, checks its words, and starts this one
//! through `systemd-run`: in a unit of its own, out of the cgroup of
//! nabweb-rs, it finishes what it began even if nabweb-rs stops or the
//! request is given up. Paths are fixed ([`Places::default`]); nothing is
//! read from the environment.
//!
//! - `start NAME`, `stop NAME`: an installed application (delivered with
//!   nabz or installed from an address), its main unit: started and
//!   enabled; stopped and disabled (its socket and its service);
//! - `install NAME`, `reinstall NAME`: the publication follows on the
//!   standard input (`externes::encode`); admitted again here
//!   (`externes::admit`: signature, key kept, archive, manifest, program)
//!   before anything is written, then installed in `/opt/nabz-applis/NAME`
//!   through a temporary folder and a rename, its service unit written by
//!   nabz (never a socket: no web page for these). `install` refuses a version that is not newer than
//!   the installed one; `reinstall` allows it (asked explicitly);
//! - `uninstall NAME`: its units, its folder, its state, its key (its
//!   fingerprint kept: `externes::forgotten_fingerprint`);
//! - `recover-all` (at boot, `nabz-upgrade-reprise.service`): every
//!   application left half done by a cut is put back in order; one whose
//!   manifest is refused (invalid, or asking for a web page) is stopped and
//!   its units removed;
//! - `ssh on|off`: the SSH units found (`crate::ssh`), started and enabled,
//!   or stopped and disabled;
//! - `install_from_address yes|no`, `private_addresses yes|no`: the
//!   settings (`externes::Settings`). Allowing the installation, installing,
//!   and starting an application installed from an address are refused
//!   while PostgreSQL trusts every local connection (pg_hba.conf).
//!
//! What it writes on its outputs may go nowhere (nabweb-rs gone): every
//! write ignores its error, and the programs it runs write to pipes it
//! reads. Everything done or refused is logged (`ExternalPaths::log`).

use std::io::{Read, Seek, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, anyhow, bail, ensure};

use crate::applis::{self, AppliName, Kind, Origin};
use crate::externes::{self, Checked, ExternalPaths, KeyHistory, Setting, Settings};

/// Largest log: beyond, its older half goes.
const MAX_LOG: u64 = 64 * 1024;

/// Where the tool works.
#[derive(Debug, Clone)]
pub struct Places {
    /// The applications delivered with nabz: their names are taken.
    pub nabz: PathBuf,
    /// The applications installed from an address, their keys, settings
    /// and the log.
    pub external: ExternalPaths,
    /// The systemd units.
    pub units: PathBuf,
    /// `/var/lib`: the state folders (`StateDirectory`, under `private/`
    /// with `DynamicUser`).
    pub state: PathBuf,
    pub systemctl: PathBuf,
    /// `runuser`, to ask PostgreSQL where its pg_hba.conf is.
    pub runuser: PathBuf,
    /// `/etc/postgresql`: the configurations of the clusters, when
    /// PostgreSQL does not answer.
    pub postgresql: PathBuf,
}

impl Default for Places {
    fn default() -> Self {
        Places {
            nabz: PathBuf::from(applis::NABZ_DIR),
            external: ExternalPaths::default(),
            units: PathBuf::from("/etc/systemd/system"),
            state: PathBuf::from("/var/lib"),
            systemctl: PathBuf::from("/bin/systemctl"),
            runuser: PathBuf::from("/sbin/runuser"),
            postgresql: PathBuf::from("/etc/postgresql"),
        }
    }
}

/// `nabweb-rs appli-tool`: the request of nabweb-appli; the exit code (0:
/// done; 1: refused or failed, the reason on the error output).
pub fn main(action: &str, argument: Option<&str>) -> i32 {
    // A hangup (the session of sudo gone) does not stop the tool. Broken
    // pipes do not either: Rust ignores SIGPIPE, and nothing here panics
    // on a write that fails.
    let hangup = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .build()
        .and_then(|runtime| {
            let signal = runtime.block_on(async {
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup())
            })?;
            Ok((runtime, signal))
        });
    let places = Places::default();
    let request = format!("{action} {}", argument.unwrap_or_default());
    let result = dispatch(&places, action, argument, &mut std::io::stdin().lock());
    drop(hangup);
    match result {
        Ok(()) => 0,
        Err(error) => {
            log(&places, &format!("refused {}: {error:#}", request.trim()));
            let _ = writeln!(std::io::stderr().lock(), "{error:#}");
            1
        }
    }
}

fn dispatch(
    places: &Places,
    action: &str,
    argument: Option<&str>,
    input: &mut dyn Read,
) -> Result<()> {
    let argument_of = || argument.ok_or_else(|| anyhow!("{action}: an argument expected"));
    let name = || {
        let argument = argument_of()?;
        AppliName::parse(argument).ok_or_else(|| anyhow!("invalid name {argument:?}"))
    };
    let switch = |on: &str, off: &str| match argument_of()? {
        word if word == on => Ok(true),
        word if word == off => Ok(false),
        word => Err(anyhow!("{on} or {off}, not {word:?}")),
    };
    match action {
        "start" => start(places, &name()?),
        "stop" => stop(places, &name()?),
        "install" => install(places, &name()?, false, input),
        "reinstall" => install(places, &name()?, true, input),
        "uninstall" => uninstall(places, &name()?),
        "recover-all" if argument.is_none() => recover_all(places),
        "ssh" => ssh(places, switch("on", "off")?),
        _ => match Setting::parse(action) {
            Some(setting) => change_setting(places, setting, switch("yes", "no")?),
            None => bail!("unknown request {action:?}"),
        },
    }
}

/// A line in the log, with the date as `nabz-upgrade.log` writes it; the
/// log keeps its last half beyond MAX_LOG. A log that cannot be written
/// does not stop the action.
fn log(places: &Places, line: &str) {
    let path = &places.external.log;
    let now = jiff::Zoned::now().strftime("%Y-%m-%d %H:%M:%S");
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| {
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .mode(0o644)
                .open(path)
        })
        .and_then(|mut file| {
            writeln!(file, "{now} {line}")?;
            if file.metadata()?.len() > MAX_LOG {
                shorten_log(path)?;
            }
            Ok(())
        });
    if let Err(error) = written {
        let _ = writeln!(std::io::stderr().lock(), "{}: {error}", path.display());
    }
}

/// Keeps the last half of the log, from the start of a line.
fn shorten_log(path: &Path) -> std::io::Result<()> {
    let mut file = std::fs::File::open(path)?;
    let length = file.metadata()?.len();
    file.seek(std::io::SeekFrom::Start(length.saturating_sub(MAX_LOG / 2)))?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail)?;
    let start = tail
        .iter()
        .position(|&byte| byte == b'\n')
        .map_or(0, |end| end + 1);
    write_atomic(path, &tail[start..], 0o644).map_err(std::io::Error::other)
}

/// Runs systemctl, its outputs read (never a pipe that may be closed);
/// Ok if it succeeds, else the end of its error output.
fn systemctl(places: &Places, arguments: &[&str]) -> Result<()> {
    let output = Command::new(&places.systemctl)
        .args(arguments)
        .output()
        .with_context(|| format!("systemctl {}", arguments.join(" ")))?;
    ensure!(
        output.status.success(),
        "systemctl {}: {}",
        arguments.join(" "),
        crate::commands::error_tail(&output.stderr)
    );
    Ok(())
}

/// What systemctl writes on its standard output, "" if it cannot run.
fn systemctl_output(places: &Places, arguments: &[&str]) -> String {
    Command::new(&places.systemctl)
        .args(arguments)
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .unwrap_or_default()
}

/// Held while the tool changes the applications: one at a time, and none
/// during an upgrade of nabz (`nabz-upgrade` holds it).
struct Lock {
    _file: std::fs::File,
}

fn lock(places: &Places) -> Result<Lock> {
    create_folder(&places.external.applis)?;
    let path = places.external.lock();
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(&path)
        .with_context(|| path.display().to_string())?;
    rustix::fs::flock(&file, rustix::fs::FlockOperation::LockExclusive)
        .with_context(|| path.display().to_string())?;
    Ok(Lock { _file: file })
}

/// A folder for root, readable by all (0755), with its parents.
fn create_folder(path: &Path) -> Result<()> {
    std::fs::create_dir_all(path).with_context(|| path.display().to_string())?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
        .with_context(|| path.display().to_string())
}

/// Writes a file through a temporary one and a rename: the old content or
/// the new one, never half of it.
fn write_atomic(path: &Path, content: &[u8], mode: u32) -> Result<()> {
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".nouveau");
    let temporary = PathBuf::from(temporary);
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .mode(mode)
        .open(&temporary)
        .with_context(|| temporary.display().to_string())?;
    file.write_all(content)?;
    file.set_permissions(std::fs::Permissions::from_mode(mode))?;
    file.sync_all()?;
    std::fs::rename(&temporary, path).with_context(|| path.display().to_string())
}

/// Removes a file, a link (not what it points to) or a folder; absent:
/// nothing. Whether there was something.
fn remove(path: &Path) -> Result<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => {
            std::fs::remove_dir_all(path).with_context(|| path.display().to_string())?;
            Ok(true)
        }
        Ok(_) => {
            std::fs::remove_file(path).with_context(|| path.display().to_string())?;
            Ok(true)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error).with_context(|| path.display().to_string()),
    }
}

fn exists(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

fn is_folder(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir())
}

/// The paths of an application installed from an address.
struct Paths {
    folder: PathBuf,
    /// The new version, being written.
    fresh: PathBuf,
    /// The installed version, during an update.
    previous: PathBuf,
    /// The folder, during an uninstallation.
    removed: PathBuf,
    key: PathBuf,
    forgotten: PathBuf,
    service: PathBuf,
    /// Never written: removed if present (an application of this name
    /// may not have one).
    socket: PathBuf,
}

impl Paths {
    fn of(places: &Places, name: &AppliName) -> Paths {
        let applis = &places.external.applis;
        let hidden = |suffix: &str| applis.join(format!(".{name}.{suffix}"));
        Paths {
            folder: applis.join(name.as_str()),
            fresh: hidden("nouveau"),
            previous: hidden("ancien"),
            removed: hidden("supprime"),
            key: places.external.key(name),
            forgotten: places.external.forgotten(name),
            service: places.units.join(name.service_unit()),
            socket: places.units.join(name.socket_unit()),
        }
    }
}

/// Writes the service unit of an application (and removes a socket unit,
/// which none may have); whether something changed.
fn write_unit(paths: &Paths, unit: &str) -> Result<bool> {
    let mut changed = remove(&paths.socket)?;
    if std::fs::read_to_string(&paths.service).ok().as_deref() != Some(unit) {
        write_atomic(&paths.service, unit.as_bytes(), 0o644)?;
        changed = true;
    }
    Ok(changed)
}

/// Removes both units of an application, stopped and disabled first (the
/// failures are ignored: they may be missing); whether there was one.
fn remove_units(places: &Places, name: &AppliName, paths: &Paths) -> Result<bool> {
    for unit in [name.socket_unit(), name.service_unit()] {
        if places.units.join(&unit).exists() {
            let _ = systemctl(places, &["disable", "--now", &unit]);
        }
    }
    let service = remove(&paths.service)?;
    Ok(remove(&paths.socket)? || service)
}

/// The end of an uninstallation: units, state, key (its fingerprint kept),
/// then the folder renamed `.supprime`. Whether the units changed.
fn remove_rest(places: &Places, name: &AppliName, paths: &Paths) -> Result<bool> {
    let service = remove(&paths.service)?;
    let units_changed = remove(&paths.socket)? || service;
    // The state: with DynamicUser, in private/, and a link to it.
    let state = format!("nabz-appli-{name}");
    remove(&places.state.join("private").join(&state))?;
    remove(&places.state.join(&state))?;
    if let Ok(Some(key)) = externes::kept_key(&places.external, name) {
        write_atomic(&paths.forgotten, key.fingerprint().as_bytes(), 0o644)?;
    }
    remove(&paths.key)?;
    remove(&paths.removed)?;
    Ok(units_changed)
}

/// Puts the application `name` back in a consistent state after an action
/// cut short: the new version being written is dropped; the previous one
/// is put back if the new one did not take its place; an uninstallation
/// is finished (folder renamed `.supprime`, or a folder without its key:
/// never an old folder with the key of another author); a key without
/// folder (an installation cut) is forgotten; the units match the folder
/// in place: its service unit, or none (none either if its manifest is
/// refused: invalid, or asking for a web page).
fn recover(places: &Places, name: &AppliName) -> Result<()> {
    let paths = Paths::of(places, name);
    remove(&paths.fresh)?;
    if is_folder(&paths.previous) {
        if is_folder(&paths.folder) {
            remove(&paths.previous)?;
        } else {
            std::fs::rename(&paths.previous, &paths.folder)?;
            log(
                places,
                &format!("recovered {name}: previous version put back"),
            );
        }
    }
    if is_folder(&paths.folder) && !exists(&paths.key) {
        std::fs::rename(&paths.folder, &paths.removed)?;
    }
    let mut changed = false;
    if exists(&paths.removed) {
        changed |= remove_rest(places, name, &paths)?;
        log(
            places,
            &format!("recovered {name}: uninstallation finished"),
        );
    }
    if is_folder(&paths.folder) {
        match applis::read(&places.external.applis, name.as_str(), Origin::External) {
            Ok(_) => {
                changed |= write_unit(
                    &paths,
                    &applis::external_unit(&places.external.applis, name),
                )?;
            }
            Err(error) => {
                if remove_units(places, name, &paths)? {
                    changed = true;
                    log(
                        places,
                        &format!("recovered {name}: stopped, units removed: {error}"),
                    );
                } else {
                    log(places, &format!("recovered {name}: {error}"));
                }
            }
        }
    } else {
        if remove(&paths.key)? {
            log(
                places,
                &format!("recovered {name}: key of an unfinished installation forgotten"),
            );
        }
        let service = remove(&paths.service)?;
        changed |= remove(&paths.socket)? || service;
    }
    if changed {
        systemctl(places, &["daemon-reload"])?;
    }
    Ok(())
}

/// The names of the applications installed from an address, temporary
/// folders included (`.<name>.<suffix>`), and of the keys without
/// application.
fn names_present(places: &Places) -> Vec<AppliName> {
    let mut names = std::collections::BTreeSet::new();
    for folder in [&places.external.applis, &places.external.keys] {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let file_name = entry.file_name();
            let Some(text) = file_name.to_str() else {
                continue;
            };
            let base = text.strip_prefix('.').unwrap_or(text);
            let base = base.split('.').next().unwrap_or_default();
            if let Some(name) = AppliName::parse(base)
                && !text.ends_with(".oubliee")
                && text != ".verrou"
            {
                names.insert(name);
            }
        }
    }
    names.into_iter().collect()
}

/// `recover-all`: see the module.
fn recover_all(places: &Places) -> Result<()> {
    let _lock = lock(places)?;
    let mut failed = Vec::new();
    for name in names_present(places) {
        if applis::delivered_by_nabz(&places.nabz, &name) {
            continue;
        }
        if let Err(error) = recover(places, &name) {
            failed.push(format!("{name}: {error:#}"));
        }
    }
    ensure!(failed.is_empty(), "{}", failed.join("; "));
    Ok(())
}

/// The application `name`, delivered with nabz or installed from an
/// address, with its main unit present.
fn installed(places: &Places, name: &AppliName) -> Result<applis::Appli> {
    let folders = applis::Folders {
        nabz: &places.nabz,
        external: &places.external.applis,
    };
    let appli = applis::find(&folders, name.as_str())
        .map_err(|error| anyhow!("unknown third-party application {name}: {error}"))?;
    let main = appli.main_unit();
    ensure!(
        places.units.join(&main).is_file(),
        "{name}: its unit {main} is missing"
    );
    Ok(appli)
}

/// `start NAME`: its main unit (the socket of a page, the service of a
/// service), now and at every boot; one installed from an address, not
/// while PostgreSQL trusts every local connection.
fn start(places: &Places, name: &AppliName) -> Result<()> {
    let appli = installed(places, name)?;
    if appli.origin == Origin::External {
        refuse_trusting_postgresql(places)?;
    }
    let _lock = lock(places)?;
    systemctl(places, &["enable", "--now", &appli.main_unit()])?;
    log(places, &format!("started {name}"));
    Ok(())
}

/// `stop NAME`: its socket and its service stopped and disabled; the
/// program is stopped even if a disabling fails, and the failure told.
fn stop(places: &Places, name: &AppliName) -> Result<()> {
    let appli = installed(places, name)?;
    let _lock = lock(places)?;
    let socket = name.socket_unit();
    let service = name.service_unit();
    let mut failed = Vec::new();
    if places.units.join(&socket).is_file() {
        failed.extend(systemctl(places, &["disable", "--now", &socket]).err());
    }
    if appli.manifest.kind == Kind::Service {
        failed.extend(systemctl(places, &["disable", "--now", &service]).err());
    }
    failed.extend(systemctl(places, &["stop", &service]).err());
    log(places, &format!("stopped {name}"));
    match failed.first() {
        None => Ok(()),
        Some(error) => Err(anyhow!("{error:#}")),
    }
}

/// Stops an application without disabling it: an update cut short leaves
/// it starting with the rabbit as before. A failure is ignored: the unit
/// may be missing.
fn halt(places: &Places, name: &AppliName) {
    let _ = systemctl(places, &["stop", &name.service_unit()]);
}

/// Whether the main unit of an installed application is active: it is
/// started again after an update.
fn running(places: &Places, main_unit: &str) -> bool {
    systemctl_output(places, &["is-active", main_unit]) == "active"
}

/// The checked files in a new folder: folders 0755, the program 0755, the
/// other files 0644, all root's, written to the disk.
fn write_folder(folder: &Path, checked: &Checked) -> Result<()> {
    remove(folder)?;
    std::fs::create_dir(folder).with_context(|| folder.display().to_string())?;
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o755))?;
    for relative in &checked.folders {
        let path = folder.join(relative);
        std::fs::create_dir(&path).with_context(|| path.display().to_string())?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
    }
    let program = checked.name.program();
    for file in &checked.files {
        let path = folder.join(&file.path);
        let mode = if file.path == program { 0o755 } else { 0o644 };
        let mut output = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(mode)
            .open(&path)
            .with_context(|| path.display().to_string())?;
        output.write_all(&file.data)?;
        output.set_permissions(std::fs::Permissions::from_mode(mode))?;
        output.sync_all()?;
    }
    std::fs::File::open(folder)?.sync_all()?;
    Ok(())
}

/// The address a publication comes from, as nabweb-rs normalised it:
/// `https://`, printable, logged as such.
fn check_source(source: &str) -> Result<()> {
    ensure!(
        source.starts_with("https://") && !source.chars().any(char::is_control),
        "the source must be an https:// address without control characters"
    );
    Ok(())
}

/// `install NAME` and `reinstall NAME`: see the module.
fn install(
    places: &Places,
    name: &AppliName,
    any_version: bool,
    input: &mut dyn Read,
) -> Result<()> {
    ensure!(
        Settings::read(&places.external.settings).install_from_address,
        "installation from an address is not allowed (Connections page)"
    );
    refuse_trusting_postgresql(places)?;
    let (source, publication) = externes::decode(input).context("reading the publication")?;
    check_source(&source)?;
    let _lock = lock(places)?;
    recover(places, name)?;
    let externes::Admitted { checked, history } =
        externes::admit(&publication, &places.nabz, &places.external)?;
    ensure!(
        checked.name == *name,
        "the archive holds {}, not {name}",
        checked.name
    );
    // The key is all that is still needed of the publication.
    let externes::Publication { key: pem, .. } = publication;
    let paths = Paths::of(places, name);
    let manifest = &checked.manifest;
    let installed = applis::read(&places.external.applis, name.as_str(), Origin::External).ok();
    if let Some(installed) = &installed
        && !any_version
    {
        let installed = &installed.manifest.version;
        ensure!(
            externes::is_newer(&manifest.version, installed) == Some(true),
            "version {} is not newer than the installed {installed} (reinstall to allow it)",
            manifest.version
        );
    }
    let unit = applis::external_unit(&places.external.applis, name);
    let program = paths.folder.join(name.program());
    let units = applis::Units {
        service: unit,
        socket: None,
    };
    applis::check_units(name, manifest, &program.to_string_lossy(), &units)
        .map_err(anyhow::Error::msg)?;
    let update = is_folder(&paths.folder);
    let main_unit = name.service_unit();
    let was_running = installed.is_some() && running(places, &main_unit);

    write_folder(&paths.fresh, &checked)?;
    // The key before the folder: a key without folder is forgotten by
    // `recover`, a folder without key is uninstalled by it.
    if history != KeyHistory::Kept {
        create_folder(&places.external.keys)?;
        write_atomic(&paths.key, &pem, 0o644)?;
    }
    let swapped = (|| -> Result<()> {
        if update {
            halt(places, name);
            std::fs::rename(&paths.folder, &paths.previous)?;
        }
        // The folder in place: the installation is done; the units follow
        // it.
        std::fs::rename(&paths.fresh, &paths.folder)?;
        write_unit(&paths, &units.service)?;
        systemctl(places, &["daemon-reload"])
    })();
    if let Err(error) = swapped {
        roll_back(places, name, &paths, update, history != KeyHistory::Kept);
        if was_running {
            let _ = systemctl(places, &["start", &main_unit]);
        }
        return Err(error.context(format!("installing {name}: the previous state is back")));
    }
    remove(&paths.previous)?;
    remove(&paths.forgotten)?;
    log(
        places,
        &format!(
            "{event} {name} {version} ({kind}, {files} files, {size} bytes) from {source}, fingerprint {print}{warning}",
            event = if update { "updated" } else { "installed" },
            version = manifest.version,
            kind = applis::kind_label(manifest.kind),
            files = checked.files.len(),
            size = checked.size(),
            print = checked.key.fingerprint(),
            warning = match &history {
                KeyHistory::OtherThanForgotten(forgotten) => {
                    format!(
                        " (another key than the one forgotten at its uninstallation, {forgotten})"
                    )
                }
                _ => String::new(),
            },
        ),
    );
    if was_running {
        systemctl(places, &["start", &main_unit])?;
        log(places, &format!("started {name}"));
    }
    Ok(())
}

/// Undoes an installation that failed after its new folder was written:
/// the previous version back in place (an update), or nothing left of the
/// new one (a first installation, its key included if it wrote it); the
/// units of what is in place. Failures are logged: `recover` will finish.
fn roll_back(places: &Places, name: &AppliName, paths: &Paths, update: bool, wrote_key: bool) {
    let undone = (|| -> Result<()> {
        if update {
            if is_folder(&paths.previous) {
                remove(&paths.folder)?;
                std::fs::rename(&paths.previous, &paths.folder)?;
            }
        } else {
            remove(&paths.folder)?;
            if wrote_key {
                remove(&paths.key)?;
            }
        }
        remove(&paths.fresh)?;
        recover(places, name)
    })();
    if let Err(error) = undone {
        log(
            places,
            &format!("recovered {name}: rollback incomplete: {error:#}"),
        );
    }
}

/// `uninstall NAME`: see the module. Possible whatever the settings.
fn uninstall(places: &Places, name: &AppliName) -> Result<()> {
    ensure!(
        !applis::delivered_by_nabz(&places.nabz, name),
        "{name}: an application delivered with nabz"
    );
    let _lock = lock(places)?;
    let paths = Paths::of(places, name);
    let present = [
        &paths.folder,
        &paths.fresh,
        &paths.previous,
        &paths.removed,
        &paths.key,
        &paths.service,
        &paths.socket,
    ]
    .into_iter()
    .any(|path| exists(path));
    ensure!(present, "{name}: not installed");
    recover(places, name)?;
    let service = name.service_unit();
    let _ = systemctl(places, &["disable", "--now", &service]);
    let _ = systemctl(places, &["stop", &service]);
    // First out of the list of the applications: from here, a cut is
    // finished by `recover`.
    if is_folder(&paths.folder) {
        std::fs::rename(&paths.folder, &paths.removed)?;
    }
    if remove_rest(places, name, &paths)? {
        systemctl(places, &["daemon-reload"])?;
    }
    let _ = systemctl(places, &["reset-failed", &name.service_unit()]);
    log(
        places,
        &format!("uninstalled {name} (units, folder, state, key)"),
    );
    Ok(())
}

/// `ssh on|off`: see the module.
fn ssh(places: &Places, on: bool) -> Result<()> {
    let found: Vec<&str> = crate::ssh::SSH_UNITS
        .into_iter()
        .filter(|unit| {
            crate::ssh::is_loaded(&systemctl_output(
                places,
                &["show", "--property=LoadState", "--value", unit],
            ))
        })
        .collect();
    ensure!(
        !found.is_empty(),
        "no SSH server found ({})",
        crate::ssh::SSH_UNITS.join(", ")
    );
    let action = if on { "enable" } else { "disable" };
    let failed: Vec<String> = found
        .iter()
        .filter_map(|unit| systemctl(places, &[action, "--now", unit]).err())
        .map(|error| format!("{error:#}"))
        .collect();
    log(
        places,
        &format!(
            "ssh {} {}{}",
            if on { "on" } else { "off" },
            found.join(" "),
            if failed.is_empty() { "" } else { " (failed)" }
        ),
    );
    ensure!(failed.is_empty(), "{}", failed.join("; "));
    Ok(())
}

/// The `pg_hba.conf` files PostgreSQL may use: the one it says (`SHOW
/// hba_file`, as postgres), else those of the clusters of
/// `/etc/postgresql`.
fn hba_files(places: &Places) -> Vec<PathBuf> {
    let said = Command::new(&places.runuser)
        .args(["-u", "postgres", "--", "psql", "-XtAc", "SHOW hba_file"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .filter(|path| path.starts_with('/'));
    if let Some(path) = said {
        return vec![PathBuf::from(path)];
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(&places.postgresql)
        .into_iter()
        .flatten()
        .flatten()
        .map(|version| version.path().join("main/pg_hba.conf"))
        .filter(|path| path.is_file())
        .collect();
    files.sort();
    files
}

/// The active lines of a pg_hba.conf whose method is `trust`: a connection
/// of any program of the rabbit (a service among them) would be accepted
/// without password.
pub fn trusting_lines(hba: &str) -> Vec<String> {
    hba.lines()
        .filter_map(|line| {
            let active = line.split('#').next().unwrap_or_default();
            let fields: Vec<&str> = active.split_whitespace().collect();
            let method = match *fields.first()? {
                "local" => fields.get(3),
                kind if kind.starts_with("host") => match fields.get(3) {
                    // An address and a separate mask.
                    Some(address)
                        if !address.contains('/')
                            && address.parse::<std::net::IpAddr>().is_ok() =>
                    {
                        fields.get(5)
                    }
                    _ => fields.get(4),
                },
                _ => None,
            }?;
            (*method == "trust").then(|| active.trim().to_owned())
        })
        .collect()
}

/// Refused while a pg_hba.conf PostgreSQL may use has a `trust` line: a
/// service could read and change the settings of nabz. Checked when the
/// installation from an address is allowed, and again at every
/// installation and every start of an application installed from an
/// address (the file may have changed since).
fn refuse_trusting_postgresql(places: &Places) -> Result<()> {
    for file in hba_files(places) {
        let text = std::fs::read_to_string(&file).with_context(|| file.display().to_string())?;
        let trusting = trusting_lines(&text);
        ensure!(
            trusting.is_empty(),
            "PostgreSQL trusts the connections of every program of the rabbit ({}: {}): \
             switch it to peer first (docs/applications-tierces.md, PostgreSQL)",
            file.display(),
            trusting.join(" | ")
        );
    }
    Ok(())
}

/// `install_from_address yes|no`, `private_addresses yes|no`.
fn change_setting(places: &Places, setting: Setting, on: bool) -> Result<()> {
    if setting == Setting::InstallFromAddress && on {
        refuse_trusting_postgresql(places)?;
    }
    let path = &places.external.settings;
    let mut settings = Settings::read(path);
    settings.set(setting, on);
    if let Some(parent) = path.parent() {
        create_folder(parent)?;
    }
    write_atomic(path, settings.render().as_bytes(), 0o644)?;
    log(
        places,
        &format!("setting {}={}", setting.key(), externes::yes_no(on)),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::externes::tests::{Author, Item, example, example_version, paths_in};

    /// Places in a temporary folder, and a fake systemctl that writes its
    /// arguments to `systemctl.log`, keeps the units enabled in
    /// `enabled/` and active in `active/`, says `loaded` for the SSH units
    /// named in the file `ssh`, and fails an action whose file `fail-<action>`
    /// exists.
    fn places(directory: &Path) -> anyhow::Result<Places> {
        let places = Places {
            nabz: directory.join("nabz"),
            external: paths_in(directory),
            units: directory.join("units"),
            state: directory.join("var-lib"),
            systemctl: directory.join("systemctl"),
            runuser: directory.join("runuser"),
            postgresql: directory.join("postgresql"),
        };
        for folder in ["units", "enabled", "active", "nabz/sudoku"] {
            std::fs::create_dir_all(directory.join(folder))?;
        }
        let dir = directory.display();
        std::fs::write(
            &places.systemctl,
            format!(
                "#!/bin/sh\n\
                 echo \"$*\" >> '{dir}/systemctl.log'\n\
                 [ -e '{dir}/fail-'\"$1\" ] && {{ echo \"$1 failed\" >&2; exit 1; }}\n\
                 case \"$1\" in\n\
                 is-enabled) [ -e '{dir}/enabled/'\"$2\" ] && echo enabled || echo disabled;;\n\
                 is-active) [ -e '{dir}/active/'\"$2\" ] && echo active || echo inactive;;\n\
                 show) grep -qx \"$4\" '{dir}/ssh' 2>/dev/null && echo loaded || echo not-found;;\n\
                 enable) touch '{dir}/enabled/'\"$3\" '{dir}/active/'\"$3\";;\n\
                 disable) rm -f '{dir}/enabled/'\"$3\" '{dir}/active/'\"$3\";;\n\
                 start) touch '{dir}/active/'\"$2\";;\n\
                 stop) rm -f '{dir}/active/'\"$2\";;\n\
                 esac\n\
                 exit 0\n"
            ),
        )?;
        std::fs::set_permissions(&places.systemctl, std::fs::Permissions::from_mode(0o755))?;
        Ok(places)
    }

    /// The calls of systemctl since the last time.
    fn calls(directory: &Path) -> String {
        let log = directory.join("systemctl.log");
        let calls = std::fs::read_to_string(&log).unwrap_or_default();
        let _ = std::fs::remove_file(&log);
        calls
    }

    fn request(places: &Places, action: &str, argument: &str) -> anyhow::Result<()> {
        dispatch(places, action, Some(argument), &mut std::io::empty())
    }

    fn allow_installation(places: &Places) -> anyhow::Result<()> {
        request(places, "install_from_address", "yes")
    }

    fn install_publication(
        places: &Places,
        action: &str,
        name: &str,
        publication: &externes::Publication,
    ) -> anyhow::Result<()> {
        let input =
            externes::encode("https://potager.example/clignote/", publication.clone()).concat();
        dispatch(places, action, Some(name), &mut input.as_slice())
    }

    fn clignote() -> anyhow::Result<AppliName> {
        AppliName::parse("clignote").ok_or_else(|| anyhow!("name"))
    }

    fn installed_version(places: &Places) -> Option<String> {
        applis::read(&places.external.applis, "clignote", Origin::External)
            .ok()
            .map(|appli| appli.manifest.version)
    }

    /// Every file under `directory`, relative, sorted (links not
    /// followed).
    fn tree(directory: &Path) -> Vec<String> {
        let mut found = Vec::new();
        let mut stack = vec![directory.to_owned()];
        while let Some(folder) = stack.pop() {
            for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                let path = entry.path();
                if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    stack.push(path.clone());
                }
                found.push(
                    path.strip_prefix(directory)
                        .map(|path| path.display().to_string())
                        .unwrap_or_default(),
                );
            }
        }
        found.sort();
        found
    }

    #[test]
    fn installation_refusee_par_defaut() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let places = places(directory.path())?;
        let publication = example(&Author::new(7)?, &[])?;
        let refused = install_publication(&places, "install", "clignote", &publication);
        assert!(format!("{refused:?}").contains("installation from an address is not allowed"));
        assert!(!places.external.applis.join("clignote").exists());
        allow_installation(&places)?;
        assert!(Settings::read(&places.external.settings).install_from_address);
        install_publication(&places, "install", "clignote", &publication)?;
        request(&places, "install_from_address", "no")?;
        assert!(install_publication(&places, "reinstall", "clignote", &publication).is_err());
        // Uninstalling stays possible.
        request(&places, "uninstall", "clignote")?;
        Ok(())
    }

    #[test]
    fn installation_mise_a_jour_desinstallation() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let places = places(directory.path())?;
        allow_installation(&places)?;
        calls(directory.path());
        let author = Author::new(7)?;
        let publication = example(&author, &[Item::File("clignote/share/a.txt", b"a")])?;
        install_publication(&places, "install", "clignote", &publication)?;
        let name = clignote()?;
        let folder = places.external.applis.join("clignote");
        let mode = |path: &Path| -> anyhow::Result<u32> {
            Ok(std::fs::metadata(path)?.permissions().mode() & 0o7777)
        };
        assert_eq!(mode(&folder.join("nabz-clignote"))?, 0o755);
        assert_eq!(mode(&folder.join("manifeste.json"))?, 0o644);
        assert_eq!(mode(&folder.join("share"))?, 0o755);
        assert_eq!(std::fs::read(folder.join("share/a.txt"))?, b"a");
        // The units are those of nabz, the key is kept, nothing started.
        assert_eq!(
            std::fs::read_to_string(places.units.join("nabz-appli-clignote.service"))?,
            applis::external_unit(&places.external.applis, &name)
        );
        assert!(!places.units.join("nabz-appli-clignote.socket").exists());
        assert_eq!(
            std::fs::read_to_string(places.external.key(&name))?,
            author.pem()
        );
        assert_eq!(calls(directory.path()), "daemon-reload\n");
        let log = std::fs::read_to_string(&places.external.log)?;
        assert!(
            log.contains("installed clignote 1.0.0 (service, 4 files"),
            "{log}"
        );
        assert!(
            log.contains("from https://potager.example/clignote/"),
            "{log}"
        );
        // The date as nabz-upgrade.log writes it.
        let date = log
            .lines()
            .last()
            .unwrap_or_default()
            .get(..19)
            .unwrap_or_default();
        assert!(
            jiff::civil::DateTime::strptime("%Y-%m-%d %H:%M:%S", date).is_ok(),
            "{log}"
        );

        // Started, then updated by the same author: stopped without being
        // disabled (a cut leaves it starting with the rabbit), started again.
        request(&places, "start", "clignote")?;
        calls(directory.path());
        let update = example_version(&author, "1.0.1", &[])?;
        install_publication(&places, "install", "clignote", &update)?;
        assert!(
            !folder.join("share").exists(),
            "the files of before are gone"
        );
        let update_calls = calls(directory.path());
        assert!(!update_calls.contains("disable"), "{update_calls}");
        assert!(
            update_calls.ends_with("daemon-reload\nstart nabz-appli-clignote.service\n"),
            "{update_calls}"
        );
        assert!(
            directory
                .path()
                .join("enabled/nabz-appli-clignote.service")
                .exists()
        );
        assert!(std::fs::read_to_string(&places.external.log)?.contains("updated clignote 1.0.1"));

        // The same version, or an older one: refused, unless reinstalled.
        for version in ["1.0.1", "1.0.0"] {
            let older = example_version(&author, version, &[])?;
            let refused = install_publication(&places, "install", "clignote", &older);
            assert!(format!("{refused:?}").contains("not newer"), "{refused:?}");
            assert_eq!(installed_version(&places).as_deref(), Some("1.0.1"));
        }
        install_publication(&places, "reinstall", "clignote", &example(&author, &[])?)?;
        assert_eq!(installed_version(&places).as_deref(), Some("1.0.0"));

        // Another author: refused, nothing changed.
        let impostor =
            example_version(&Author::new(8)?, "2.0.0", &[Item::File("clignote/x", b"x")])?;
        let refused = install_publication(&places, "install", "clignote", &impostor);
        assert!(
            format!("{refused:?}").contains("another key"),
            "{refused:?}"
        );
        assert!(!folder.join("x").exists());
        assert_eq!(
            std::fs::read_to_string(places.external.key(&name))?,
            author.pem()
        );

        // Uninstalled: nothing left of it, its state neither; the
        // fingerprint of its key kept.
        let private = places.state.join("private/nabz-appli-clignote");
        std::fs::create_dir_all(&private)?;
        std::fs::write(private.join("etat.json"), "{}")?;
        std::os::unix::fs::symlink(&private, places.state.join("nabz-appli-clignote"))?;
        calls(directory.path());
        request(&places, "uninstall", "clignote")?;
        assert_eq!(tree(&places.external.applis), [".verrou"]);
        assert!(tree(&places.units).is_empty());
        assert_eq!(tree(&places.external.keys), ["clignote.oubliee"]);
        assert_eq!(
            std::fs::read_to_string(places.external.forgotten(&name))?,
            author.public().fingerprint()
        );
        assert_eq!(tree(&places.state), ["private"]);
        assert!(calls(directory.path()).starts_with(
            "disable --now nabz-appli-clignote.service\n\
             stop nabz-appli-clignote.service\n\
             daemon-reload\n"
        ));
        // Another author may now install it: the log says it is not the
        // key forgotten; installed, the fingerprint forgotten goes.
        install_publication(&places, "install", "clignote", &impostor)?;
        assert!(folder.join("x").exists());
        assert!(
            std::fs::read_to_string(&places.external.log)?
                .contains("another key than the one forgotten at its uninstallation")
        );
        assert!(!places.external.forgotten(&name).exists());
        // Once uninstalled, unknown.
        request(&places, "uninstall", "clignote")?;
        assert!(request(&places, "uninstall", "clignote").is_err());
        Ok(())
    }

    /// An update that fails after the program was stopped: the previous
    /// version back, started again; a first installation that fails:
    /// nothing left, its key neither.
    #[test]
    fn installation_en_erreur() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let places = places(directory.path())?;
        allow_installation(&places)?;
        let author = Author::new(7)?;
        let name = clignote()?;
        install_publication(&places, "install", "clignote", &example(&author, &[])?)?;
        request(&places, "start", "clignote")?;
        calls(directory.path());
        std::fs::write(directory.path().join("fail-daemon-reload"), "")?;
        let update = example_version(&author, "1.0.1", &[])?;
        let failed = install_publication(&places, "install", "clignote", &update);
        assert!(
            format!("{failed:?}").contains("the previous state is back"),
            "{failed:?}"
        );
        assert_eq!(installed_version(&places).as_deref(), Some("1.0.0"));
        assert!(calls(directory.path()).ends_with("start nabz-appli-clignote.service\n"));
        assert!(
            directory
                .path()
                .join("enabled/nabz-appli-clignote.service")
                .exists()
        );
        assert!(
            directory
                .path()
                .join("active/nabz-appli-clignote.service")
                .exists()
        );
        assert!(
            tree(&places.external.applis)
                .iter()
                .all(|path| !path.starts_with(".clignote"))
        );
        // A first installation.
        std::fs::remove_file(directory.path().join("fail-daemon-reload"))?;
        request(&places, "uninstall", "clignote")?;
        std::fs::write(directory.path().join("fail-daemon-reload"), "")?;
        assert!(install_publication(&places, "install", "clignote", &update).is_err());
        assert_eq!(tree(&places.external.applis), [".verrou"]);
        assert!(!places.external.key(&name).exists());
        assert!(tree(&places.units).is_empty());
        Ok(())
    }

    #[test]
    fn noms_refuses() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let places = places(directory.path())?;
        allow_installation(&places)?;
        let publication = example(&Author::new(7)?, &[])?;
        // Another name than the archive's, a name of nabz, invalid names.
        assert!(install_publication(&places, "install", "potager", &publication).is_err());
        assert!(request(&places, "uninstall", "sudoku").is_err());
        assert!(install_publication(&places, "install", "sudoku", &publication).is_err());
        for name in [
            "",
            "../clignote",
            "Clignote",
            ".clignote.nouveau",
            "clignote extra",
        ] {
            assert!(
                install_publication(&places, "install", name, &publication).is_err(),
                "{name}"
            );
            for action in ["uninstall", "start", "stop"] {
                assert!(request(&places, action, name).is_err(), "{action} {name}");
            }
        }
        for (action, argument) in [
            ("restart", "clignote"),
            ("ssh", "maybe"),
            ("ssh", "yes"),
            ("install_from_address", "on"),
            ("private_addresses", ""),
            ("external", "yes"),
            ("rm", "-rf"),
            ("recover-all", "clignote"),
        ] {
            assert!(
                request(&places, action, argument).is_err(),
                "{action} {argument}"
            );
        }
        assert!(dispatch(&places, "start", None, &mut std::io::empty()).is_err());
        assert!(
            tree(&places.external.applis)
                .iter()
                .all(|path| path == ".verrou")
        );
        // The source must be the https:// address, without control
        // characters (it is logged).
        for source in ["http://potager.example/", "https://potager.example/\nfaux"] {
            let input = externes::encode(source, publication.clone()).concat();
            let refused = dispatch(&places, "install", Some("clignote"), &mut input.as_slice());
            assert!(format!("{refused:?}").contains("source"), "{source:?}");
        }
        assert!(!places.external.applis.join("clignote").exists());
        Ok(())
    }

    /// Start and stop: the main unit of a page (delivered with nabz) or of
    /// a service (installed from an address); refused without its unit.
    #[test]
    fn demarrer_arreter() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let places = places(directory.path())?;
        std::fs::write(
            places.nabz.join("sudoku/manifeste.json"),
            r#"{"title": {"fr": "Sudoku", "en": "Sudoku"}, "description": {"fr": "Grilles.", "en": "Grids."}, "version": "1.0.0"}"#,
        )?;
        assert!(request(&places, "start", "sudoku").is_err(), "no unit");
        std::fs::write(places.units.join("nabz-appli-sudoku.socket"), "")?;
        calls(directory.path());
        request(&places, "start", "sudoku")?;
        assert_eq!(
            calls(directory.path()),
            "enable --now nabz-appli-sudoku.socket\n"
        );
        request(&places, "stop", "sudoku")?;
        assert_eq!(
            calls(directory.path()),
            "disable --now nabz-appli-sudoku.socket\nstop nabz-appli-sudoku.service\n"
        );
        // A service installed from an address.
        allow_installation(&places)?;
        install_publication(
            &places,
            "install",
            "clignote",
            &example(&Author::new(7)?, &[])?,
        )?;
        calls(directory.path());
        request(&places, "start", "clignote")?;
        assert_eq!(
            calls(directory.path()),
            "enable --now nabz-appli-clignote.service\n"
        );
        // A disabling that fails: the program is stopped all the same, the
        // failure told.
        std::fs::write(directory.path().join("fail-disable"), "")?;
        let failed = request(&places, "stop", "clignote");
        assert!(
            format!("{failed:?}").contains("disable failed"),
            "{failed:?}"
        );
        assert_eq!(
            calls(directory.path()),
            "disable --now nabz-appli-clignote.service\nstop nabz-appli-clignote.service\n"
        );
        assert!(request(&places, "start", "absente").is_err());
        Ok(())
    }

    /// Whatever step an installation is cut at, the next request finds an
    /// application fully installed (old or new version) or not installed
    /// at all: never half of it.
    #[test]
    fn installation_coupee() -> anyhow::Result<()> {
        let author = Author::new(7)?;
        let name = clignote()?;
        let consistent = |places: &Places| -> anyhow::Result<Option<String>> {
            recover(places, &name)?;
            let paths = Paths::of(places, &name);
            let hidden: Vec<String> = tree(&places.external.applis)
                .into_iter()
                .filter(|path| path.starts_with(".clignote"))
                .collect();
            assert!(hidden.is_empty(), "{hidden:?}");
            if is_folder(&paths.folder) {
                let appli = applis::read(&places.external.applis, "clignote", Origin::External)
                    .map_err(anyhow::Error::msg)?;
                assert_eq!(
                    std::fs::read_to_string(&paths.service)?,
                    applis::external_unit(&places.external.applis, &name)
                );
                assert!(paths.key.exists());
                Ok(Some(appli.manifest.version))
            } else {
                assert!(!paths.key.exists() && !paths.service.exists() && !paths.socket.exists());
                Ok(None)
            }
        };
        // The states a cut leaves, step by step (see `install`): the new
        // folder written, the key written, the old folder moved away, the
        // new one in place before its units.
        for step in 0..5 {
            for update in [false, true] {
                let directory = tempfile::tempdir()?;
                let places = places(directory.path())?;
                allow_installation(&places)?;
                create_folder(&places.external.applis)?;
                let paths = Paths::of(&places, &name);
                if update {
                    install_publication(&places, "install", "clignote", &example(&author, &[])?)?;
                }
                let checked = externes::verify(&example_version(&author, "1.0.1", &[])?)?;
                if step >= 1 {
                    write_folder(&paths.fresh, &checked)?;
                }
                if step >= 2 && !update {
                    create_folder(&places.external.keys)?;
                    std::fs::write(&paths.key, author.pem())?;
                }
                if step >= 3 && update {
                    std::fs::rename(&paths.folder, &paths.previous)?;
                }
                if step >= 4 {
                    std::fs::rename(&paths.fresh, &paths.folder)?;
                    std::fs::remove_file(&paths.service).ok();
                }
                let state = consistent(&places)?;
                let expected = match (update, step >= 4) {
                    (_, true) => Some("1.0.1"),
                    (true, false) => Some("1.0.0"),
                    (false, false) => None,
                };
                assert_eq!(state.as_deref(), expected, "step {step}, update {update}");
                // And it can be installed again.
                install_publication(&places, "reinstall", "clignote", &example(&author, &[])?)?;
                assert_eq!(consistent(&places)?.as_deref(), Some("1.0.0"));
            }
        }
        // Units left by an uninstallation cut short: removed.
        let directory = tempfile::tempdir()?;
        let places = places(directory.path())?;
        let paths = Paths::of(&places, &name);
        std::fs::write(&paths.service, "[Unit]\n")?;
        assert_eq!(consistent(&places)?, None);
        Ok(())
    }

    /// An uninstallation cut short is finished by the next request, or at
    /// boot: never the old folder with the key of an impostor.
    #[test]
    fn desinstallation_coupee() -> anyhow::Result<()> {
        let author = Author::new(7)?;
        let impostor =
            example_version(&Author::new(8)?, "1.0.0", &[Item::File("clignote/x", b"x")])?;
        let name = clignote()?;
        // Cut after the folder was renamed `.supprime`, or (an older order)
        // after the key was removed.
        for cut in ["supprime", "sans clé"] {
            let directory = tempfile::tempdir()?;
            let places = places(directory.path())?;
            allow_installation(&places)?;
            install_publication(
                &places,
                "install",
                "clignote",
                &example(&author, &[Item::File("clignote/vieux", b"v")])?,
            )?;
            let paths = Paths::of(&places, &name);
            let state = places.state.join("private/nabz-appli-clignote");
            std::fs::create_dir_all(&state)?;
            if cut == "supprime" {
                std::fs::rename(&paths.folder, &paths.removed)?;
            } else {
                std::fs::remove_file(&paths.key)?;
            }
            // The impostor comes next: a new installation, from scratch.
            install_publication(&places, "install", "clignote", &impostor)?;
            assert!(paths.folder.join("x").exists(), "{cut}");
            assert!(!paths.folder.join("vieux").exists(), "{cut}");
            assert!(!state.exists(), "{cut}: the state of before is gone");
            assert_eq!(
                std::fs::read_to_string(&paths.key)?,
                Author::new(8)?.pem(),
                "{cut}"
            );
            assert!(
                tree(&places.external.applis)
                    .iter()
                    .all(|path| !path.starts_with(".clignote"))
            );
        }
        Ok(())
    }

    /// At boot, every application half done is put back in order; a
    /// folder kept aside by a cut update comes back.
    #[test]
    fn reprise_au_demarrage() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let places = places(directory.path())?;
        allow_installation(&places)?;
        let author = Author::new(7)?;
        install_publication(&places, "install", "clignote", &example(&author, &[])?)?;
        let name = clignote()?;
        let paths = Paths::of(&places, &name);
        std::fs::rename(&paths.folder, &paths.previous)?;
        std::fs::create_dir_all(places.external.applis.join(".autre.nouveau"))?;
        std::fs::write(places.external.keys.join("orpheline.pub"), author.pem())?;
        dispatch(&places, "recover-all", None, &mut std::io::empty())?;
        assert_eq!(installed_version(&places).as_deref(), Some("1.0.0"));
        assert_eq!(
            tree(&places.external.applis),
            [
                ".verrou",
                "clignote",
                "clignote/LISEZMOI",
                "clignote/manifeste.json",
                "clignote/nabz-clignote"
            ]
        );
        assert_eq!(tree(&places.external.keys), ["clignote.pub"]);
        Ok(())
    }

    /// An application installed from an address whose manifest asks for a
    /// web page (none can be installed so: left by hand, or by an earlier
    /// version) is refused: at boot it is stopped and disabled, its units
    /// (socket included) removed; it cannot be started, only uninstalled.
    #[test]
    fn page_externe_refusee() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let places = places(directory.path())?;
        let folder = places.external.applis.join("vitrine");
        std::fs::create_dir_all(&folder)?;
        std::fs::write(
            folder.join("manifeste.json"),
            r#"{"title": {"fr": "Vitrine", "en": "Showcase"}, "description": {"fr": "Une page.", "en": "A page."}, "version": "1.0.0"}"#,
        )?;
        std::fs::create_dir_all(&places.external.keys)?;
        std::fs::write(
            places.external.keys.join("vitrine.pub"),
            Author::new(7)?.pem(),
        )?;
        for unit in ["nabz-appli-vitrine.socket", "nabz-appli-vitrine.service"] {
            std::fs::write(places.units.join(unit), "[Unit]\n")?;
            std::fs::write(directory.path().join("enabled").join(unit), "")?;
        }
        calls(directory.path());
        dispatch(&places, "recover-all", None, &mut std::io::empty())?;
        assert_eq!(
            calls(directory.path()),
            "disable --now nabz-appli-vitrine.socket\n\
             disable --now nabz-appli-vitrine.service\n\
             daemon-reload\n"
        );
        assert!(tree(&places.units).is_empty());
        assert!(tree(&directory.path().join("enabled")).is_empty());
        let log = std::fs::read_to_string(&places.external.log)?;
        assert!(
            log.contains("recovered vitrine: stopped, units removed"),
            "{log}"
        );
        assert!(log.contains("a web page"), "{log}");
        assert!(request(&places, "start", "vitrine").is_err());
        // Nothing more at the next boot; uninstalled on request.
        dispatch(&places, "recover-all", None, &mut std::io::empty())?;
        assert_eq!(calls(directory.path()), "");
        request(&places, "uninstall", "vitrine")?;
        assert_eq!(tree(&places.external.applis), [".verrou"]);
        Ok(())
    }

    #[test]
    fn ssh_detecte() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let places = places(directory.path())?;
        assert!(request(&places, "ssh", "off").is_err());
        std::fs::write(directory.path().join("ssh"), "dropbear.service\n")?;
        calls(directory.path());
        request(&places, "ssh", "off")?;
        assert_eq!(
            calls(directory.path()),
            "show --property=LoadState --value dropbear.service\n\
             show --property=LoadState --value ssh.socket\n\
             show --property=LoadState --value ssh.service\n\
             disable --now dropbear.service\n"
        );
        std::fs::write(directory.path().join("ssh"), "ssh.socket\nssh.service\n")?;
        request(&places, "ssh", "on")?;
        assert!(
            calls(directory.path())
                .ends_with("enable --now ssh.socket\nenable --now ssh.service\n")
        );
        assert!(
            std::fs::read_to_string(&places.external.log)?
                .contains("ssh on ssh.socket ssh.service")
        );
        Ok(())
    }

    #[test]
    fn reglages() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let places = places(directory.path())?;
        request(&places, "private_addresses", "yes")?;
        assert_eq!(
            Settings::read(&places.external.settings),
            Settings {
                install_from_address: false,
                private_addresses: true
            }
        );
        let mode = std::fs::metadata(&places.external.settings)?
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o644);
        request(&places, "install_from_address", "yes")?;
        request(&places, "private_addresses", "no")?;
        assert_eq!(
            Settings::read(&places.external.settings),
            Settings {
                install_from_address: true,
                private_addresses: false
            }
        );
        assert!(
            std::fs::read_to_string(&places.external.log)?.contains("setting private_addresses=no")
        );
        Ok(())
    }

    /// Installing from an address is refused while PostgreSQL trusts
    /// every local connection: a service could read and change the
    /// settings of nabz.
    #[test]
    fn postgresql_en_confiance() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let places = places(directory.path())?;
        let hba = places.postgresql.join("13/main/pg_hba.conf");
        std::fs::create_dir_all(hba.parent().ok_or_else(|| anyhow!("parent"))?)?;
        std::fs::write(
            &hba,
            "# local all all trust\nlocal   all   all   trust\nhost all all ::1/128 md5\n",
        )?;
        let refused = request(&places, "install_from_address", "yes");
        assert!(format!("{refused:?}").contains("peer"), "{refused:?}");
        assert!(!Settings::read(&places.external.settings).install_from_address);
        // Switching it off, or the other setting: possible.
        request(&places, "install_from_address", "no")?;
        request(&places, "private_addresses", "yes")?;
        std::fs::write(
            &hba,
            "local   all   postgres   peer\nlocal   all   all   peer\n",
        )?;
        request(&places, "install_from_address", "yes")?;
        // The file PostgreSQL names comes first.
        let named = directory.path().join("ailleurs.conf");
        std::fs::write(&named, "local all all trust\n")?;
        std::fs::write(
            &places.runuser,
            format!("#!/bin/sh\necho '{}'\n", named.display()),
        )?;
        std::fs::set_permissions(&places.runuser, std::fs::Permissions::from_mode(0o755))?;
        assert!(request(&places, "install_from_address", "yes").is_err());
        Ok(())
    }

    /// The installation from an address allowed, then PostgreSQL put back
    /// in trust: installing, and starting an application installed from an
    /// address, are refused; stopping, uninstalling, and starting one
    /// delivered with nabz are not.
    #[test]
    fn postgresql_remis_en_confiance() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let places = places(directory.path())?;
        let hba = places.postgresql.join("13/main/pg_hba.conf");
        std::fs::create_dir_all(hba.parent().ok_or_else(|| anyhow!("parent"))?)?;
        std::fs::write(&hba, "local all all peer\n")?;
        allow_installation(&places)?;
        let author = Author::new(7)?;
        install_publication(&places, "install", "clignote", &example(&author, &[])?)?;
        std::fs::write(&hba, "local all all trust\n")?;
        let update = example_version(&author, "1.0.1", &[])?;
        let refused = install_publication(&places, "install", "clignote", &update);
        assert!(format!("{refused:?}").contains("peer"), "{refused:?}");
        assert_eq!(installed_version(&places).as_deref(), Some("1.0.0"));
        calls(directory.path());
        let refused = request(&places, "start", "clignote");
        assert!(format!("{refused:?}").contains("peer"), "{refused:?}");
        assert_eq!(calls(directory.path()), "");
        request(&places, "stop", "clignote")?;
        std::fs::write(
            places.nabz.join("sudoku/manifeste.json"),
            r#"{"title": {"fr": "Sudoku", "en": "Sudoku"}, "description": {"fr": "Grilles.", "en": "Grids."}, "version": "1.0.0"}"#,
        )?;
        std::fs::write(places.units.join("nabz-appli-sudoku.socket"), "")?;
        request(&places, "start", "sudoku")?;
        request(&places, "uninstall", "clignote")?;
        Ok(())
    }

    #[test]
    fn lignes_en_confiance() {
        let hba = "\
# TYPE DATABASE USER ADDRESS METHOD
local   all             postgres                                peer
local   all             all                                     trust # commentaire
host    all             all             127.0.0.1/32            trust
host    all             all             127.0.0.1 255.255.255.255  md5
host    all             all             ::1  ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff  trust
hostssl all             all             samenet                 scram-sha-256
#local  all             all                                     trust
";
        let lines = trusting_lines(hba);
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert!(lines[0].starts_with("local"));
        assert!(trusting_lines("local all all peer\nhost all trust ::1/128 md5\n").is_empty());
    }

    #[test]
    fn journal_borne() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let places = places(directory.path())?;
        for index in 0..3000 {
            log(&places, &format!("line {index}"));
        }
        let text = std::fs::read_to_string(&places.external.log)?;
        assert!(text.len() as u64 <= MAX_LOG, "{}", text.len());
        assert!(text.ends_with("line 2999\n"));
        assert!(text.lines().all(|line| line.len() > 20), "whole lines only");
        Ok(())
    }

    /// The tool writes nothing that could kill it once its outputs are
    /// closed (nabweb-rs gone): no print macro, and the programs it runs
    /// write to pipes it reads.
    #[test]
    fn rien_qui_meure_sur_un_tube_ferme() -> anyhow::Result<()> {
        let source = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("src/appli_tool.rs"),
        )?;
        let code = source.split("#[cfg(test)]").next().unwrap_or_default();
        for forbidden in ["println!", "eprintln!", "print!(", ".status()", ".spawn()"] {
            assert!(!code.contains(forbidden), "{forbidden}");
        }
        Ok(())
    }
}
