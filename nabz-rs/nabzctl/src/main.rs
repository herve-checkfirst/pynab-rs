//! nabzctl: see lib.rs and docs/nabzctl.md.

use std::io::{IsTerminal, Write};
use std::os::fd::AsFd;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use nabweb_settings::volume::MAX as VOLUME_MAX;
use nabzctl::host::Host;
use nabzctl::rabbit::{self, EAR_MAX, Rabbit};
use nabzctl::restore::Options;
use nabzctl::services;
use nabzctl::system::System;
use serde_json::{Value, json};

/// How long an answer of nabd is awaited by default, but for `send`.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Parser)]
#[command(
    version,
    about = "Administration of the Nabaztag running nabz (in place of pynab_cli)",
    after_help = "The commands of the rabbit (state … shutdown) work on the rabbit, or from another \
computer with --host, through SSH. The administration commands (services … recover) run on the \
rabbit, as root (from another computer: ssh -t HOST sudo nabzctl …).\n\n\
Exit status: 0 done, 1 failure, 2 wrong usage."
)]
struct Cli {
    /// Talk to the rabbit HOST ([user@]name) through SSH (ssh -W): nabd
    /// stays reachable from the rabbit only.
    #[arg(long, global = true, env = "NABZCTL_HOST", value_name = "HOST")]
    host: Option<String>,
    /// Wait at most SECONDS for each answer of nabd (default: 30; for send,
    /// no limit unless given).
    #[arg(long, global = true, value_name = "SECONDS")]
    timeout: Option<u64>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(flatten)]
    Rabbit(RabbitCommand),
    #[command(flatten)]
    Admin(AdminCommand),
}

/// The commands of the rabbit, through nabd.
#[derive(Subcommand)]
enum RabbitCommand {
    /// State of the rabbit, and what nabd says of it (gestalt).
    State,
    /// Show the events (voice commands, button, ears, NFC tags) until
    /// Ctrl+C.
    ///
    /// Connects again if nabd restarts, waiting longer each time (up to
    /// 30 s).
    Monitor,
    /// Test the ears or the LEDs.
    Test {
        /// What to test.
        #[arg(value_enum)]
        part: Part,
    },
    /// Send the rabbit to sleep.
    Sleep,
    /// Wake the rabbit up.
    Wakeup,
    /// Move the ears to LEFT and RIGHT (0 to 16), or at random.
    Ears {
        /// Position of the left ear, 0 to 16.
        #[arg(required_unless_present = "random", value_parser = clap::value_parser!(u8).range(0..=i64::from(EAR_MAX)))]
        left: Option<u8>,
        /// Position of the right ear, 0 to 16.
        #[arg(required_unless_present = "random", value_parser = clap::value_parser!(u8).range(0..=i64::from(EAR_MAX)))]
        right: Option<u8>,
        /// Two positions at random.
        #[arg(long, conflicts_with_all = ["left", "right"])]
        random: bool,
    },
    /// Act as a hand on a simulated rabbit (nabd-rs run --simulated):
    /// press its button, move its ears, put a tag on its nose, tilt or tap
    /// it.
    ///
    /// Refused by a rabbit that is not simulated. What the services get
    /// shows in `nabzctl monitor`.
    Sim {
        #[command(subcommand)]
        hand: Hand,
    },
    /// Send the packets of FILE and show what nabd sends back.
    ///
    /// One JSON packet per line, as pynab_cli's json files; FILE or
    /// FILE.json. Exit status 1 if an answer reports a failure, or if an
    /// answer is missing.
    Send {
        /// The file of packets.
        file: PathBuf,
    },
    /// Reboot the rabbit.
    Reboot {
        /// Do not ask for a confirmation.
        #[arg(long)]
        yes: bool,
    },
    /// Shut the rabbit down (it starts again only when plugged in again).
    Shutdown {
        /// Do not ask for a confirmation.
        #[arg(long)]
        yes: bool,
    },
}

