//! nabd in Rust (pynab's nabd; voice commands by nabz-kws, see voice.rs).
//!
//!   nabd-rs run [--pidfile F] [--simulated]
//!                              the daemon; --simulated (or NABD_SIMULATED=1):
//!                              on the simulated hardware of a machine
//!                              without the card, see hw::should_simulate
//!   nabd-rs boot start|stop    LEDs at boot and at shutdown (nabboot.service)
//!   nabd-rs decode             (hidden) the decoder of the sounds, started by
//!                              the daemon: see hw/sound.rs
//!   nabd-rs sink               (hidden) the player of the simulated
//!                              hardware, instead of aplay: see hw/sound.rs
//!
//! Hardware tests, run by hand on the rabbit with nabd stopped (it holds
//! the devices):
//!
//!   nabd-rs test leds      colours on each LED
//!   nabd-rs test ears      positions, then a move of each ear
//!   nabd-rs test sound F   plays a sound (file or URL) as the daemon
//!   nabd-rs test button    shows the gestures for 40 s
//!   nabd-rs test nfc       shows the tags put on the nose (30 s), NFC
//!                          reader (2022 card) or RFID reader (2019 cards)

use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};

mod boot;
mod choreography;
mod config;
mod hw;
mod micro;
mod nabd;
mod ndef;
mod nfc;
mod perform;
mod resources;
mod settings;
mod signature;
mod tone;
mod voice;

#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Top,
}

#[derive(Subcommand)]
enum Top {
    /// The daemon.
    Run {
        #[arg(long, default_value = "/run/nabd.pid")]
        pidfile: PathBuf,
        /// Run on simulated hardware (also NABD_SIMULATED=1); refused on a
        /// real rabbit.
        #[arg(long)]
        simulated: bool,
    },
    /// LEDs at boot and at shutdown, and the driver of the tag reader, NFC
    /// or RFID (as pynab's nabboot).
    Boot {
        #[arg(value_enum)]
        action: BootAction,
    },
    /// Hardware tests (nabd stopped).
    #[command(subcommand)]
    Test(Test),
    /// Decodes a sound from the standard input to the standard output, for
    /// the daemon (hw/sound.rs).
    #[command(hide = true)]
    Decode {
        /// Extension of the sound, a hint of its format.
        #[arg(long)]
        extension: Option<String>,
        /// Where to start, in seconds from the start of the sound.
        #[arg(long)]
        start: Option<f64>,
        /// The music of a phone: raw S16_LE at RATE and CHANNELS (from
        /// bluealsa-cli), cut into chunks without decoding.
        #[arg(long, num_args = 2, value_names = ["RATE", "CHANNELS"], conflicts_with_all = ["extension", "start"])]
        raw: Option<Vec<u32>>,
    },
    /// Reads raw S16_LE samples from standard input at the pace they would
    /// play, and discards them: stands in for aplay on the simulated
    /// hardware and takes its format arguments (see hw/sound.rs).
    #[command(hide = true)]
    Sink {
        /// Type of the input: raw only.
        #[arg(short = 't', value_parser = ["raw"])]
        kind: String,
        /// Format of the samples: S16_LE only.
        #[arg(short = 'f', value_parser = ["S16_LE"])]
        format: String,
        /// Sample rate (Hz).
        #[arg(short = 'r')]
        rate: u32,
        /// Number of channels.
        #[arg(short = 'c')]
        channels: u32,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum BootAction {
    Start,
    Stop,
}

#[derive(Subcommand)]
enum Test {
    /// Colours on each LED.
    Leds,
    /// Positions, then a move of each ear.
    Ears,
    /// Plays a sound (file or URL) as the daemon.
    Sound { file: PathBuf },
    /// Shows the gestures for 40 s.
    Button,
    /// Shows the tags put on the nose (30 s): NFC reader (2022 card) or
    /// RFID reader (2019 cards).
    Nfc,
}

/// Opening the devices fails if nabd holds them, or without root.
const DEVICES_BUSY: &str = "(root? nabd-rs stopped?)";

fn main() -> Result<()> {
    let filter =
        tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .without_time()
        .init();
    match Cli::parse().command {
        Top::Run { pidfile, simulated } => {
            let simulated = simulated
                || std::env::var_os("NABD_SIMULATED").is_some_and(|value| {
                    value == "1" || {
                        tracing::warn!(?value, "NABD_SIMULATED ignored: only 1 asks for it");
                        false
                    }
                });
            runtime()?.block_on(run(&pidfile, simulated))
        }
        Top::Boot {
            action: BootAction::Start,
        } => boot::start(),
        Top::Boot {
            action: BootAction::Stop,
        } => boot::stop(),
        Top::Test(Test::Leds) => test_leds(),
        Top::Test(Test::Ears) => test_ears(),
        Top::Test(Test::Sound { file }) => runtime()?.block_on(test_sound(&file)),
        Top::Test(Test::Button) => runtime()?.block_on(test_button()),
        Top::Test(Test::Nfc) => runtime()?.block_on(nfc::test()),
        Top::Decode {
            raw: Some(format), ..
        } => match format[..] {
            [rate, channels] => hw::sound::decode_raw(rate, channels),
            _ => anyhow::bail!("--raw RATE CHANNELS"),
        },
        Top::Decode {
            extension, start, ..
        } => hw::sound::decode(extension.as_deref(), start),
        Top::Sink { rate, channels, .. } => hw::sound::sink(rate, channels),
    }
}

/// One thread: the Pi Zero has one core (blocking work goes to tokio's pool).
fn runtime() -> Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?)
}

