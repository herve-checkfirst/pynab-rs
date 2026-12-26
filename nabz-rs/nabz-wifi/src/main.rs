//! nabz-wifi: the Wi-Fi of the Nabaztag, in place of comitup. Connected: it
//! watches. Not connected: it tries the known networks of NetworkManager,
//! then opens an access point (`Nabaztag-<nnn>`) with a captive portal to
//! choose a network. See README.md.

mod alias;
mod config;
mod dietpi;
mod host;
mod i18n;
mod machine;
mod nabd;
mod network;
mod nm;
mod portal;
mod replace;
mod wpa;

use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use tokio::signal::unix::{SignalKind, signal};

use crate::config::{COMITUP_ID_PATH, CONF_PATH, Config, ID_PATH, Id};
use crate::network::{HotspotProfile, Network, Psk, Ssid, WifiStatus, visible};

#[derive(Parser)]
#[command(
    version,
    about = "Wi-Fi of the Nabaztag: known networks, else an access point with a captive portal"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Manage the Wi-Fi (default; as root, by nabz-wifi.service).
    Run,
    /// Show the configuration, the state of the Wi-Fi, the known and visible
    /// networks; changes nothing. Exit status 0 only when connected as a
    /// client (3 otherwise).
    Check,
    /// Print the host name of the rabbit, `nabaztag-<nnn>`, from its
    /// identifier (drawn and saved if there is none yet): the name the
    /// image of nabz gives the rabbit at its first boot.
    Hostname,
    /// Print, in JSON, the name of the access point and whether it has a
    /// password (`{"name": "Nabaztag-664", "password": false}`), for the
    /// System page (as root, through sudo: the configuration is root's).
    /// Changes nothing; fails before the first start (no identifier yet).
    AccessPoint,
    /// Hand the rabbit over to someone else (System page, through
    /// nabweb-hand-over.service, as root): forget every Wi-Fi network of
    /// NetworkManager, of the old files of wpa_supplicant and of DietPi, then
    /// power the rabbit off. At its new home it knows no network: it opens
    /// its access point. Exit status 75 during an upgrade, a restore or a
    /// backup (nothing forgotten); 1 if a network cannot be forgotten (the
    /// rabbit stays on).
    HandOver,
}

/// Longest clean-up when nabz-wifi stops.
const STOP_WAIT: Duration = Duration::from_secs(30);
/// Before the networks are forgotten: the answer of the System page reaches
/// the browser before the Wi-Fi goes.
const HAND_OVER_PAUSE: Duration = Duration::from_secs(3);
/// The power-off when nabd does not answer (stopped, or a pynab nabd).
const POWEROFF: [&str; 2] = ["/bin/systemctl", "poweroff"];
/// The lock of nabz-upgrade (as nabzctl takes it): no hand-over during an
/// upgrade, a restore or a backup, and none of them during the hand-over.
const UPGRADE_LOCK: &str = "/run/nabz-upgrade.lock";
/// The exit status when that lock is held (EX_TEMPFAIL, as nabzctl).
const EXIT_LOCK_HELD: u8 = 75;
/// A lock just released can still look held for a moment (a forked
/// process holds the descriptor until its exec): tried that many times…
/// (as nabzctl)
const LOCK_TRIES: u32 = 20;
/// …that far apart.
const LOCK_PAUSE: Duration = Duration::from_millis(50);

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        // journald adds the time; no colour codes in the journal.
        .with_ansi(std::io::stderr().is_terminal())
        .without_time()
        .init();
    let command = Cli::parse().command.unwrap_or(Command::Run);
    // One core on the Pi Zero: one thread.
    let runtime = || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .context("starting the runtime")
    };
    let result = match command {
        // Configuration and identifier read before the runtime starts.
        Command::Run => setup().and_then(|setup| runtime()?.block_on(run(setup))),
        Command::Check => runtime().and_then(|runtime| runtime.block_on(check())),
        Command::HandOver => runtime().and_then(|runtime| {
            runtime.block_on(hand_over_with(&Places::RABBIT, nm::forget_known))
        }),
        Command::AccessPoint => access_point(),
        Command::Hostname => {
            config::load_id(ID_PATH.as_ref(), COMITUP_ID_PATH.as_ref()).map(|id| {
                println!("{}", config::host_name(&id));
                ExitCode::SUCCESS
            })
        }
    };
    result.unwrap_or_else(|error| {
        tracing::error!(error = format!("{error:#}"), "nabz-wifi stopped");
        ExitCode::FAILURE
    })
}

