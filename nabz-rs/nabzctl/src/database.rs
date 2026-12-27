//! The database of nabz in PostgreSQL ([`DATABASE`]): dumped by `pg_dump` (a
//! snapshot: consistent while the services run), restored beside it, then
//! swapped.
//!
//! The administrator of PostgreSQL only runs fixed statements of nabzctl
//! ([`query`]): it creates the database being restored ([`RESTORED`]), with
//! the encoding and locale of the database of nabz, owned by its role
//! ([`DATABASE_ROLE`]), renames and drops databases. The dump is played by
//! another psql, connected as that role (`session_user` is `pynab`: no
//! `SET ROLE` nor `SET SESSION AUTHORIZATION` leads anywhere else) and run
//! as the account [`DATABASE_ACCOUNT`], never root ([`load`]). Its input
//! starts with `\restrict` and a random key of nabzctl: psql then runs no
//! command of its own (`\!` runs a shell) until `\unrestrict` with that
//! key, which the dump cannot know.
//!
//! The dump is also filtered before psql reads it ([`filter`]), a
//! safeguard rather than a guarantee: the statements on a database
//! (`CREATE DATABASE`… of the dumps of pynab_cli's `backup_pynab_db`,
//! `pg_dump -C -c`), the `\connect` to pynab and the `\restrict` and
//! `\unrestrict` of pg_dump are dropped; any other command of psql, a
//! change of role or of session, `set_config` (but the `search_path` of
//! pg_dump), a statement on a role, the word `DATABASE` anywhere else, a
//! COPY other than from the standard input are refused, even in the body
//! of a function. The SQL of a dump is
//! still executed by the owner of the database: restore only backups you
//! trust.
//!
//! The dump runs as the owner of the databases of nabz: with dynamic SQL
//! (`EXECUTE 'ALTER DATA' || 'BASE …'`), out of reach of the filter, it can
//! change them, and their settings or those of its role. So the witness
//! of a restoration is no comment alone, which it could write, and what it
//! may have set is reset once it is loaded ([`reset_settings`]).
//!
//! The witness ([`Witness`]): a random token, written to a file of root
//! alone ([`WITNESS_FILE`]) and synced before the swap. The swap
//! ([`swap`]) is one transaction: the restored database gets the token in
//! its comment ([`WITNESS`] and the token), `pynab` becomes [`PREVIOUS`],
//! the restored one becomes `pynab`. Both stay until the files are in
//! place too ([`commit`]: the comment goes, then the file). Found together
//! by the next restoration or at boot, the file and the same token on
//! `pynab` mean the restoration was cut after the swap, and everything
//! goes back ([`roll_back`], `nabzctl recover`); the file alone, that it
//! was cut before the swap or once done; the comment alone, nothing (the
//! dump could have written it).