async fn run(pidfile: &Path, simulated: bool) -> Result<()> {
    let hw::Opened {
        hw,
        release_leds: _release_leds,
        reader,
        model,
        mut ears_moved,
        mut button_events,
        mut tags,
        mut gestures,
    } = if hw::should_simulate(simulated, Path::new("/")) {
        hw::Hardware::simulated()
    } else {
        // First: it may sleep, blocking the only thread of the runtime,
        // while the rabbit's drivers load; nothing else may run yet.
        hw::Hardware::open()
    };
    let model_name = model.name;
    // Without it nabd still runs, but plays no sound nor choreography of
    // the services: say why at once.
    if !hw.data_dir.is_dir() {
        tracing::error!(
            "data directory {} missing: no sound nor choreography of the services",
            resources::DATA_DIR
        );
    }
    hw.leds.starting();
    let listener = tokio::net::TcpListener::bind(nabd::ADDRESS)
        .await
        .with_context(|| format!("listening on {}", nabd::ADDRESS))?;
    if let Err(error) = std::fs::write(pidfile, format!("{}\n", std::process::id())) {
        tracing::warn!(%error, "pid file");
    }
    let micro = micro::Micro::from_env();
    // mixerd may still be paused if nabd-rs stopped during a take.
    micro.resume_mixerd();
    // No voice commands without a microphone (simulated hardware).
    let kws = if model.simulated {
        None
    } else {
        voice::Kws::from_env()
    };
    let daemon = nabd::Nabd::new(hw, reader, model, kws, micro);
    tokio::spawn(Arc::clone(&daemon).idle_worker());
    // The settings chosen on the Rabbit page: the locale, the heartbeat,
    // the actions of the gestures and the correction of the room, each read
    // until it is (PostgreSQL may start after nabd-rs). French, violet, no
    // action and the default correction until then.
    for slot in config::Slot::ALL {
        let target = Arc::clone(&daemon);
        tokio::spawn(async move { target.read_at_start(slot).await });
    }
    let target = Arc::clone(&daemon);
    tokio::spawn(async move {
        while let Some(event) = button_events.recv().await {
            target.button_event(event);
        }
    });
    let target = Arc::clone(&daemon);
    tokio::spawn(async move {
        while let Some(ear) = ears_moved.recv().await {
            target.ear_moved(ear);
        }
    });
    let target = Arc::clone(&daemon);
    tokio::spawn(async move {
        while let Some(detection) = tags.recv().await {
            target.rfid_event(detection);
        }
    });
    let target = Arc::clone(&daemon);
    tokio::spawn(async move {
        while let Some(gesture) = gestures.recv().await {
            target.gesture_event(gesture);
        }
    });
    tracing::info!(model = model_name, "nabd ready");
    let applis = nabd::applis_listener(Path::new(nabclient::APPLIS_SOCKET));
    let result = nabd::listen(daemon, listener, applis).await;
    let _ = std::fs::remove_file(pidfile);
    let _ = std::fs::remove_file(nabclient::APPLIS_SOCKET);
    result
}

