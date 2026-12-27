//! Backup and restoration of a rabbit in a test folder (dry run), with the
//! fake systemctl, psql (a PostgreSQL with states: one folder per
//! database) and pg_dump of tests/faux, and a fake nabweb-rs migrate: the
//! archive, the checks before anything changes, the swaps and their
//! undoing. The cuts (nabzctl killed) are in tests/coupures.rs; the real
//! PostgreSQL (15 and 13) in test-sauvegarde.sh.

use super::*;
use crate::backup::backup;
use crate::services::tests::{calls, fake, fake_systemctl, set};
use std::path::PathBuf;

/// A rabbit under a test folder.
struct Rabbit {
    folder: tempfile::TempDir,
    system: System,
}

const DUMP: &str = "--\n-- PostgreSQL database dump\n--\nCREATE TABLE public.t (i integer);\nCOPY public.t (i) FROM stdin;\n1\n\\.\n";

/// The files of the written folders, and one that is not in them (a sound
/// of a service).
const WRITTEN: [(&str, &str); 5] = [
    (
        "opt/nabz/donnees/nabchor/etat/usages.json",
        "{\"danse\": []}",
    ),
    (
        "opt/nabz/donnees/nabchor/choreographies/nabchor/danse.chor",
        "chor",
    ),
    ("opt/nabz/donnees/nabtags/etat/tags.json", "{\"tags\": []}"),
    (
        "opt/nabz/donnees/nabtags/etat/tag-names.json",
        "{\"names\": {}}",
    ),
    (
        "opt/nabz/donnees/nabpodcastd/sounds/nabpodcastd/episodes/Émission du jour/1.mp3",
        "mp3",
    ),
];

const SECRETS: [(&str, &str); 3] = [
    ("etc/pynab/secret_key", "cle-de-test"),
    (
        "etc/pynab/nabweb-password",
        "$argon2id$v=19$m=19456,t=2,p=1$c2Vs$aGFjaA\n",
    ),
    ("etc/nabz-wifi.conf", "ap_password: motdepasse-essai\n"),
];

fn write(path: &Path, text: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, text)?;
    Ok(())
}

fn mode(path: &Path) -> Result<u32> {
    Ok(std::fs::metadata(path)?.permissions().mode() & 0o7777)
}

impl Rabbit {
    fn new() -> Result<Rabbit> {
        let folder = crate::system::test_folder()?;
        let root = folder.path();
        let mut system = System::dry_run(root);
        let at = root.display().to_string();
        system.programs.systemctl = fake_systemctl(root)?;
        system.programs.psql = vec![fake("psql"), at.clone()];
        system.programs.psql_owner = vec![fake("psql"), at.clone()];
        system.programs.pg_dump = vec![fake("pg_dump"), at];
        system.programs.migrate = vec!["true".to_owned()];
        write(&root.join("bases/pynab/contenu"), DUMP)?;
        write(&root.join("opt/nabz/VERSION"), "1.0.0\n")?;
        for (path, text) in WRITTEN.iter().chain(&SECRETS) {
            write(&root.join(path), text)?;
        }
        // A tag kept from the others: so it stays.
        std::fs::set_permissions(
            root.join(WRITTEN[2].0),
            std::fs::Permissions::from_mode(0o600),
        )?;
        write(&root.join("opt/nabz/donnees/nabd/sounds/x.mp3"), "son")?;
        set(
            root,
            "actifs",
            &["nabd-rs.service", "nabz.service", "nabweb.socket"],
        )?;
        Ok(Rabbit { folder, system })
    }

    fn root(&self) -> &Path {
        self.folder.path()
    }

    fn backup(&self) -> Result<PathBuf> {
        let archive = self.root().join("sauvegarde.tar.gz");
        backup(&self.system, &archive)?;
        // The size of the database asked by the backup: not what a
        // restoration does.
        let _ = std::fs::remove_file(self.root().join("psql.log"));
        Ok(archive)
    }

