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
//! A file found must stay under the base once its links are followed: pynab
//! links some sounds to others (nabclockd/sounds/sleep/…), but a link out of
//! /opt/pynab, put there by a service that owns a folder of it, would have
//! nabd (root) read any file.

use std::path::{Path, PathBuf};

pub const BASE: &str = "/opt/pynab";

/// Glob of pynab: "*" or "*.suffix" (the only patterns used).
fn matches(pattern: &str, name: &str) -> bool {
    match pattern.strip_prefix('*') {
        Some(suffix) => name.ends_with(suffix) && !name.starts_with('.'),
        None => pattern == name,
    }
}

pub fn find(base: &Path, kind: &str, locale: &str, resources: &str) -> Option<PathBuf> {
    resources
        .split(';')
        .find_map(|resource| find_one(base, kind, locale, resource))
}

/// The file is under the base, its links followed.
fn inside(base: &Path, path: &Path) -> bool {
    match (base.canonicalize(), path.canonicalize()) {
        (Ok(base), Ok(path)) => path.starts_with(base),
        _ => false,
    }
}

fn find_one(base: &Path, kind: &str, locale: &str, resource: &str) -> Option<PathBuf> {
    let path = Path::new(resource);
    if path.is_absolute() || resource.split('/').any(|part| part == "..") {
        return None;
    }
    let mut services: Vec<PathBuf> = std::fs::read_dir(base)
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
                    && inside(base, path)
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
        .find(|path| path.is_file() && inside(base, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> tempfile::TempDir {
        let base = tempfile::tempdir().unwrap_or_else(|_| std::process::abort());
        for file in [
            "nabclockd/sounds/fr_FR/nabclockd/9/a.mp3",
            "nabclockd/sounds/en_US/nabclockd/9/b.mp3",
            "nabd/sounds/nabd/abort.wav",
            "nabsurprised/sounds/nabsurprised/respirations/r.mp3",
            "nabsurprised/sounds/nabsurprised/.gitkeep",
        ] {
            let path = base.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap_or(base.path())).unwrap_or_default();
            std::fs::write(path, b"").unwrap_or_default();
        }
        base
    }

    #[test]
    fn file_in_language_or_common() {
        let base = base();
        assert!(find(base.path(), "sounds", "fr_FR", "nabd/abort.wav").is_some());
        let clock = find(base.path(), "sounds", "fr_FR", "nabclockd/9/*.mp3");
        assert!(clock.is_some_and(|path| path.ends_with("fr_FR/nabclockd/9/a.mp3")));
    }

    #[test]
    fn services_in_alphabetical_order() {
        let base = base();
        for service in ["zzz", "aaa"] {
            let path = base.path().join(service).join("sounds/nabd/abort.wav");
            std::fs::create_dir_all(path.parent().unwrap_or(base.path())).unwrap_or_default();
            std::fs::write(path, b"").unwrap_or_default();
        }
        let found = find(base.path(), "sounds", "fr_FR", "nabd/abort.wav");
        assert!(found.is_some_and(|path| path.starts_with(base.path().join("aaa"))));
    }

    #[test]
    fn alternatives_and_misses() {
        let base = base();
        let found = find(
            base.path(),
            "sounds",
            "fr_FR",
            "nabsurprised/02-14/*.mp3;nabsurprised/respirations/*.mp3",
        );
        assert!(found.is_some_and(|path| path.ends_with("r.mp3")));
        assert_eq!(
            find(base.path(), "sounds", "fr_FR", "nabsurprised/*.mp3"),
            None
        );
        assert_eq!(find(base.path(), "sounds", "fr_FR", "../etc/passwd"), None);
    }

    #[test]
    fn links_stay_under_the_base() -> std::io::Result<()> {
        let base = base();
        let outside = tempfile::tempdir()?;
        std::fs::write(outside.path().join("secret.mp3"), b"")?;
        let sleep = base.path().join("nabclockd/sounds/sleep");
        std::fs::create_dir_all(&sleep)?;
        // As pynab: a sound linked to another one of /opt/pynab.
        std::os::unix::fs::symlink(
            base.path().join("nabd/sounds/nabd/abort.wav"),
            sleep.join("yawn.mp3"),
        )?;
        assert!(find(base.path(), "sounds", "fr_FR", "sleep/yawn.mp3").is_some());
        // Out of it: never found, by name or by pattern.
        std::os::unix::fs::symlink(outside.path().join("secret.mp3"), sleep.join("secret.mp3"))?;
        assert_eq!(
            find(base.path(), "sounds", "fr_FR", "sleep/secret.mp3"),
            None
        );
        for _ in 0..20 {
            let drawn = find(base.path(), "sounds", "fr_FR", "sleep/*.mp3");
            assert!(drawn.is_some_and(|path| path.ends_with("yawn.mp3")));
        }
        Ok(())
    }
}
