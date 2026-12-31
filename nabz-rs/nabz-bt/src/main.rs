//! nabz-bt: the Bluetooth daemon of Welcome home (see the crate
//! documentation, and docs/accueil.md).
//!
//! - `nabz-bt up`: powers the controller on (HCIDEVUP). Run as root by
//!   systemd before the daemon (`ExecStartPre=+`), the only step that needs
//!   `CAP_NET_ADMIN`.
//! - `nabz-bt`: the daemon, started by systemd on the first question
//!   (nabz-bt.socket), under a dynamic user with `CAP_NET_RAW` only; ends
//!   after ten minutes without a question, or when the controller is found
//!   off (the next question powers it on again).

use std::process::ExitCode;

use anyhow::{Context, Result};
use nabpresence::protocol::SPEAKER_ON;
use nabz_bt::link::{DEVICE, Link};
use nabz_bt::server::{IDLE_EXIT, serve};

fn main() -> ExitCode {
    // Info and above, without date (the journal dates the lines) nor colour
    // (`/journal` looks for the level at the head of the line); no filter
    // from the environment (its parser would double the size of the program).
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_ansi(false)
        .without_time()
        .init();
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let result = match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => run(),
        ["up"] => power_on(),
        ["--version"] => {
            println!("nabz-bt {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        _ => {
            eprintln!(
                "nabz-bt {}: Bluetooth daemon of Welcome home, started by \
                 nabz-bt.socket. Usage: nabz-bt [up | --version]",
                env!("CARGO_PKG_VERSION")
            );
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!("{error:#}");
            ExitCode::FAILURE
        }
    }
}

/// HCIDEVUP on hci0. Failing (no controller yet) is not fatal for the unit
/// (`ExecStartPre=-+`): the daemon then answers "no-controller".
fn power_on() -> Result<()> {
    hci_sys::power_on(DEVICE).context("powering the Bluetooth controller hci0 on")
}

fn run() -> Result<()> {
    let listener = listenfd::ListenFd::from_env()
        .take_unix_listener(0)
        .context("the socket of systemd (LISTEN_FDS)")?
        .context("no socket from systemd: nabz-bt is started by nabz-bt.socket")?;
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "nabz-bt started");
    // The folder of the unit of the speaker's bluetoothd: only root makes
    // it, only while it runs.
    let speaker_on = || std::path::Path::new(SPEAKER_ON).is_dir();
    serve(&listener, Link::open, speaker_on, IDLE_EXIT).context("socket of nabz-bt")?;
    tracing::info!("stopping");
    Ok(())
}