    fn restore_with(&self, file: &Path, options: Options) -> Result<String> {
        let mut out = Vec::new();
        // Another test that starts a program at that moment holds a copy of
        // the descriptor of the lock until the program runs: tried again.
        let mut result = restore(&self.system, file, options, &mut out);
        for _ in 0..20 {
            let busy = result
                .as_ref()
                .err()
                .is_some_and(|error| format!("{error:#}").contains("is running"));
            if !busy {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
            out.clear();
            result = restore(&self.system, file, options, &mut out);
        }
        let text = String::from_utf8_lossy(&out).into_owned();
        result
            .map(|()| text.clone())
            .map_err(|error| error.context(text))
    }

    fn restore(&self, file: &Path) -> Result<String> {
        self.restore_with(file, Options::default())
    }

    /// `nabzctl recover`, tried again while the lock is busy (see
    /// [`Rabbit::restore_with`]); what it said.
    fn recover(&self) -> Result<String> {
        let mut out = Vec::new();
        let mut result = recover(&self.system, &mut out);
        for _ in 0..20 {
            let busy = result
                .as_ref()
                .err()
                .is_some_and(|error| format!("{error:#}").contains("is running"));
            if !busy {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
            out.clear();
            result = recover(&self.system, &mut out);
        }
        result.map(|()| String::from_utf8_lossy(&out).into_owned())
    }

    fn read(&self, path: &str) -> Option<String> {
        std::fs::read_to_string(self.root().join(path)).ok()
    }

    /// The content of a database of the fake PostgreSQL.
    fn base(&self, name: &str) -> Option<String> {
        self.read(&format!("bases/{name}/contenu"))
    }

    /// The comment of the database of nabz, the one of the witness or
    /// another.
    fn witness(&self) -> bool {
        self.read("bases/pynab/commentaire").is_some()
    }

    fn witness_file(&self) -> PathBuf {
        self.system.path(database::WITNESS_FILE)
    }

    /// A restoration cut after the swap, as it leaves its witness: a token
    /// in the file of root and in the comment of the database.
    fn plant_witness(&self, token: &str) -> Result<()> {
        write(&self.witness_file(), &format!("{token}\n"))?;
        std::fs::set_permissions(self.witness_file(), std::fs::Permissions::from_mode(0o600))?;
        write(
            &self.root().join("bases/pynab/commentaire"),
            &format!("{} {token}", database::WITNESS),
        )
    }

    /// Changes the database, the written files and the settings after the
    /// backup.
    fn change(&self) -> Result<()> {
        std::fs::remove_file(self.root().join(WRITTEN[1].0))?;
        write(&self.root().join(WRITTEN[0].0), "changé")?;
        write(
            &self.root().join("opt/nabz/donnees/nabtags/etat/nouveau"),
            "x",
        )?;
        write(&self.root().join(SECRETS[0].0), "autre clé")?;
        write(&self.root().join("bases/pynab/contenu"), "changée\n")?;
        Ok(())
    }

    fn psql_log(&self) -> String {
        self.read("psql.log").unwrap_or_default()
    }

    /// Nothing was changed: no service stopped, the files and the database
    /// as changed, nothing left beside.
    fn unchanged(&self) {
        assert!(
            calls(self.root())
                .iter()
                .all(|call| !call.starts_with("stop")),
            "{:?}",
            calls(self.root())
        );
        assert_eq!(self.read(WRITTEN[0].0).as_deref(), Some("changé"));
        assert_eq!(self.read(SECRETS[0].0).as_deref(), Some("autre clé"));
        assert_eq!(self.base("pynab").as_deref(), Some("changée\n"));
        assert_eq!(self.base("pynab_restore"), None);
        self.nothing_beside();
    }

    fn nothing_beside(&self) {
        let beside: Vec<_> = walk_names(self.root())
            .into_iter()
            .filter(|name| name.contains(".nabzctl-"))
            .collect();
        assert!(beside.is_empty(), "{beside:?}");
        assert!(!self.witness(), "witness left");
        assert!(!self.witness_file().exists(), "witness file left");
    }
}

fn walk_names(folder: &Path) -> Vec<String> {
    let mut names = Vec::new();
    if let Ok(entries) = std::fs::read_dir(folder) {
        for entry in entries.flatten() {
            let path = entry.path();
            names.push(path.display().to_string());
            if path.is_dir() && !path.is_symlink() {
                names.extend(walk_names(&path));
            }
        }
    }
    names
}

/// The members of an archive.
fn members(archive: &Path) -> Result<Vec<String>> {
    let mut names = Vec::new();
    let file = File::open(archive)?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(file));
    for entry in tar.entries()? {
        names.push(entry?.path()?.display().to_string());
    }
    Ok(names)
}

fn error_of(result: Result<String>) -> String {
    result
        .err()
        .map(|error| format!("{error:#}"))
        .unwrap_or_default()
}

#[test]
fn sauvegarde_puis_restauration() -> Result<()> {
    let rabbit = Rabbit::new()?;
    // A link planted in a written folder: never followed.
    std::os::unix::fs::symlink(
        rabbit.root().join(SECRETS[2].0),
        rabbit.root().join("opt/nabz/donnees/nabtags/etat/piege"),
    )?;
    let archive = rabbit.backup()?;
    assert_eq!(mode(&archive)?, 0o600);
    assert_eq!(
        members(&archive)?,
        [
            "database/pynab.sql",
            "data/nabchor/choreographies/nabchor/danse.chor",
            "data/nabchor/etat/usages.json",
            "data/nabtags/etat/tag-names.json",
            "data/nabtags/etat/tags.json",
            "data/nabpodcastd/sounds/nabpodcastd/episodes/Émission du jour/1.mp3",
            "settings/secret_key",
            "settings/nabweb-password",
            "settings/nabz-wifi.conf",
            "manifest.json"
        ]
    );
    // An existing file is never replaced.
    assert!(backup(&rabbit.system, &archive).is_err());

    rabbit.change()?;
    let said = rabbit.restore(&archive)?;
    for (path, text) in WRITTEN.iter().chain(&SECRETS) {
        assert_eq!(rabbit.read(path).as_deref(), Some(*text), "{path}");
    }
    assert_eq!(rabbit.read("opt/nabz/donnees/nabtags/etat/nouveau"), None);
    assert_eq!(mode(&rabbit.root().join(SECRETS[2].0))?, 0o600);
    assert_eq!(mode(&rabbit.root().join(SECRETS[0].0))?, 0o640);
    // Each file keeps its permissions: never more open than it was.
    assert_eq!(mode(&rabbit.root().join(WRITTEN[2].0))?, 0o600);
    assert_eq!(mode(&rabbit.root().join(WRITTEN[0].0))?, 0o644);
    assert_eq!(
        mode(&rabbit.root().join("opt/nabz/donnees/nabtags/etat"))?,
        0o755
    );
    rabbit.nothing_beside();
    assert_eq!(
        calls(rabbit.root()),
        [
            "stop nabweb.socket",
            "stop nabweb.service",
            "stop nabz.service",
            "stop nabd-rs.service",
            "start nabd-rs.service",
            "start nabz.service",
            "start nabweb.socket",
            "try-restart nabz-wifi.service"
        ]
    );
    // The database: the saved one in place, the replaced one kept.
    assert_eq!(rabbit.base("pynab").as_deref(), Some(DUMP));
    assert_eq!(
        rabbit.base("pynab_before_restore").as_deref(),
        Some("changée\n")
    );
    let log = rabbit.psql_log();
    assert!(
        log.contains(
            "CREATE DATABASE pynab_restore OWNER pynab TEMPLATE template0 ENCODING 'UTF8'"
        )
    );
    assert!(log.contains("\\restrict "));
    // The comment of the swap holds a token (32 hexadecimal digits).
    let swap = log
        .split_once(
            "BEGIN;\nCOMMENT ON DATABASE pynab_restore IS 'nabzctl: restoration not finished ",
        )
        .map(|(_, after)| after)
        .context("no swap")?;
    assert!(swap[..32].bytes().all(|b| b.is_ascii_hexdigit()), "{swap}");
    assert!(swap[32..].starts_with("';\nALTER DATABASE pynab RENAME TO pynab_before_restore;\nALTER DATABASE pynab_restore RENAME TO pynab;\nCOMMIT;"), "{swap}");
    assert!(log.contains("COMMENT ON DATABASE pynab IS NULL;"));
    // What the dump may have set, reset before the swap.
    let reset = log
        .find("ALTER DATABASE pynab_restore RESET ALL;")
        .context("no reset")?;
    assert!(reset < log.find("BEGIN;").context("no swap")?);
    for statement in [
        "ALTER DATABASE pynab RESET ALL;",
        "ALTER DATABASE pynab WITH ALLOW_CONNECTIONS true CONNECTION LIMIT -1;",
        "ALTER ROLE pynab IN DATABASE pynab_restore RESET ALL;",
        "ALTER ROLE pynab RESET ALL;",
    ] {
        assert!(log.contains(statement), "{statement}");
    }
    assert!(
        said.contains("sudo -u postgres psql -c 'DROP DATABASE pynab_before_restore'"),
        "{said}"
    );
    Ok(())
}

/// nabweb-rs migrate fails: the database and the files go back as they
/// were, the services start again.
#[test]
fn echec_de_migrate_tout_revient() -> Result<()> {
    let mut rabbit = Rabbit::new()?;
    let archive = rabbit.backup()?;
    rabbit.change()?;
    rabbit.system.programs.migrate = vec!["false".to_owned()];
    let error = error_of(rabbit.restore(&archive));
    assert!(
        error.contains("everything was put back as it was"),
        "{error}"
    );
    assert_eq!(rabbit.read(WRITTEN[0].0).as_deref(), Some("changé"));
    assert_eq!(rabbit.read(WRITTEN[1].0), None);
    assert_eq!(
        rabbit
            .read("opt/nabz/donnees/nabtags/etat/nouveau")
            .as_deref(),
        Some("x")
    );
    assert_eq!(rabbit.read(SECRETS[0].0).as_deref(), Some("autre clé"));
    rabbit.nothing_beside();
    assert_eq!(rabbit.base("pynab").as_deref(), Some("changée\n"));
    assert_eq!(rabbit.base("pynab_restore"), None);
    let calls = calls(rabbit.root());
    assert_eq!(
        calls.last().map(String::as_str),
        Some("start nabweb.socket")
    );
    Ok(())
}

/// A service that does not stop, or a connection left: nothing is
/// changed, the database loaded beside goes, the services start again.
#[test]
fn service_qui_ne_s_arrete_pas() -> Result<()> {
    let rabbit = Rabbit::new()?;
    let archive = rabbit.backup()?;
    rabbit.change()?;
    std::fs::write(rabbit.root().join("tenaces"), "nabz.service\n")?;
    let error = error_of(rabbit.restore(&archive));
    assert!(
        error.contains("still active after systemctl stop: nabz.service"),
        "{error}"
    );
    assert!(error.contains("nothing was changed"), "{error}");
    assert_eq!(rabbit.read(WRITTEN[0].0).as_deref(), Some("changé"));
    rabbit.nothing_beside();
    assert_eq!(rabbit.base("pynab_restore"), None);
    assert_eq!(rabbit.base("pynab").as_deref(), Some("changée\n"));
    assert!(calls(rabbit.root()).contains(&"start nabz.service".to_owned()));

    std::fs::remove_file(rabbit.root().join("tenaces"))?;
    std::fs::write(rabbit.root().join("connexions"), "pynab (psql)\n")?;
    let error = error_of(rabbit.restore(&archive));
    assert!(error.contains("connections to the database pynab left: pynab (psql)"));
    rabbit.nothing_beside();
    assert_eq!(rabbit.base("pynab").as_deref(), Some("changée\n"));
    Ok(())
}

/// An archive changed after the backup is refused before anything
/// changes.
#[test]
fn archives_abimees() -> Result<()> {
    let rabbit = Rabbit::new()?;
    let archive = rabbit.backup()?;
    rabbit.change()?;
    let bytes = std::fs::read(&archive)?;
    let file = |name: &str, bytes: &[u8]| -> Result<PathBuf> {
        let path = rabbit.root().join(name);
        std::fs::write(&path, bytes)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        Ok(path)
    };

    // Truncated.
    let truncated = file("tronquee.tar.gz", &bytes[..bytes.len() / 2])?;
    assert!(rabbit.restore(&truncated).is_err());
    // A byte changed in the middle (gzip or tar or a sum notices it).
    let mut flipped = bytes.clone();
    let middle = flipped.len() / 2;
    flipped[middle] ^= 0x40;
    let damaged = file("abimee.tar.gz", &flipped)?;
    assert!(rabbit.restore(&damaged).is_err());
    // At the end: the padding of the tar, the sum of gzip.
    for from_end in [10, 6] {
        let mut flipped = bytes.clone();
        let position = flipped.len() - from_end;
        flipped[position] ^= 0x01;
        let damaged = file("abimee.tar.gz", &flipped)?;
        assert!(
            rabbit.restore(&damaged).is_err(),
            "byte {from_end} from the end"
        );
    }
    // Neither a backup nor a dump.
    let other = file("autre.txt", b"bonjour")?;
    assert!(error_of(rabbit.restore(&other)).contains("neither a backup"));
    // Writable by others: its content could change meanwhile.
    std::fs::set_permissions(&archive, std::fs::Permissions::from_mode(0o666))?;
    assert!(error_of(rabbit.restore(&archive)).contains("not a file of root alone"));
    rabbit.unchanged();
    assert_eq!(rabbit.psql_log(), "");
    Ok(())
}

/// A tar member written by hand: `path` and `kind` as given, unchecked
/// (tar::Builder refuses `..`).
fn raw_member(
    builder: &mut tar::Builder<impl io::Write>,
    path: &str,
    kind: tar::EntryType,
    link: Option<&str>,
    content: &[u8],
) -> Result<()> {
    let mut header = tar::Header::new_gnu();
    header.set_entry_type(kind);
    header.set_size(content.len() as u64);
    header.set_mode(0o644);
    if path.len() > 100 {
        // A GNU long name, as tar::Builder writes it.
        let mut long = tar::Header::new_gnu();
        long.set_entry_type(tar::EntryType::GNULongName);
        let mut name = path.as_bytes().to_vec();
        name.push(0);
        long.set_size(name.len() as u64);
        long.as_mut_bytes()[..13].copy_from_slice(b"././@LongLink");
        long.set_cksum();
        builder.append(&long, &name[..])?;
    }
    let bytes = header.as_mut_bytes();
    bytes[..100].fill(0);
    let short = &path.as_bytes()[..path.len().min(100)];
    bytes[..short.len()].copy_from_slice(short);
    if let Some(link) = link {
        bytes[157..257].fill(0);
        bytes[157..157 + link.len()].copy_from_slice(link.as_bytes());
    }
    header.set_cksum();
    builder.append(&header, content)?;
    Ok(())
}

/// An archive with the members of `archive`, then `extra` (path, kind,
/// link, content), each before the manifest, the manifest listing it
/// with its true sum: only the path, the kind or the content can refuse
/// it.
fn with_extra(
    rabbit: &Rabbit,
    archive: &Path,
    name: &str,
    extra: &[(&str, tar::EntryType, Option<&str>, &[u8])],
) -> Result<PathBuf> {
    let mut manifest = None;
    let mut members = Vec::new();
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(File::open(archive)?));
    for entry in tar.entries()? {
        let mut entry = entry?;
        let name = entry.path()?.display().to_string();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes)?;
        if name == archive::MANIFEST {
            manifest = Some(serde_json::from_slice::<Manifest>(&bytes)?);
        } else {
            members.push((name, bytes));
        }
    }
    let mut manifest = manifest.context("no manifest")?;
    for (path, _, _, content) in extra {
        let mut hashing = archive::Hashing::new(*content);
        io::copy(&mut hashing, &mut io::sink())?;
        manifest.files.retain(|entry| entry.path != *path);
        manifest.files.push(archive::Entry {
            path: (*path).to_owned(),
            size: hashing.size,
            sha256: hashing.sha256(),
        });
    }
    let output = rabbit.root().join(name);
    let gzip = flate2::write::GzEncoder::new(File::create(&output)?, flate2::Compression::fast());
    let mut builder = tar::Builder::new(gzip);
    for (name, bytes) in &members {
        if !extra.iter().any(|(path, ..)| path == name) {
            raw_member(&mut builder, name, tar::EntryType::Regular, None, bytes)?;
        }
    }
    for (path, kind, link, content) in extra {
        raw_member(&mut builder, path, *kind, *link, content)?;
    }
    let text = serde_json::to_vec(&manifest)?;
    raw_member(
        &mut builder,
        archive::MANIFEST,
        tar::EntryType::Regular,
        None,
        &text,
    )?;
    builder.into_inner()?.finish()?.flush()?;
    std::fs::set_permissions(&output, std::fs::Permissions::from_mode(0o600))?;
    Ok(output)
}

