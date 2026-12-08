//! What the administration commands act on: the paths of the rabbit, the
//! programs they run and the accounts they run them as, the owners of the
//! files they write, the free space.
//!
//! For the tests, as the scripts of the package do with RACINE and
//! SYSTEMCTL, variables replace them. They are read only in a dry run:
//! when `NABZCTL_RACINE` is set to another folder than `/`; on the rabbit
//! itself, every `NABZCTL_*` and `NABWEB_*` variable is ignored (a variable
//! left in the environment of root never changes what nabzctl runs).
//!
//!   NABZCTL_RACINE       prefix of every path (the RACINE of the scripts of
//!                        the package): a dry run; no root needed, and the
//!                        files written keep the user of the test
//!   NABZCTL_SYSTEMCTL    systemctl (a command and its first arguments,
//!                        separated by spaces)
//!   NABZCTL_JOURNALCTL   journalctl
//!   NABZCTL_PSQL         psql of the administrator of PostgreSQL
//!   NABZCTL_PSQL_OWNER   psql connected as the owner of the database
//!   NABZCTL_PG_DUMP      pg_dump connected as the owner of the database
//!   NABZCTL_MIGRATE      nabweb-rs migrate
//!   NABZCTL_COUPURE      a point where nabzctl kills itself, as a power
//!                        failure would ([`System::cut`])
//!   NABWEB_*             the settings of nabweb-rs (data directory, secret
//!                        key, password), as nabweb-rs reads them
//!
//! Every program runs in a session of its own ([`System::command`]),
//! without the terminal of nabzctl.

use std::io;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail, ensure};
use nabweb_settings::Settings;

/// The account that the programs connected to the database run as, on the
/// rabbit: mapped to the role `pynab` by `pg_ident.conf` (install.sh), or
/// let in by the `trust` of a rabbit installed with pynab. Never root:
/// what a restored dump makes psql do, it does as this account.
pub const DATABASE_ACCOUNT: &str = "nabweb";
/// The administrator of PostgreSQL.
pub const POSTGRES_ACCOUNT: &str = "postgres";

/// A user and a group, as numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Owner {
    pub uid: u32,
    pub gid: u32,
}

/// The programs run by the administration commands: each a program and its
/// first arguments.
#[derive(Debug, Clone)]
pub struct Programs {
    pub systemctl: Vec<String>,
    pub journalctl: Vec<String>,
    /// psql of the administrator; the database is given by `PGDATABASE`.
    pub psql: Vec<String>,
    /// psql of the owner of the database (`PGUSER`, `PGDATABASE`).
    pub psql_owner: Vec<String>,
    /// pg_dump of the owner of the database.
    pub pg_dump: Vec<String>,
    /// `nabweb-rs migrate`, run after a restoration.
    pub migrate: Vec<String>,
}

impl Default for Programs {
    fn default() -> Self {
        let words = |words: &[&str]| words.iter().map(|&word| word.to_owned()).collect();
        Programs {
            systemctl: words(&["systemctl"]),
            journalctl: words(&["journalctl"]),
            psql: words(&["psql"]),
            psql_owner: words(&["psql"]),
            pg_dump: words(&["pg_dump"]),
            migrate: words(&["/opt/nabz/bin/nabweb-rs", "migrate"]),
        }
    }
}

/// Where the administration commands act.
#[derive(Debug, Clone)]
pub struct System {
    /// Prefix of every path in a dry run; `None` on the rabbit.
    root: Option<PathBuf>,
    /// The settings of nabweb-rs (their paths without the prefix).
    pub settings: Settings,
    pub programs: Programs,
    /// Free bytes for a non-root user on the file system of a folder.
    pub free_space: fn(&Path) -> io::Result<u64>,
}

impl System {
    /// The rabbit, or, in a dry run (`NABZCTL_RACINE`), what the variables
    /// put in its place.
    pub fn from_env() -> Result<System> {
        System::from_vars(|name| std::env::var(name).ok())
    }

