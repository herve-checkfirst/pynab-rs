//! Sounds and choreographies of the services (pynab: nabd/resources.py).
//!
//! A resource is "app/…/file" or several separated by ";" (the first found
//! wins). It is looked for in every <service>/<kind>/<locale>/ then
//! <service>/<kind>/, the services in alphabetical order (pynab follows
//! settings.py, unknown here); a last component "*" or "*.mp3" picks a file
//! at random.
//!
//! The lookups read directories: blocking, keep them off the runtime thread
//! when they are frequent.
//!
//! A file found must stay under the data directory once its links are
//! followed: some sounds are links to others (nabclockd/sounds/sleep/…), but
//! a link out of the data directory, put there by a service that owns a
//! folder of it, would have nabd (root) read any file.
//!
//! A third-party service has sounds of its own, private: `file:<path>`
//! (`nabclient::SERVICE_SOUND`) names a file of the folder `sons/` of its
//! state (`nabclient::SERVICE_SOUNDS`). Only for a connection on the Unix
//! socket of the third-party services, from the service itself
//! ([`peer_sounds`]); opened when it is played, without any link
//! ([`open_service_sound`]).
//!
//! Who asks for a sound ([`Provenance`]) is known by the socket its
//! connection came by, never by what the other end says of itself.

use std::fs::File;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub use nabtags::DATA_DIR;

use crate::hw::fetch::Reach;

/// Who sent a command, known by the socket its connection came by (1.21).
/// It decides what its sounds may be: its own (`file:`), the music of a
/// phone, the house.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Provenance {
    /// nabz and its services: the TCP port 127.0.0.1:10543, which the unit
    /// of a service installed from an address closes to it
    /// (`IPAddressDeny=`, written by nabweb-rs). The house, the music of a
    /// phone; no `file:` sound.
    Nabz,
    /// A program on the Unix socket of the third-party services
    /// (`nabclient::APPLIS_SOCKET`): third-party, always, recognised or
    /// not. The Internet only, no music of a phone. `sounds`: the folder of
    /// its own sounds if it is a third-party service recognised by its
    /// credentials ([`peer_sounds`]); none for any other program.
    Appli { sounds: Option<PathBuf> },
}

impl Provenance {
    /// What its sounds read at an address may reach.
    pub fn reach(&self) -> Reach {
        match self {
            Provenance::Nabz => Reach::House,
            Provenance::Appli { .. } => Reach::Internet,
        }
    }

    /// The folder of its `file:` sounds, if it has one.
    pub fn sounds(&self) -> Option<&Path> {
        match self {
            Provenance::Nabz => None,
            Provenance::Appli { sounds } => sounds.as_deref(),
        }
    }
}

/// Where systemd keeps the state of the services with `DynamicUser`:
/// `StateDirectory=nabz-appli-<name>` is `/var/lib/private/nabz-appli-<name>`,
/// owned by the service's user (`/var/lib/nabz-appli-<name>` is a link to
/// it, and `STATE_DIRECTORY` that link). The folder itself is root's, 0700.
pub const SERVICES_STATE: &str = "/var/lib/private";

/// The largest sound of a third-party service: a message of several
/// minutes (about 16 minutes of mp3 at 128 kbit/s, 8 of WAV at 16 kHz,
/// mono). Larger, it is not played.
pub const MAX_SERVICE_SOUND: u64 = 16 << 20;

/// The folder of the sounds of the third-party service at the other end of
/// a connection on the Unix socket: `<state>/nabz-appli-<name>/sons`, if
/// the process `pid` (its credentials when it connected) runs in the unit
/// `nabz-appli-<name>.service` (read in `<proc>/<pid>/cgroup`), and if that
/// unit's state folder belongs to `uid`. A pid can be reused by another
/// process once its own has ended; the uid cannot (`DynamicUser`: one user
/// per running service), hence the second check. `None` for anything else
/// (nabz itself, a program of the rabbit, a test).
pub fn peer_sounds(proc: &Path, state: &Path, pid: i32, uid: u32) -> Option<PathBuf> {
    let cgroup = std::fs::read_to_string(proc.join(pid.to_string()).join("cgroup")).ok()?;
    let name = service_of_cgroup(&cgroup)?;
    let folder = state.join(format!("nabz-appli-{name}"));
    let metadata = std::fs::symlink_metadata(&folder).ok()?;
    (metadata.is_dir() && metadata.uid() == uid).then(|| folder.join(nabclient::SERVICE_SOUNDS))
}