#[test]
fn chemins_hostiles_refuses() -> Result<()> {
    let rabbit = Rabbit::new()?;
    let archive = rabbit.backup()?;
    rabbit.change()?;
    let regular = tar::EntryType::Regular;
    let pirate: &[u8] = b"pirate";
    let deep = format!(
        "data/nabtags/etat/{}f",
        "d/".repeat(crate::files::MAX_DEPTH + 1)
    );
    let too_long = format!("data/nabtags/etat/{}", "x/".repeat(2100));
    for (name, path, kind, link, content, expected) in [
        (
            "remonte.tar.gz",
            "data/nabtags/etat/../../../../etc/pirate",
            regular,
            None,
            pirate,
            "path refused",
        ),
        (
            "absolu.tar.gz",
            "/etc/pirate",
            regular,
            None,
            pirate,
            "path refused",
        ),
        (
            "inconnu.tar.gz",
            "data/nabd/sounds/pirate.mp3",
            regular,
            None,
            pirate,
            "not a file of a backup",
        ),
        (
            "lien.tar.gz",
            "data/nabtags/etat/lien",
            tar::EntryType::Symlink,
            Some("/etc/shadow"),
            pirate,
            "not a regular file",
        ),
        (
            "lien-dur.tar.gz",
            "data/nabtags/etat/dur",
            tar::EntryType::Link,
            Some("settings/secret_key"),
            pirate,
            "not a regular file",
        ),
        (
            "dossier.tar.gz",
            "data/nabtags/etat/sous",
            tar::EntryType::Directory,
            None,
            pirate,
            "not a regular file",
        ),
        (
            "pax.tar.gz",
            "data/nabtags/etat/pax",
            tar::EntryType::XHeader,
            None,
            &b"30 path=data/nabtags/etat/y\n"[..],
            "not a regular file",
        ),
        (
            "profond.tar.gz",
            deep.as_str(),
            regular,
            None,
            pirate,
            "deeper than",
        ),
        (
            "long.tar.gz",
            too_long.as_str(),
            regular,
            None,
            pirate,
            "too long",
        ),
        (
            "cle.tar.gz",
            "settings/nabweb-password",
            regular,
            None,
            &b"motdepasse\n"[..],
            "not the Argon2 hash",
        ),
        (
            "wifi.tar.gz",
            "settings/wifi.json",
            regular,
            None,
            &b"{"[..],
            "not JSON",
        ),
        (
            "sql.tar.gz",
            "database/pynab.sql",
            regular,
            None,
            &b"-- PostgreSQL database dump\n\\! id\n"[..],
            "command of psql refused",
        ),
    ] {
        let hostile = with_extra(&rabbit, &archive, name, &[(path, kind, link, content)])?;
        let error = error_of(rabbit.restore(&hostile));
        assert!(error.contains(expected), "{name}: {error}");
    }
    rabbit.unchanged();
    // The same construction with a valid path is accepted: the refusals
    // above come from the path, the kind or the content.
    let valid = with_extra(
        &rabbit,
        &archive,
        "valide.tar.gz",
        &[("data/nabtags/etat/en-plus", regular, None, pirate)],
    )?;
    rabbit.restore(&valid)?;
    assert_eq!(
        rabbit
            .read("opt/nabz/donnees/nabtags/etat/en-plus")
            .as_deref(),
        Some("pirate")
    );
    assert!(!rabbit.root().join("etc/pirate").exists());
    Ok(())
}

