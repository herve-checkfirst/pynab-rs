//! nabz: daemon of the nabz services of the Nabaztag, in Rust.
//!
//! Replaces, in one process, the Python daemons of pynab: our own services
//! (nabtelegramd, nabmessagesd, nabbirthdayd) and the upstream ones (clock,
//! weather, air quality, tai chi, surprises, radio, webhook, IFTTT, Magic 8
//! Ball, interactive books, Mastodon). Their settings rows are in
//! nabweb-rs, which writes the same PostgreSQL tables as pynab's Django
//! interface did: the daemon reads and writes them, and speaks to nabd with
//! the same JSON protocol. New in nabz: podcasts, MQTT, the welcome by
//! phone (src/presence, which asks the Bluetooth daemon nabz-bt), and the
//! warren (src/warren: families of rabbits that move their ears together
//! through Nostr relays).

mod actions;
mod birthdays;
mod choreographies;
mod db;
mod http;
mod messages;
mod mqtt;
mod nabd;
mod podcasts;
mod presence;
mod services;
mod telegram;
#[cfg(test)]
mod testdb;
mod voice;
mod warren;

use std::io::IsTerminal;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::watch;
use tracing::info;

/// Daemon of the nabz services of the Nabaztag.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Runs the services (systemd unit nabz.service).
    Run,
    /// Checks the whole chain: PostgreSQL, nabd and HTTPS.
    Check,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        // journald adds the time; no colour codes in the journal.
        .with_ansi(std::io::stderr().is_terminal())
        .without_time()
        .init();
    match Cli::parse().command {
        Command::Run => run().await,
        Command::Check => check().await,
    }
}

/// Events of nabd wanted by the services: the button, the ears (MQTT),
/// every tag (each service picks its application; MQTT publishes them all;
/// in 0.1.1 the tags of nabchor were missing here), and the voice commands.
const SUBSCRIPTIONS: &[&str] = &[
    "button",
    "ears",
    "rfid/*",
    "asr/nabclockd",
    "asr/nabtaichid",
    "asr/nabsurprised",
    "asr/nabradio",
    "asr/nabairqualityd",
    "asr/nabweatherd",
];

async fn run() -> Result<()> {
    use services::info::{self, airquality::AirQuality, weather::Weather};
    use services::random::{self, Kind};

    // First of all: the settings cards may ask for a reload (SIGUSR1, sent by
    // systemctl kill) while nabz is still connecting; the default action
    // would kill it.
    let mut usr1 = signal(SignalKind::user_defined1())?;
    let mut term = signal(SignalKind::terminate())?;
    let (db, db_task) = db::connect().await?;
    let (nabd, nabd_state, nabd_reader) = nabd::Nabd::connect(nabd::ADDRESS, SUBSCRIPTIONS).await?;
    let nabd = Arc::new(nabd);
    let (reload_sender, reload) = watch::channel(());

    let mut services = tokio::task::JoinSet::new();
    let mut start =
        |name: &'static str,
         service: std::pin::Pin<Box<dyn Future<Output = Result<()>> + Send>>| {
            services.spawn(async move { (name, service.await) });
        };
    start(
        "telegram",
        Box::pin(telegram::run(
            Arc::clone(&db),
            Arc::clone(&nabd),
            nabd_state.clone(),
            reload.clone(),
        )),
    );
    start(
        "MQTT",
        Box::pin(mqtt::run(
            Arc::clone(&db),
            Arc::clone(&nabd),
            nabd_state.clone(),
            reload.clone(),
        )),
    );
    start(
        "podcasts",
        Box::pin(podcasts::run(
            Arc::clone(&db),
            Arc::clone(&nabd),
            reload.clone(),
        )),
    );
    start(
        "messages",
        Box::pin(messages::run(
            Arc::clone(&db),
            Arc::clone(&nabd),
            reload.clone(),
        )),
    );
    start(
        "birthdays",
        Box::pin(birthdays::run(
            Arc::clone(&db),
            Arc::clone(&nabd),
            reload.clone(),
        )),
    );
    start(
        "clock",
        Box::pin(services::clock::run(
            Arc::clone(&db),
            Arc::clone(&nabd),
            nabd_state,
            reload.clone(),
        )),
    );
    start(
        "taichi",
        Box::pin(random::run(
            Kind::Taichi,
            Arc::clone(&db),
            Arc::clone(&nabd),
            reload.clone(),
        )),
    );
    start(
        "surprises",
        Box::pin(random::run(
            Kind::Surprise,
            Arc::clone(&db),
            Arc::clone(&nabd),
            reload.clone(),
        )),
    );
    start(
        "radio, webhook and IFTTT",
        Box::pin(services::tags::run(Arc::clone(&db), Arc::clone(&nabd))),
    );
    start(
        "magic 8 ball",
        Box::pin(services::interactive::eightball(
            Arc::clone(&db),
            reload.clone(),
        )),
    );
    start(
        "books",
        Box::pin(services::interactive::books(Arc::clone(&db))),
    );
    start(
        "mastodon",
        Box::pin(services::mastodon::run(Arc::clone(&db), reload.clone())),
    );
    start(
        "warren",
        Box::pin(warren::run(
            Arc::clone(&db),
            Arc::clone(&nabd),
            reload.clone(),
        )),
    );
    start(
        "welcome by phone",
        Box::pin(presence::run(
            Arc::clone(&db),
            Arc::clone(&nabd),
            reload.clone(),
        )),
    );
    start(
        "air quality",
        Box::pin(info::run(
            AirQuality::new()?,
            Arc::clone(&db),
            Arc::clone(&nabd),
            reload.clone(),
        )),
    );
    start(
        "weather",
        Box::pin(info::run(
            Weather::new()?,
            Arc::clone(&db),
            Arc::clone(&nabd),
            reload,
        )),
    );

    info!(
        version = env!("CARGO_PKG_VERSION"),
        services = services.len(),
        "nabz started"
    );
    let reloads = async {
        while usr1.recv().await.is_some() {
            info!("reloading settings");
            reload_sender.send_replace(());
        }
    };
    tokio::select! {
        Some(ended) = services.join_next() => {
            // A service never ends by itself: an error (systemd restarts us).
            let (name, result) = ended.context("a service panicked")?;
            match result {
                Ok(()) => bail!("service {name} stopped"),
                Err(error) => return Err(error.context(format!("service {name} failed"))),
            }
        }
        result = nabd_reader.run() => result?,
        _ = db_task => bail!("PostgreSQL connection lost"),
        () = reloads => {}
        _ = term.recv() => info!("stopping"),
    }
    Ok(())
}

async fn check() -> Result<()> {
    let (db, _db_task) = db::connect().await?;
    // No row yet on a new database: the card creates it.
    let row = db
        .query_opt(
            "SELECT bot_username FROM nabtelegramd_config WHERE id = 1",
            &[],
        )
        .await
        .context("reading the Telegram settings")?;
    let bot: String = row
        .map(|row| row.try_get(0))
        .transpose()?
        .unwrap_or_default();
    info!(bot, "PostgreSQL: ok");

    let (_nabd, mut state, reader) = nabd::Nabd::connect(nabd::ADDRESS, &[]).await?;
    tokio::select! {
        changed = state.changed() => changed?,
        result = reader.run() => result?,
    }
    info!(state = ?state.borrow(), "nabd: ok");

    let status = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()?
        .get("https://api.telegram.org/")
        .send()
        .await
        .context("HTTPS to api.telegram.org")?
        .status();
    info!(%status, "HTTPS (rustls): ok");
    Ok(())
}