/// The `<name>` of the unit `nabz-appli-<name>.service` that holds a
/// process, from its `/proc/<pid>/cgroup`: the line of systemd, in the
/// unified hierarchy (`0::/system.slice/…`) or the legacy one
/// (`1:name=systemd:/system.slice/…`).
fn service_of_cgroup(cgroup: &str) -> Option<&str> {
    cgroup.lines().find_map(|line| {
        let mut fields = line.splitn(3, ':');
        let (_, controllers, path) = (fields.next()?, fields.next()?, fields.next()?);
        if !controllers.is_empty() && controllers != "name=systemd" {
            return None;
        }
        let name = path
            .strip_prefix("/system.slice/nabz-appli-")?
            .strip_suffix(".service")?;
        nabclient::is_appli_name(name).then_some(name)
    })
}

/// The file of `file:<path>` in the folder `sounds` of a service: `<path>`
/// relative, made of names (no empty one, no `.` nor `..`). Not opened
/// here: it is when it is played ([`open_service_sound`]).
pub fn service_sound(sounds: &Path, path: &str) -> Option<PathBuf> {
    let names = !path.is_empty()
        && path
            .split('/')
            .all(|name| !name.is_empty() && name != "." && name != "..");
    names.then(|| sounds.join(path))
}

/// Opens a sound of a service, `location` under `state`
/// ([`SERVICES_STATE`]); `None` if it is not under it (an ordinary file).
/// Resolved beneath `state` without following any link (`openat2`,
/// `RESOLVE_NO_SYMLINKS`: none of the components, the folders of the
/// service included), never blocking (a pipe or a device opens at once,
/// then is refused), a regular file of [`MAX_SERVICE_SOUND`] at most. A
/// hard link to a file of the system cannot be made by the service: its
/// unit leaves it only its own folder writable, on a mount of its own
/// (`link` across mounts fails), and the kernel refuses a link to a file
/// one does not own (`fs.protected_hardlinks`). Gone (the service deleted
/// it): not found, the sound is not played.
pub fn open_service_sound(state: &Path, location: &Path) -> Option<io::Result<File>> {
    use rustix::fs::{Mode, OFlags, ResolveFlags};
    let relative = location.strip_prefix(state).ok()?;
    let open = || {
        let base = rustix::fs::open(
            state,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        // O_NONBLOCK has no effect on the reads of a regular file.
        let file = File::from(rustix::fs::openat2(
            &base,
            relative,
            OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC,
            Mode::empty(),
            ResolveFlags::BENEATH
                | ResolveFlags::NO_SYMLINKS
                | ResolveFlags::NO_MAGICLINKS
                | ResolveFlags::NO_XDEV,
        )?);
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a file"));
        }
        if metadata.len() > MAX_SERVICE_SOUND {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "too large"));
        }
        Ok(file)
    };
    Some(open())
}

/// Glob of pynab: "*" or "*.suffix" (the only patterns used).
fn matches(pattern: &str, name: &str) -> bool {
    match pattern.strip_prefix('*') {
        Some(suffix) => name.ends_with(suffix) && !name.starts_with('.'),
        None => pattern == name,
    }
}

pub fn find(data_dir: &Path, kind: &str, locale: &str, resources: &str) -> Option<PathBuf> {
    resources
        .split(';')
        .find_map(|resource| find_one(data_dir, kind, locale, resource))
}

/// The file is under the data directory, its links followed.
fn inside(data_dir: &Path, path: &Path) -> bool {
    match (data_dir.canonicalize(), path.canonicalize()) {
        (Ok(data_dir), Ok(path)) => path.starts_with(data_dir),
        _ => false,
    }
}