/// The version of nabz of the backup: newer than the one installed, or not
/// comparable, refused unless forced.
#[test]
fn sauvegarde_plus_recente() -> Result<()> {
    let rabbit = Rabbit::new()?;
    let archive = rabbit.backup()?;
    rabbit.change()?;
    write(&rabbit.root().join("opt/nabz/VERSION"), "0.9.0\n")?;
    let error = error_of(rabbit.restore(&archive));
    assert!(
        error.contains("made by nabz 1.0.0, and nabz 0.9.0 is installed"),
        "{error}"
    );
    rabbit.unchanged();
    write(&rabbit.root().join("opt/nabz/VERSION"), "1.0.0-rc1\n")?;
    assert!(error_of(rabbit.restore(&archive)).contains("--force"));
    std::fs::remove_file(rabbit.root().join("opt/nabz/VERSION"))?;
    assert!(error_of(rabbit.restore(&archive)).contains("of an unknown version"));
    rabbit.unchanged();
    rabbit.restore_with(&archive, Options { force: true })?;
    assert_eq!(rabbit.read(WRITTEN[0].0).as_deref(), Some(WRITTEN[0].1));
    // Older: restored (migrate brings it up to date).
    write(&rabbit.root().join("opt/nabz/VERSION"), "1.2.0\n")?;
    rabbit.change()?;
    rabbit.restore(&archive)?;
    Ok(())
}

