//! nabweb-rs: the web interface of the Nabaztag, in Rust, which replaces
//! Django's `nabweb` page by page (see README.md).

mod app;
mod appli_tool;
mod applis;
mod auth;
#[cfg(test)]
mod catalogs;
mod check;
mod commands;
mod dates;
mod db;
mod externes;
#[cfg(test)]
mod fake_tools;
mod fetch;
mod files;
mod http;
mod i18n;
mod migrate;
mod nabd;
mod pages;
#[cfg(test)]
mod po;
mod server;
mod services;
mod signature;
mod ssh;
mod stun;
mod units;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(about = "Web interface of the Nabaztag")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Serve the interface (default): on the socket of systemd, or on --listen.
    Serve {
        /// TCP address, for development (e.g. 127.0.0.1:8000).
        #[arg(long)]
        listen: Option<SocketAddr>,
    },
    /// Check the configuration (as the user nabweb): socket, database,
    /// secret key, password, sudo rules, nabd.
    Check,
    /// Create or bring up to date the schema of the database (migrations
    /// embedded in the binary); adopts a database made by Django. Exit
    /// code 3: this database is refused; 1: another error (PostgreSQL out
    /// of reach…), worth trying again later.
    Migrate {
        /// Only say what would be done, changing nothing; the same refusals
        /// (nabz-upgrade asks the new version before installing it).
        #[arg(long)]
        check: bool,
    },
    /// Verify the Ed25519 signature of a file (nabz-upgrade): exit code 0 if
    /// valid, 1 otherwise. Reads no settings.
    VerifySignature {
        /// Ed25519 public key, PEM (`openssl pkey -pubout`).
        key: PathBuf,
        /// The signed file (1 MiB at most).
        file: PathBuf,
        /// The 64 raw bytes of the signature (`openssl pkeyutl -sign -rawin`).
        signature: PathBuf,
    },
    /// Verify the publication of a third-party application in FOLDER
    /// (SHA256SUMS, SHA256SUMS.sig, auteur.pub and the archive) as the
    /// rabbit does before installing it, and show what would be installed.
    /// Reads no settings.
    VerifyAppli {
        /// The folder of the publication.
        folder: PathBuf,
    },
    /// Run as root by the tool nabweb-appli (sudo, systemd-run): start,
    /// stop, install or uninstall a third-party application, switch SSH or
    /// a setting; `recover-all` at boot (docs/applications-tierces.md).
    /// Reads no settings.
    #[command(hide = true)]
    AppliTool {
        /// start, stop, install, reinstall, uninstall, recover-all, ssh,
        /// install_from_address or private_addresses.
        action: String,
        /// A name, on/off or yes/no; none for recover-all.
        argument: Option<String>,
    },
    /// Set the password of the interface (as root on the rabbit).
    Password {
        /// Hash file (default: NABWEB_PASSWORD_FILE, else /etc/pynab/nabweb-password).
        #[arg(long)]
        file: Option<PathBuf>,
    },
}

fn main() -> Result<()> {
    // Without date (systemd dates the lines) nor colour: the level at the
    // head of the line, as `/journal` looks for it (paquet/nabz-aide-distance).
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_ansi(false)
        .without_time()
        .init();
    // The settings are read only by the commands that use them:
    // verify-signature runs with nothing configured (nabz-upgrade), and so
    // do verify-appli and appli-tool (as root: nothing from the
    // environment).
    let settings = nabweb_settings::Settings::from_env;
    match Cli::parse().command {
        Some(Command::VerifySignature {
            key,
            file,
            signature,
        }) => signature::run(&key, &file, &signature),
        Some(Command::VerifyAppli { folder }) => externes::verify_folder(&folder),
        // Its exit code, its error written without panicking (its outputs
        // may be closed).
        Some(Command::AppliTool { action, argument }) => {
            std::process::exit(appli_tool::main(&action, argument.as_deref()))
        }
        Some(Command::Password { file }) => {
            auth::set_password(&file.unwrap_or(settings()?.password_file))
        }
        Some(Command::Serve { listen }) => run(settings()?, listen),
        Some(Command::Check) => tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(check::run(&settings()?)),
        Some(Command::Migrate { check }) => {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?
                .block_on(migrate::run(&settings()?.database, check));
            if let Err(error) = result {
                eprintln!("Error: {error:#}");
                std::process::exit(migrate::exit_code(&error));
            }
            Ok(())
        }
        None => run(settings()?, None),
    }
}

fn run(settings: nabweb_settings::Settings, listen: Option<SocketAddr>) -> Result<()> {
    let auth = auth::Auth::load(&settings.secret_key_file, &settings.password_file)?;
    if auth.is_open() {
        tracing::info!("no password: the interface is open (System page to set one)");
    }
    let app = Arc::new(app::App::new(settings, auth));
    // One core on the Pi Zero: one thread.
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(server::serve(app, listen))
}