    /// [`System::from_env`] with the variables that `var` gives.
    fn from_vars(var: impl Fn(&str) -> Option<String>) -> Result<System> {
        let var = |name: &str| var(name).filter(|value| !value.is_empty());
        let Some(root) = var("NABZCTL_RACINE").map(PathBuf::from) else {
            return Ok(System::rabbit());
        };
        ensure!(
            root.is_absolute(),
            "NABZCTL_RACINE: an absolute folder, not {}",
            root.display()
        );
        if root.parent().is_none() {
            // `/`: the rabbit itself.
            return Ok(System::rabbit());
        }
        let mut system = System::dry_run(&root);
        system.settings = Settings::from_vars(var)?;
        let programs = &mut system.programs;
        for (name, program) in [
            ("NABZCTL_SYSTEMCTL", &mut programs.systemctl),
            ("NABZCTL_JOURNALCTL", &mut programs.journalctl),
            ("NABZCTL_PSQL", &mut programs.psql),
            ("NABZCTL_PSQL_OWNER", &mut programs.psql_owner),
            ("NABZCTL_PG_DUMP", &mut programs.pg_dump),
            ("NABZCTL_MIGRATE", &mut programs.migrate),
        ] {
            if let Some(value) = var(name) {
                *program = value.split_whitespace().map(str::to_owned).collect();
            }
        }
        Ok(system)
    }

    /// The rabbit: its paths, its programs, the settings of nabweb-rs by
    /// default.
    fn rabbit() -> System {
        System {
            root: None,
            settings: Settings::default(),
            programs: Programs::default(),
            free_space,
        }
    }

    /// A dry run under `root` (tests), with the default settings and
    /// programs.
    pub fn dry_run(root: &Path) -> System {
        System {
            root: Some(root.to_path_buf()),
            ..System::rabbit()
        }
    }

    /// A dry run: paths under a test folder, the user of the test for every
    /// owner and account, no root needed.
    pub fn is_dry_run(&self) -> bool {
        self.root.is_some()
    }

    /// The path of the rabbit `absolute` (under the prefix in a dry run).
    pub fn path(&self, absolute: impl AsRef<Path>) -> PathBuf {
        let absolute = absolute.as_ref();
        match &self.root {
            Some(root) => root.join(absolute.strip_prefix("/").unwrap_or(absolute)),
            None => absolute.to_path_buf(),
        }
    }

    /// The administration commands change the rabbit as root.
    pub fn require_root(&self) -> Result<()> {
        if !self.is_dry_run() && !rustix::process::geteuid().is_root() {
            bail!("run as root on the rabbit (sudo nabzctl …)");
        }
        Ok(())
    }

    /// The user that can change everything: root, or the user of a dry run.
    pub fn superuser(&self) -> u32 {
        if self.is_dry_run() {
            rustix::process::geteuid().as_raw()
        } else {
            0
        }
    }

    /// The uid of `user` and the gid of `group`; the user of the test in a
    /// dry run.
    pub fn owner(&self, user: &str, group: &str) -> Result<Owner> {
        if self.is_dry_run() {
            return Ok(Owner {
                uid: rustix::process::geteuid().as_raw(),
                gid: rustix::process::getegid().as_raw(),
            });
        }
        Ok(Owner {
            uid: account_id("/etc/passwd", user)?,
            gid: account_id("/etc/group", group)?,
        })
    }

    /// The account `name`: its user, and its group of the same name.
    pub fn account(&self, name: &str) -> Result<Owner> {
        self.owner(name, name)
    }

    /// A command of `argv` (a program and its first arguments), in a
    /// session of its own (`setsid`): without the terminal of nabzctl, it
    /// can neither read it nor push characters into it (TIOCSTI), nor get
    /// the Ctrl+C meant for nabzctl. In a root session of Dropbear, PATH
    /// lacks the sbin folders: added at the end, as the scripts of the
    /// package do, so that the commands of the tests found first keep their
    /// place. Standard input closed, unless the caller gives one.
    pub fn command(&self, argv: &[String]) -> Result<Command> {
        ensure!(!argv.is_empty(), "empty command");
        let mut command = self.program(&["setsid".to_owned()])?;
        command.args(argv).stdin(std::process::Stdio::null());
        Ok(command)
    }

    /// A command of `argv` in the session of nabzctl, PATH completed as by
    /// [`System::command`]: only for a program that takes the place of
    /// nabzctl (`exec`), and so its terminal.
    pub fn program(&self, argv: &[String]) -> Result<Command> {
        let (program, arguments) = argv.split_first().context("empty command")?;
        let mut command = Command::new(program);
        command.args(arguments).env("PATH", programs_path());
        Ok(command)
    }

    /// [`System::command`] as the account `account`, from `/` (the folder of
    /// root is closed to the other users), without the environment of
    /// root: only PATH and the language (`LANG`, `LANGUAGE`, `LC_*`); the
    /// caller adds the `PG*` it wants.
    pub fn command_as(&self, argv: &[String], account: Owner) -> Result<Command> {
        let mut command = self.command(argv)?;
        command.env_clear().env("PATH", programs_path());
        for (name, value) in std::env::vars_os() {
            let language = name.to_str().is_some_and(|name| {
                name == "LANG" || name == "LANGUAGE" || name.starts_with("LC_")
            });
            if language {
                command.env(name, value);
            }
        }
        command.uid(account.uid).gid(account.gid).current_dir("/");
        Ok(command)
    }