#[test]
fn disque_plein() -> Result<()> {
    let mut rabbit = Rabbit::new()?;
    let archive = rabbit.backup()?;
    rabbit.change()?;
    rabbit.system.free_space = |_| Ok(MARGIN);
    assert!(error_of(rabbit.restore(&archive)).contains("not enough free space"));
    rabbit.unchanged();
    assert_eq!(rabbit.psql_log(), "");
    // The backup too, before writing the archive.
    let error = backup(&rabbit.system, &rabbit.root().join("autre.tar.gz"))
        .err()
        .map(|e| format!("{e:#}"));
    assert!(error.is_some_and(|error| error.contains("not enough free space")));
    assert!(!rabbit.root().join("autre.tar.gz").exists());
    let left: Vec<_> = std::fs::read_dir(rabbit.root())?
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(".nabzctl-"))
        .collect();
    assert!(left.is_empty(), "temporary files left");
    Ok(())
}

/// A backup through a link to a folder: written in the folder itself, the
/// path resolved once; a link to an open folder is refused.
#[test]
fn sauvegarde_par_un_lien() -> Result<()> {
    let rabbit = Rabbit::new()?;
    let folder = rabbit.root().join("sauvegardes");
    std::fs::create_dir(&folder)?;
    let link = rabbit.root().join("lien");
    std::os::unix::fs::symlink(&folder, &link)?;
    let summary = backup(&rabbit.system, &link.join("s.tar.gz"))?;
    assert_eq!(summary.path, folder.canonicalize()?.join("s.tar.gz"));
    assert!(folder.join("s.tar.gz").is_file());
    assert!(link.is_symlink());
    // The same archive again: it exists, refused.
    assert!(backup(&rabbit.system, &link.join("s.tar.gz")).is_err());
    let open = rabbit.root().join("ouvert");
    std::fs::create_dir(&open)?;
    std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o777))?;
    std::os::unix::fs::symlink(&open, rabbit.root().join("vers-ouvert"))?;
    let error = backup(&rabbit.system, &rabbit.root().join("vers-ouvert/s.tar.gz"))
        .err()
        .map(|error| format!("{error:#}"));
    assert!(
        error
            .as_deref()
            .is_some_and(|error| error.contains("another user than root")),
        "{error:?}"
    );
    assert!(!open.join("s.tar.gz").exists());
    Ok(())
}