/// The administration commands, on the rabbit, as root.
#[derive(Subcommand)]
enum AdminCommand {
    /// The services of nabz (root).
    Services {
        /// What to do with them.
        #[arg(value_enum)]
        action: ServicesAction,
    },
    /// The logs of the services (root; journalctl).
    Logs {
        /// A service, by its name in `services status` without .service or
        /// .socket (nabd-rs, nabz, nabweb, nabz-wifi…); all by default.
        service: Option<String>,
        /// Number of lines.
        #[arg(short = 'n', long, default_value_t = 20)]
        lines: u32,
        /// Show the new lines as they come, until Ctrl+C.
        #[arg(short, long)]
        follow: bool,
    },
    /// Read, or set, the volume of the speaker (root).
    Volume {
        /// The volume to set, 0 to 100; without it, the volume is shown.
        #[arg(value_parser = clap::value_parser!(u8).range(0..=i64::from(VOLUME_MAX)))]
        level: Option<u8>,
    },
    /// Save the database, the folders written by the services and the
    /// settings in FILE (root).
    ///
    /// FILE holds secrets (password and key of the interface, tokens of
    /// Telegram, Mastodon and MQTT, Wi-Fi password): keep it private. Its
    /// folder must be root's (/root, /var/backups). FILE `-`: the archive
    /// on the standard output (never a terminal), the dump of the database
    /// kept meanwhile in /var/backups.
    Backup {
        /// The archive to write (never an existing file), or `-`.
        file: PathBuf,
    },
    /// Restore a backup of nabzctl, or a SQL dump of pynab (root).
    ///
    /// A SQL dump of pynab_cli's backup_pynab_db restores the database
    /// alone. Then nabweb-rs migrate brings the database up to date. The
    /// services are stopped meanwhile.
    ///
    /// Restore only your own backups: an archive installs the session key
    /// and the password of the web interface (whoever made it has the
    /// interface in hand), and the SQL of its database is executed.
    Restore {
        /// The backup of nabzctl, or the SQL dump, a file of root alone.
        file: PathBuf,
        /// Do not ask for a confirmation.
        #[arg(long)]
        yes: bool,
        /// Restore a backup made by a newer nabz than the one installed,
        /// or of an unknown version (its database may hold what this nabz
        /// does not know).
        #[arg(long)]
        force: bool,
    },
    /// Finish an interrupted restoration: put everything back as before
    /// it (root; done at boot).
    Recover,
}

/// A hand on the simulated rabbit.
#[derive(Subcommand)]
enum Hand {
    /// Press or release the button, or click it, one ACTION after the
    /// other: `click click` is a double click.
    Button {
        #[arg(value_enum, required = true, value_name = "ACTION")]
        actions: Vec<ButtonAction>,
    },
    /// Move an ear by hand to POSITION (0 to 16): the rabbit then finds
    /// its position again, as after a real hand.
    Ear {
        #[arg(value_enum)]
        side: Side,
        /// Position of the ear, 0 to 16.
        #[arg(value_parser = clap::value_parser!(u8).range(0..=i64::from(EAR_MAX)))]
        position: u8,
    },
    /// Put the tag UID on the nose, in place of the one there: as it was
    /// last taken off (written meanwhile by rfid_write), blank the first
    /// time; or take it off (--remove).
    Tag {
        /// UID of the tag, as the services show it (d0:02:1b:05:04:03:02:01).
        #[arg(required_unless_present = "remove", conflicts_with = "remove")]
        uid: Option<String>,
        /// Type of the tag.
        #[arg(long, value_enum, default_value = "st25tb", conflicts_with = "remove")]
        tech: Tech,
        /// Take the tag off the nose.
        #[arg(long)]
        remove: bool,
    },
    /// Make a gesture of the accelerometer: tilt the rabbit, then set it
    /// straight again, or tap it.
    Gesture {
        #[arg(value_enum)]
        gesture: Gesture,
    },
}

/// The tag types of the simulated reader.
#[derive(Clone, Copy, ValueEnum)]
enum Tech {
    /// A ztamp of the Nabaztag.
    St25tb,
    /// An NFC sticker (NTAG).
    #[value(name = "iso14443a_t2t", alias = "t2t")]
    Iso14443aT2t,
}