fn config_path() -> PathBuf {
    std::env::var_os("NABZ_WIFI_CONF").map_or_else(|| PathBuf::from(CONF_PATH), PathBuf::from)
}

fn hostname() -> String {
    rustix::system::uname()
        .nodename()
        .to_string_lossy()
        .into_owned()
}

/// What `run` needs, read from the files.
struct Setup {
    config: Config,
    hotspot: HotspotProfile,
}

fn setup() -> Result<Setup> {
    if !rustix::process::geteuid().is_root() {
        bail!("nabz-wifi run must be run as root");
    }
    let config = Config::load(&config_path())?;
    let id = config::load_id(ID_PATH.as_ref(), COMITUP_ID_PATH.as_ref())?;
    let hotspot = hotspot_profile(&config, &id)?;
    Ok(Setup { config, hotspot })
}

/// The access point: its name from the identifier, its password if any.
fn hotspot_profile(config: &Config, id: &str) -> Result<HotspotProfile> {
    let name = config::expand_ap_name(&config.ap_name, id, &hostname())?;
    let psk = match config.ap_password.as_str() {
        "" => None,
        password => Some(Psk::parse(password).context("ap_password")?),
    };
    Ok(HotspotProfile {
        ssid: Ssid::new(name.into_bytes()).context("access point name")?,
        psk,
    })
}

async fn run(setup: Setup) -> Result<ExitCode> {
    let Setup { config, hotspot } = setup;
    // Waits for the device: exiting would only make systemd restart
    // nabz-wifi in a loop, and nabz-upgrade roll the update back.
    let nm = nm::Nm::connect(&config.primary_wifi_device, Some(nm::DEVICE_POLL)).await?;
    tracing::info!(
        networkmanager = %nm.version,
        interface = %nm.interface,
        access_point = %hotspot.ssid,
        protected = hotspot.psk.is_some(),
        "nabz-wifi started"
    );
    let portal = portal::Shared::new(&hotspot.ssid.display());
    let host = host::System::new(
        config.external_callback.clone(),
        &nm.interface,
        portal.0.clone(),
    );
    let mut machine =
        machine::Machine::new(&nm, &host, portal, hotspot, machine::Timings::default());
    let mut terminate = signal(SignalKind::terminate()).context("SIGTERM handler")?;
    let mut interrupt = signal(SignalKind::interrupt()).context("SIGINT handler")?;
    let hostname = hostname();
    let result = tokio::select! {
        result = machine.run() => result,
        () = alias::run(&nm, &hostname) => Ok(()),
        _ = terminate.recv() => Ok(()),
        _ = interrupt.recv() => Ok(()),
    };
    tracing::info!("stopping");
    // Bounded: systemd would kill nabz-wifi anyway (ExecStopPost then
    // starts nginx).
    if tokio::time::timeout(STOP_WAIT, machine.clean_up())
        .await
        .is_err()
    {
        tracing::error!("clean-up not finished in time");
    }
    result.map(|()| ExitCode::SUCCESS)
}