/// What an interrupted backup left beside goes with the next one.
#[test]
fn restes_d_une_sauvegarde() -> Result<()> {
    let rabbit = Rabbit::new()?;
    std::fs::create_dir(rabbit.root().join(".nabzctl-abc"))?;
    std::fs::write(rabbit.root().join(".nabzctl-def.partial"), "x")?;
    let summary = backup(&rabbit.system, &rabbit.root().join("s.tar.gz"))?;
    assert_eq!(summary.removed.len(), 2);
    assert!(!rabbit.root().join(".nabzctl-abc").exists());
    Ok(())
}

/// A SQL dump of pynab_cli: the database alone, then migrate.
#[test]
fn dump_de_pynab_cli() -> Result<()> {
    let rabbit = Rabbit::new()?;
    let dump = rabbit.root().join("pynab.db.sql");
    let text = "--\n-- PostgreSQL database dump\n--\nDROP DATABASE IF EXISTS pynab;\nCREATE DATABASE pynab WITH TEMPLATE = template0 ENCODING = 'UTF8' LOCALE = 'C';\n\\connect pynab\nCREATE TABLE public.t (i integer);\n";
    std::fs::write(&dump, text)?;
    std::fs::set_permissions(&dump, std::fs::Permissions::from_mode(0o600))?;
    rabbit.change()?;
    rabbit.restore(&dump)?;
    assert_eq!(
        rabbit.base("pynab").as_deref(),
        Some("--\n-- PostgreSQL database dump\n--\nCREATE TABLE public.t (i integer);\n")
    );
    assert_eq!(
        rabbit.base("pynab_before_restore").as_deref(),
        Some("changée\n")
    );
    // The files are not touched.
    assert_eq!(rabbit.read(WRITTEN[0].0).as_deref(), Some("changé"));
    rabbit.nothing_beside();
    // A dump with a shell command: refused before anything.
    std::fs::write(&dump, "-- PostgreSQL database dump\n\\! reboot\n")?;
    std::fs::remove_file(rabbit.root().join("appels"))?;
    std::fs::remove_file(rabbit.root().join("psql.log"))?;
    write(&rabbit.root().join("bases/pynab/contenu"), "changée\n")?;
    assert!(rabbit.restore(&dump).is_err());
    rabbit.unchanged();
    assert_eq!(rabbit.psql_log(), "");
    Ok(())
}

/// The database refused by psql: its error is said, nothing changed.
#[test]
fn dump_refuse_par_postgresql() -> Result<()> {
    let rabbit = Rabbit::new()?;
    let dump = rabbit.root().join("pynab.db.sql");
    std::fs::write(&dump, "-- PostgreSQL database dump\nSELECT 'ERREUR SQL';\n")?;
    std::fs::set_permissions(&dump, std::fs::Permissions::from_mode(0o600))?;
    rabbit.change()?;
    let error = error_of(rabbit.restore(&dump));
    assert!(
        error.contains("the dump was refused by PostgreSQL"),
        "{error}"
    );
    assert!(error.contains("ERROR: erreur dans le dump"), "{error}");
    rabbit.unchanged();
    // What it may have set on the database in place goes too.
    let log = rabbit.psql_log();
    assert!(log.contains("ALTER DATABASE pynab RESET ALL;"), "{log}");
    assert!(
        log.contains("ALTER ROLE pynab IN DATABASE pynab RESET ALL;"),
        "{log}"
    );
    Ok(())
}