/// The `sim` packet that puts the tag `uid` on the nose (None: takes it
/// off).
fn tag_packet(uid: Option<&str>, tech: Tech) -> Value {
    let tag = uid.map(|uid| json!({"tech": word(tech), "uid": uid}));
    json!({"type": "sim", "tag": tag})
}

#[derive(Clone, Copy, ValueEnum)]
enum ButtonAction {
    /// Press it, until `up`.
    Down,
    /// Release it.
    Up,
    /// Press it, then release it.
    Click,
}

#[derive(Clone, Copy, ValueEnum)]
enum Side {
    Left,
    Right,
}

/// The gestures of the accelerometer, as in `gesture_event`.
#[derive(Clone, Copy, ValueEnum)]
#[value(rename_all = "snake_case")]
enum Gesture {
    /// Leant to its left.
    TiltLeft,
    /// Leant to its right.
    TiltRight,
    /// Leant forward (towards its nose).
    TiltForward,
    /// Leant back.
    TiltBack,
    /// One tap.
    Tap,
    /// Two taps in a row.
    DoubleTap,
}

#[derive(Clone, Copy, ValueEnum)]
enum Part {
    /// The test of the ears (nabd moves them).
    Ears,
    /// The test of the LEDs.
    Leds,
}

#[derive(Clone, Copy, ValueEnum)]
enum ServicesAction {
    /// One line per unit: running or not, started at boot or not.
    Status,
    /// Start what starts at boot.
    Start,
    /// Stop what runs, the last first.
    Stop,
    /// Stop what runs, then start it again, with what starts at boot.
    Restart,
}

/// Prints a line on the standard output; quits quietly once its reader
/// is gone (`nabzctl monitor | head`), instead of failing on each line.
macro_rules! show {
    ($($argument:tt)*) => {
        if writeln!(std::io::stdout(), $($argument)*).is_err() {
            std::process::exit(0);
        }
    };
}

/// The word of a value on the command line, the one its packet takes.
fn word(value: impl ValueEnum) -> String {
    value
        .to_possible_value()
        .map(|value| value.get_name().to_owned())
        .unwrap_or_default()
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "nabzctl: {error:#}");
            if error
                .chain()
                .any(|cause| cause.is::<nabzctl::system::LockHeld>())
            {
                ExitCode::from(nabzctl::system::EXIT_LOCK_HELD)
            } else {
                ExitCode::FAILURE
            }
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode> {
    let host = cli.host.as_deref().map(Host::parse).transpose()?;
    let timeout = cli.timeout.map(Duration::from_secs);
    match cli.command {
        Command::Admin(command) => {
            if let Some(host) = &host {
                bail!(
                    "the administration commands run on the rabbit itself, as root: ssh -t {host} sudo nabzctl …"
                );
            }
            let system = System::from_env()?;
            system.require_root()?;
            administer(&system, command)
        }
        Command::Rabbit(command) => {
            // Asked before connecting: an SSH password is asked after.
            match &command {
                RabbitCommand::Reboot { yes } => confirm("Reboot the rabbit?", *yes)?,
                RabbitCommand::Shutdown { yes } => confirm(
                    "Shut the rabbit down? It starts again only when plugged in again.",
                    *yes,
                )?,
                _ => {}
            }
            let packets = match &command {
                RabbitCommand::Send { file } => read_packets(file)?,
                _ => Vec::new(),
            };
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?
                .block_on(talk(host.as_ref(), timeout, command, packets))
        }
    }
}