/// The lock of nabz-upgrade (`UPGRADE_LOCK`), held until the file is
/// dropped; None if another holds it. A copy of
/// `nabzctl::system::upgrade_lock` (same file, mode, tries), asynchronous:
/// nabz-wifi does not depend on nabzctl.
async fn upgrade_lock(path: &Path) -> Result<Option<std::fs::File>> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .open(path)
        .with_context(|| format!("opening {}", path.display()))?;
    // Made by an older nabz-upgrade, readable by all.
    rustix::fs::fchmod(&file, rustix::fs::Mode::from_raw_mode(0o600))
        .with_context(|| format!("mode of {}", path.display()))?;
    for _ in 0..LOCK_TRIES {
        match rustix::fs::flock(&file, rustix::fs::FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => return Ok(Some(file)),
            Err(rustix::io::Errno::WOULDBLOCK) => tokio::time::sleep(LOCK_PAUSE).await,
            Err(error) => return Err(error).with_context(|| format!("locking {}", path.display())),
        }
    }
    Ok(None)
}

/// What the hand-over works on: the rabbit's (`Places::RABBIT`), or those
/// of a test.
struct Places<'a> {
    lock: &'a str,
    wpa: &'a [&'a str],
    dietpi: &'a [&'a str],
    nabd: &'a str,
    poweroff: [&'a str; 2],
    pause: Duration,
}

impl Places<'static> {
    const RABBIT: Places<'static> = Places {
        lock: UPGRADE_LOCK,
        wpa: &wpa::FILES,
        dietpi: &dietpi::FILES,
        nabd: nabd::ADDRESS,
        poweroff: POWEROFF,
        pause: HAND_OVER_PAUSE,
    };
}

