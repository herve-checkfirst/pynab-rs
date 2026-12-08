//! `nabzctl restore FILE`: a backup of nabzctl, or a SQL dump of the
//! database alone (pynab_cli's `backup_pynab_db`: from pynab to nabz,
//! with its settings).
//!
//! In this order, each step only once the previous one succeeded:
//! 1. the file is checked whole, nothing touched yet: format, manifest,
//!    sums, paths ([`crate::archive`]), the SQL ([`database::filter`]),
//!    the content of the settings; the version of nabz that made it; the
//!    free space on the disks;
//! 2. what an interrupted restoration left is put in order ([`recover`]):
//!    if it was cut after the swap (its witness, see [`database`]),
//!    everything goes back as it was before it;
//! 3. the folders and settings are written beside their place, the dump
//!    is loaded beside `pynab`, the services still running, then what it
//!    may have set on the databases and on their role is reset; then the
//!    services are stopped (not nabz-wifi: the network stays); one still
//!    active, or a connection to the database left, or Ctrl+C, stops the
//!    restoration, and nothing was changed;
//! 4. the witness is written, then the database (with the token of the
//!    witness), then the folders and settings, are swapped with those in
//!    place, then `nabweb-rs migrate` brings the schema up to date (a
//!    backup of an older nabz, a database of pynab); if the swap of the
//!    databases is refused, nothing was changed; if anything fails after
//!    it, all of it goes back as it was;
//! 5. the witness goes (the restoration is done), the database kept by
//!    the restoration before (`pynab_discarded` since the swap) is
//!    dropped, the old folders and settings are removed (the old database
//!    stays, as `pynab_before_restore`), the services started again.
//!
//! From step 3 on, Ctrl+C, SIGTERM and SIGHUP (the SSH session closed) do
//! not kill nabzctl: before the swap, the restoration stops cleanly and
//! the services start again; after, it goes on to the end.
//!
//! The files restored get the owner of their place (nabweb or nabz for the
//! written folders, see [`WRITTEN_FOLDERS`] and [`SETTINGS`]), never that
//! of the archive; a file keeps the permissions it had (0755 at most).

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufReader, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail, ensure};

use crate::archive::{
    self, Kind, Manifest, Member, SETTINGS, Setting, Version, WRITTEN_FOLDERS, WrittenFolder,
};
use crate::backup::MARGIN;
use crate::database;
use crate::files::{self, Swap};
use crate::services::{self, Service, WIFI};
use crate::system::{self, Owner, System};

/// How a restoration goes.
#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// Restore a backup made by a newer nabz, or of an unknown version.
    pub force: bool,
}

/// What a file holds, once checked.
#[derive(Debug)]
pub enum Source {
    Backup(Manifest),
    SqlDump,
}

