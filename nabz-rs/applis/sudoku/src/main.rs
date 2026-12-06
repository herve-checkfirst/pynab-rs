//! nabz-sudoku: a game of Sudoku in the browser, which the rabbit plays
//! along with; the first third-party application of nabz
//! (docs/applications-tierces.md, docs/sudoku.md).
//!
//! Started by systemd at the first request on its socket
//! (`nabz-appli-sudoku.socket`, `LISTEN_FDS`), under a user of its own
//! (`DynamicUser`); stops once idle; the game is kept in the state folder
//! of the unit (`STATE_DIRECTORY`).

mod game;
mod grid;
mod rabbit;
mod web;

use std::net::SocketAddr;
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use listenfd::ListenFd;
use nabclient::{Event, next_event};
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::broadcast;

use crate::game::{Game, Saves, Store};
use crate::grid::Level;
use crate::rabbit::Rabbit;
use crate::web::Shared;

/// Stop after this long without a request of the page (variable
/// `NABZ_SUDOKU_IDLE_EXIT_S`, 0: never).
const IDLE_EXIT: Duration = Duration::from_secs(20 * 60);
/// How often idleness is checked, at most.
const IDLE_CHECK: Duration = Duration::from_secs(30);
/// Time left to the link to nabd to send the removal of the progress info
/// before the program ends.
const INFO_REMOVAL_DELAY: Duration = Duration::from_millis(300);

#[derive(Parser)]
#[command(about = "Sudoku of the Nabaztag, a third-party application of nabz")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Serve the game: on the socket of systemd, or on --listen.
    Serve {
        /// TCP address, for development (e.g. 127.0.0.1:8001).
        #[arg(long)]
        listen: Option<SocketAddr>,
    },
    /// Draw grids and tell how long it took (to measure the Pi Zero).
    Generate {
        #[arg(long, default_value = "hard", value_parser = parse_level)]
        level: Level,
        #[arg(long, default_value_t = 10)]
        count: usize,
    },
}

fn parse_level(name: &str) -> Result<Level, String> {
    Level::parse(name).ok_or_else(|| "easy, medium or hard".to_owned())
}

/// Settings, from the environment (the unit).
struct Settings {
    /// `STATE_DIRECTORY`, set by systemd (`StateDirectory=`).
    state_dir: PathBuf,
    idle_exit: Option<Duration>,
}

impl Settings {
    fn from_env() -> Result<Settings> {
        let var = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        let state_dir = var("STATE_DIRECTORY")
            // Several folders are separated by colons: the first.
            .and_then(|dirs| dirs.split(':').next().map(PathBuf::from))
            .context("STATE_DIRECTORY: the state folder (StateDirectory= of the unit)")?;
        let idle_exit = match var("NABZ_SUDOKU_IDLE_EXIT_S") {
            None => Some(IDLE_EXIT),
            Some(seconds) => {
                let seconds: u64 = seconds
                    .parse()
                    .map_err(|_| anyhow::anyhow!("NABZ_SUDOKU_IDLE_EXIT_S: a number of seconds"))?;
                (seconds > 0).then(|| Duration::from_secs(seconds))
            }
        };
        Ok(Settings {
            state_dir,
            idle_exit,
        })
    }
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .without_time()
        .init();
    match Cli::parse().command {
        Command::Serve { listen } => {
            let settings = Settings::from_env()?;
            // The socket of systemd, taken before anything else runs (and
            // its variables read before any thread starts).
            let socket = ListenFd::from_env()
                .take_unix_listener(0)
                .context("socket of systemd")?;
            // One core on a Pi Zero: one thread, and one more at most for
            // the grids and the saves (TasksMax of the unit).
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .max_blocking_threads(1)
                .build()?
                .block_on(serve(settings, socket, listen))
        }
        Command::Generate { level, count } => {
            generate(level, count);
            Ok(())
        }
    }
}

fn generate(level: Level, count: usize) {
    let mut rng = fastrand::Rng::new();
    let start = Instant::now();
    for _ in 0..count {
        let begin = Instant::now();
        let puzzle = grid::generate(level, &mut rng);
        println!(
            "{} {} clues {} ms",
            String::from(puzzle.clues),
            puzzle.clues.filled(),
            begin.elapsed().as_millis()
        );
    }
    let total = start.elapsed();
    println!(
        "{count} grids ({level:?}): {} ms on average",
        total.as_millis() / u128::try_from(count.max(1)).unwrap_or(1)
    );
}

