//! nabz: daemon of the nabz services of the Nabaztag, in Rust.
//!
//! Replaces, in one process, the Python daemons of pynab: our own services
//! (nabtelegramd, nabmessagesd, nabbirthdayd) and the upstream ones (clock,
//! weather, air quality, tai chi, surprises, radio, webhook, IFTTT, Magic 8
//! Ball, interactive books, Mastodon). Their settings rows are in
//! nabweb-rs, which writes the same PostgreSQL tables as pynab's Django
//! interface did: the daemon reads and writes them, and speaks to nabd with
//! the same JSON protocol. New in nabz: podcasts, MQTT, the welcome by
//! phone (src/presence, which asks the Bluetooth daemon nabz-bt), the
//! warren (src/warren: families of rabbits that move their ears together
//! through Nostr relays), and the commands of the people allowed in its
//! row (src/people, through Nostr; src/commands, shared with Telegram).

mod actions;
mod birthdays;
mod choreographies;
mod climate;
mod commands;
mod db;
mod http;
mod librivox;
mod messages;
mod mqtt;
mod nabd;
mod nostr_hub;
mod people;
mod podcasts;
mod presence;
mod scheduled;
mod services;
mod song;
mod telegram;
#[cfg(test)]
mod testdb;
mod voice;
mod warren;
mod weather_query;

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
    climate::SUBSCRIPTION,
];

/// What every service may need; each start gets its own copies.
#[derive(Clone)]
struct Shared {
    db: Arc<tokio_postgres::Client>,
    nabd: Arc<nabd::Nabd>,
    state: watch::Receiver<Option<String>>,
    reload: watch::Receiver<()>,
    /// The reload of the two services of the scheduled messages (saying
    /// them, preparing their voices): at every reload, and alone when a
    /// command schedules or cancels one (`Common.scheduled_changed`), or
    /// when an audio book is left at another chapter (the voice of its
    /// resumption).
    scheduled_reload: watch::Receiver<()>,
    /// The Nostr hub: shared by every service that speaks Nostr (the warren,
    /// the people, the doorbell of the messages), no connection until one
    /// asks for relays.
    nostr: nostr_hub::Hub,
    /// What the commands share (Telegram, Nostr): the texts to say (also
    /// MQTT's), the questions to Météo-France, the ears asked of the warren.
    commands: commands::world::Common,
    /// The texts of `commands.speaker`, for the service that says them.
    texts: messages::Texts,
    /// The requests of `commands.songs`, for the song recognition.
    songs_asked: song::Asked,
}

impl Shared {
    fn new(
        db: Arc<tokio_postgres::Client>,
        nabd: Arc<nabd::Nabd>,
        state: watch::Receiver<Option<String>>,
        reload: &Arc<watch::Sender<()>>,
        scheduled_reload: &Arc<watch::Sender<()>>,
        nostr: nostr_hub::Hub,
    ) -> Result<Shared> {
        let (speaker, texts) = messages::Speaker::new();
        let (songs, songs_asked) = song::Requests::new();
        Ok(Shared {
            db,
            nabd,
            state,
            reload: reload.subscribe(),
            scheduled_reload: scheduled_reload.subscribe(),
            nostr,
            commands: commands::world::Common {
                speaker,
                weather: Arc::new(weather_query::WeatherQueries::new()?),
                ears: warren::AskedEars::new(),
                scheduled_changed: Arc::clone(scheduled_reload),
                songs,
            },
            texts,
            songs_asked,
        })
    }
}