/// The administration commands.
fn administer(system: &System, command: AdminCommand) -> Result<ExitCode> {
    match command {
        AdminCommand::Services { action } => manage(system, action)?,
        AdminCommand::Logs {
            service,
            lines,
            follow,
        } => {
            // journalctl takes the place of nabzctl, and its terminal.
            let error = services::logs(system, service.as_deref(), lines, follow)?.exec();
            return Err(error).context("running journalctl");
        }
        AdminCommand::Volume { level } => {
            let volume = nabzctl::volume::volume(system, level)?;
            show!("volume: {volume}");
        }
        AdminCommand::Backup { file } => {
            let to_output = file.as_os_str() == "-";
            let summary = if to_output {
                let output = std::io::stdout();
                if output.is_terminal() {
                    bail!(
                        "backup -: the archive goes to the standard output, not to a terminal (nabzctl backup - > FILE)"
                    );
                }
                // Its descriptor, in pieces of 64 KiB: the stdout of Rust
                // writes at every newline, and an archive has many.
                let raw = std::fs::File::from(output.as_fd().try_clone_to_owned()?);
                let mut writer = std::io::BufWriter::with_capacity(64 * 1024, raw);
                let summary = nabzctl::backup::backup_to(system, &mut writer)?;
                writer
                    .into_inner()
                    .map_err(|error| error.into_error())
                    .context("writing the archive")?;
                summary
            } else {
                nabzctl::backup::backup(system, &file)?
            };
            let mut warnings = std::io::stderr();
            for removed in &summary.removed {
                let _ = writeln!(
                    warnings,
                    "left by an interrupted backup, removed: {removed}"
                );
            }
            for skipped in &summary.skipped {
                let _ = writeln!(warnings, "not saved: {skipped}");
            }
            let said = format!(
                "{}: {} files, {} KiB, nabz {} (keep it private: it holds the secrets of the rabbit)",
                summary.path.display(),
                summary.manifest.files.len(),
                summary.size.div_ceil(1024),
                summary.manifest.nabz_version
            );
            // The standard output carries the archive: the summary goes beside.
            if to_output {
                let _ = writeln!(warnings, "{said}");
            } else {
                show!("{said}");
            }
        }
        AdminCommand::Restore { file, yes, force } => {
            let question = match nabzctl::archive::kind(
                &std::fs::File::open(&file)
                    .with_context(|| format!("opening {}", file.display()))?,
            )? {
                nabzctl::archive::Kind::Backup => format!(
                    "Restore {} on this rabbit? Its services stop meanwhile; its database, folders and settings are replaced.",
                    file.display()
                ),
                nabzctl::archive::Kind::SqlDump => format!(
                    "Restore the database of the SQL dump {} on this rabbit? Its services stop meanwhile; its database is replaced (folders and settings stay).",
                    file.display()
                ),
            };
            confirm(&question, yes)?;
            nabzctl::restore::restore(system, &file, Options { force }, &mut std::io::stdout())?;
        }
        AdminCommand::Recover => nabzctl::restore::recover(system, &mut std::io::stdout())?,
    }
    Ok(ExitCode::SUCCESS)
}