/// The swap of the databases refused (a connection came back): nothing
/// was changed, what was written beside goes, the witness too, the
/// services start again.
#[test]
fn echange_refuse_rien_ne_change() -> Result<()> {
    let rabbit = Rabbit::new()?;
    let archive = rabbit.backup()?;
    // A database kept by a restoration before: it stays.
    write(
        &rabbit.root().join("bases/pynab_before_restore/contenu"),
        "gardée\n",
    )?;
    rabbit.change()?;
    std::fs::write(rabbit.root().join("connectees"), "pynab\n")?;
    let error = error_of(rabbit.restore(&archive));
    assert!(error.contains("nothing was changed"), "{error}");
    assert!(error.contains("la base pynab est employée"), "{error}");
    assert_eq!(
        rabbit.base("pynab_before_restore").as_deref(),
        Some("gardée\n")
    );
    assert_eq!(rabbit.base("pynab_discarded"), None);
    assert_eq!(rabbit.read(WRITTEN[0].0).as_deref(), Some("changé"));
    assert_eq!(rabbit.read(SECRETS[0].0).as_deref(), Some("autre clé"));
    assert_eq!(rabbit.base("pynab").as_deref(), Some("changée\n"));
    assert_eq!(rabbit.base("pynab_restore"), None);
    rabbit.nothing_beside();
    assert_eq!(
        calls(rabbit.root()).last().map(String::as_str),
        Some("start nabweb.socket")
    );
    Ok(())
}

/// What an interrupted restoration left: with the witness on the
/// database, everything goes back as before it, then the restoration is
/// done; without it, what was beside goes.
#[test]
fn reprise_avant_restauration() -> Result<()> {
    let rabbit = Rabbit::new()?;
    let archive = rabbit.backup()?;
    rabbit.change()?;
    // A cut after the swap: the database of the cut restoration in place
    // with its witness, a folder swapped (the old one beside), a settings
    // file put where there was none.
    let root = rabbit.root();
    std::fs::rename(
        root.join("bases/pynab"),
        root.join("bases/pynab_before_restore"),
    )?;
    write(&root.join("bases/pynab/contenu"), "coupée\n")?;
    rabbit.plant_witness("0123456789abcdef0123456789abcdef")?;
    let etat = root.join("opt/nabz/donnees/nabtags/etat");
    std::fs::rename(
        &etat,
        root.join("opt/nabz/donnees/nabtags/etat.nabzctl-old"),
    )?;
    write(&etat.join("tags.json"), "coupé")?;
    write(&root.join("etc/nabz/upgrade.conf"), "releases_url = x\n")?;
    write(&root.join("etc/nabz/upgrade.conf.nabzctl-absent"), "")?;
    write(
        &root.join("opt/nabz/donnees/nabchor/etat.nabzctl-new/x"),
        "x",
    )?;
    let said = rabbit.recover()?;
    assert!(said.contains("interrupted after the swap"), "{said}");
    assert_eq!(rabbit.read(WRITTEN[0].0).as_deref(), Some("changé"));
    assert_eq!(rabbit.read(WRITTEN[2].0).as_deref(), Some(WRITTEN[2].1));
    assert_eq!(rabbit.read(SECRETS[0].0).as_deref(), Some("autre clé"));
    assert_eq!(rabbit.base("pynab").as_deref(), Some("changée\n"));
    assert_eq!(rabbit.base("pynab_restore"), None);
    assert!(!root.join("etc/nabz/upgrade.conf").exists());
    rabbit.nothing_beside();
    // Its services stopped to go back, then started again.
    let calls = calls(root);
    assert!(calls.contains(&"stop nabz.service".to_owned()), "{calls:?}");
    assert_eq!(
        calls.last().map(String::as_str),
        Some("start --no-block nabweb.socket")
    );
    // Then restored: the database before the cut is the one kept.
    rabbit.restore(&archive)?;
    assert_eq!(rabbit.base("pynab").as_deref(), Some(DUMP));
    assert_eq!(
        rabbit.base("pynab_before_restore").as_deref(),
        Some("changée\n")
    );
    for (path, text) in WRITTEN.iter().chain(&SECRETS) {
        assert_eq!(rabbit.read(path).as_deref(), Some(*text), "{path}");
    }
    rabbit.nothing_beside();
    Ok(())
}