/// Starts every service, each supervised: one that fails is started again
/// later (after `pause`, doubled up to `services::RESTART_PAUSE_MAX`), the
/// others go on (services::supervise).
fn start_services(
    shared: Shared,
    pause: std::time::Duration,
) -> tokio::task::JoinSet<std::convert::Infallible> {
    use services::info::{self, airquality::AirQuality, weather::Weather};
    use services::random::{self, Kind};

    let mut services = tokio::task::JoinSet::new();
    let mut start = |name: &'static str, service: fn(Shared) -> services::Service| {
        let shared = shared.clone();
        services.spawn(services::supervise(
            name,
            move || {
                let mut shared = shared.clone();
                // A service (started again) reads its settings first: a
                // reload asked before is not one for it.
                shared.reload.mark_unchanged();
                shared.scheduled_reload.mark_unchanged();
                service(shared)
            },
            pause,
            services::RESTART_PAUSE_MAX,
        ));
    };
    start("telegram", |s| {
        Box::pin(telegram::run(s.db, s.nabd, s.state, s.commands, s.reload))
    });
    start("MQTT", |s| {
        Box::pin(mqtt::run(
            s.db,
            s.nabd,
            s.state,
            s.commands.speaker,
            s.reload,
        ))
    });
    start("texts said", |s| {
        Box::pin(messages::speak(s.db, s.nabd, s.texts))
    });
    start("podcasts", |s| {
        Box::pin(podcasts::run(s.db, s.nabd, s.reload))
    });
    start("messages", |s| {
        Box::pin(messages::run(s.db, s.nabd, s.nostr, s.reload))
    });
    start("birthdays", |s| {
        Box::pin(birthdays::run(s.db, s.nabd, s.reload))
    });
    start("voices prepared", |s| {
        Box::pin(messages::prepare::run(s.db, s.scheduled_reload))
    });
    start("scheduled messages", |s| {
        Box::pin(scheduled::run(s.db, s.nabd, s.scheduled_reload))
    });
    start("clock", |s| {
        Box::pin(services::clock::run(s.db, s.nabd, s.state, s.reload))
    });
    start("taichi", |s| {
        Box::pin(random::run(Kind::Taichi, s.db, s.nabd, s.reload))
    });
    start("surprises", |s| {
        Box::pin(random::run(Kind::Surprise, s.db, s.nabd, s.reload))
    });
    start("radio, webhook and IFTTT", |s| {
        Box::pin(services::tags::run(s.db, s.nabd))
    });
    start("magic 8 ball", |s| {
        Box::pin(services::interactive::eightball(s.db, s.reload))
    });
    start("books", |s| Box::pin(services::interactive::books(s.db)));
    start("librivox catalogue", |s| {
        Box::pin(librivox::run(s.db, s.reload))
    });
    start("audio books", |s| {
        Box::pin(services::interactive::librivox(
            s.db,
            s.reload,
            s.commands.scheduled_changed,
        ))
    });
    start("song recognition", |s| {
        Box::pin(song::run(
            s.db,
            s.nabd,
            s.commands.speaker,
            s.songs_asked,
            s.reload,
        ))
    });
    start("mastodon", |s| {
        Box::pin(services::mastodon::run(s.db, s.reload))
    });
    start("warren", |s| {
        Box::pin(warren::run(
            s.db,
            s.nabd,
            s.nostr,
            s.commands.ears,
            s.reload,
        ))
    });
    start("people", |s| {
        Box::pin(people::run(
            s.db, s.nabd, s.state, s.nostr, s.commands, s.reload,
        ))
    });
    start("Welcome home", |s| {
        Box::pin(presence::run(s.db, s.nabd, s.reload))
    });
    start("air quality", |s| {
        Box::pin(async move { info::run(AirQuality::new()?, s.db, s.nabd, s.reload).await })
    });
    start("room", |s| Box::pin(climate::run(s.db, s.nabd, s.state)));
    start("weather", |s| {
        Box::pin(async move { info::run(Weather::new()?, s.db, s.nabd, s.reload).await })
    });
    services
}