fn find_one(data_dir: &Path, kind: &str, locale: &str, resource: &str) -> Option<PathBuf> {
    let path = Path::new(resource);
    if path.is_absolute() || resource.split('/').any(|part| part == "..") {
        return None;
    }
    let mut services: Vec<PathBuf> = std::fs::read_dir(data_dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    services.sort();
    let name = path.file_name()?.to_string_lossy().into_owned();
    let parent = path.parent().unwrap_or(Path::new(""));
    let folders = |service: &PathBuf| {
        [
            service.join(kind).join(locale).join(parent),
            service.join(kind).join(parent),
        ]
    };
    if name.starts_with('*') {
        let mut candidates: Vec<PathBuf> = services
            .iter()
            .flat_map(folders)
            .filter_map(|folder| std::fs::read_dir(folder).ok())
            .flat_map(|entries| entries.flatten().map(|entry| entry.path()))
            .filter(|path| {
                path.is_file()
                    && path
                        .file_name()
                        .is_some_and(|n| matches(&name, &n.to_string_lossy()))
                    && inside(data_dir, path)
            })
            .collect();
        candidates.sort();
        if candidates.is_empty() {
            return None;
        }
        return Some(candidates.swap_remove(fastrand::usize(..candidates.len())));
    }
    services
        .iter()
        .flat_map(folders)
        .map(|folder| folder.join(&name))
        .find(|path| path.is_file() && inside(data_dir, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_data_dir() -> tempfile::TempDir {
        let data_dir = tempfile::tempdir().unwrap_or_else(|_| std::process::abort());
        for file in [
            "nabclockd/sounds/fr_FR/nabclockd/9/a.mp3",
            "nabclockd/sounds/en_US/nabclockd/9/b.mp3",
            "nabd/sounds/nabd/abort.wav",
            "nabsurprised/sounds/nabsurprised/respirations/r.mp3",
            "nabsurprised/sounds/nabsurprised/.gitkeep",
        ] {
            let path = data_dir.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap_or(data_dir.path())).unwrap_or_default();
            std::fs::write(path, b"").unwrap_or_default();
        }
        data_dir
    }

    #[test]
    fn file_in_language_or_common() {
        let data_dir = sample_data_dir();
        assert!(find(data_dir.path(), "sounds", "fr_FR", "nabd/abort.wav").is_some());
        let clock = find(data_dir.path(), "sounds", "fr_FR", "nabclockd/9/*.mp3");
        assert!(clock.is_some_and(|path| path.ends_with("fr_FR/nabclockd/9/a.mp3")));
    }

    #[test]
    fn services_in_alphabetical_order() {
        let data_dir = sample_data_dir();
        for service in ["zzz", "aaa"] {
            let path = data_dir.path().join(service).join("sounds/nabd/abort.wav");
            std::fs::create_dir_all(path.parent().unwrap_or(data_dir.path())).unwrap_or_default();
            std::fs::write(path, b"").unwrap_or_default();
        }
        let found = find(data_dir.path(), "sounds", "fr_FR", "nabd/abort.wav");
        assert!(found.is_some_and(|path| path.starts_with(data_dir.path().join("aaa"))));
    }

    #[test]
    fn alternatives_and_misses() {
        let data_dir = sample_data_dir();
        let found = find(
            data_dir.path(),
            "sounds",
            "fr_FR",
            "nabsurprised/02-14/*.mp3;nabsurprised/respirations/*.mp3",
        );
        assert!(found.is_some_and(|path| path.ends_with("r.mp3")));
        assert_eq!(
            find(data_dir.path(), "sounds", "fr_FR", "nabsurprised/*.mp3"),
            None
        );
        assert_eq!(
            find(data_dir.path(), "sounds", "fr_FR", "../etc/passwd"),
            None
        );
    }

    /// The unit of a process, in both hierarchies; nothing for another
    /// unit, a group under the unit, or an invalid name.
    #[test]
    fn unite_lue_dans_le_cgroup() {
        let unified = "0::/system.slice/nabz-appli-clignote.service\n";
        assert_eq!(service_of_cgroup(unified), Some("clignote"));
        let hybrid = "12:pids:/system.slice/nabz-appli-x.service\n\
                      1:name=systemd:/system.slice/nabz-appli-sudoku.service\n\
                      0::/system.slice/nabz-appli-sudoku.service\n";
        assert_eq!(service_of_cgroup(hybrid), Some("sudoku"));
        for other in [
            "",
            "0::/system.slice/nabz.service",
            "0::/system.slice/nabz-appli-x.service/sub",
            "0::/system.slice/nabz-appli-../x.service",
            "0::/system.slice/nabz-appli-A.service",
            "0::/user.slice/nabz-appli-x.service",
            "0::/system.slice/nabz-appli-.service",
            // Another controller, which a process cannot choose either.
            "12:pids:/system.slice/nabz-appli-x.service",
        ] {
            assert_eq!(service_of_cgroup(other), None, "{other:?}");
        }
    }

    /// A fake /proc with the process `pid` in the unit of `name`.
    fn fake_proc(proc: &Path, pid: i32, name: &str) -> io::Result<()> {
        let folder = proc.join(pid.to_string());
        std::fs::create_dir_all(&folder)?;
        let cgroup = format!("0::/system.slice/nabz-appli-{name}.service\n");
        std::fs::write(folder.join("cgroup"), cgroup)
    }

    /// Two services: each its own folder; a uid that is not the owner of
    /// the state (a reused pid), a state folder that is a link, a process
    /// of no service, or none: nothing.
    #[test]
    fn dossier_du_pair() -> io::Result<()> {
        let proc = tempfile::tempdir()?;
        let state = tempfile::tempdir()?;
        let uid = rustix::process::getuid().as_raw();
        for (pid, name) in [(10, "a"), (11, "b")] {
            fake_proc(proc.path(), pid, name)?;
            std::fs::create_dir(state.path().join(format!("nabz-appli-{name}")))?;
        }
        let sounds = |pid| peer_sounds(proc.path(), state.path(), pid, uid);
        assert_eq!(sounds(10), Some(state.path().join("nabz-appli-a/sons")));
        assert_eq!(sounds(11), Some(state.path().join("nabz-appli-b/sons")));
        assert_eq!(peer_sounds(proc.path(), state.path(), 10, uid + 1), None);
        fake_proc(proc.path(), 12, "lien")?;
        std::os::unix::fs::symlink(
            state.path().join("nabz-appli-a"),
            state.path().join("nabz-appli-lien"),
        )?;
        assert_eq!(sounds(12), None);
        fake_proc(proc.path(), 13, "absent")?;
        assert_eq!(sounds(13), None);
        let folder = proc.path().join("14");
        std::fs::create_dir(&folder)?;
        std::fs::write(folder.join("cgroup"), "0::/system.slice/nabz.service\n")?;
        assert_eq!(sounds(14), None);
        assert_eq!(sounds(15), None);
        Ok(())
    }

    /// `file:<path>`: names only, relative.
    #[test]
    fn chemin_d_un_son_de_service() {
        let sounds = Path::new("/s");
        assert_eq!(
            service_sound(sounds, "a.mp3"),
            Some(PathBuf::from("/s/a.mp3"))
        );
        assert_eq!(
            service_sound(sounds, "m/a.mp3"),
            Some(PathBuf::from("/s/m/a.mp3"))
        );
        for path in [
            "",
            "/etc/shadow",
            "../a.mp3",
            "m/../../a.mp3",
            "m//a.mp3",
            "./a.mp3",
            "m/",
            ".",
        ] {
            assert_eq!(service_sound(sounds, path), None, "{path:?}");
        }
    }

    /// A state folder with the service `a` and its sound, and `b`.
    fn sample_state() -> io::Result<tempfile::TempDir> {
        let state = tempfile::tempdir()?;
        for name in ["a", "b"] {
            std::fs::create_dir_all(state.path().join(format!("nabz-appli-{name}/sons")))?;
            std::fs::write(
                state
                    .path()
                    .join(format!("nabz-appli-{name}/sons/{name}.mp3")),
                b"son",
            )?;
        }
        Ok(state)
    }

    fn open_in(state: &Path, relative: &str) -> io::Result<File> {
        open_service_sound(state, &state.join(relative))
            .unwrap_or_else(|| Err(io::Error::other("not under")))
    }

    /// Opened: a file of the service; refused: a link (to a file of the
    /// system, to another service's sound, its folder `sons` replaced by
    /// a link), a pipe (at once, without waiting for a writer), a folder, a
    /// file too large, a file gone. Out of the state: not a sound of a
    /// service.
    #[test]
    fn ouverture_d_un_son_de_service() -> io::Result<()> {
        use std::io::Read;
        use std::os::unix::fs::symlink;
        let state = sample_state()?;
        let root = state.path();
        let mut text = String::new();
        open_in(root, "nabz-appli-a/sons/a.mp3")?.read_to_string(&mut text)?;
        assert_eq!(text, "son");
        let sons = root.join("nabz-appli-a/sons");
        symlink("/etc/passwd", sons.join("passwd.mp3"))?;
        symlink(root.join("nabz-appli-b/sons/b.mp3"), sons.join("b.mp3"))?;
        symlink("../../nabz-appli-b/sons/b.mp3", sons.join("relatif.mp3"))?;
        for link in ["passwd.mp3", "b.mp3", "relatif.mp3"] {
            assert!(
                open_in(root, &format!("nabz-appli-a/sons/{link}")).is_err(),
                "{link}"
            );
        }
        // Lexically checked before (service_sound), refused here all the
        // same: out of the state.
        assert!(open_in(root, "nabz-appli-a/sons/../../../etc/passwd").is_err());
        std::fs::rename(&sons, root.join("nabz-appli-a/vrais"))?;
        symlink(root.join("nabz-appli-b/sons"), &sons)?;
        assert!(open_in(root, "nabz-appli-a/sons/b.mp3").is_err());
        std::fs::remove_file(&sons)?;
        std::fs::rename(root.join("nabz-appli-a/vrais"), &sons)?;
        rustix::fs::mknodat(
            rustix::fs::CWD,
            sons.join("tube.mp3"),
            rustix::fs::FileType::Fifo,
            rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
            0,
        )?;
        assert!(open_in(root, "nabz-appli-a/sons/tube.mp3").is_err());
        std::fs::create_dir(sons.join("dossier.mp3"))?;
        assert!(open_in(root, "nabz-appli-a/sons/dossier.mp3").is_err());
        let big = File::create(sons.join("gros.mp3"))?;
        big.set_len(MAX_SERVICE_SOUND)?;
        assert!(open_in(root, "nabz-appli-a/sons/gros.mp3").is_ok());
        big.set_len(MAX_SERVICE_SOUND + 1)?;
        assert!(open_in(root, "nabz-appli-a/sons/gros.mp3").is_err());
        let gone = open_in(root, "nabz-appli-a/sons/efface.mp3");
        assert_eq!(
            gone.map(drop).map_err(|error| error.kind()),
            Err(io::ErrorKind::NotFound)
        );
        assert!(open_service_sound(root, Path::new("/etc/passwd")).is_none());
        Ok(())
    }

    #[test]
    fn links_stay_under_the_base() -> std::io::Result<()> {
        let data_dir = sample_data_dir();
        let outside = tempfile::tempdir()?;
        std::fs::write(outside.path().join("secret.mp3"), b"")?;
        let sleep = data_dir.path().join("nabclockd/sounds/sleep");
        std::fs::create_dir_all(&sleep)?;
        // As in pynab's data: a sound that links to another sound of the
        // data directory.
        std::os::unix::fs::symlink(
            data_dir.path().join("nabd/sounds/nabd/abort.wav"),
            sleep.join("yawn.mp3"),
        )?;
        assert!(find(data_dir.path(), "sounds", "fr_FR", "sleep/yawn.mp3").is_some());
        // Out of it: never found, by name or by pattern.
        std::os::unix::fs::symlink(outside.path().join("secret.mp3"), sleep.join("secret.mp3"))?;
        assert_eq!(
            find(data_dir.path(), "sounds", "fr_FR", "sleep/secret.mp3"),
            None
        );
        for _ in 0..20 {
            let drawn = find(data_dir.path(), "sounds", "fr_FR", "sleep/*.mp3");
            assert!(drawn.is_some_and(|path| path.ends_with("yawn.mp3")));
        }
        Ok(())
    }
}