/// The commands of the rabbit, through nabd.
async fn talk(
    host: Option<&Host>,
    timeout: Option<Duration>,
    command: RabbitCommand,
    packets: Vec<serde_json::Value>,
) -> Result<ExitCode> {
    if let RabbitCommand::Monitor = command {
        return monitor(host, timeout.unwrap_or(DEFAULT_TIMEOUT)).await;
    }
    let mut rabbit = Rabbit::connect(host, timeout.unwrap_or(DEFAULT_TIMEOUT)).await?;
    rabbit.greeting().await?;
    match command {
        RabbitCommand::State => {
            let gestalt = rabbit.request(json!({"type": "gestalt"})).await?;
            for line in rabbit::state_lines(&gestalt) {
                show!("{line}");
            }
        }
        RabbitCommand::Monitor => {}
        RabbitCommand::Test { part } => {
            let test = match part {
                Part::Ears => "ears",
                Part::Leds => "leds",
            };
            rabbit.order(json!({"type": "test", "test": test})).await?;
            show!("test {test}: ok");
        }
        RabbitCommand::Sleep => {
            rabbit.order(json!({"type": "sleep"})).await?;
            show!("asleep");
        }
        RabbitCommand::Wakeup => {
            rabbit.order(json!({"type": "wakeup"})).await?;
            show!("awake");
        }
        RabbitCommand::Ears {
            left,
            right,
            random,
        } => {
            let (left, right) = match (left, right) {
                (Some(left), Some(right)) if !random => (left, right),
                _ => rabbit::random_ears(),
            };
            rabbit.order(rabbit::ears_packet(left, right)?).await?;
            show!("ears: {left} {right}");
        }
        RabbitCommand::Sim {
            hand: Hand::Button { actions },
        } => {
            for action in actions {
                let action = word(action);
                rabbit
                    .order(json!({"type": "sim", "button": action}))
                    .await?;
                show!("button: {action}");
            }
        }
        RabbitCommand::Sim {
            hand: Hand::Ear { side, position },
        } => {
            let side = word(side);
            rabbit
                .order(json!({"type": "sim", "ear": side, "position": position}))
                .await?;
            show!("{side} ear: {position}");
        }
        RabbitCommand::Sim {
            hand: Hand::Tag { uid, tech, .. },
        } => {
            rabbit.order(tag_packet(uid.as_deref(), tech)).await?;
            match uid {
                Some(uid) => show!("tag: {uid}"),
                None => show!("tag: removed"),
            }
        }
        RabbitCommand::Sim {
            hand: Hand::Gesture { gesture },
        } => {
            let gesture = word(gesture);
            rabbit
                .order(json!({"type": "sim", "gesture": gesture}))
                .await?;
            show!("gesture: {gesture}");
        }
        RabbitCommand::Send { .. } => {
            let outcome = rabbit
                .play(&packets, timeout, |packet| {
                    show!("{}", rabbit::compact(packet))
                })
                .await?;
            let failures = outcome.failures().count();
            let mut report = std::io::stderr();
            let _ = writeln!(
                report,
                "{} packets sent, {} answers, {} failures, {} without answer",
                packets.len(),
                outcome.responses.len(),
                failures,
                outcome.unanswered.len()
            );
            if !outcome.unanswered.is_empty() {
                let _ = writeln!(
                    report,
                    "without answer: {}. nabzctl stopped waiting (--timeout, or nabd closed the connection): nabd drops what it still had to play for nabzctl, the rest is abandoned",
                    outcome.unanswered.join(", ")
                );
            }
            if failures > 0 || !outcome.unanswered.is_empty() {
                return Ok(ExitCode::FAILURE);
            }
        }
        RabbitCommand::Reboot { .. } => {
            rabbit
                .order(json!({"type": "shutdown", "mode": "reboot"}))
                .await?;
            show!("the rabbit reboots");
        }
        RabbitCommand::Shutdown { .. } => {
            rabbit
                .order(json!({"type": "shutdown", "mode": "halt"}))
                .await?;
            show!("the rabbit shuts down: plug it in again to start it");
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// The longest wait before connecting again.
const MAX_RECONNECTION: Duration = Duration::from_secs(30);

/// `nabzctl monitor`: the events until Ctrl+C, connected again after a
/// loss, waiting twice longer each time (1 s, 2 s… up to 30 s; back to 1 s
/// after a connection that lasted). Ctrl+C reaches ssh too (`--host`): a
/// connection lost at the same time is no failure.
async fn monitor(host: Option<&Host>, timeout: Duration) -> Result<ExitCode> {
    let mut interrupt = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())?;
    let mut delay = Duration::from_secs(1);
    loop {
        let started = std::time::Instant::now();
        let session = async {
            let mut rabbit = Rabbit::connect(host, timeout).await?;
            let state = rabbit.greeting().await?;
            // A refusal of nabd is no loss: it would refuse again.
            if let Err(error) = rabbit.subscribe().await {
                return Ok(Err(error));
            }
            show!("state: {state} (Ctrl+C to stop)");
            rabbit
                .monitor(|packet| show!("{packet}"))
                .await
                .map(|()| Ok(()))
        };
        let ended: Result<Result<()>> = tokio::select! {
            biased;
            _ = interrupt.recv() => return Ok(ExitCode::SUCCESS),
            ended = session => ended,
        };
        if tokio::time::timeout(Duration::from_millis(200), interrupt.recv())
            .await
            .is_ok()
        {
            return Ok(ExitCode::SUCCESS);
        }
        let lost = match ended {
            Ok(Err(refused)) => return Err(refused),
            Ok(Ok(())) => "nabd closed the connection".to_owned(),
            Err(error) => format!("{error:#}"),
        };
        if started.elapsed() > MAX_RECONNECTION {
            delay = Duration::from_secs(1);
        }
        let _ = writeln!(
            std::io::stderr(),
            "{lost}; connecting again in {} s",
            delay.as_secs()
        );
        tokio::select! {
            _ = interrupt.recv() => return Ok(ExitCode::SUCCESS),
            () = tokio::time::sleep(delay) => {}
        }
        delay = (delay * 2).min(MAX_RECONNECTION);
    }
}

/// The packets of `file`, or of `file.json` (as pynab_cli), checked whole.
fn read_packets(file: &Path) -> Result<Vec<serde_json::Value>> {
    let mut with_extension = file.as_os_str().to_owned();
    with_extension.push(".json");
    let with_extension = PathBuf::from(with_extension);
    let path = if file.is_file() || !with_extension.is_file() {
        file
    } else {
        &with_extension
    };
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    nabclient::script::parse(&text).with_context(|| format!("{}: nothing sent", path.display()))
}

fn manage(system: &System, action: ServicesAction) -> Result<()> {
    let all = services::services(system);
    match action {
        ServicesAction::Status => {
            for line in services::status(system)? {
                show!("{line}");
            }
        }
        ServicesAction::Start => {
            let enabled = services::enabled(system, &all)?;
            services::start(system, &enabled)?;
            show!("started: {}", services::names(&enabled));
        }
        ServicesAction::Stop => {
            let active = services::active(system, &all)?;
            services::stop(system, &active)?;
            show!("stopped: {}", services::names(&active));
        }
        ServicesAction::Restart => {
            let active = services::active(system, &all)?;
            let stopped = services::stop(system, &active);
            let again = services::again(system, &all, &active)?;
            let started = services::start(system, &again);
            stopped?;
            started?;
            show!("restarted: {}", services::names(&again));
        }
    }
    Ok(())
}

/// Asks `question` on the terminal, unless `yes`; refuses without a
/// terminal.
fn confirm(question: &str, yes: bool) -> Result<()> {
    if yes {
        return Ok(());
    }
    if !std::io::stdin().is_terminal() {
        bail!("{question} Confirm with --yes (no terminal to ask)");
    }
    print!("{question} [y/N] ");
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    if !matches!(answer.trim(), "y" | "Y" | "yes" | "o" | "oui") {
        bail!("cancelled");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The packet files of pynab_cli are read as they are, with or without
    /// their .json; a name with another dot keeps it.
    #[test]
    fn fichiers_de_pynab_cli() -> Result<()> {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pynab_cli");
        let mut count = 0;
        for entry in std::fs::read_dir(&folder)? {
            let path = entry?.path();
            if path
                .extension()
                .is_some_and(|extension| extension == "json")
            {
                assert!(!read_packets(&path)?.is_empty());
                count += 1;
            }
        }
        assert_eq!(count, 22);
        assert_eq!(read_packets(&folder.join("ears"))?.len(), 66);
        assert!(read_packets(&folder.join("absent")).is_err());
        let other = tempfile::tempdir()?;
        std::fs::write(other.path().join("v1.2.json"), "{\"type\": \"gestalt\"}\n")?;
        assert_eq!(read_packets(&other.path().join("v1.2"))?.len(), 1);
        Ok(())
    }

    #[test]
    fn arguments() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
        let parse = |line: &[&str]| Cli::try_parse_from(line).is_ok();
        assert!(parse(&["nabzctl", "ears", "0", "16"]));
        assert!(parse(&["nabzctl", "ears", "--random"]));
        assert!(!parse(&["nabzctl", "ears", "17", "0"]));
        assert!(!parse(&["nabzctl", "ears", "3"]));
        assert!(!parse(&["nabzctl", "ears", "3", "4", "--random"]));
        assert!(parse(&["nabzctl", "--host", "lapin", "state"]));
        assert!(parse(&["nabzctl", "logs", "nabz", "-n", "50", "-f"]));
        assert!(!parse(&["nabzctl", "volume", "101"]));
        assert!(parse(&["nabzctl", "services", "restart"]));
        assert!(parse(&[
            "nabzctl", "restore", "--yes", "--force", "f.tar.gz"
        ]));
        assert!(parse(&["nabzctl", "recover"]));
        assert!(parse(&["nabzctl", "send", "--timeout", "5", "f.json"]));
        assert!(parse(&["nabzctl", "sim", "button", "click", "click"]));
        assert!(parse(&["nabzctl", "sim", "button", "down"]));
        assert!(!parse(&["nabzctl", "sim", "button"]));
        assert!(!parse(&["nabzctl", "sim", "button", "double"]));
        assert!(parse(&["nabzctl", "sim", "ear", "left", "16"]));
        assert!(!parse(&["nabzctl", "sim", "ear", "left", "17"]));
        assert!(!parse(&["nabzctl", "sim", "ear", "middle", "5"]));
        assert!(parse(&["nabzctl", "sim", "tag", "d0:02:1b:05:04:03:02:01"]));
        assert!(parse(&[
            "nabzctl",
            "sim",
            "tag",
            "04:01:02:03:04:05:06",
            "--tech",
            "t2t",
        ]));
        assert!(parse(&["nabzctl", "sim", "tag", "--remove"]));
        assert!(!parse(&["nabzctl", "sim", "tag"]));
        assert!(!parse(&["nabzctl", "sim", "tag", "d0:02", "--remove"]));
        assert!(!parse(&[
            "nabzctl", "sim", "tag", "--remove", "--tech", "t2t"
        ]));
        assert!(!parse(&[
            "nabzctl",
            "sim",
            "tag",
            "d0:02",
            "--tech",
            "iso14443b"
        ]));
        for gesture in [
            "tilt_left",
            "tilt_right",
            "tilt_forward",
            "tilt_back",
            "tap",
            "double_tap",
        ] {
            assert!(parse(&["nabzctl", "sim", "gesture", gesture]), "{gesture}");
        }
        assert!(!parse(&["nabzctl", "sim", "gesture"]));
        assert!(!parse(&["nabzctl", "sim", "gesture", "upside_down"]));
        assert!(!parse(&["nabzctl", "sim", "gesture", "tilt-left"]));
        assert!(!parse(&["nabzctl", "sim", "gesture", "tap", "tap"]));
    }

    /// The `sim` packets take the words of the command line.
    #[test]
    fn sim_words() {
        assert_eq!(word(ButtonAction::Down), "down");
        assert_eq!(word(ButtonAction::Up), "up");
        assert_eq!(word(ButtonAction::Click), "click");
        assert_eq!(word(Side::Left), "left");
        assert_eq!(word(Side::Right), "right");
        assert_eq!(word(Gesture::TiltForward), "tilt_forward");
        assert_eq!(word(Gesture::DoubleTap), "double_tap");
        assert_eq!(
            tag_packet(Some("d0:02"), Tech::St25tb),
            json!({"type": "sim", "tag": {"tech": "st25tb", "uid": "d0:02"}})
        );
        assert_eq!(
            tag_packet(Some("04:01"), Tech::Iso14443aT2t),
            json!({"type": "sim", "tag": {"tech": "iso14443a_t2t", "uid": "04:01"}})
        );
        assert_eq!(
            tag_packet(None, Tech::St25tb),
            json!({"type": "sim", "tag": null})
        );
    }

    /// The administration commands refuse --host, before anything.
    #[test]
    fn administration_sur_le_lapin_seulement() -> Result<()> {
        let cli = Cli::try_parse_from(["nabzctl", "--host", "lapin", "services", "status"])?;
        let error = run(cli).err().map(|error| error.to_string());
        assert!(error.is_some_and(|error| error.contains("ssh -t lapin sudo nabzctl")));
        let cli = Cli::try_parse_from(["nabzctl", "--host=-oProxyCommand=x", "state"])?;
        let error = run(cli).err().map(|error| error.to_string());
        assert!(error.is_some_and(|error| error.contains("invalid host")));
        Ok(())
    }
}
