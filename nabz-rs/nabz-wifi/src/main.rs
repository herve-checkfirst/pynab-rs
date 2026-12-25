//! nabz-wifi: the Wi-Fi of the Nabaztag, in place of comitup. Connected: it
//! watches. Not connected: it tries the known networks of NetworkManager,
//! then opens an access point (`Nabaztag-<nnn>`) with a captive portal to
//! choose a network. See README.md.

mod alias;
mod config;
mod host;
mod i18n;
mod machine;
mod nabd;
mod network;
mod nm;
mod portal;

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
}

/// Longest clean-up when nabz-wifi stops.
const STOP_WAIT: Duration = Duration::from_secs(30);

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
