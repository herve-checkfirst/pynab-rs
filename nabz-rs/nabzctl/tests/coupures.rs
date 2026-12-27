//! Restorations cut as a power failure would cut them (nabzctl killed by
//! SIGKILL at a point named by NABZCTL_COUPURE), then `nabzctl recover`
//! or a new restoration; and the signals of a terminal or of a closed SSH
//! session. The binary runs on a rabbit in a test folder (NABZCTL_RACINE),
//! with the fake systemctl, psql and pg_dump of tests/faux: a PostgreSQL
//! with states, one folder per database.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use anyhow::{Context, Result, ensure};

const DUMP: &str = "--\n-- PostgreSQL database dump\n--\nCREATE TABLE public.t (i integer);\n";

/// A file of a written folder, and its content at the backup.
const TAGS: (&str, &str) = ("opt/nabz/donnees/nabtags/etat/tags.json", "{\"tags\": []}");
const USAGES: (&str, &str) = ("opt/nabz/donnees/nabchor/etat/usages.json", "{}");
const KEY: (&str, &str) = ("etc/pynab/secret_key", "cle-de-test");

/// The units of the rabbit: running, and started at boot.
const UNITS: [&str; 3] = ["nabd-rs.service", "nabz.service", "nabweb.socket"];

struct Rabbit {
    folder: tempfile::TempDir,
    archive: PathBuf,
}

fn fake(program: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/faux")
        .join(program)
        .display()
        .to_string()
}

fn write(path: &Path, text: &str) -> Result<()> {
    std::fs::create_dir_all(path.parent().context("no folder")?)?;
    std::fs::write(path, text)?;
    Ok(())
}

impl Rabbit {
    /// A rabbit, its backup, then changes.
    fn new() -> Result<Rabbit> {
        let folder = nabzctl::system::test_folder()?;
        let root = folder.path();
        write(&root.join("bases/pynab/contenu"), DUMP)?;
        write(&root.join("opt/nabz/VERSION"), "1.0.0\n")?;
        for (path, text) in [TAGS, USAGES, KEY] {
            write(&root.join(path), text)?;
        }
        for folder in ["actifs", "actives"] {
            std::fs::create_dir_all(root.join(folder))?;
            for unit in UNITS {
                std::fs::write(root.join(folder).join(unit), "")?;
            }
        }
        let archive = root.join("sauvegarde.tar.gz");
        let mut rabbit = Rabbit {
            folder,
            archive: archive.clone(),
        };
        let backup = rabbit.nabzctl(&["backup", &archive.display().to_string()], &[])?;
        ensure!(backup.status.success(), "backup: {backup:?}");
        rabbit.archive = archive;
        write(&rabbit.root().join(TAGS.0), "changé")?;
        write(&rabbit.root().join(KEY.0), "autre clé")?;
        write(&rabbit.root().join("bases/pynab/contenu"), "changée\n")?;
        Ok(rabbit)
    }

    fn root(&self) -> &Path {
        self.folder.path()
    }

    /// nabzctl on this rabbit, with the variables `extra` besides.
    fn nabzctl(&self, arguments: &[&str], extra: &[(&str, &str)]) -> Result<Output> {
        let root = self.root().display().to_string();
        let with_root = |program: &str| format!("{} {root}", fake(program));
        let mut command = Command::new(env!("CARGO_BIN_EXE_nabzctl"));
        command
            .args(arguments)
            .env("NABZCTL_RACINE", &root)
            .env("NABZCTL_SYSTEMCTL", with_root("systemctl"))
            .env("NABZCTL_PSQL", with_root("psql"))
            .env("NABZCTL_PSQL_OWNER", with_root("psql"))
            .env("NABZCTL_PG_DUMP", with_root("pg_dump"))
            .env("NABZCTL_MIGRATE", "true")
            .env_remove("NABZCTL_COUPURE");
        for (name, value) in extra {
            command.env(name, value);
        }
        Ok(command.output()?)
    }

    fn restore(&self, extra: &[(&str, &str)]) -> Result<Output> {
        self.nabzctl(
            &["restore", "--yes", &self.archive.display().to_string()],
            extra,
        )
    }