    /// In a dry run, kills nabzctl at `point` if `NABZCTL_COUPURE` names
    /// it, as a power failure would (SIGKILL: nothing is cleaned up); never
    /// on the rabbit.
    pub fn cut(&self, point: &str) {
        if self.is_dry_run() && std::env::var("NABZCTL_COUPURE").is_ok_and(|cut| cut == point) {
            let _ = rustix::process::kill_process(
                rustix::process::getpid(),
                rustix::process::Signal::KILL,
            );
        }
    }
}

/// The PATH of the programs run: that of nabzctl, the sbin folders at the
/// end (see [`System::command`]).
fn programs_path() -> String {
    let path = std::env::var("PATH").unwrap_or_default();
    format!("{path}:/usr/local/sbin:/usr/sbin:/sbin")
}

/// The id (third field) of `name` in /etc/passwd or /etc/group.
fn account_id(file: &str, name: &str) -> Result<u32> {
    let text = std::fs::read_to_string(file).with_context(|| format!("reading {file}"))?;
    id_in(&text, name).with_context(|| format!("{name} missing from {file}"))
}

fn id_in(text: &str, name: &str) -> Option<u32> {
    text.lines().find_map(|line| {
        let mut fields = line.split(':');
        (fields.next() == Some(name))
            .then(|| fields.nth(1)?.parse().ok())
            .flatten()
    })
}

/// The closest folder of `path` that exists: `path` itself, or one of its
/// parents (`/` at worst).
pub fn nearest(path: &Path) -> PathBuf {
    path.ancestors()
        .find(|path| path.exists())
        .unwrap_or(Path::new("/"))
        .to_path_buf()
}

/// Free bytes on the file system of `folder`, or of its closest existing
/// parent.
pub fn free_space(folder: &Path) -> io::Result<u64> {
    let stat = rustix::fs::statvfs(nearest(folder))?;
    Ok(stat.f_bavail.saturating_mul(stat.f_frsize))
}

