//! `nabzctl backup -`: the archive on the standard output (the download of
//! the System page of the web interface). The binary runs on a rabbit in a
//! test folder (NABZCTL_RACINE), with the fake psql and pg_dump of
//! tests/faux. Checked: the archive is the same as `backup FILE` makes;
//! nothing is left in /var/backups, also when the reader goes away or
//! nabzctl gets SIGTERM; the lock
//! of nabz-upgrade held, nothing is written.

use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};

fn fake(program: &str, root: &Path) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/faux")
        .join(program);
    format!("{} {}", path.display(), root.display())
}

fn write(path: &Path, text: &str) -> Result<()> {
    std::fs::create_dir_all(path.parent().context("no folder")?)?;
    std::fs::write(path, text)?;
    Ok(())
}

/// A rabbit: a database, a written folder, a setting.
fn rabbit() -> Result<tempfile::TempDir> {
    let folder = nabzctl::system::test_folder()?;
    let root = folder.path();
    write(
        &root.join("bases/pynab/contenu"),
        "CREATE TABLE public.t (i integer);\n",
    )?;
    write(&root.join("opt/nabz/VERSION"), "1.0.0\n")?;
    write(&root.join("opt/nabz/donnees/nabtags/etat/tags.json"), "{}")?;
    write(&root.join("etc/pynab/secret_key"), "cle-de-test")?;
    Ok(folder)
}

fn nabzctl(root: &Path, arguments: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nabzctl"));
    command
        .args(arguments)
        .env("NABZCTL_RACINE", root)
        .env("NABZCTL_SYSTEMCTL", fake("systemctl", root))
        .env("NABZCTL_PSQL", fake("psql", root))
        .env("NABZCTL_PSQL_OWNER", fake("psql", root))
        .env("NABZCTL_PG_DUMP", fake("pg_dump", root))
        .env("NABZCTL_MIGRATE", "true")
        .env_remove("NABZCTL_COUPURE");
    command
}

/// The names in a tar.gz, and the content of one of them.
fn entries(archive: &[u8], wanted: &str) -> Result<(Vec<String>, String)> {
    let mut names = Vec::new();
    let mut content = String::new();
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    for entry in tar.entries()? {
        let mut entry = entry?;
        let name = entry.path()?.display().to_string();
        if name == wanted {
            entry.read_to_string(&mut content)?;
        }
        names.push(name);
    }
    Ok((names, content))
}