async fn run() -> Result<()> {
    // First of all: the settings cards may ask for a reload (SIGUSR1, sent by
    // systemctl kill) while nabz is still connecting; the default action
    // would kill it.
    let mut usr1 = signal(SignalKind::user_defined1())?;
    let mut term = signal(SignalKind::terminate())?;
    let (db, db_task) = db::connect().await?;
    let (nabd, nabd_state, nabd_reader) = nabd::Nabd::connect(nabd::ADDRESS, SUBSCRIPTIONS).await?;
    let nabd = Arc::new(nabd);
    let reload = Arc::new(watch::Sender::new(()));
    let scheduled_reload = Arc::new(watch::Sender::new(()));
    tokio::spawn(services::clock::watch_synchronization());
    let nostr = nostr_hub::Hub::new()?;
    // The key of the rabbit, for the relays that ask it (NIP-42), whichever
    // service speaks Nostr: the warren reads the same file. A file on the
    // SD card (fsync when made): away from the loop.
    let key = tokio::task::spawn_blocking(|| {
        nostr_hub::identity::load_or_create(&services::data_path(nostr_hub::identity::KEY_DIR))
    })
    .await?;
    match key {
        Ok(keys) => nostr.set_keys(&keys),
        Err(error) => tracing::warn!("nostr hub: no key ({error:#})"),
    }

    let mut services = start_services(
        Shared::new(db, nabd, nabd_state, &reload, &scheduled_reload, nostr)?,
        services::RESTART_PAUSE,
    );
    info!(
        version = env!("CARGO_PKG_VERSION"),
        services = services.len(),
        "nabz started"
    );
    let reloads = async {
        while usr1.recv().await.is_some() {
            info!("reloading settings");
            reload.send_replace(());
            scheduled_reload.send_replace(());
        }
    };
    tokio::select! {
        Some(ended) = services.join_next() => {
            // A supervisor never ends (services::supervise).
            match ended.context("a service supervisor panicked")? {}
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

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::Duration;

    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    use super::*;

    /// The logs of the test, kept to be read.
    #[derive(Clone, Default)]
    struct Logs(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for Logs {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if let Ok(mut logs) = self.0.lock() {
                logs.extend_from_slice(bytes);
            }
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// A fake nabd on its address: the state "idle" on each connection,
    /// then whatever nabz sends is read and dropped.
    async fn fake_nabd() -> Result<()> {
        let listener = tokio::net::TcpListener::bind(nabd::ADDRESS).await?;
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let (reader, mut writer) = stream.into_split();
                    writer
                        .write_all(b"{\"type\":\"state\",\"state\":\"idle\"}\n")
                        .await?;
                    let mut lines = BufReader::new(reader).lines();
                    while lines.next_line().await?.is_some() {}
                    anyhow::Ok(())
                });
            }
        });
        Ok(())
    }

    /// The test that was missing (a rabbit installed from the image went
    /// round in circles: « no weather settings »): on a new database, made
    /// by the migrations of nabweb-rs alone, every service starts and keeps
    /// running, none fails.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: nabweb-rs/test-web.sh"]
    async fn every_service_runs_on_a_new_database_postgres() -> Result<()> {
        let logs = Logs::default();
        let writer = logs.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .finish();
        let _logging = tracing::subscriber::set_default(subscriber);
        let db = Arc::new(testdb::scratch_database("nabz_base_neuve").await?);
        fake_nabd().await?;
        let (nabd, state, reader) = nabd::Nabd::connect(nabd::ADDRESS, SUBSCRIPTIONS).await?;
        tokio::spawn(reader.run());
        let reload = Arc::new(watch::Sender::new(()));
        let scheduled_reload = Arc::new(watch::Sender::new(()));
        let shared = Shared::new(
            db,
            Arc::new(nabd),
            state,
            &reload,
            &scheduled_reload,
            nostr_hub::Hub::new()?,
        )?;
        // A message scheduled by a command wakes the two services of the
        // scheduled messages, not the others.
        shared.commands.scheduled_changed.send_replace(());
        assert!(shared.scheduled_reload.has_changed()?);
        assert!(!shared.reload.has_changed()?);
        let mut services = start_services(shared, Duration::from_secs(3600));
        assert_eq!(services.len(), 24);
        tokio::time::sleep(Duration::from_secs(5)).await;
        services.abort_all();
        let logs = logs
            .0
            .lock()
            .map(|logs| String::from_utf8_lossy(&logs).into_owned())
            .unwrap_or_default();
        for failure in ["service failed", "service stopped", "service panicked"] {
            assert!(!logs.contains(failure), "{logs}");
        }
        Ok(())
    }
}