fn test_leds() -> Result<()> {
    let mut leds =
        ws281x_sys::Leds::open().with_context(|| format!("opening the LEDs {DEVICES_BUSY}"))?;
    let colours = [
        ("rouge", (255, 0, 0)),
        ("vert", (0, 255, 0)),
        ("bleu", (0, 0, 255)),
        ("blanc", (255, 255, 255)),
    ];
    let names = ["nez", "gauche", "centre", "droite", "bas"];
    for (name, colour) in colours {
        println!("toutes les LED en {name}");
        for index in 0..ws281x_sys::COUNT {
            leds.set(index, colour)?;
        }
        leds.show()?;
        sleep(Duration::from_secs(2));
    }
    for (index, name) in names.iter().enumerate() {
        println!("LED {name} seule, en violet");
        for other in 0..ws281x_sys::COUNT {
            leds.set(
                other,
                if other == index {
                    (255, 0, 255)
                } else {
                    (0, 0, 0)
                },
            )?;
        }
        leds.show()?;
        sleep(Duration::from_secs(1));
    }
    strip_off(&mut leds)?;
    println!("éteintes");
    Ok(())
}

/// The five LEDs off.
fn strip_off(leds: &mut ws281x_sys::Leds) -> Result<()> {
    for index in 0..ws281x_sys::COUNT {
        leds.set(index, hw::leds::BLACK)?;
    }
    leds.show()?;
    Ok(())
}

/// Position of an ear (0-16), None if unknown: "?" then one byte back.
fn ear_position(ear: &mut std::fs::File) -> Result<Option<u8>> {
    ear.write_all(b"?")?;
    let mut byte = [0u8; 1];
    ear.read_exact(&mut byte)?;
    Ok((byte[0] != 0xFF).then_some(byte[0]))
}

fn test_ears() -> Result<()> {
    for index in 0..2 {
        let side = if index == 0 { "gauche" } else { "droite" };
        let path = format!("/dev/ear{index}");
        let mut ear = match OpenOptions::new().read(true).write(true).open(&path) {
            Ok(ear) => ear,
            Err(error) => {
                println!("oreille {side} : {path} indisponible ({error})");
                continue;
            }
        };
        // A broken ear is refused by the driver (pynab: "apparently broken").
        let result = (|| -> Result<()> {
            println!("oreille {side} : position {:?}", ear_position(&mut ear)?);
            for target in [8u8, 0] {
                println!("oreille {side} : vers la position {target}");
                ear.write_all(&[b'>', target])?;
                // "." blocks until the motor stops.
                ear.write_all(b".")?;
                println!("oreille {side} : position {:?}", ear_position(&mut ear)?);
            }
            Ok(())
        })();
        if let Err(error) = result {
            println!("oreille {side} : cassée selon le pilote ({error})");
        }
    }
    Ok(())
}

/// Plays a sound with the daemon's player (on hw::sound::DEVICE).
async fn test_sound(file: &Path) -> Result<()> {
    let location = file.to_str().context("file name not in UTF-8")?;
    println!("{location} sur {}", hw::sound::DEVICE);
    let sound = hw::sound::Sound::default();
    let started = Instant::now();
    sound.start(location);
    let outcome = sound.wait(None).await;
    println!("{outcome:?} en {:.1} s", started.elapsed().as_secs_f32());
    Ok(())
}

/// Shows the gestures of the button (as the daemon sees them) for 40 s:
/// LEDs green while listening, blue nose while pressed.
async fn test_button() -> Result<()> {
    use hw::leds::{Leds, NOSE};
    const SECONDS: u64 = 40;
    const GREEN: hw::leds::Rgb = (0, 160, 0);
    const BLUE: hw::leds::Rgb = (0, 0, 255);
    let strip =
        ws281x_sys::Leds::open().with_context(|| format!("opening the LEDs {DEVICES_BUSY}"))?;
    let leds = Leds::start(strip);
    let _release_leds = leds.close_on_drop();
    let (presses, mut gestures) = tokio::sync::mpsc::unbounded_channel();
    hw::button::start(presses).with_context(|| format!("opening the button {DEVICES_BUSY}"))?;
    leds.set_all(GREEN);
    println!("appuie sur le bouton ({SECONDS} s)…");
    let started = tokio::time::Instant::now();
    let deadline = started + Duration::from_secs(SECONDS);
    while let Ok(Some(gesture)) = tokio::time::timeout_at(deadline, gestures.recv()).await {
        println!("{:5.2} s : {gesture}", started.elapsed().as_secs_f32());
        match gesture {
            "down" => leds.set(NOSE, BLUE),
            "up" => leds.set(NOSE, GREEN),
            _ => {}
        }
    }
    leds.off();
    Ok(())
}