/// `nabz-wifi hand-over`, its places given, and the step of NetworkManager
/// (`nm::forget_known`, or that of a test). In this order:
///
/// 1. the lock of the upgrades, else exit status 75: nothing forgotten;
/// 2. the pause, so that the answer of the System page leaves first;
/// 3. every file of wpa_supplicant and of DietPi read, and its new content
///    made: an unreadable one (a symbolic link…) stops everything, nothing
///    forgotten yet;
/// 4. the networks of NetworkManager deleted: if one is left, the files are
///    not touched;
/// 5. the files replaced, one after the other: if one fails, those before
///    it are replaced, the others not (each file is whole, old or new);
/// 6. the power-off by nabd (magenta LEDs, ears down), or without it.
///
/// Any failure leaves the rabbit on (exit status 1, the reason in the
/// journal): the person sees it did not work. After step 4, the rabbit
/// knows no network of NetworkManager any more: it opens its access point,
/// where it is given the network again before trying anew.
async fn hand_over_with<F, Forgotten>(places: &Places<'_>, forget_nm: F) -> Result<ExitCode>
where
    F: FnOnce() -> Forgotten,
    Forgotten: Future<Output = Result<usize>>,
{
    // Held until the power-off: no upgrade starts in between.
    let Some(_lock) = upgrade_lock(Path::new(places.lock)).await? else {
        tracing::error!(
            "an upgrade, a restore or a backup is running: nothing forgotten, try again once it is over"
        );
        return Ok(ExitCode::from(EXIT_LOCK_HELD));
    };
    tokio::time::sleep(places.pause).await;
    let mut replacements = Vec::new();
    for file in places.wpa {
        replacements.extend(wpa::prepare(Path::new(file))?);
    }
    for file in places.dietpi {
        replacements.extend(dietpi::prepare(Path::new(file))?);
    }
    let forgotten = forget_nm().await?;
    tracing::info!(count = forgotten, "networks of NetworkManager forgotten");
    for replacement in replacements {
        let file = replacement.path().display().to_string();
        replacement.commit()?;
        tracing::info!(file, "networks of the file forgotten");
    }
    tracing::info!("every Wi-Fi network forgotten: powering off");
    if let Err(error) = nabd::shutdown(places.nabd).await {
        tracing::warn!(
            error = format!("{error:#}"),
            "nabd did not answer: powering off without it"
        );
        let [program, argument] = places.poweroff;
        let status = tokio::process::Command::new(program)
            .arg(argument)
            .status()
            .await
            .with_context(|| format!("{program} {argument}"))?;
        if !status.success() {
            bail!("{program} {argument}: {status}");
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// `nabz-wifi access-point`: the name of the access point and whether it
/// has a password, in JSON, read only.
fn access_point() -> Result<ExitCode> {
    let config = Config::load(&config_path())?;
    let id = match config::find_id(ID_PATH.as_ref(), COMITUP_ID_PATH.as_ref()) {
        Id::Own(id) | Id::Comitup(id) => id,
        Id::None => bail!("no identifier yet: the name of the access point is not drawn"),
    };
    let hotspot = hotspot_profile(&config, &id)?;
    println!(
        "{}",
        serde_json::json!({"name": hotspot.ssid.display(), "password": hotspot.psk.is_some()})
    );
    Ok(ExitCode::SUCCESS)
}

/// One line of `nabz-wifi check`.
fn show(label: &str, value: impl std::fmt::Display) {
    println!("{label:<16}{value}");
}

async fn check() -> Result<ExitCode> {
    let path = config_path();
    let config = Config::load(&path)?;
    show("configuration", path.display());
    let (id, origin) = match config::find_id(ID_PATH.as_ref(), COMITUP_ID_PATH.as_ref()) {
        Id::Own(id) => (id, ID_PATH),
        Id::Comitup(id) => (id, COMITUP_ID_PATH),
        // What the template gives before the first start draws an id.
        Id::None => (String::new(), "none yet, drawn at the first start"),
    };
    show("identifier", format!("{id} ({origin})"));
    let hotspot = hotspot_profile(&config, &id)?;
    let protection = if hotspot.psk.is_some() {
        "WPA2"
    } else {
        "open"
    };
    show("access point", format!("{} ({protection})", hotspot.ssid));
    match &config.external_callback {
        Some(script) => show("callback", script.display()),
        None => show("callback", "none"),
    }
    let dnsmasq = if Path::new(host::DNSMASQ).exists() {
        "present"
    } else {
        "MISSING"
    };
    show("dnsmasq", format!("{} ({dnsmasq})", host::DNSMASQ));
    let nm = nm::Nm::connect(&config.primary_wifi_device, None).await?;
    show(
        "NetworkManager",
        format!("{} ({})", nm.version, nm.interface),
    );
    let status = nm.status().await?;
    show("status", &status);
    for known in nm.known().await? {
        let hidden = if known.hidden { ", hidden" } else { "" };
        show("known", format!("{} ({}){hidden}", known.id, known.ssid));
    }
    match nm.scan().await {
        Ok(scan) => {
            for network in visible(scan, &hotspot.ssid) {
                let secured = if network.secured { ", secured" } else { "" };
                show(
                    "visible",
                    format!("{} {} %{secured}", network.ssid, network.strength),
                );
            }
        }
        Err(error) => show("visible", format!("scan failed: {error:#}")),
    }
    Ok(match status {
        WifiStatus::Client(_) => ExitCode::SUCCESS,
        _ => {
            println!("not connected as a Wi-Fi client");
            ExitCode::from(3)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn the_hand_over_refuses_during_an_upgrade() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("nabz-upgrade.lock");
        // Free: taken, and held until dropped.
        let held = upgrade_lock(&path).await?.context("a free lock")?;
        // Held (by an upgrade): None, after a few tries.
        assert!(upgrade_lock(&path).await?.is_none());
        drop(held);
        assert!(upgrade_lock(&path).await?.is_some());
        // A link in its place is refused, never followed.
        let link = directory.path().join("link.lock");
        std::os::unix::fs::symlink(&path, &link)?;
        assert!(upgrade_lock(&link).await.is_err());
        Ok(())
    }

    /// The places of a hand-over in a temporary directory: the lock, one
    /// file of wpa_supplicant and one of DietPi, each with a network, and a
    /// power-off that writes `powered-off`.
    struct Rabbit {
        directory: tempfile::TempDir,
        lock: String,
        wpa: String,
        dietpi: String,
        poweroff: String,
    }

    const WPA: &str = "country=FR\nnetwork={\nssid=\"Maison-Alice\"\npsk=\"secret\"\n}\n";
    const DIETPI: &str = "aWIFI_SSID[0]='Maison-Alice'\naWIFI_KEY[0]='secret'\n";

    impl Rabbit {
        fn new() -> Result<Rabbit> {
            use std::os::unix::fs::PermissionsExt;
            let directory = tempfile::tempdir()?;
            let path = |name: &str| directory.path().join(name).display().to_string();
            let rabbit = Rabbit {
                lock: path("nabz-upgrade.lock"),
                wpa: path("wpa_supplicant.conf"),
                dietpi: path("dietpi-wifi.txt"),
                poweroff: path("systemctl"),
                directory,
            };
            std::fs::write(&rabbit.wpa, WPA)?;
            std::fs::write(&rabbit.dietpi, DIETPI)?;
            let script = format!(
                "#!/bin/sh\necho \"$1\" > '{}'\n",
                rabbit.powered_off().display()
            );
            std::fs::write(&rabbit.poweroff, script)?;
            std::fs::set_permissions(&rabbit.poweroff, std::fs::Permissions::from_mode(0o755))?;
            Ok(rabbit)
        }

        /// The places, without any file of wpa_supplicant or of DietPi.
        fn places<'a>(&'a self, nabd: &'a str) -> Places<'a> {
            Places {
                lock: &self.lock,
                wpa: &[],
                dietpi: &[],
                nabd,
                poweroff: [&self.poweroff, "poweroff"],
                pause: Duration::ZERO,
            }
        }

        fn powered_off(&self) -> PathBuf {
            self.directory.path().join("powered-off")
        }

        fn files(&self) -> Result<(String, String)> {
            Ok((
                std::fs::read_to_string(&self.wpa)?,
                std::fs::read_to_string(&self.dietpi)?,
            ))
        }
    }

    /// A nabd that answers the first packet, and gives it back.
    async fn fake_nabd() -> Result<(String, tokio::task::JoinHandle<Result<String>>)> {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?.to_string();
        let nabd = tokio::spawn(async move {
            let (stream, _) = listener.accept().await?;
            let (reader, mut writer) = stream.into_split();
            let line = BufReader::new(reader)
                .lines()
                .next_line()
                .await?
                .unwrap_or_default();
            writer
                .write_all(
                    b"{\"type\":\"response\",\"request_id\":\"nabz-wifi\",\"status\":\"ok\"}\r\n",
                )
                .await?;
            Ok(line)
        });
        Ok((address, nabd))
    }

    /// The address of a nabd that is not there.
    async fn no_nabd() -> Result<String> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        Ok(listener.local_addr()?.to_string())
    }

    fn exit(code: ExitCode) -> String {
        format!("{code:?}")
    }

    /// Every file read before NetworkManager, replaced after it, then the
    /// power-off by nabd.
    #[tokio::test]
    async fn the_hand_over_in_order() -> Result<()> {
        let rabbit = Rabbit::new()?;
        let (address, nabd) = fake_nabd().await?;
        let places = Places {
            wpa: &[rabbit.wpa.as_str()],
            dietpi: &[rabbit.dietpi.as_str()],
            ..rabbit.places(&address)
        };
        let code = hand_over_with(&places, || async {
            // The files are read, not yet changed.
            assert_eq!(rabbit.files()?, (WPA.to_owned(), DIETPI.to_owned()));
            Ok(2)
        })
        .await?;
        assert_eq!(exit(code), exit(ExitCode::SUCCESS));
        let (wpa, dietpi) = rabbit.files()?;
        assert_eq!(wpa, "country=FR\n");
        assert_eq!(dietpi, "aWIFI_SSID[0]=''\naWIFI_KEY[0]=''\n");
        let packet: serde_json::Value = serde_json::from_str(&nabd.await??)?;
        assert_eq!(packet["type"], "shutdown");
        assert!(!rabbit.powered_off().exists(), "nabd powers off");
        Ok(())
    }

    #[tokio::test]
    async fn without_nabd_the_rabbit_powers_off_all_the_same() -> Result<()> {
        let rabbit = Rabbit::new()?;
        let address = no_nabd().await?;
        let code = hand_over_with(&rabbit.places(&address), || async { Ok(0) }).await?;
        assert_eq!(exit(code), exit(ExitCode::SUCCESS));
        assert_eq!(std::fs::read_to_string(rabbit.powered_off())?, "poweroff\n");
        Ok(())
    }

    /// An unreadable file: nothing forgotten, the rabbit stays on.
    #[tokio::test]
    async fn nothing_forgotten_if_a_file_cannot_be_read() -> Result<()> {
        let rabbit = Rabbit::new()?;
        let link = rabbit.directory.path().join("link.conf");
        std::os::unix::fs::symlink(&rabbit.wpa, &link)?;
        let link = link.display().to_string();
        let address = no_nabd().await?;
        let places = Places {
            wpa: &[link.as_str()],
            dietpi: &[rabbit.dietpi.as_str()],
            ..rabbit.places(&address)
        };
        let called = std::cell::Cell::new(false);
        let failed = hand_over_with(&places, || async {
            called.set(true);
            Ok(1)
        })
        .await;
        assert!(failed.is_err());
        assert!(!called.get(), "NetworkManager untouched");
        assert_eq!(rabbit.files()?, (WPA.to_owned(), DIETPI.to_owned()));
        assert!(!rabbit.powered_off().exists());
        Ok(())
    }

    /// A network of NetworkManager left: the files are not touched, the
    /// rabbit stays on.
    #[tokio::test]
    async fn a_network_left_keeps_the_files_and_the_rabbit_on() -> Result<()> {
        let rabbit = Rabbit::new()?;
        let address = no_nabd().await?;
        let places = Places {
            wpa: &[rabbit.wpa.as_str()],
            dietpi: &[rabbit.dietpi.as_str()],
            ..rabbit.places(&address)
        };
        let failed = hand_over_with(&places, || async { bail!("networks not forgotten: x") }).await;
        assert!(failed.is_err());
        assert_eq!(rabbit.files()?, (WPA.to_owned(), DIETPI.to_owned()));
        assert!(!rabbit.powered_off().exists());
        Ok(())
    }

    /// The lock held: exit status 75, nothing done.
    #[tokio::test]
    async fn the_lock_held_does_nothing() -> Result<()> {
        let rabbit = Rabbit::new()?;
        let _upgrade = upgrade_lock(Path::new(&rabbit.lock))
            .await?
            .context("a free lock")?;
        let address = no_nabd().await?;
        let places = Places {
            wpa: &[rabbit.wpa.as_str()],
            ..rabbit.places(&address)
        };
        let called = std::cell::Cell::new(false);
        let code = hand_over_with(&places, || async {
            called.set(true);
            Ok(0)
        })
        .await?;
        assert_eq!(exit(code), exit(ExitCode::from(EXIT_LOCK_HELD)));
        assert!(!called.get());
        assert_eq!(rabbit.files()?.0, WPA);
        assert!(!rabbit.powered_off().exists());
        Ok(())
    }

    #[test]
    fn the_access_point_from_the_configuration() -> Result<()> {
        let open = hotspot_profile(&Config::default(), "6646")?;
        assert_eq!(open.ssid.display(), "Nabaztag-664");
        assert!(open.psk.is_none());
        let protected = Config {
            ap_password: "motdepasse".to_owned(),
            ..Config::default()
        };
        let profile = hotspot_profile(&protected, "6646")?;
        assert_eq!(profile.psk.as_ref().map(Psk::as_str), Some("motdepasse"));
        let too_short = Config {
            ap_password: "court".to_owned(),
            ..Config::default()
        };
        let error = hotspot_profile(&too_short, "6646")
            .err()
            .map(|e| format!("{e:#}"));
        assert_eq!(
            error.as_deref(),
            Some("ap_password: fewer than 8 characters")
        );
        Ok(())
    }
}