async fn serve(
    settings: Settings,
    socket: Option<UnixListener>,
    listen: Option<SocketAddr>,
) -> Result<()> {
    let store = Store::new(&settings.state_dir);
    let saved = store.load();
    let (saves, saving) = Saves::new(store);
    let saving = tokio::spawn(saving);
    let is_new = saved.is_none();
    let game = match saved {
        Some(game) => game,
        None => {
            tracing::info!("no saved game: a new one");
            let mut rng = fastrand::Rng::new();
            let puzzle =
                tokio::task::spawn_blocking(move || grid::generate(Level::Medium, &mut rng))
                    .await?;
            Game::new(Level::Medium, puzzle, web::now())
        }
    };
    let (rabbit, events) = Rabbit::connect(nabclient::ADDRESS);
    let shared = Arc::new(Shared::new(game, saves, rabbit));
    if is_new {
        shared.queue_save();
    }
    let playing = tokio::spawn(play_along(Arc::clone(&shared), events));
    let shutdown = stop_signal(Arc::clone(&shared), settings.idle_exit);
    let routes = web::router(Arc::clone(&shared));
    if let Some(socket) = socket {
        socket.set_nonblocking(true)?;
        let listener = tokio::net::UnixListener::from_std(socket)?;
        tracing::info!("serving on the socket of systemd");
        axum::serve(listener, routes)
            .with_graceful_shutdown(shutdown)
            .await?;
    } else if let Some(address) = listen {
        let listener = tokio::net::TcpListener::bind(address)
            .await
            .with_context(|| format!("{address}"))?;
        tracing::info!(%address, "serving");
        axum::serve(listener, routes)
            .with_graceful_shutdown(shutdown)
            .await?;
    } else {
        bail!("no socket: start through nabz-appli-sudoku.socket, or give --listen");
    }
    playing.abort();
    // The LEDs of the rabbit no longer show the game; the last change is
    // written.
    shared.rabbit.show_progress(None);
    shared.finish_saving();
    let (saved, ()) = tokio::join!(saving, tokio::time::sleep(INFO_REMOVAL_DELAY));
    saved?;
    Ok(())
}

/// The rabbit's side: its button (a click: a hint), and the progress shown
/// again at each connection to nabd.
async fn play_along(shared: Arc<Shared>, mut events: broadcast::Receiver<Event>) {
    let mut connected = shared.rabbit.connected();
    if *connected.borrow_and_update() {
        shared.show_progress();
    }
    loop {
        tokio::select! {
            changed = connected.changed() => {
                if changed.is_err() {
                    return;
                }
                if *connected.borrow_and_update() {
                    shared.show_progress();
                }
            }
            event = next_event(&mut events) => match event {
                Some(Event::Button(button)) if button == "click" => shared.button_hint(),
                Some(_) => {}
                None => return,
            },
        }
    }
}

/// Resolves on SIGTERM, SIGINT, or after `idle_exit` without requests.
async fn stop_signal(shared: Arc<Shared>, idle_exit: Option<Duration>) {
    let idle = async {
        let Some(limit) = idle_exit else {
            return std::future::pending().await;
        };
        loop {
            tokio::time::sleep(limit.min(IDLE_CHECK)).await;
            if shared.activity.idle_for() >= limit {
                tracing::info!("no request for {} s: stopping", limit.as_secs());
                return;
            }
        }
    };
    let terminate = async {
        match signal(SignalKind::terminate()) {
            Ok(mut terminate) => {
                terminate.recv().await;
            }
            Err(error) => {
                tracing::warn!(%error, "SIGTERM not handled");
                std::future::pending::<()>().await;
            }
        }
    };
    tokio::select! {
        () = idle => {}
        () = terminate => tracing::info!("SIGTERM: stopping"),
        _ = tokio::signal::ctrl_c() => tracing::info!("SIGINT: stopping"),
    }
    shared.close();
}

#[cfg(test)]
mod tests {
    /// The manifest is at the version of the crate (to raise with it); the
    /// folder names the program (`nabz-<name>`) and the path of the page.
    #[test]
    fn manifeste() -> anyhow::Result<()> {
        let manifest: serde_json::Value = serde_json::from_str(include_str!("../manifeste.json"))?;
        assert_eq!(manifest["version"], env!("CARGO_PKG_VERSION"));
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        assert_eq!(env!("CARGO_BIN_NAME"), format!("nabz-{folder}"));
        assert_eq!(crate::web::PREFIX, format!("/applis/{folder}"));
        Ok(())
    }
}