/// `bytes` random bytes of the kernel (`/dev/urandom`), in hexadecimal.
pub fn random_hex(bytes: usize) -> Result<String> {
    let mut random = vec![0u8; bytes];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut source| io::Read::read_exact(&mut source, &mut random))
        .context("reading /dev/urandom")?;
    Ok(random.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Can root alone (the user of a dry run) change it? Owned by root, and
/// writable neither by its group nor by the others.
pub fn root_alone(system: &System, metadata: &std::fs::Metadata) -> bool {
    metadata.uid() == system.superuser() && metadata.mode() & 0o022 == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiants() {
        let passwd = "root:x:0:0:root:/root:/bin/sh\nnabweb:x:998:997::/nonexistent:/usr/sbin/nologin\nnab:x:5:5::/:/bin/sh\n";
        assert_eq!(id_in(passwd, "nabweb"), Some(998));
        assert_eq!(id_in(passwd, "root"), Some(0));
        assert_eq!(id_in(passwd, "nabz"), None);
        assert_eq!(id_in("nabz:x:abc:1::/:/bin/sh", "nabz"), None);
    }

    #[test]
    fn chemins() -> Result<()> {
        let system = System::dry_run(Path::new("/tmp/essai"));
        assert!(system.is_dry_run());
        assert_eq!(
            system.path("/etc/pynab/secret_key"),
            Path::new("/tmp/essai/etc/pynab/secret_key")
        );
        assert!(system.require_root().is_ok());
        let owner = system.owner("nabweb", "nabweb")?;
        assert_eq!(owner.uid, rustix::process::geteuid().as_raw());
        assert_eq!(system.superuser(), owner.uid);
        let rabbit = System::rabbit();
        assert!(!rabbit.is_dry_run());
        assert_eq!(rabbit.superuser(), 0);
        assert_eq!(
            rabbit.path("/etc/pynab/secret_key"),
            Path::new("/etc/pynab/secret_key")
        );
        Ok(())
    }

    /// Every program in a session of its own, the sbin folders in PATH.
    #[test]
    fn commandes() -> Result<()> {
        let system = System::dry_run(Path::new("/tmp/essai"));
        let command = system.command(&["psql".to_owned(), "-X".to_owned()])?;
        assert_eq!(command.get_program(), "setsid");
        let arguments: Vec<_> = command.get_args().collect();
        assert_eq!(arguments, ["psql", "-X"]);
        let path = command
            .get_envs()
            .find(|(name, _)| *name == "PATH")
            .and_then(|(_, value)| value)
            .map(|value| value.to_string_lossy().into_owned());
        assert!(path.is_some_and(|path| path.ends_with(":/usr/local/sbin:/usr/sbin:/sbin")));
        assert!(system.command(&[]).is_err());
        // The program leads a session of its own (session id = its pid).
        let output = system
            .command(&[
                "sh".to_owned(),
                "-c".to_owned(),
                "read -r _ _ _ _ _ s _ < /proc/$$/stat; [ \"$s\" = $$ ]".to_owned(),
            ])?
            .status()?;
        assert!(output.success());
        Ok(())
    }

    /// A program run as another account gets PATH and the language, never
    /// the rest of the environment of root (HOME, the variables of cargo
    /// here).
    #[test]
    fn environnement_d_un_autre_compte() -> Result<()> {
        let system = System::dry_run(Path::new("/tmp/essai"));
        let account = system.account("nabweb")?;
        let mut command = system.command_as(&["env".to_owned()], account)?;
        let output = command.env("PGUSER", "pynab").output()?;
        assert!(output.status.success());
        let text = String::from_utf8_lossy(&output.stdout);
        let names: Vec<&str> = text
            .lines()
            .filter_map(|line| line.split_once('=').map(|(name, _)| name))
            .collect();
        assert!(
            names.contains(&"PATH") && names.contains(&"PGUSER"),
            "{names:?}"
        );
        assert!(
            names
                .iter()
                .all(|name| ["PATH", "PGUSER", "LANG", "LANGUAGE"].contains(name)
                    || name.starts_with("LC_")),
            "{names:?}"
        );
        Ok(())
    }

    /// A program run as another account starts in `/`, not in the folder of
    /// nabzctl: in `/root`, closed to that account, psql said `could not
    /// change directory to "/root": Permission denied`.
    #[test]
    fn un_autre_compte_part_de_la_racine() -> Result<()> {
        let system = System::dry_run(Path::new("/tmp/essai"));
        let account = system.account("nabweb")?;
        let output = system
            .command_as(&["pwd".to_owned(), "-P".to_owned()], account)?
            .output()?;
        assert!(output.status.success());
        assert_eq!(String::from_utf8_lossy(&output.stdout), "/\n");
        assert_ne!(std::env::current_dir()?, Path::new("/"));
        Ok(())
    }

    /// The variables count in a dry run only: on the rabbit (no
    /// NABZCTL_RACINE, or `/`), never.
    #[test]
    fn variables_d_essai_seulement() -> Result<()> {
        let vars = |root: &'static str| {
            move |name: &str| {
                match name {
                    "NABZCTL_RACINE" => Some(root),
                    "NABZCTL_SYSTEMCTL" => Some("/bin/faux systemctl"),
                    "NABZCTL_PSQL" => Some("faux-psql"),
                    "NABWEB_SECRET_KEY_FILE" => Some("/ailleurs/cle"),
                    _ => None,
                }
                .map(str::to_owned)
            }
        };
        for root in ["", "/", "//"] {
            let system = System::from_vars(vars(root))?;
            assert!(!system.is_dry_run(), "{root:?}");
            assert_eq!(system.programs.systemctl, ["systemctl"]);
            assert_eq!(system.programs.psql, ["psql"]);
            assert_eq!(
                system.settings.secret_key_file,
                Path::new("/etc/pynab/secret_key")
            );
        }
        let system = System::from_vars(vars("/tmp/essai"))?;
        assert!(system.is_dry_run());
        assert_eq!(system.programs.systemctl, ["/bin/faux", "systemctl"]);
        assert_eq!(system.programs.psql, ["faux-psql"]);
        assert_eq!(system.settings.secret_key_file, Path::new("/ailleurs/cle"));
        assert!(System::from_vars(vars("essai")).is_err());
        Ok(())
    }

    #[test]
    fn hasard() -> Result<()> {
        let token = random_hex(16)?;
        assert_eq!(token.len(), 32);
        assert!(token.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(token, random_hex(16)?);
        Ok(())
    }

    #[test]
    fn place_libre() -> io::Result<()> {
        let folder = tempfile::tempdir()?;
        assert!(free_space(&folder.path().join("absent/encore"))? > 0);
        assert_eq!(nearest(&folder.path().join("absent/encore")), folder.path());
        Ok(())
    }
}