/// What nabzctl left in the folder of the dump.
fn leftovers(root: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(root.join("var/backups"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect()
}

#[test]
fn sauvegarde_sur_la_sortie_standard() -> Result<()> {
    let folder = rabbit()?;
    let root = folder.path();
    let output: Output = nabzctl(root, &["backup", "-"]).output()?;
    ensure!(output.status.success(), "backup -: {output:?}");
    let (names, key) = entries(&output.stdout, "settings/secret_key")?;
    assert_eq!(key, "cle-de-test");
    assert_eq!(
        names.first().map(String::as_str),
        Some("database/pynab.sql")
    );
    assert_eq!(names.last().map(String::as_str), Some("manifest.json"));
    assert!(
        names.contains(&"data/nabtags/etat/tags.json".to_owned()),
        "{names:?}"
    );
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(
        said.contains("-: ") && said.contains("keep it private"),
        "{said}"
    );
    assert_eq!(leftovers(root), Vec::<PathBuf>::new());

    // The same content as `backup FILE`.
    let file = root.join("root/lapin.tar.gz");
    std::fs::create_dir_all(file.parent().context("no folder")?)?;
    let saved = nabzctl(root, &["backup", &file.display().to_string()]).output()?;
    ensure!(saved.status.success(), "backup FILE: {saved:?}");
    let (in_file, _) = entries(&std::fs::read(&file)?, "")?;
    assert_eq!(in_file, names);
    Ok(())
}

/// The reader gone before the end: nabzctl fails, and removes the dump.
#[test]
fn lecteur_parti() -> Result<()> {
    let folder = rabbit()?;
    let root = folder.path();
    let mut child = nabzctl(root, &["backup", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    drop(child.stdout.take());
    let output = child.wait_with_output()?;
    assert!(!output.status.success(), "{output:?}");
    assert_eq!(leftovers(root), Vec::<PathBuf>::new());
    Ok(())
}

/// The reader gone in the middle of the archive (a pipe full of an
/// incompressible file, 4 KiB read): nabzctl fails at its next write and
/// removes the dump.
#[test]
fn lecteur_parti_au_milieu() -> Result<()> {
    let folder = rabbit()?;
    let root = folder.path();
    let mut random = vec![0u8; 1 << 20];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut random)?;
    let big = root.join("opt/nabz/donnees/nabtags/etat/hasard.bin");
    std::fs::write(&big, &random)?;
    let mut child = nabzctl(root, &["backup", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut output = child.stdout.take().context("no output")?;
    let mut first = [0u8; 4096];
    output.read_exact(&mut first)?;
    drop(output);
    let output = child.wait_with_output()?;
    assert!(!output.status.success(), "{output:?}");
    assert_ne!(output.status.code(), Some(75), "{output:?}");
    assert_eq!(leftovers(root), Vec::<PathBuf>::new());
    Ok(())
}

/// SIGTERM during the dump (the web interface stops the download):
/// nabzctl stops pg_dump, fails, and removes the dump.
#[test]
fn sauvegarde_sigterm_pendant_le_dump() -> Result<()> {
    let folder = rabbit()?;
    let root = folder.path();
    write(&root.join("pg_dump-lent"), "")?;
    let child = nabzctl(root, &["backup", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let noted = root.join("pg_dump.pid");
    let deadline = Instant::now() + Duration::from_secs(30);
    while !noted.exists() {
        ensure!(Instant::now() < deadline, "pg_dump never started");
        std::thread::sleep(Duration::from_millis(20));
    }
    let pg_dump: i32 = std::fs::read_to_string(&noted)?.trim().parse()?;
    let nabzctl = rustix::process::Pid::from_raw(i32::try_from(child.id())?).context("pid")?;
    rustix::process::kill_process(nabzctl, rustix::process::Signal::TERM)?;
    let output = child.wait_with_output()?;
    assert!(!output.status.success(), "{output:?}");
    assert_ne!(output.status.code(), Some(75), "{output:?}");
    assert!(output.stdout.is_empty());
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(said.contains("interrupted"), "{said}");
    assert_eq!(leftovers(root), Vec::<PathBuf>::new());
    // nabzctl waited for its end: the fake pg_dump is gone.
    assert!(!Path::new(&format!("/proc/{pg_dump}")).exists());
    Ok(())
}

/// `backup FILE` with the lock held: refused with the same code, no file.
#[test]
fn verrou_backup_fichier() -> Result<()> {
    let folder = rabbit()?;
    let root = folder.path();
    std::fs::create_dir_all(root.join("run"))?;
    std::fs::create_dir_all(root.join("root"))?;
    let lock = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(root.join("run/nabz-upgrade.lock"))?;
    rustix::fs::flock(&lock, rustix::fs::FlockOperation::LockExclusive)?;
    let file = root.join("root/lapin.tar.gz");
    let output = nabzctl(root, &["backup", &file.display().to_string()]).output()?;
    assert_eq!(output.status.code(), Some(75), "{output:?}");
    assert!(!file.exists());
    Ok(())
}

/// The lock fails otherwise (its file a link, refused): an error as any
/// other, code 1; 75 says the lock held, and only that.
#[test]
fn nabzctl_75_seulement_pour_le_verrou() -> Result<()> {
    let folder = rabbit()?;
    let root = folder.path();
    std::fs::create_dir_all(root.join("run"))?;
    std::os::unix::fs::symlink(root.join("ailleurs"), root.join("run/nabz-upgrade.lock"))?;
    let output = nabzctl(root, &["backup", "-"]).output()?;
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty());
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(said.contains("nabz-upgrade.lock"), "{said}");
    assert!(!said.contains("a backup is running"), "{said}");
    Ok(())
}

/// An upgrade or a restoration running (the lock held): refused, nothing
/// written; what a killed backup left is removed by the next one.
#[test]
fn verrou_et_restes() -> Result<()> {
    let folder = rabbit()?;
    let root = folder.path();
    std::fs::create_dir_all(root.join("run"))?;
    let lock = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(root.join("run/nabz-upgrade.lock"))?;
    rustix::fs::flock(&lock, rustix::fs::FlockOperation::LockExclusive)?;
    let output = nabzctl(root, &["backup", "-"]).output()?;
    // EX_TEMPFAIL: the web interface tells it from a failure.
    assert_eq!(output.status.code(), Some(75), "{output:?}");
    assert!(output.stdout.is_empty());
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(said.contains("a backup is running"), "{said}");
    drop(lock);

    let left = root.join("var/backups/.nabzctl-tue");
    write(&left.join("pynab.sql"), "dump d'une sauvegarde tuée")?;
    let output = nabzctl(root, &["backup", "-"]).output()?;
    ensure!(output.status.success(), "backup -: {output:?}");
    assert!(!left.exists());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("left by an interrupted backup, removed")
    );
    Ok(())
}