    /// Restored with a cut at `point`: nabzctl killed there.
    fn cut(&self, point: &str, extra: &[(&str, &str)]) -> Result<()> {
        let mut variables = vec![("NABZCTL_COUPURE", point)];
        variables.extend_from_slice(extra);
        let output = self.restore(&variables)?;
        ensure!(
            output.status.code().is_none(),
            "{point}: not killed: {output:?}"
        );
        Ok(())
    }

    fn read(&self, path: &str) -> Option<String> {
        std::fs::read_to_string(self.root().join(path)).ok()
    }

    fn base(&self, name: &str) -> Option<String> {
        self.read(&format!("bases/{name}/contenu"))
    }

    /// The comment of the witness on the database of nabz.
    fn witness(&self) -> bool {
        self.root().join("bases/pynab/commentaire").exists()
    }

    /// The file of the witness, root's.
    fn witness_file(&self) -> bool {
        self.root().join("var/lib/nabzctl/restoration").exists()
    }

    fn beside(&self) -> Vec<String> {
        let mut found = Vec::new();
        let mut folders = vec![self.root().to_path_buf()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.display().to_string().contains(".nabzctl-") {
                    found.push(path.display().to_string());
                }
                if path.is_dir() && !path.is_symlink() {
                    folders.push(path);
                }
            }
        }
        found
    }

    /// The rabbit as before the restoration: files, settings and database
    /// as changed, nothing beside, no witness, its services running.
    fn as_before(&self) {
        assert_eq!(self.read(TAGS.0).as_deref(), Some("changé"));
        assert_eq!(self.read(KEY.0).as_deref(), Some("autre clé"));
        assert_eq!(self.base("pynab").as_deref(), Some("changée\n"));
        assert_eq!(self.base("pynab_restore"), None);
        assert!(!self.witness());
        assert!(!self.witness_file());
        assert_eq!(self.beside(), Vec::<String>::new());
        self.running();
    }

    /// The rabbit restored: files, settings and database of the backup, the
    /// one replaced kept, nothing beside, no witness, its services running.
    fn restored(&self) {
        assert_eq!(self.read(TAGS.0).as_deref(), Some(TAGS.1));
        assert_eq!(self.read(USAGES.0).as_deref(), Some(USAGES.1));
        assert_eq!(self.read(KEY.0).as_deref(), Some(KEY.1));
        assert_eq!(self.base("pynab").as_deref(), Some(DUMP));
        assert_eq!(
            self.base("pynab_before_restore").as_deref(),
            Some("changée\n")
        );
        assert_eq!(self.base("pynab_restore"), None);
        assert_eq!(self.base("pynab_discarded"), None);
        assert!(!self.witness());
        assert!(!self.witness_file());
        assert_eq!(self.beside(), Vec::<String>::new());
        self.running();
    }

    fn running(&self) {
        for unit in UNITS {
            assert!(
                self.root().join("actifs").join(unit).exists(),
                "{unit} stopped"
            );
        }
    }

    fn recover(&self) -> Result<String> {
        let output = self.nabzctl(&["recover"], &[])?;
        ensure!(output.status.success(), "recover: {output:?}");
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

/// Cut once the databases are swapped, then restored again: the database
/// kept beside is the one before the first restoration, not the one of the
/// cut restoration; the services, left stopped by the cut, start again.
#[test]
fn coupure_apres_l_echange_puis_relance() -> Result<()> {
    let rabbit = Rabbit::new()?;
    rabbit.cut("apres-l-echange-des-bases", &[])?;
    assert!(rabbit.witness() && rabbit.witness_file());
    assert_eq!(rabbit.base("pynab").as_deref(), Some(DUMP));
    assert!(!rabbit.root().join("actifs/nabz.service").exists());
    let output = rabbit.restore(&[])?;
    assert!(output.status.success(), "{output:?}");
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(said.contains("interrupted after the swap"), "{said}");
    rabbit.restored();
    Ok(())
}

/// Cut between the swaps of two folders, before migrate, during the
/// undoing of a failed migrate: recover puts everything back as before.
#[test]
fn coupures_avant_la_fin_puis_reprise() -> Result<()> {
    for (point, extra) in [
        ("entre-deux-fichiers", &[][..]),
        ("avant-migrate", &[][..]),
        ("pendant-le-retour", &[("NABZCTL_MIGRATE", "false")][..]),
    ] {
        let rabbit = Rabbit::new()?;
        rabbit.cut(point, extra)?;
        assert!(rabbit.witness() && rabbit.witness_file(), "{point}");
        assert!(!rabbit.beside().is_empty(), "{point}");
        let said = rabbit.recover()?;
        assert!(said.contains("everything goes back"), "{point}: {said}");
        rabbit.as_before();
        assert_eq!(
            rabbit.base("pynab_before_restore"),
            None,
            "{point}: the database before the first restoration is pynab again"
        );
    }
    Ok(())
}

/// At boot, nothing interrupted (nabzctl-reprise.service, before nabd-rs):
/// recover runs psql once, not four times, and says so.
#[test]
fn reprise_sans_restauration_coupee_un_seul_psql() -> Result<()> {
    let rabbit = Rabbit::new()?;
    let log = rabbit.root().join("psql.log");
    std::fs::remove_file(&log)?;
    let said = rabbit.recover()?;
    assert!(said.contains("no interrupted restoration"), "{said}");
    let runs = std::fs::read_to_string(&log)?;
    // Each run of the fake psql ends its input with a line "--".
    assert_eq!(
        runs.lines().filter(|line| *line == "--").count(),
        1,
        "{runs}"
    );
    Ok(())
}

/// Cut once the file of the witness is written, before the swap: the
/// database in place is the good one; recover drops the one loaded beside
/// and removes the file, nothing goes back.
#[test]
fn coupure_avant_l_echange() -> Result<()> {
    let rabbit = Rabbit::new()?;
    rabbit.cut("avant-l-echange-des-bases", &[])?;
    assert!(rabbit.witness_file() && !rabbit.witness());
    assert_eq!(rabbit.base("pynab_restore").as_deref(), Some(DUMP));
    let said = rabbit.recover()?;
    assert!(!said.contains("goes back"), "{said}");
    assert!(said.contains("dropped pynab_restore"), "{said}");
    rabbit.as_before();
    Ok(())
}

/// Cut between the comment and the file of the witness, at the end: the
/// restoration is done; recover finishes it, never goes back.
#[test]
fn coupure_entre_les_deux_temoins() -> Result<()> {
    let rabbit = Rabbit::new()?;
    rabbit.cut("entre-les-deux-temoins", &[])?;
    assert!(rabbit.witness_file() && !rabbit.witness());
    assert!(!rabbit.beside().is_empty());
    let said = rabbit.recover()?;
    assert!(!said.contains("goes back"), "{said}");
    rabbit.restored();
    Ok(())
}

/// A comment of a restoration on the database in place, without the file
/// of the witness (the dump of a restoration could write it): recover
/// leaves everything, and a restoration goes on.
#[test]
fn commentaire_sans_fichier() -> Result<()> {
    let rabbit = Rabbit::new()?;
    write(
        &rabbit.root().join("bases/pynab/commentaire"),
        "nabzctl: restoration not finished 0123456789abcdef0123456789abcdef",
    )?;
    let said = rabbit.recover()?;
    assert!(said.contains("none is in progress"), "{said}");
    assert_eq!(rabbit.base("pynab").as_deref(), Some("changée\n"));
    let output = rabbit.restore(&[])?;
    assert!(output.status.success(), "{output:?}");
    rabbit.restored();
    Ok(())
}

/// With a database kept by a restoration before: cut after the swap,
/// recover gives it back its name; cut once the restoration is done,
/// before it is dropped, recover drops it.
#[test]
fn base_gardee_par_la_restauration_d_avant() -> Result<()> {
    let rabbit = Rabbit::new()?;
    let kept = rabbit.root().join("bases/pynab_before_restore/contenu");
    write(&kept, "gardée\n")?;
    rabbit.cut("apres-l-echange-des-bases", &[])?;
    assert_eq!(rabbit.base("pynab_discarded").as_deref(), Some("gardée\n"));
    rabbit.recover()?;
    rabbit.as_before();
    assert_eq!(
        rabbit.base("pynab_before_restore").as_deref(),
        Some("gardée\n")
    );
    assert_eq!(rabbit.base("pynab_discarded"), None);

    rabbit.cut("avant-le-rebut", &[])?;
    assert_eq!(rabbit.base("pynab_discarded").as_deref(), Some("gardée\n"));
    let said = rabbit.recover()?;
    assert!(said.contains("dropped pynab_discarded"), "{said}");
    rabbit.restored();
    assert_eq!(rabbit.base("pynab_discarded"), None);
    Ok(())
}

/// Cut while the old folders are removed, the restoration done: recover
/// finishes it.
#[test]
fn coupure_pendant_le_nettoyage() -> Result<()> {
    let rabbit = Rabbit::new()?;
    rabbit.cut("pendant-le-nettoyage", &[])?;
    assert!(!rabbit.witness());
    assert!(!rabbit.beside().is_empty());
    rabbit.recover()?;
    rabbit.restored();
    Ok(())
}

/// Ctrl+C (or a closed SSH session) while things are written beside: the
/// restoration stops cleanly, nothing changed, the services start again.
/// After the swap: it goes on to the end.
#[test]
fn signaux() -> Result<()> {
    let rabbit = Rabbit::new()?;
    let interrupting = rabbit.root().join("psql-interrompu");
    std::fs::write(
        &interrupting,
        format!("#!/bin/sh\nkill -INT $PPID\nexec {} \"$@\"\n", fake("psql")),
    )?;
    make_executable(&interrupting)?;
    let owner = format!("{} {}", interrupting.display(), rabbit.root().display());
    let output = rabbit.restore(&[("NABZCTL_PSQL_OWNER", &owner)])?;
    let error = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(error.contains("interrupted"), "{error}");
    assert!(error.contains("nothing was changed"), "{error}");
    rabbit.as_before();

    let hanging_up = rabbit.root().join("migrate-raccroche");
    std::fs::write(
        &hanging_up,
        "#!/bin/sh\nkill -TERM $PPID\nkill -HUP $PPID\nkill -INT $PPID\nexit 0\n",
    )?;
    make_executable(&hanging_up)?;
    let output = rabbit.restore(&[("NABZCTL_MIGRATE", &hanging_up.display().to_string())])?;
    assert!(output.status.success(), "{output:?}");
    rabbit.restored();
    Ok(())
}

/// psql and pg_dump run as another account without the environment of
/// root: PATH, the language, their PG* variables, nothing else.
#[test]
fn environnement_de_psql() -> Result<()> {
    let rabbit = Rabbit::new()?;
    let seen = rabbit.root().join("environnement");
    let spying = rabbit.root().join("psql-espion");
    std::fs::write(
        &spying,
        format!(
            "#!/bin/sh\nenv > {}\nexec {} \"$@\"\n",
            seen.display(),
            fake("psql")
        ),
    )?;
    make_executable(&spying)?;
    let owner = format!("{} {}", spying.display(), rabbit.root().display());
    let output = rabbit.restore(&[
        ("NABZCTL_PSQL_OWNER", &owner),
        ("SECRET_DE_ROOT", "ne pas transmettre"),
        ("LC_MESSAGES", "C"),
    ])?;
    assert!(output.status.success(), "{output:?}");
    let environment = std::fs::read_to_string(&seen)?;
    let names: Vec<&str> = environment
        .lines()
        .filter_map(|line| line.split_once('=').map(|(name, _)| name))
        .collect();
    assert!(names.contains(&"LC_MESSAGES"), "{names:?}");
    assert!(!names.contains(&"SECRET_DE_ROOT"), "{names:?}");
    assert!(!names.contains(&"NABZCTL_RACINE"), "{names:?}");
    assert!(!names.contains(&"HOME"), "{names:?}");
    for name in ["PATH", "PGHOST", "PGDATABASE", "PGUSER"] {
        assert!(names.contains(&name), "{name}: {names:?}");
    }
    Ok(())
}

fn make_executable(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    Ok(())
}