/// What a place is.
#[derive(Debug, Clone, Copy)]
enum What {
    Folder(&'static WrittenFolder),
    Setting(&'static Setting),
}

/// A place that a restoration writes: a written folder or a settings file,
/// its owner, and the swap with what is there.
#[derive(Debug)]
struct Place {
    what: What,
    owner: Owner,
    swap: Swap,
}

/// Every place a restoration can write, the owners resolved first.
fn places(system: &System) -> Result<Vec<Place>> {
    let data_dir = system.path(&system.settings.data_dir);
    let mut places = Vec::new();
    for folder in &WRITTEN_FOLDERS {
        places.push(Place {
            what: What::Folder(folder),
            owner: system.account(folder.owner)?,
            swap: Swap::new(data_dir.join(folder.path)),
        });
    }
    for setting in &SETTINGS {
        places.push(Place {
            what: What::Setting(setting),
            owner: system.owner(setting.user, setting.group)?,
            swap: Swap::new(setting.path_on(system)),
        });
    }
    Ok(places)
}

/// A warning, on the error output; never an error itself (the terminal
/// may be gone).
fn warn(message: impl std::fmt::Display) {
    let _ = writeln!(io::stderr(), "warning: {message}");
}

/// Restores `file` on the rabbit; what is done goes to `out`.
pub fn restore(system: &System, file: &Path, options: Options, out: &mut dyn Write) -> Result<()> {
    system.require_root()?;
    let _lock = lock(system)?;
    let mut places = places(system)?;
    let source = open_source(system, file)?;
    let checked =
        check(system, &source, out).with_context(|| format!("{}: refused", file.display()))?;
    match &checked {
        Source::Backup(manifest) => {
            writeln!(
                out,
                "backup checked: made by nabz {} on {}, {} files",
                manifest.nabz_version,
                manifest.created,
                manifest.files.len()
            )?;
            check_version(system, manifest, options)?;
        }
        Source::SqlDump => writeln!(out, "SQL dump checked: the database alone will be restored")?,
    }
    check_space(system, &source, &checked)?;
    let recovered = recover_locked(system, &mut places, out)?;

    // From here on, a signal does not kill nabzctl (see the module).
    let interrupted = catch_signals()?;
    let all = restored_services(system);
    // What ran, or what a recovery above stopped: started again at the end.
    let mut running = recovered.unwrap_or_default();
    let mut staged = Vec::new();
    let prepared = prepare(
        system,
        &source,
        &checked,
        &mut places,
        &mut staged,
        &all,
        &mut running,
        &interrupted,
        out,
    );
    if let Err(error) = prepared {
        abandon(system, &mut places, &staged);
        start_again(system, &all, &running, out);
        return Err(error.context("nothing was changed"));
    }

    // The swap: from here on, nabzctl goes to the end, and its messages no
    // longer decide anything.
    let witness = match apply(system, &mut places, &staged) {
        Ok(witness) => witness,
        Err(Failure::Unchanged(error)) => {
            abandon(system, &mut places, &staged);
            start_again(system, &all, &running, out);
            return Err(error.context("nothing was changed"));
        }
        Err(Failure::Changed(error)) => {
            start_again(system, &all, &running, out);
            return Err(error);
        }
    };
    // The old folders and settings, and the database kept by the
    // restoration before, stay while the witness does: `nabzctl recover`
    // can then go either way.
    let committed = database::commit(system, witness);
    match &committed {
        Err(error) => warn(format!(
            "the witness of the restoration stays ({error:#}): nabzctl recover settles it (everything back as before while the comment of the witness stays on the database)"
        )),
        Ok(()) => {
            system.cut("avant-le-rebut");
            if let Err(error) = database::drop_discarded(system) {
                warn(format!("{error:#}"));
            }
        }
    }
    for (count, index) in staged.iter().enumerate() {
        let place = &mut places[*index];
        if committed.is_ok()
            && let Err(error) = place.swap.commit()
        {
            warn(format!("{error:#}"));
        }
        let _ = writeln!(out, "restored: {}", place.swap.target.display());
        if count == 0 {
            system.cut("pendant-le-nettoyage");
        }
    }
    let _ = writeln!(
        out,
        "database restored, schema brought up to date (nabweb-rs migrate)"
    );
    start_again(system, &all, &running, out);
    let wifi = staged
        .iter()
        .any(|index| matches!(places[*index].what, What::Setting(setting) if setting.of_wifi()));
    if wifi {
        // Only if it runs: it reads its configuration at start.
        let restarted = system
            .command(&system.programs.systemctl)
            .and_then(|mut command| {
                Ok(command
                    .args(["try-restart", &format!("{WIFI}.service")])
                    .status()?)
            });
        if !restarted.is_ok_and(|status| status.success()) {
            warn(format!(
                "{WIFI} not restarted: its new settings wait for its next start"
            ));
        }
    }
    let _ = writeln!(
        out,
        "restored; the previous database is kept as {previous} (to free its room: sudo -u postgres psql -c 'DROP DATABASE {previous}')",
        previous = database::PREVIOUS
    );
    Ok(())
}

/// `nabzctl recover`: what an interrupted restoration left put in order
/// (see [`recover_locked`]); then, if there was anything, the services
/// that it stopped and those that start at boot are started, without
/// waiting for them: at boot (nabzctl-reprise.service), they wait for it.
pub fn recover(system: &System, out: &mut dyn Write) -> Result<()> {
    system.require_root()?;
    let _lock = lock(system)?;
    let mut places = places(system)?;
    let Some(stopped) = recover_locked(system, &mut places, out)? else {
        writeln!(out, "no interrupted restoration")?;
        return Ok(());
    };
    let all = restored_services(system);
    let started = services::again(system, &all, &stopped)
        .and_then(|again| services::start_without_waiting(system, &again).map(|()| again));
    match started {
        Ok(again) => writeln!(out, "started: {}", services::names(&again))?,
        Err(error) => warn(format!("services not started: {error:#}")),
    }
    Ok(())
}

/// The services stopped by a restoration: all but nabz-wifi.
fn restored_services(system: &System) -> Vec<Service> {
    services::services(system)
        .into_iter()
        .filter(|service| service.name() != WIFI)
        .collect()
}

/// If a restoration was cut after the swap (its witness: the file and the
/// same token on the database, see [`database`]), everything goes back as
/// it was before it: the services stopped, the old folders and settings in
/// place again, the old database `pynab` again; otherwise, what it left
/// beside goes. Says what was done, and returns the services it stopped
/// (`None`: nothing to do).
fn recover_locked(
    system: &System,
    places: &mut [Place],
    out: &mut dyn Write,
) -> Result<Option<Vec<Service>>> {
    let witness = database::Witness::read(system)?;
    let back = match &witness {
        Some(witness) => witness.on_database(system)?,
        None => {
            if database::has_comment_of_a_restoration(system)? {
                writeln!(
                    out,
                    "the database {} carries the comment of a restoration, but none is in progress (no {}): nothing done",
                    database::DATABASE,
                    database::WITNESS_FILE
                )?;
            }
            false
        }
    };
    let all = restored_services(system);
    let mut running = Vec::new();
    if back {
        writeln!(
            out,
            "a restoration was interrupted after the swap: everything goes back as before it"
        )?;
        running = services::active(system, &all)?;
        services::stop(system, &running).context("the services must stop to go back")?;
    }
    let mut done = Vec::new();
    let mut skipped = Vec::new();
    let top = system.path("/");
    for place in places.iter_mut() {
        let target = &place.swap.target;
        if !target.parent().is_some_and(|folder| folder.exists()) {
            // Nothing can have been left beside.
            continue;
        }
        // A folder above that a service can change: what is beside could
        // be its links; left as it is.
        if let Err(error) = files::check_parents(system, &top, target, false) {
            warn(format!("{} not put in order: {error:#}", target.display()));
            skipped.push(target.display().to_string());
            continue;
        }
        done.extend(place.swap.recover(back)?);
    }
    // Going back, the database and the witness wait for every place: the
    // witness gone, a later recovery would remove the old ones left.
    ensure!(
        !back || skipped.is_empty(),
        "not put back: {}; the database and the witness of the restoration stay, nabzctl recover once root alone can change their folders",
        skipped.join(", ")
    );
    let restored = database::exists(system, database::RESTORED)?;
    if let Some(witness) = witness {
        if back {
            database::roll_back(system, &witness)?;
            done.push(format!(
                "database {} back, the interrupted one dropped",
                database::DATABASE
            ));
        }
        witness.remove(system)?;
        done.push(format!("removed {}", database::WITNESS_FILE));
    }
    if restored || !done.is_empty() {
        // The dump may have been loaded, whole or not.
        database::reset_settings(system)?;
    }
    if database::exists(system, database::RESTORED)? {
        database::drop_restored(system)?;
        done.push(format!("dropped {}", database::RESTORED));
    }
    // Not going back (it was taken back as the previous one otherwise):
    // the restoration that left it was done.
    if !back && database::exists(system, database::DISCARDED)? {
        database::drop_discarded(system)?;
        done.push(format!("dropped {}", database::DISCARDED));
    }
    for line in &done {
        writeln!(out, "left by an interrupted restoration: {line}")?;
    }
    Ok((!done.is_empty()).then_some(running))
}

/// The services of `all` that ran, or that start at boot, started again;
/// a failure is said, not returned.
fn start_again(system: &System, all: &[Service], running: &[Service], out: &mut dyn Write) {
    let started = services::again(system, all, running)
        .and_then(|again| services::start(system, &again).map(|()| again));
    match started {
        Ok(again) => {
            let _ = writeln!(out, "started again: {}", services::names(&again));
        }
        Err(error) => warn(format!("services not started again: {error:#}")),
    }
}

/// SIGINT, SIGTERM and SIGHUP set the flag returned instead of killing
/// nabzctl.
fn catch_signals() -> Result<Arc<AtomicBool>> {
    let flag = Arc::new(AtomicBool::new(false));
    for signal in [
        signal_hook::consts::SIGINT,
        signal_hook::consts::SIGTERM,
        signal_hook::consts::SIGHUP,
    ] {
        signal_hook::flag::register(signal, Arc::clone(&flag)).context("catching the signals")?;
    }
    Ok(flag)
}

/// Step 3: everything written beside, the dump loaded beside, the services
/// stopped; `staged` gets the places written, `running` the services
/// stopped. Nothing in place is changed.
#[allow(clippy::too_many_arguments)]
fn prepare(
    system: &System,
    source: &File,
    checked: &Source,
    places: &mut [Place],
    staged: &mut Vec<usize>,
    all: &[Service],
    running: &mut Vec<Service>,
    interrupted: &AtomicBool,
    out: &mut dyn Write,
) -> Result<()> {
    let still = |interrupted: &AtomicBool| {
        ensure!(!interrupted.load(Ordering::SeqCst), "interrupted");
        Ok(())
    };
    database::create_restored(system)?;
    let loaded = match checked {
        Source::Backup(manifest) => stage(system, source, manifest, places, staged, out),
        Source::SqlDump => (|| {
            let total = source.metadata()?.len();
            let mut progress = Progress::new("loading the dump", total);
            let mut reading = Reading {
                inner: archive::from_start(source)?,
                done: 0,
                progress: &mut progress,
                out: &mut *out,
            };
            database::load(system, &mut reading)
        })(),
    };
    // Whether it was loaded or not, what the dump may have set goes.
    let reset = database::reset_settings(system);
    loaded?;
    reset?;
    writeln!(
        out,
        "loaded beside: database {}, {} folders and settings",
        database::RESTORED,
        staged.len()
    )?;
    still(interrupted)?;
    let active = services::active(system, all)?;
    writeln!(out, "stopping: {}", services::names(&active))?;
    for service in &active {
        if !running.contains(service) {
            running.push(service.clone());
        }
    }
    services::stop(system, &active)?;
    let left = database::connections(system)?;
    ensure!(
        left.is_empty(),
        "connections to the database {} left: {}",
        database::DATABASE,
        left.join(", ")
    );
    still(interrupted)
}

/// Back as before step 4, on a failure before the swap: what was written
/// beside goes, the database loaded beside too; a failure is said, not
/// returned.
fn abandon(system: &System, places: &mut [Place], staged: &[usize]) {
    for index in staged {
        if let Err(failure) = places[*index].swap.undo() {
            warn(format!("{failure:#}"));
        }
    }
    if let Err(failure) = database::drop_restored(system) {
        warn(format!("{failure:#}"));
    }
}

/// How step 4 failed.
enum Failure {
    /// Before the swap, or the swap refused: nothing in place changed.
    Unchanged(anyhow::Error),
    /// After it: everything was put back, or `nabzctl recover` finishes.
    Changed(anyhow::Error),
}

/// Step 4: writes the witness, swaps, migrates, and goes back as it was on
/// a failure; returns the witness, for [`database::commit`].
fn apply(
    system: &System,
    places: &mut [Place],
    staged: &[usize],
) -> std::result::Result<database::Witness, Failure> {
    let witness = database::Witness::write(system).map_err(Failure::Unchanged)?;
    system.cut("avant-l-echange-des-bases");
    if let Err(error) = database::swap(system, &witness) {
        // One transaction: done or not, as the database says.
        return match witness.on_database(system) {
            Ok(false) => {
                if let Err(failure) = witness.remove(system) {
                    warn(format!("{failure:#}"));
                }
                Err(Failure::Unchanged(error))
            }
            Ok(true) => Err(Failure::Changed(go_back(
                system, places, staged, witness, error,
            ))),
            Err(failure) => Err(Failure::Changed(error.context(format!(
                "the databases may have been swapped ({failure:#}): nabzctl recover finishes it"
            )))),
        };
    }
    system.cut("apres-l-echange-des-bases");
    let applied = (|| -> Result<()> {
        for (count, index) in staged.iter().enumerate() {
            places[*index].swap.swap()?;
            if count == 0 {
                system.cut("entre-deux-fichiers");
            }
        }
        system.cut("avant-migrate");
        let status = system
            .command(&system.programs.migrate)?
            .status()
            .context("running nabweb-rs migrate")?;
        ensure!(status.success(), "nabweb-rs migrate failed ({status})");
        Ok(())
    })();
    match applied {
        Ok(()) => Ok(witness),
        Err(error) => Err(Failure::Changed(go_back(
            system, places, staged, witness, error,
        ))),
    }
}

/// After the swap, `error`: the folders and settings go back, then the
/// database, then the witness goes; returns `error`, with what could not
/// be put back. A folder or setting that does not come back keeps the
/// database and the witness as they are: `nabzctl recover` then sees a
/// restoration cut after the swap, and puts everything back.
fn go_back(
    system: &System,
    places: &mut [Place],
    staged: &[usize],
    witness: database::Witness,
    error: anyhow::Error,
) -> anyhow::Error {
    let mut back = Vec::new();
    for index in staged.iter().rev() {
        if let Err(failure) = places[*index].swap.undo() {
            back.push(format!("{failure:#}"));
        }
        system.cut("pendant-le-retour");
    }
    if back.is_empty() {
        let rolled_back =
            database::roll_back(system, &witness).and_then(|()| witness.remove(system));
        if let Err(failure) = rolled_back {
            back.push(format!("{failure:#}"));
        }
    }
    if back.is_empty() {
        return error.context("everything was put back as it was");
    }
    error.context(format!(
        "could not put everything back ({}): nabzctl recover finishes it",
        back.join("; ")
    ))
}

/// The lock of nabz-upgrade (`flock` of /run/nabz-upgrade.lock, 0600),
/// held until the end: no upgrade, and no other restoration, meanwhile.
fn lock(system: &System) -> Result<File> {
    let path = system.path("/run/nabz-upgrade.lock");
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .open(&path)
        .with_context(|| format!("opening {}", path.display()))?;
    // Made by an older nabz-upgrade, readable by all.
    rustix::fs::fchmod(&file, rustix::fs::Mode::from_raw_mode(0o600))?;
    if rustix::fs::flock(&file, rustix::fs::FlockOperation::NonBlockingLockExclusive).is_err() {
        bail!("an upgrade or another restoration is running: try again once it is over");
    }
    Ok(file)
}

/// Opens the file to restore: a regular file that no other user than root
/// can change (otherwise its content could change between the check and
/// the restoration).
fn open_source(system: &System, file: &Path) -> Result<File> {
    let source = File::open(file).with_context(|| format!("opening {}", file.display()))?;
    let metadata = source.metadata()?;
    ensure!(
        metadata.is_file() && system::root_alone(system, &metadata),
        "{}: not a file of root alone; as root: install -m 600 {} /root/ and restore that copy",
        file.display(),
        file.display()
    );
    Ok(source)
}

/// Step 1: the whole file read and checked; nothing is written.
fn check(system: &System, file: &File, out: &mut dyn Write) -> Result<Source> {
    let total = file.metadata()?.len();
    match archive::kind(file)? {
        Kind::Backup => {
            let mut progress = Progress::new("checking the backup", total);
            let manifest = archive::read(
                file,
                free_on_disks(system)?,
                &mut |done| progress.show(done, out),
                |member, _, _, content| {
                    match member {
                        Member::Database => {
                            database::filter(BufReader::new(content), io::sink())?;
                        }
                        Member::Setting(setting) => {
                            archive::read_setting(setting, content)?;
                        }
                        Member::Data { .. } | Member::Manifest => {}
                    }
                    Ok(())
                },
            )?;
            Ok(Source::Backup(manifest))
        }
        Kind::SqlDump => {
            database::filter(BufReader::new(archive::from_start(file)?), io::sink())?;
            Ok(Source::SqlDump)
        }
    }
}

/// Refuses a backup of a newer nabz than the one installed, or of a
/// version that cannot be compared (a suffix, `-rc1`…), unless forced:
/// the database could hold what this nabz does not know.
fn check_version(system: &System, manifest: &Manifest, options: Options) -> Result<()> {
    let installed = archive::installed_version(system);
    let comparable = |version: Option<&Version>| version.filter(|v| v.suffix.is_none()).cloned();
    let saved = comparable(Version::parse(&manifest.nabz_version).as_ref());
    let here = comparable(installed.as_deref().and_then(Version::parse).as_ref());
    let refused = match (saved, here) {
        (Some(saved), Some(here)) => saved.numbers > here.numbers,
        _ => true,
    };
    if refused && !options.force {
        bail!(
            "made by nabz {}, and nabz {} is installed: upgrade nabz first, or restore anyway with --force",
            manifest.nabz_version,
            installed.as_deref().unwrap_or("of an unknown version")
        );
    }
    if refused {
        warn(format!(
            "made by nabz {}, restored anyway (--force)",
            manifest.nabz_version
        ));
    }
    Ok(())
}

/// The disks written by a restoration, each with the closest existing
/// folder of the first place found on it.
fn disks(system: &System) -> Result<BTreeMap<u64, std::path::PathBuf>> {
    let mut disks = BTreeMap::new();
    for folder in [
        system.path("/var/lib/postgresql"),
        system.path(&system.settings.data_dir),
    ] {
        let existing = system::nearest(&folder);
        let disk = std::fs::metadata(&existing)?.dev();
        disks.entry(disk).or_insert(existing);
    }
    Ok(disks)
}

/// The free space of the disks written by a restoration, together: the
/// most an archive restored can hold once decompressed.
fn free_on_disks(system: &System) -> Result<u64> {
    let mut free = 0u64;
    for folder in disks(system)?.values() {
        free = free.saturating_add((system.free_space)(folder)?);
    }
    Ok(free)
}

/// Room for what is written beside (folders and settings) and for the
/// database loaded beside (counted twice its dump: tables and indexes),
/// on each disk, plus [`MARGIN`].
fn check_space(system: &System, file: &File, checked: &Source) -> Result<()> {
    let (dump, rest) = match checked {
        Source::Backup(manifest) => (
            manifest.size(|path| path == archive::DATABASE),
            manifest.size(|path| path != archive::DATABASE),
        ),
        Source::SqlDump => (file.metadata()?.len(), 0),
    };
    let needs = [
        (system.path("/var/lib/postgresql"), dump.saturating_mul(2)),
        (system.path(&system.settings.data_dir), rest),
    ];
    let mut by_disk: BTreeMap<u64, (std::path::PathBuf, u64)> = BTreeMap::new();
    for (folder, need) in needs {
        let existing = system::nearest(&folder);
        let disk = std::fs::metadata(&existing)?.dev();
        let entry = by_disk.entry(disk).or_insert((existing, 0));
        entry.1 = entry.1.saturating_add(need);
    }
    for (folder, need) in by_disk.values() {
        let free = (system.free_space)(folder)?;
        let need = need.saturating_add(MARGIN);
        if free < need {
            bail!(
                "not enough free space on the disk of {}: {} MiB needed, {} MiB free; nothing was changed",
                folder.display(),
                need >> 20,
                free >> 20
            );
        }
    }
    Ok(())
}

/// Step 3 (files): the folders and settings of `manifest` written beside
/// their place, with their owner and permissions, the dump loaded beside
/// as it is read (one pass over the archive).
fn stage(
    system: &System,
    backup: &File,
    manifest: &Manifest,
    places: &mut [Place],
    staged: &mut Vec<usize>,
    out: &mut dyn Write,
) -> Result<()> {
    let top = system.path("/");
    for (index, place) in places.iter().enumerate() {
        let wanted = match place.what {
            What::Folder(folder) => manifest.folders().any(|saved| saved == folder),
            What::Setting(setting) => manifest.settings().any(|saved| saved == setting),
        };
        if !wanted {
            continue;
        }
        files::check_parents(system, &top, &place.swap.target, true)?;
        if let What::Folder(_) = place.what {
            files::create_folder(&place.swap.new, 0o700)?;
        }
        staged.push(index);
    }
    let staged_now: &[usize] = staged;
    let find = |what: &dyn Fn(&What) -> bool| {
        staged_now
            .iter()
            .find(|index| what(&places[**index].what))
            .map(|index| places[*index].swap.new.clone())
            .context("not in the manifest")
    };
    let sizes: std::collections::HashMap<&str, u64> = manifest
        .files
        .iter()
        .map(|entry| (entry.path.as_str(), entry.size))
        .collect();
    let mut progress = Progress::new("restoring", backup.metadata()?.len());
    // At most what the manifest lists, and its tar headers.
    let limit = manifest
        .size(|_| true)
        .saturating_add((manifest.files.len() as u64).saturating_mul(3 << 10))
        .saturating_add(1 << 20);
    archive::read(
        backup,
        limit,
        &mut |done| progress.show(done, out),
        |member, path, mode, content| {
            let expected = *sizes.get(path).context("not in the manifest")?;
            // Never more than the manifest says (the sums are checked at
            // the end only).
            let mut bounded = content.take(expected.saturating_add(1));
            match member {
                Member::Manifest => Ok(()),
                Member::Database => database::load(system, &mut bounded),
                Member::Data { folder, relative } => {
                    let new = find(&|what| matches!(what, What::Folder(f) if f == folder))?;
                    let destination = new.join(relative);
                    if let Some(parent) = destination.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    write_new(&destination, &mut bounded, expected, (mode & 0o755) | 0o600)
                }
                Member::Setting(setting) => {
                    let text = archive::read_setting(setting, &mut bounded)?;
                    let new = find(&|what| matches!(what, What::Setting(s) if s == setting))?;
                    write_new(&new, &mut text.as_bytes(), expected, setting.mode)
                }
            }
        },
    )?;
    // The owners and the permissions of the folders, once everything is
    // written (until then, only root can open them).
    for index in staged.iter() {
        let place = &places[*index];
        match place.what {
            What::Folder(_) => set_owner_and_modes(&place.swap.new, place.owner)?,
            What::Setting(_) => chown(&place.swap.new, place.owner)?,
        }
    }
    Ok(())
}

/// A new file (never an existing one) of `size` bytes at most, written to
/// the disk, mode 0600 while it is written, then `mode`.
fn write_new(path: &Path, content: &mut dyn Read, size: u64, mode: u32) -> Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    let written = io::copy(content, &mut file)?;
    ensure!(written <= size, "longer than the manifest says");
    file.sync_all()?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
    Ok(())
}

/// The tree `top` to `owner`, its folders 0755 (the files keep theirs).
fn set_owner_and_modes(top: &Path, owner: Owner) -> Result<()> {
    for entry in std::fs::read_dir(top)? {
        let path = entry?.path();
        if std::fs::symlink_metadata(&path)?.is_dir() {
            set_owner_and_modes(&path, owner)?;
        } else {
            chown(&path, owner)?;
        }
    }
    chown(top, owner)?;
    std::fs::set_permissions(top, std::fs::Permissions::from_mode(0o755))?;
    Ok(())
}

fn chown(path: &Path, owner: Owner) -> Result<()> {
    std::os::unix::fs::lchown(path, Some(owner.uid), Some(owner.gid))
        .with_context(|| format!("changing the owner of {}", path.display()))
}

/// The progress of a long step, every tenth.
struct Progress {
    what: &'static str,
    total: u64,
    shown: u64,
}

impl Progress {
    fn new(what: &'static str, total: u64) -> Progress {
        Progress {
            what,
            total: total.max(1),
            shown: 0,
        }
    }

    fn show(&mut self, done: u64, out: &mut dyn Write) {
        let tenth = done.saturating_mul(10) / self.total;
        if tenth > self.shown && tenth < 10 {
            self.shown = tenth;
            let _ = writeln!(out, "{}: {}%", self.what, tenth * 10);
        }
    }
}

/// A file read with its progress shown.
struct Reading<'a, R> {
    inner: R,
    done: u64,
    progress: &'a mut Progress,
    out: &'a mut dyn Write,
}

impl<R: Read> Read for Reading<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buffer)?;
        self.done = self.done.saturating_add(read as u64);
        self.progress.show(self.done, self.out);
        Ok(read)
    }
}

#[cfg(test)]
mod tests;