use std::io::{BufRead, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
pub use nabweb_settings::{DATABASE, DATABASE_ROLE};

use crate::archive::shown;
use crate::files;
use crate::system::{self, DATABASE_ACCOUNT, POSTGRES_ACCOUNT, System};

/// The database being restored.
pub const RESTORED: &str = "pynab_restore";
/// The database replaced by the last restoration.
pub const PREVIOUS: &str = "pynab_before_restore";
/// The one replaced by the restoration before, until this one is done
/// ([`drop_discarded`]): back as [`PREVIOUS`] if it goes back.
pub const DISCARDED: &str = "pynab_discarded";
/// The comment of a database swapped in by a restoration not finished,
/// before its token.
pub const WITNESS: &str = "nabzctl: restoration not finished";
/// The file of the witness of a restoration in progress (root's alone).
pub const WITNESS_FILE: &str = "/var/lib/nabzctl/restoration";
/// The bytes of a token, random (32 hexadecimal digits).
const TOKEN_BYTES: usize = 16;
/// The longest line of a dump outside of the data of a COPY.
const MAX_LINE: usize = 8 << 20;
/// The longest statement (its lines) of a dump.
const MAX_STATEMENT: usize = 16 << 20;

/// The environment of the programs that connect to `database`.
fn connecting(command: &mut Command, database: &str) {
    command
        .env("PGHOST", nabweb_settings::DATABASE_SOCKET)
        .env("PGDATABASE", database)
        .env_remove("PGUSER");
}

/// The same, as the owner of the database.
fn connecting_as_owner(command: &mut Command, database: &str) {
    connecting(command, database);
    command.env("PGUSER", DATABASE_ROLE);
}

/// What a program printed on its error output, read while it runs (it
/// would block once the pipe is full); the end of it, at most 4 KiB.
fn errors_of(child: &mut Child) -> std::thread::JoinHandle<String> {
    let stderr = child.stderr.take();
    std::thread::spawn(move || {
        let Some(mut stderr) = stderr else {
            return String::new();
        };
        let mut text = Vec::new();
        let _ = (&mut stderr).take(64 << 10).read_to_end(&mut text);
        let _ = std::io::copy(&mut stderr, &mut std::io::sink());
        let text = String::from_utf8_lossy(&text);
        let lines: Vec<&str> = text.lines().rev().take(5).collect();
        lines
            .into_iter()
            .rev()
            .map(|line| shown(line).trim_matches('"').to_owned())
            .collect::<Vec<_>>()
            .join(" / ")
    })
}

/// `pg_dump` of the database of nabz into `output`: plain SQL, without
/// owners nor privileges, without the comings and goings of Welcome home
/// ([`without_presence`]), and without the rows of [`NOT_KEPT`]; run as [`DATABASE_ACCOUNT`], connected
/// as the owner of the database. `interrupted` set meanwhile (a signal,
/// [`system::catch_signals`]): pg_dump is stopped ([`stop`]), and the dump
/// fails.
pub fn dump(system: &System, output: std::fs::File, interrupted: &AtomicBool) -> Result<()> {
    let account = system.account(DATABASE_ACCOUNT)?;
    let mut command = system.command_as(&system.programs.pg_dump, account)?;
    connecting_as_owner(&mut command, DATABASE);
    let mut child = command
        .args(["--no-owner", "--no-privileges"])
        .arg(format!("--exclude-table-data={NOT_KEPT}"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("running pg_dump")?;
    let errors = errors_of(&mut child);
    let stdout = child.stdout.take().context("pg_dump without output")?;
    // Copied by a thread: this one watches the flag meanwhile, pg_dump
    // possibly silent for long.
    let (written, status) = std::thread::scope(|scope| {
        let copying = scope.spawn(move || {
            let mut output = std::io::BufWriter::new(output);
            without_presence(std::io::BufReader::new(stdout), &mut output)
                .and_then(|()| output.flush().map_err(Into::into))
        });
        let status = wait_unless_interrupted(&mut child, interrupted);
        // pg_dump ended or stopped: its output closed, the copy ends.
        let written = copying
            .join()
            .unwrap_or_else(|_| Err(anyhow::anyhow!("the copy of the dump panicked")));
        (written, status)
    });
    let errors = errors.join().unwrap_or_default();
    let status = status?;
    ensure!(status.success(), "pg_dump failed ({status}): {errors}");
    written.context("writing the dump")?;
    Ok(())
}

/// How often [`wait_unless_interrupted`] looks at its child and the flag.
const WATCH: Duration = Duration::from_millis(50);
/// How long [`stop`] gives a child after SIGTERM, before SIGKILL.
const STOP_GRACE: Duration = Duration::from_secs(5);

/// The end of `child`; or, `interrupted` set first, `child` stopped and an
/// error.
fn wait_unless_interrupted(child: &mut Child, interrupted: &AtomicBool) -> Result<ExitStatus> {
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if interrupted.load(Ordering::SeqCst) {
            stop(child);
            bail!("interrupted");
        }
        std::thread::sleep(WATCH);
    }
}

/// SIGTERM to `child` (not reaped yet: its pid is still its own), SIGKILL
/// if it is still there after [`STOP_GRACE`]; then reaped.
fn stop(child: &mut Child) {
    let pid = i32::try_from(child.id())
        .ok()
        .and_then(rustix::process::Pid::from_raw);
    if let Some(pid) = pid {
        let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
    }
    let deadline = Instant::now() + STOP_GRACE;
    while Instant::now() < deadline {
        if let Ok(Some(_)) = child.try_wait() {
            return;
        }
        std::thread::sleep(WATCH);
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// The table whose rows a backup does not keep (its schema stays): the
/// history of the room (nabz 1.12), a measure a minute for 8 days, which
/// would double the archive and is worth nothing restored.
pub const NOT_KEPT: &str = "public.nabd_climate_reading";

/// The table of the phones of Welcome home, as pg_dump copies it.
const PRESENCE_COPY: &[u8] = b"COPY public.nabpresenced_phone (";

/// Copies a plain dump from `input` to `output`, the rows of the phones of
/// Welcome home without their state nor its times: `state`
/// unknown, `state_at` and `last_seen` empty (nabpresence::status). Their
/// first name, address and greeting stay: they are settings. A backup thus
/// never keeps when someone came or went.
pub fn without_presence(mut input: impl BufRead, output: &mut impl Write) -> Result<()> {
    let mut line = Vec::new();
    // In the rows of the table: the columns to empty, and their values.
    let mut emptied: Option<Vec<(usize, &[u8])>> = None;
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        if let Some(columns) = &emptied {
            if line == b"\\.\n" {
                emptied = None;
            } else {
                let body = line.strip_suffix(b"\n").unwrap_or(&line);
                let mut fields: Vec<&[u8]> = body.split(|byte| *byte == b'\t').collect();
                for (index, value) in columns {
                    if let Some(field) = fields.get_mut(*index) {
                        *field = value;
                    }
                }
                output.write_all(&fields.join(&b'\t'))?;
                output.write_all(b"\n")?;
                continue;
            }
        } else if let Some(rest) = line.strip_prefix(PRESENCE_COPY) {
            let names = rest.split(|byte| *byte == b')').next().unwrap_or_default();
            let columns = names
                .split(|byte| *byte == b',')
                .enumerate()
                .filter_map(|(index, name)| {
                    let value: &[u8] = match name.trim_ascii() {
                        b"state" => b"unknown",
                        b"state_at" | b"last_seen" => b"\\N",
                        _ => return None,
                    };
                    Some((index, value))
                })
                .collect();
            emptied = Some(columns);
        }
        output.write_all(&line)?;
    }
}

/// psql of the administrator on `database`, `sql` (statements of nabzctl
/// only) on its standard input; returns what it printed (rows: `-t -A`,
/// `|` between the columns).
pub fn query(system: &System, database: &str, sql: &str) -> Result<String> {
    let account = system.account(POSTGRES_ACCOUNT)?;
    let mut command = system.command_as(&system.programs.psql, account)?;
    connecting(&mut command, database);
    let mut child = command
        .args(["-X", "-q", "-t", "-A", "-v", "ON_ERROR_STOP=1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("running psql")?;
    let mut input = child.stdin.take().context("psql without input")?;
    let written = input.write_all(sql.as_bytes());
    drop(input);
    let output = child.wait_with_output()?;
    let errors = String::from_utf8_lossy(&output.stderr);
    ensure!(
        output.status.success(),
        "psql failed ({}) on: {sql} ({})",
        output.status,
        errors.trim()
    );
    written.context("writing to psql")?;
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// The size of the database of nabz on the disk, in bytes: more than its
/// dump in SQL (indexes, free space of the tables).
pub fn size(system: &System) -> Result<u64> {
    let text = query(
        system,
        DATABASE,
        "SELECT pg_database_size(current_database());",
    )?;
    text.trim()
        .parse()
        .with_context(|| format!("size of the database: {text:?}"))
}

/// `sql` on the table of the phones of Welcome home, if the
/// database has it (a version before it has not), in one line.
fn on_presence(sql: &str) -> String {
    format!(
        "DO $$ BEGIN IF to_regclass('public.nabpresenced_phone') IS NOT NULL THEN {sql}; \
         END IF; END $$;"
    )
}

/// After a restoration: no state of Welcome home is restored (they
/// were true when the backup was made, not now).
pub fn forget_presence(system: &System) -> Result<()> {
    query(system, DATABASE, &on_presence(nabpresence::status::FORGET)).map(drop)
}

/// A SQL string literal.
fn literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

pub fn exists(system: &System, name: &str) -> Result<bool> {
    let sql = format!(
        "SELECT 1 FROM pg_database WHERE datname = {};\n",
        literal(name)
    );
    Ok(query(system, "postgres", &sql)? == "1")
}

/// What `nabzctl recover` looks at first, at each boot: the comment of the
/// database of nabz, and whether [`RESTORED`] and [`DISCARDED`] are there.
#[derive(Debug, PartialEq, Eq)]
pub struct Databases {
    pub comment: String,
    pub restored: bool,
    pub discarded: bool,
}

/// [`Databases`] in one psql, not three: psql of Debian is a wrapper in
/// Perl, seconds on a Pi Zero W, and nabd-rs waits for `nabzctl recover`.
/// One row per statement; the comment last (it may have several lines).
pub fn databases(system: &System) -> Result<Databases> {
    let count = |name: &str| {
        format!(
            "SELECT count(*) FROM pg_database WHERE datname = {};\n",
            literal(name)
        )
    };
    let sql = format!(
        "{}{}SELECT shobj_description(oid, 'pg_database') FROM pg_database WHERE datname = {};\n",
        count(RESTORED),
        count(DISCARDED),
        literal(DATABASE)
    );
    parse_databases(&query(system, "postgres", &sql)?)
}

fn parse_databases(text: &str) -> Result<Databases> {
    let mut lines = text.splitn(3, '\n');
    let mut flag = |name: &str| match lines.next() {
        Some("0") => Ok(false),
        Some("1") => Ok(true),
        other => anyhow::bail!("psql: {name} counted {other:?}"),
    };
    let restored = flag(RESTORED)?;
    let discarded = flag(DISCARDED)?;
    Ok(Databases {
        comment: lines.next().unwrap_or_default().trim().to_owned(),
        restored,
        discarded,
    })
}

/// The connections to the database of nabz, as `user (program)`.
pub fn connections(system: &System) -> Result<Vec<String>> {
    let sql = format!(
        "SELECT usename || ' (' || coalesce(application_name, '') || ')' FROM pg_stat_activity WHERE datname = {};\n",
        literal(DATABASE)
    );
    Ok(query(system, "postgres", &sql)?
        .lines()
        .map(str::to_owned)
        .filter(|line| !line.is_empty())
        .collect())
}

/// The comment of the database of nabz (empty without one).
fn comment(system: &System) -> Result<String> {
    let sql = format!(
        "SELECT shobj_description(oid, 'pg_database') FROM pg_database WHERE datname = {};\n",
        literal(DATABASE)
    );
    query(system, "postgres", &sql)
}

/// The witness of a restoration in progress: its token, in [`WITNESS_FILE`]
/// and, from the swap on, in the comment of the database of nabz.
#[derive(Debug)]
pub struct Witness {
    token: String,
}

impl Witness {
    fn path(system: &System) -> PathBuf {
        system.path(WITNESS_FILE)
    }

    /// A new witness, its file written and synced with its folder (before
    /// the swap); refused if one is already there (a restoration not
    /// finished: `nabzctl recover` first).
    pub fn write(system: &System) -> Result<Witness> {
        let path = Witness::path(system);
        files::check_parents(system, &system.path("/"), &path, true)?;
        let token = system::random_hex(TOKEN_BYTES)?;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
            .open(&path)
            .with_context(|| {
                format!(
                    "creating {} (a restoration not finished? nabzctl recover first)",
                    path.display()
                )
            })?;
        writeln!(file, "{token}")?;
        file.sync_all()?;
        let folder = path.parent().context("witness without folder")?;
        files::sync_folder(folder)?;
        // The folder itself, if it was just created.
        files::sync_folder(folder.parent().context("witness without folder")?)?;
        Ok(Witness { token })
    }

    /// The witness of a restoration in progress, if its file is there: a
    /// file of root alone, in folders of root alone, holding a token.
    pub fn read(system: &System) -> Result<Option<Witness>> {
        let path = Witness::path(system);
        let folder = path.parent().context("witness without folder")?;
        if std::fs::symlink_metadata(folder).is_err() {
            return Ok(None);
        }
        files::check_parents(system, &system.path("/"), &path, false)?;
        let Some((mut file, _)) = files::open_setting(&path)? else {
            return Ok(None);
        };
        ensure!(
            system::root_alone(system, &file.metadata()?),
            "{}: not a file of root alone, refused",
            path.display()
        );
        let mut text = String::new();
        (&mut file).take(256).read_to_string(&mut text)?;
        let token = text.trim();
        ensure!(
            token.len() == 2 * TOKEN_BYTES && token.bytes().all(|b| b.is_ascii_hexdigit()),
            "{}: not a witness of nabzctl, refused",
            path.display()
        );
        Ok(Some(Witness {
            token: token.to_owned(),
        }))
    }

    /// The comment that the swap gives to the restored database.
    fn comment(&self) -> String {
        format!("{WITNESS} {}", self.token)
    }

    /// Does the database of nabz carry this witness: was it swapped in by
    /// this restoration, not finished?
    pub fn on_database(&self, system: &System) -> Result<bool> {
        Ok(self.carried_by(&comment(system)?))
    }

    /// Is `comment`, that of the database of nabz, this witness?
    pub fn carried_by(&self, comment: &str) -> bool {
        comment == self.comment()
    }

    /// Its file removed, the folder synced.
    pub fn remove(self, system: &System) -> Result<()> {
        let path = Witness::path(system);
        files::remove(&path)?;
        files::sync_folder(path.parent().context("witness without folder")?)
    }
}

/// Drops [`RESTORED`] if it exists (left by a restoration that failed or
/// was cut).
pub fn drop_restored(system: &System) -> Result<()> {
    query(
        system,
        "postgres",
        &format!("DROP DATABASE IF EXISTS {RESTORED};\n"),
    )?;
    Ok(())
}

/// Creates [`RESTORED`], empty, with the encoding and locale of the
/// database of nabz (C and UTF-8 without it, as install.sh), owned by
/// [`DATABASE_ROLE`].
pub fn create_restored(system: &System) -> Result<()> {
    drop_restored(system)?;
    let locale = query(
        system,
        "postgres",
        &format!(
            "SELECT pg_encoding_to_char(encoding) || '|' || datcollate || '|' || datctype FROM pg_database WHERE datname = {};\n",
            literal(DATABASE)
        ),
    )?;
    let (encoding, collate, ctype) = match locale.split('|').collect::<Vec<_>>()[..] {
        [encoding, collate, ctype] => (encoding, collate, ctype),
        _ => ("UTF8", "C", "C"),
    };
    query(
        system,
        "postgres",
        &format!(
            "CREATE DATABASE {RESTORED} OWNER {DATABASE_ROLE} TEMPLATE template0 ENCODING {} LC_COLLATE {} LC_CTYPE {};\n",
            literal(encoding),
            literal(collate),
            literal(ctype)
        ),
    )?;
    Ok(())
}

/// Plays `dump` into [`RESTORED`] (see the module): psql as
/// [`DATABASE_ACCOUNT`], connected as [`DATABASE_ROLE`], restricted, the
/// dump filtered. An error of psql comes first, before the refusal of the
/// filter or a pipe closed by psql.
pub fn load(system: &System, dump: &mut dyn Read) -> Result<()> {
    let account = system.account(DATABASE_ACCOUNT)?;
    let mut command = system.command_as(&system.programs.psql_owner, account)?;
    connecting_as_owner(&mut command, RESTORED);
    let mut child = command
        .args(["-X", "-q", "-v", "ON_ERROR_STOP=1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .context("running psql")?;
    let errors = errors_of(&mut child);
    let input = child.stdin.take().context("psql without input")?;
    let mut input = std::io::BufWriter::new(input);
    let key = system::random_hex(TOKEN_BYTES)?;
    let written = writeln!(input, "\\restrict {key}")
        .map_err(anyhow::Error::from)
        .and_then(|()| filter(std::io::BufReader::new(dump), &mut input))
        .and_then(|()| Ok(input.flush()?));
    drop(input);
    let status = child.wait()?;
    let errors = errors.join().unwrap_or_default();
    if errors.contains("authentication failed") {
        bail!(
            "{errors}: {DATABASE_ACCOUNT} must connect to {RESTORED} as {DATABASE_ROLE} (pg_hba.conf: local {DATABASE},{RESTORED} {DATABASE_ROLE} peer map=nabz, as install.sh writes it)"
        );
    }
    ensure!(
        status.success(),
        "the dump was refused by PostgreSQL (psql: {status}): {errors}"
    );
    written
}

/// The restored database in place of that of nabz, in one transaction,
/// with the token of `witness` in its comment; the latter kept as
/// [`PREVIOUS`], the one kept before as [`DISCARDED`]: nothing is dropped
/// (`DROP DATABASE` is no part of a transaction), a refused swap changes
/// nothing. `witness` is written first ([`Witness::write`]): it refuses
/// while the file of another restoration is there, whose previous
/// database is then the only good one.
pub fn swap(system: &System, witness: &Witness) -> Result<()> {
    let discarded = if exists(system, PREVIOUS)? {
        format!("ALTER DATABASE {PREVIOUS} RENAME TO {DISCARDED};\n")
    } else {
        String::new()
    };
    let previous = if exists(system, DATABASE)? {
        format!("ALTER DATABASE {DATABASE} RENAME TO {PREVIOUS};\n")
    } else {
        String::new()
    };
    query(
        system,
        "postgres",
        &format!(
            "BEGIN;\nCOMMENT ON DATABASE {RESTORED} IS {};\n{discarded}{previous}ALTER DATABASE {RESTORED} RENAME TO {DATABASE};\nCOMMIT;\n",
            literal(&witness.comment())
        ),
    )?;
    Ok(())
}

/// Drops [`DISCARDED`] if it exists: once a restoration is done, or left
/// by one cut after it was done.
pub fn drop_discarded(system: &System) -> Result<()> {
    query(
        system,
        "postgres",
        &format!("DROP DATABASE IF EXISTS {DISCARDED};\n"),
    )?;
    Ok(())
}

/// The restoration is finished: the witness goes, its comment then its
/// file. Connected to `postgres`: the database of nabz could refuse to be
/// written (`default_transaction_read_only`).
pub fn commit(system: &System, witness: Witness) -> Result<()> {
    query(
        system,
        "postgres",
        &format!("COMMENT ON DATABASE {DATABASE} IS NULL;\n"),
    )?;
    system.cut("entre-les-deux-temoins");
    witness.remove(system)
}

/// Back to the databases before [`swap`]: the restored one dropped (with
/// the comment of `witness`), [`PREVIOUS`] the database of nabz again,
/// [`DISCARDED`] [`PREVIOUS`] again. Refused unless the database of nabz carries
/// `witness`: it is then the one swapped in by this restoration. The file
/// of `witness` stays: removed by the caller.
pub fn roll_back(system: &System, witness: &Witness) -> Result<()> {
    ensure!(
        witness.on_database(system)?,
        "{DATABASE} does not carry the witness of this restoration: not rolled back"
    );
    let previous = if exists(system, PREVIOUS)? {
        format!("ALTER DATABASE {PREVIOUS} RENAME TO {DATABASE};\n")
    } else {
        String::new()
    };
    let discarded = if exists(system, DISCARDED)? {
        format!("ALTER DATABASE {DISCARDED} RENAME TO {PREVIOUS};\n")
    } else {
        String::new()
    };
    query(
        system,
        "postgres",
        &format!(
            "BEGIN;\nALTER DATABASE {DATABASE} RENAME TO {RESTORED};\n{previous}{discarded}COMMIT;\n"
        ),
    )?;
    drop_restored(system)
}

/// What a dump may have set with dynamic SQL on the databases of nabz
/// (`pynab`, the restored one, the previous one) and on its role, reset:
/// the settings of each database and of the role in it, the connections
/// allowed, the settings of the role. A dump of pg_dump sets none of them
/// (its `ALTER DATABASE` are dropped by the filter, the settings of a role
/// are never dumped), nor does the installation of nabz or of pynab: a
/// restoration resets them all once the dump is loaded, or failed to.
pub fn reset_settings(system: &System) -> Result<()> {
    let mut sql = String::new();
    for name in [DATABASE, RESTORED, PREVIOUS] {
        if exists(system, name)? {
            sql.push_str(&format!(
                "ALTER DATABASE {name} RESET ALL;\nALTER DATABASE {name} WITH ALLOW_CONNECTIONS true CONNECTION LIMIT -1;\nALTER ROLE {DATABASE_ROLE} IN DATABASE {name} RESET ALL;\n"
            ));
        }
    }
    sql.push_str(&format!("ALTER ROLE {DATABASE_ROLE} RESET ALL;\n"));
    query(system, "postgres", &sql)?;
    Ok(())
}

/// Where the lexer of psql is, between two bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Lexer {
    Normal,
    /// In a string `'…'`; `escapes`: an `E'…'` string, where `\'` is a
    /// quote.
    Quote {
        escapes: bool,
    },
    /// In a quoted identifier `"…"`.
    Identifier,
    /// In a string `$tag$…$tag$`.
    Dollar(Vec<u8>),
    /// In comments `/* … */`, nested.
    Comment(u32),
}

/// What is done with a statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Keep,
    /// A statement on a database: not played.
    Drop,
    /// `COPY … FROM stdin`: its data follows.
    Copy,
}

fn is_identifier(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80
}

/// Does a token of psql start right after `before`? Not in the middle of
/// an identifier (`a$b`, `xE'`), where `$` and `E` go on with it; yes
/// after a number (`1$$`, `1E'…'`, `1e5$$`) or a parameter (`$1$$`), as
/// the lexer of psql reads them. Its other subtleties (`1e$$`, an
/// identifier for psql 13, is one here too) are not followed further:
/// `\restrict` keeps psql from running a command of its own wherever the
/// filter would see the end of a string.
fn starts_token(before: &[u8]) -> bool {
    let start = before
        .iter()
        .rposition(|&b| !(is_identifier(b) || b == b'$'))
        .map_or(0, |i| i + 1);
    let run = &before[start..];
    let digits = |part: &[u8]| part.iter().all(u8::is_ascii_digit);
    let number = match run.iter().position(|&b| b == b'e' || b == b'E') {
        Some(e) => e > 0 && e + 1 < run.len() && digits(&run[..e]) && digits(&run[e + 1..]),
        None => digits(run.strip_prefix(b"$").unwrap_or(run)),
    };
    run.is_empty() || number
}

/// The length of a dollar quote `$tag$` at the start of `text`, if one is
/// there.
fn dollar_quote(text: &[u8]) -> Option<usize> {
    let rest = text.strip_prefix(b"$")?;
    let tag = rest.iter().take_while(|&&b| is_identifier(b)).count();
    if tag > 0 && rest[0].is_ascii_digit() {
        return None;
    }
    (rest.get(tag) == Some(&b'$')).then_some(tag + 2)
}

/// The words of a statement: letters, digits and `_`, in capitals; the
/// comments of the bodies of functions dropped too.
fn words(statement: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(statement);
    let mut flat = String::with_capacity(text.len());
    let mut rest = text.as_ref();
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("/*") {
            rest = after.split_once("*/").map_or("", |(_, after)| after);
            flat.push(' ');
        } else if let Some(after) = rest.strip_prefix("--") {
            rest = after.split_once('\n').map_or("", |(_, after)| after);
            flat.push(' ');
        } else {
            let mut chars = rest.chars();
            if let Some(c) = chars.next() {
                flat.push(if c.is_ascii_alphanumeric() || c == '_' {
                    c
                } else {
                    ' '
                });
            }
            rest = chars.as_str();
        }
    }
    flat.split_whitespace().map(str::to_owned).collect()
}

/// What is done with a statement, from its text (see [`words`]); an error
/// for a refused one.
fn judge(statement: &[u8]) -> Result<Verdict> {
    // The search_path of pg_dump, the only set_config allowed.
    let text = String::from_utf8_lossy(statement).replace(
        "PG_CATALOG.SET_CONFIG('SEARCH_PATH', '', FALSE)",
        "PG_CATALOG.SEARCH_PATH_OF_PG_DUMP",
    );
    let words = words(text.as_bytes());
    let starts = |start: &[&str]| words.len() >= start.len() && words[..start.len()] == *start;
    if starts(&["CREATE", "DATABASE"])
        || starts(&["DROP", "DATABASE"])
        || starts(&["ALTER", "DATABASE"])
        || starts(&["COMMENT", "ON", "DATABASE"])
    {
        return Ok(Verdict::Drop);
    }
    if words == ["SET", "STANDARD_CONFORMING_STRINGS", "ON"] {
        return Ok(Verdict::Keep);
    }
    const REFUSED: [&[&str]; 18] = [
        &["SET", "ROLE"],
        &["RESET", "ROLE"],
        &["LOCAL", "ROLE"],
        &["SESSION", "ROLE"],
        &["SESSION", "AUTHORIZATION"],
        &["RESET", "ALL"],
        &["SET_CONFIG"],
        &["STANDARD_CONFORMING_STRINGS"],
        // Any other statement on a database (`ALTER DATABASE` in the body
        // of a function…); dynamic SQL still builds the word from pieces:
        // a safeguard, the witness and the reset of the settings protect.
        &["DATABASE"],
        &["ALTER", "ROLE"],
        &["ALTER", "USER"],
        &["ALTER", "GROUP"],
        &["CREATE", "ROLE"],
        &["CREATE", "USER"],
        &["CREATE", "GROUP"],
        &["DROP", "ROLE"],
        &["DROP", "USER"],
        &["DROP", "GROUP"],
    ];
    if let Some(found) = REFUSED.iter().find(|refused| {
        words
            .windows(refused.len())
            .any(|window| window == **refused)
    }) {
        bail!("{} refused", found.join(" "));
    }
    if starts(&["COPY"]) {
        let from_stdin = words.ends_with(&["FROM".to_owned(), "STDIN".to_owned()])
            && !words.iter().any(|word| word == "PROGRAM");
        ensure!(from_stdin, "COPY other than \"COPY … FROM stdin\" refused");
        return Ok(Verdict::Copy);
    }
    Ok(Verdict::Keep)
}

/// Copies a plain SQL dump of pg_dump to `output`, without what would act
/// outside of the database it is played into (see the module); an error
/// names the line refused. The lines are read at most [`MAX_LINE`] bytes
/// long, the data of a COPY as they come, whatever their length.
pub fn filter(mut input: impl BufRead, mut output: impl Write) -> Result<()> {
    let mut lexer = Lexer::Normal;
    // The lines since the last end of statement at the end of a line, the
    // verdicts of the statements ended in them, and the statement being
    // read (in capitals, comments and blanks as one space).
    let mut pending: Vec<u8> = Vec::new();
    let mut verdicts: Vec<Verdict> = Vec::new();
    let mut statement: Vec<u8> = Vec::new();
    let mut restrict_key: Option<Vec<u8>> = None;
    let mut line = Vec::new();
    let mut number = 0usize;
    loop {
        line.clear();
        let read = (&mut input)
            .take(MAX_LINE as u64 + 1)
            .read_until(b'\n', &mut line)
            .context("reading the dump")?;
        if read == 0 {
            break;
        }
        number += 1;
        ensure!(
            line.len() <= MAX_LINE || line.ends_with(b"\n"),
            "line {number}: longer than {MAX_LINE} bytes"
        );
        let text = line.strip_suffix(b"\n").unwrap_or(&line);
        let at_boundary = lexer == Lexer::Normal && pending.is_empty();
        let trimmed = text.trim_ascii();
        // An error names the line and shows it.
        let refused = |error: anyhow::Error| {
            anyhow::anyhow!(
                "line {number}: {error:#}: {}",
                shown(&String::from_utf8_lossy(trimmed))
            )
        };
        if at_boundary && trimmed.starts_with(b"\\") {
            meta(trimmed, &mut restrict_key).map_err(refused)?;
            continue;
        }
        let mut copy = false;
        let mut index = 0;
        while index < text.len() {
            let byte = text[index];
            let next = text.get(index + 1).copied();
            let previous = index.checked_sub(1).map(|i| text[i]);
            index += 1;
            match &mut lexer {
                Lexer::Normal => {
                    if copy && !byte.is_ascii_whitespace() {
                        return Err(refused(anyhow::anyhow!(
                            "something after \"COPY … FROM stdin;\""
                        )));
                    }
                    match byte {
                        b'-' if next == Some(b'-') => break,
                        b'/' if next == Some(b'*') => {
                            lexer = Lexer::Comment(1);
                            index += 1;
                            statement.push(b' ');
                        }
                        b'\'' => {
                            let escapes = matches!(previous, Some(b'E' | b'e'))
                                && starts_token(&text[..index - 2]);
                            lexer = Lexer::Quote { escapes };
                            statement.push(byte);
                        }
                        b'"' => {
                            lexer = Lexer::Identifier;
                            statement.push(byte);
                        }
                        b'$' if starts_token(&text[..index - 1]) => {
                            match dollar_quote(&text[index - 1..]) {
                                Some(length) => {
                                    lexer =
                                        Lexer::Dollar(text[index - 1..index - 1 + length].to_vec());
                                    index += length - 1;
                                    statement.push(b'\'');
                                }
                                None => statement.push(byte),
                            }
                        }
                        b'\\' => {
                            return Err(refused(anyhow::anyhow!("command of psql refused")));
                        }
                        b';' => {
                            let verdict = judge(&statement).map_err(refused)?;
                            verdicts.push(verdict);
                            copy = verdict == Verdict::Copy;
                            statement.clear();
                        }
                        _ if byte.is_ascii_whitespace() => {
                            if !statement.ends_with(b" ") {
                                statement.push(b' ');
                            }
                        }
                        _ => statement.push(byte.to_ascii_uppercase()),
                    }
                }
                Lexer::Quote { escapes } => {
                    statement.push(byte.to_ascii_uppercase());
                    if *escapes && byte == b'\\' {
                        if let Some(escaped) = next {
                            statement.push(escaped.to_ascii_uppercase());
                            index += 1;
                        }
                    } else if byte == b'\'' {
                        if next == Some(b'\'') {
                            statement.push(b'\'');
                            index += 1;
                        } else {
                            lexer = Lexer::Normal;
                        }
                    }
                }
                Lexer::Identifier => {
                    statement.push(byte.to_ascii_uppercase());
                    if byte == b'"' {
                        if next == Some(b'"') {
                            statement.push(b'"');
                            index += 1;
                        } else {
                            lexer = Lexer::Normal;
                        }
                    }
                }
                Lexer::Dollar(tag) => {
                    if text[index - 1..].starts_with(tag) {
                        index += tag.len() - 1;
                        statement.push(b'\'');
                        lexer = Lexer::Normal;
                    } else {
                        statement.push(byte.to_ascii_uppercase());
                    }
                }
                Lexer::Comment(depth) => {
                    if byte == b'/' && next == Some(b'*') {
                        *depth += 1;
                        index += 1;
                    } else if byte == b'*' && next == Some(b'/') {
                        *depth -= 1;
                        index += 1;
                        if *depth == 0 {
                            lexer = Lexer::Normal;
                        }
                    }
                }
            }
        }
        // The end of the line: a blank, or a line of a string.
        statement.push(if lexer == Lexer::Normal { b' ' } else { b'\n' });
        pending.extend_from_slice(&line);
        if !line.ends_with(b"\n") {
            pending.push(b'\n');
        }
        let ended = lexer == Lexer::Normal && statement.iter().all(|b| *b == b' ');
        if !ended {
            ensure!(
                pending.len() <= MAX_STATEMENT,
                "line {number}: statement longer than {MAX_STATEMENT} bytes"
            );
            continue;
        }
        statement.clear();
        let dropped = verdicts.iter().filter(|v| **v == Verdict::Drop).count();
        if dropped == 0 {
            output.write_all(&pending)?;
        } else {
            ensure!(
                dropped == verdicts.len(),
                "line {number}: a statement on a database sharing its lines with another"
            );
        }
        pending.clear();
        verdicts.clear();
        if copy {
            copy_data(&mut input, &mut output, &mut number)?;
        }
    }
    ensure!(
        pending.iter().all(u8::is_ascii_whitespace) && lexer == Lexer::Normal,
        "the dump ends in the middle of a statement: truncated"
    );
    Ok(())
}

/// A command of psql between two statements: the `\restrict` and
/// `\unrestrict` of pg_dump (the same key), and its `\connect` to the
/// database of nabz, are dropped; anything else is refused.
fn meta(command: &[u8], restrict_key: &mut Option<Vec<u8>>) -> Result<()> {
    let words: Vec<&[u8]> = command[1..]
        .split(u8::is_ascii_whitespace)
        .filter(|word| !word.is_empty())
        .collect();
    match words.as_slice() {
        [b"restrict", key] => match restrict_key {
            None => *restrict_key = Some(key.to_vec()),
            Some(known) if known == key => {}
            Some(_) => bail!("\\restrict with another key refused"),
        },
        [b"unrestrict", key] => ensure!(
            restrict_key.as_deref() == Some(*key),
            "\\unrestrict refused"
        ),
        [b"connect" | b"c", .., target]
            if *target == DATABASE.as_bytes()
                || *target == format!("\"dbname='{DATABASE}'\"").as_bytes() => {}
        _ => bail!("command of psql refused"),
    }
    Ok(())
}

/// The data of a COPY, copied as they come up to the line `\.` alone
/// (included), whatever the length of their lines.
fn copy_data(input: &mut impl BufRead, output: &mut impl Write, number: &mut usize) -> Result<()> {
    // Where the current line is: 0 at its start, 1 after `\`, 2 after
    // `\.`, 3 after `\.\r`, 4 elsewhere.
    let mut state = 0u8;
    loop {
        let buffer = input.fill_buf().context("reading the dump")?;
        ensure!(
            !buffer.is_empty(),
            "the dump ends in the middle of the data of a COPY: truncated"
        );
        let mut end = None;
        for (index, &byte) in buffer.iter().enumerate() {
            state = match (state, byte) {
                (2 | 3, b'\n') => {
                    end = Some(index + 1);
                    break;
                }
                (_, b'\n') => 0,
                (0, b'\\') => 1,
                (1, b'.') => 2,
                (2, b'\r') => 3,
                _ => 4,
            };
            if byte == b'\n' {
                *number += 1;
            }
        }
        let length = end.unwrap_or(buffer.len());
        output.write_all(&buffer[..length])?;
        input.consume(length);
        if end.is_some() {
            *number += 1;
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The answer of psql to [`databases`]: two counts, then the comment
    /// (none, of several lines); anything else is refused.
    #[test]
    fn etat_des_bases_en_une_fois() -> Result<()> {
        assert_eq!(
            parse_databases("0\n1\n")?,
            Databases {
                comment: String::new(),
                restored: false,
                discarded: true
            }
        );
        assert_eq!(
            parse_databases(&format!("1\n0\n{WITNESS} abc\nsuite"))?,
            Databases {
                comment: format!("{WITNESS} abc\nsuite"),
                restored: true,
                discarded: false
            }
        );
        assert_eq!(parse_databases("0\n0")?.comment, "");
        for wrong in ["", "1", "2\n0\n", "ERROR\n0\n", "0\n\n"] {
            assert!(parse_databases(wrong).is_err(), "{wrong:?}");
        }
        Ok(())
    }

    fn filtered(dump: &str) -> Result<String> {
        let mut output = Vec::new();
        filter(dump.as_bytes(), &mut output)?;
        Ok(String::from_utf8(output)?)
    }

    /// A dump of pynab_cli (pg_dump 13.23 -C -c --if-exists): the
    /// statements on the database, the \connect, the \restrict and
    /// \unrestrict go, the rest stays.
    #[test]
    fn dump_de_pynab_cli() -> Result<()> {
        let dump = "\\restrict abc\n--\n-- PostgreSQL database dump\n--\nSELECT pg_catalog.set_config('search_path', '', false);\nSET standard_conforming_strings = on;\nDROP DATABASE IF EXISTS pynab;\nCREATE DATABASE pynab WITH TEMPLATE = template0 ENCODING = 'UTF8' LOCALE = 'en_GB.UTF-8';\nALTER DATABASE pynab OWNER TO pynab;\n\\unrestrict abc\n\\connect pynab\n\\restrict abc\nSET statement_timeout = 0;\nCOPY public.t (id, texte) FROM stdin;\n1\t\\\\connect autre\n2\t\\N\n3\tune très longue ligne \\. qui continue\n\\.\nALTER TABLE public.t OWNER TO pynab;\n\\unrestrict abc\n";
        assert_eq!(
            filtered(dump)?,
            "--\n-- PostgreSQL database dump\n--\nSELECT pg_catalog.set_config('search_path', '', false);\nSET standard_conforming_strings = on;\nSET statement_timeout = 0;\nCOPY public.t (id, texte) FROM stdin;\n1\t\\\\connect autre\n2\t\\N\n3\tune très longue ligne \\. qui continue\n\\.\nALTER TABLE public.t OWNER TO pynab;\n"
        );
        Ok(())
    }

    /// Strings, identifiers, dollar quotes and comments are followed
    /// across lines: what they hold is no command of psql.
    #[test]
    fn chaines_et_commentaires() -> Result<()> {
        let dump = "CREATE FUNCTION public.f() RETURNS text\n    LANGUAGE sql AS $_$\nSELECT 'a\\b';\n$_$;\nCOMMENT ON TABLE public.t IS 'deux\nlignes \\! id';\nSELECT E'\\'\\\\', \"col\"\"\\\";\n/* commentaire\n \\! id */ SELECT 1; -- \\! id\nCOPY public.t (a) FROM stdin;\n\\\\.\n\\.\r\n";
        assert_eq!(filtered(dump)?, dump);
        Ok(())
    }

    #[test]
    fn lignes_refusees() {
        for (dump, expected) in [
            ("SELECT 1;\n\\! reboot\n", "line 2: command of psql refused"),
            ("SELECT 1; \\! id\n", "line 1: command of psql refused"),
            ("SELECT 1\n\\! id\n;\n", "line 2: command of psql refused"),
            ("\\connect postgres\n", "line 1: command of psql refused"),
            ("\\connect pynab_autre\n", "command of psql refused"),
            ("\\copy t to '/etc/x'\n", "command of psql refused"),
            ("\\unrestrict abc\n", "\\unrestrict refused"),
            ("\\restrict abc\n\\unrestrict abd\n", "\\unrestrict refused"),
            ("\\restrict abc\n\\restrict abd\n", "another key"),
            ("RESET ROLE;\n", "line 1: RESET ROLE refused"),
            ("SET  ROLE postgres;\n", "SET ROLE refused"),
            ("SET\tROLE postgres;\n", "SET ROLE refused"),
            ("SET\nROLE postgres;\n", "line 2: SET ROLE refused"),
            ("/**/SET ROLE postgres;\n", "SET ROLE refused"),
            ("SET/**/ROLE postgres;\n", "SET ROLE refused"),
            ("set local role postgres;\n", "LOCAL ROLE refused"),
            ("SELECT 1; RESET ROLE;\n", "RESET ROLE refused"),
            (
                "set session authorization postgres;\n",
                "SESSION AUTHORIZATION refused",
            ),
            ("RESET ALL;\n", "RESET ALL refused"),
            (
                "SELECT set_config('role', 'postgres', false);\n",
                "SET_CONFIG refused",
            ),
            (
                "SELECT pg_catalog.set_config ( 'role' , '', false);\n",
                "SET_CONFIG refused",
            ),
            ("DO $$ BEGIN RESET ROLE; END $$;\n", "RESET ROLE refused"),
            (
                "DO $x$ BEGIN\nRESET/**/ROLE; END $x$;\n",
                "RESET ROLE refused",
            ),
            (
                "DO 'BEGIN EXECUTE ''SET ROLE x''; END';\n",
                "SET ROLE refused",
            ),
            (
                "DO $$ BEGIN EXECUTE 'COMMENT ON DATABASE pynab IS ''x'''; END $$;\n",
                "DATABASE refused",
            ),
            (
                "DO $$ BEGIN EXECUTE 'ALTER DATABASE pynab SET default_transaction_read_only = on'; END $$;\n",
                "DATABASE refused",
            ),
            (
                "SECURITY LABEL ON/**/DATABASE pynab IS 'x';\n",
                "DATABASE refused",
            ),
            // psql reads a dollar quote or an escape string right after a
            // number: what follows its end is SQL again.
            ("SELECT 1$$'$$; \\! id\n", "command of psql refused"),
            ("SELECT 1E'\\''; \\! id\n", "command of psql refused"),
            ("SELECT 1e5$$'$$; \\! id\n", "command of psql refused"),
            (
                "SET standard_conforming_strings = off;\n",
                "STANDARD_CONFORMING_STRINGS refused",
            ),
            (
                "ALTER ROLE pynab SET search_path = x;\n",
                "ALTER ROLE refused",
            ),
            (
                "ALTER USER pynab SET search_path = x;\n",
                "ALTER USER refused",
            ),
            (
                "GRANT CONNECT ON DATABASE pynab TO PUBLIC;\n",
                "DATABASE refused",
            ),
            ("COPY t FROM PROGRAM 'id';\n", "COPY other than"),
            ("COPY t FROM '/etc/shadow';\n", "COPY other than"),
            ("COPY t TO STDOUT;\n", "COPY other than"),
            ("COPY t (a) FROM stdin; SELECT 1;\n", "something after"),
            // A COPY in a comment or a string is no COPY: what follows is
            // read as SQL.
            (
                "-- COPY t (a) FROM stdin;\n\\! id\n",
                "line 2: command of psql refused",
            ),
            (
                "/* COPY t (a) FROM stdin;\n*/\n\\! id\n",
                "line 3: command of psql refused",
            ),
            (
                "SELECT 'x\nCOPY t (a) FROM stdin;';\n\\! id\n",
                "line 3: command of psql refused",
            ),
            (
                "SELECT $$\nCOPY t (a) FROM stdin;\n$$;\n\\! id\n",
                "line 4: command of psql refused",
            ),
            (
                "SELECT 1; CREATE DATABASE autre;\n",
                "a statement on a database sharing its lines with another",
            ),
            ("COPY public.t (id) FROM stdin;\n1\n", "truncated"),
            ("SELECT 'pas fini;\n", "truncated"),
            ("SELECT 1\n", "truncated"),
        ] {
            let error = filtered(dump).err().map(|error| format!("{error:#}"));
            assert!(
                error
                    .as_deref()
                    .is_some_and(|error| error.contains(expected)),
                "{dump:?}: {error:?}"
            );
        }
    }

    /// A statement on a database over several lines goes whole.
    #[test]
    fn instruction_sur_la_base_sur_plusieurs_lignes() -> Result<()> {
        assert_eq!(
            filtered("CREATE DATABASE pynab\n  WITH OWNER pynab;\nSELECT 1;\n")?,
            "SELECT 1;\n"
        );
        Ok(())
    }

    /// Lines longer than the limit are refused, data of a COPY of any
    /// length passes.
    #[test]
    fn longueurs() -> Result<()> {
        let long = "x".repeat(MAX_LINE + 10);
        let refused = filtered(&format!("SELECT '{long}';\n"))
            .err()
            .map(|e| e.to_string());
        assert!(refused.is_some_and(|error| error.contains("longer than")));
        let copy = format!("COPY t (a) FROM stdin;\n{long}\n\\.\nSELECT 1;\n");
        assert_eq!(filtered(&copy)?, copy);
        Ok(())
    }

    /// The reference database of a rabbit installed with pynab
    /// (nabweb-rs/migrations/reference-pynab.sql) passes as it is.
    #[test]
    fn base_de_reference() -> Result<()> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../nabweb-rs/migrations/reference-pynab.sql");
        let text = std::fs::read_to_string(path)?;
        let expected = if text.ends_with('\n') {
            text.clone()
        } else {
            format!("{text}\n")
        };
        assert_eq!(filtered(&text)?, expected);
        Ok(())
    }

    #[test]
    fn litteraux() {
        assert_eq!(literal("en_GB.UTF-8"), "'en_GB.UTF-8'");
        assert_eq!(literal("a'b"), "'a''b'");
    }

    #[test]
    fn guillemets_dollar() {
        assert_eq!(dollar_quote(b"$$ x"), Some(2));
        assert_eq!(dollar_quote(b"$_$x"), Some(3));
        assert_eq!(dollar_quote(b"$body$"), Some(6));
        assert_eq!(dollar_quote(b"$1"), None);
        assert_eq!(dollar_quote(b"$1$"), None);
        assert_eq!(dollar_quote(b"$a b$"), None);
    }

    /// Where psql starts a token: after a number, not inside an
    /// identifier.
    #[test]
    fn debuts_de_mot() -> Result<()> {
        for (before, starts) in [
            (&b""[..], true),
            (b"SELECT ", true),
            (b"SELECT 1", true),
            (b"x = 12", true),
            (b"1e5", true),
            (b"$1", true),
            (b"(", true),
            (b"a", false),
            (b"x1", false),
            (b"a$", false),
            (b"1e", false),
            (b"_1", false),
            ("é".as_bytes(), false),
        ] {
            assert_eq!(starts_token(before), starts, "{before:?}");
        }
        // Inside an identifier, `$` and `E'` open nothing.
        let kept = "SELECT a$b, xE'\\', 'x';\nSELECT 1;\n";
        assert_eq!(filtered(kept)?, kept);
        Ok(())
    }

    /// The phones of Welcome home go into a backup without their
    /// state nor its times; every other line as it is.
    #[test]
    fn dump_without_presence() -> Result<()> {
        let dump = "CREATE TABLE public.nabpresenced_phone (id integer);\n\
            COPY public.nabpresenced_phone (id, name, address, greeting, state, state_at, last_seen) FROM stdin;\n\
            1\tAlice\tAA:BB:CC:DD:EE:01\ttaichi\tpresent\t2026-12-08 18:02:00+01\t2026-12-08 18:02:00+01\n\
            2\tBruno\tAA:BB:CC:DD:EE:02\tears-and-lights\tabsent\t2026-12-08 07:45:00+01\t\\N\n\
            \\.\n\
            COPY public.nabpodcastd_feed (id, name, checked_at) FROM stdin;\n\
            3\tPompon\t2026-12-08 18:02:00+01\n\
            \\.\n";
        let mut output = Vec::new();
        without_presence(dump.as_bytes(), &mut output)?;
        let output = String::from_utf8(output)?;
        assert_eq!(
            output,
            "CREATE TABLE public.nabpresenced_phone (id integer);\n\
            COPY public.nabpresenced_phone (id, name, address, greeting, state, state_at, last_seen) FROM stdin;\n\
            1\tAlice\tAA:BB:CC:DD:EE:01\ttaichi\tunknown\t\\N\t\\N\n\
            2\tBruno\tAA:BB:CC:DD:EE:02\tears-and-lights\tunknown\t\\N\t\\N\n\
            \\.\n\
            COPY public.nabpodcastd_feed (id, name, checked_at) FROM stdin;\n\
            3\tPompon\t2026-12-08 18:02:00+01\n\
            \\.\n"
        );
        assert!(!output.contains("2026-12-08 07:45"));
        Ok(())
    }
}