/// What a restoration left beside a place whose folder above can be
/// changed by a service: skipped, said, never followed.
#[test]
fn reprise_sous_un_dossier_ouvert() -> Result<()> {
    let rabbit = Rabbit::new()?;
    let nabtags = rabbit.root().join("opt/nabz/donnees/nabtags");
    let old = nabtags.join("etat.nabzctl-old");
    write(&old.join("tags.json"), "ancien")?;
    let new = rabbit
        .root()
        .join("opt/nabz/donnees/nabchor/etat.nabzctl-new");
    write(&new.join("x"), "x")?;
    std::fs::set_permissions(&nabtags, std::fs::Permissions::from_mode(0o777))?;
    rabbit.recover()?;
    // Left as it was under the open folder; put in order elsewhere.
    assert!(old.join("tags.json").exists());
    assert!(!new.exists());
    assert_eq!(rabbit.read(WRITTEN[2].0).as_deref(), Some(WRITTEN[2].1));
    std::fs::set_permissions(&nabtags, std::fs::Permissions::from_mode(0o755))?;
    rabbit.recover()?;
    assert!(!old.exists());

    // Going back: the database and the witness wait for the place.
    let root = rabbit.root();
    std::fs::rename(
        root.join("bases/pynab"),
        root.join("bases/pynab_before_restore"),
    )?;
    write(&root.join("bases/pynab/contenu"), "coupée\n")?;
    rabbit.plant_witness("0123456789abcdef0123456789abcdef")?;
    let etat = nabtags.join("etat");
    std::fs::rename(&etat, &old)?;
    write(&etat.join("tags.json"), "coupé")?;
    std::fs::set_permissions(&nabtags, std::fs::Permissions::from_mode(0o777))?;
    let error = rabbit.recover().err().map(|error| format!("{error:#}"));
    assert!(
        error
            .as_deref()
            .is_some_and(|error| error.contains("not put back")),
        "{error:?}"
    );
    assert_eq!(rabbit.base("pynab").as_deref(), Some("coupée\n"));
    assert!(rabbit.witness() && rabbit.witness_file().exists());
    assert!(old.exists());
    std::fs::set_permissions(&nabtags, std::fs::Permissions::from_mode(0o755))?;
    rabbit.recover()?;
    assert_eq!(rabbit.read(WRITTEN[2].0).as_deref(), Some(WRITTEN[2].1));
    assert_eq!(rabbit.base("pynab").as_deref(), Some(DUMP));
    rabbit.nothing_beside();
    Ok(())
}

/// The comment of a restoration on the database of nabz, without the file
/// of its witness, or with another token: the dump of a restoration could
/// have written it; nothing is dropped, nothing goes back.
#[test]
fn commentaire_seul_sans_effet() -> Result<()> {
    let rabbit = Rabbit::new()?;
    let archive = rabbit.backup()?;
    rabbit.change()?;
    let comment = rabbit.root().join("bases/pynab/commentaire");
    for token in ["", "0123456789abcdef0123456789abcdef"] {
        write(&comment, &format!("{} {token}", database::WITNESS))?;
        let said = rabbit.recover()?;
        assert!(said.contains("but none is in progress"), "{said}");
        assert!(said.contains("no interrupted restoration"), "{said}");
        assert_eq!(rabbit.base("pynab").as_deref(), Some("changée\n"));
        assert!(rabbit.witness());
    }
    // A witness of another token: a restoration cut before the swap (or
    // once done); its file goes, the database stays.
    rabbit.plant_witness("fedcba9876543210fedcba9876543210")?;
    write(&comment, &format!("{} 0123", database::WITNESS))?;
    write(
        &rabbit.root().join("bases/pynab_restore/contenu"),
        "à moitié\n",
    )?;
    let said = rabbit.recover()?;
    assert!(!said.contains("goes back"), "{said}");
    assert!(said.contains("dropped pynab_restore"), "{said}");
    assert_eq!(rabbit.base("pynab").as_deref(), Some("changée\n"));
    assert_eq!(rabbit.base("pynab_restore"), None);
    assert!(!rabbit.witness_file().exists());
    // And a restoration done over it: the comment goes with the database
    // it was on.
    rabbit.restore(&archive)?;
    assert_eq!(rabbit.base("pynab").as_deref(), Some(DUMP));
    rabbit.nothing_beside();
    // A witness file that is no witness: refused, nothing touched.
    write(&rabbit.witness_file(), "pas un jeton\n")?;
    std::fs::set_permissions(
        rabbit.witness_file(),
        std::fs::Permissions::from_mode(0o600),
    )?;
    let error = rabbit.recover().err().map(|error| format!("{error:#}"));
    assert!(
        error
            .as_deref()
            .is_some_and(|error| error.contains("not a witness of nabzctl")),
        "{error:?}"
    );
    assert_eq!(rabbit.base("pynab").as_deref(), Some(DUMP));
    Ok(())
}

/// Two restorations, or a restoration during an upgrade: refused; the
/// lock is root's alone.
#[test]
fn une_seule_a_la_fois() -> Result<()> {
    let rabbit = Rabbit::new()?;
    let archive = rabbit.backup()?;
    let lock_path = rabbit.root().join("run/nabz-upgrade.lock");
    write(&lock_path, "")?;
    std::fs::set_permissions(&lock_path, std::fs::Permissions::from_mode(0o644))?;
    let held = crate::system::upgrade_lock(&rabbit.system)?;
    assert_eq!(mode(&lock_path)?, 0o600);
    let error = restore(
        &rabbit.system,
        &archive,
        Options::default(),
        &mut Vec::new(),
    )
    .err()
    .map(|error| format!("{error:#}"));
    assert!(
        error.is_some_and(|error| error.contains("an upgrade, a restoration or a backup is running"))
    );
    drop(held);
    rabbit.restore(&archive)?;
    Ok(())
}
