//! Tools of the keyword model, on the server (training) and on the rabbit
//! (recognition).
//!
//!   nabz-kws dataset --speech DIR [--background DIR] --out DIR   training set
//!   nabz-kws classify MODEL CLASSES.json FILE…                  recognise files
//!   nabz-kws bench MODEL [N]                                    speed and memory
//!   nabz-kws listen [--model M] [--classes C] [--rate R] …      raw PCM on stdin
//!   nabz-kws micro measure [--json] [--channels N]              microphone levels
//!
//! `listen` is run by nabd-rs while the button is held: arecord writes
//! into its stdin, and at the end of the input it writes one JSON line,
//! `{"class":"meteo","probability":0.97}`, and exits with 0 (another code:
//! no recognition).
//!
//! `micro measure` is run by nabd-rs for the "Micro" page of nabweb-rs:
//! raw PCM (S16_LE, 16 kHz) on stdin, the levels of each channel on stdout.

use std::io::Read;
use std::path::PathBuf;
use std::time::Instant;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};

use kws::{audio, dataset, features, listen, micro, model::Model};

#[derive(Parser)]
#[command(name = "nabz-kws", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Builds the training set (features of augmented examples).
    Dataset {
        #[arg(long)]
        speech: PathBuf,
        #[arg(long)]
        background: Option<PathBuf>,
        #[arg(long)]
        out: PathBuf,
        /// Changed copies of each example.
        #[arg(long, default_value_t = 8)]
        variants: usize,
        /// Windows of background only (class "silence").
        #[arg(long, default_value_t = 1500)]
        silences: usize,
        #[arg(long, default_value_t = 42)]
        seed: u64,
    },
    /// Recognises recordings: best class and its probability.
    Classify {
        model: PathBuf,
        meta: PathBuf,
        files: Vec<PathBuf>,
    },
    /// Inference time and memory, on random features.
    Bench {
        model: PathBuf,
        #[arg(default_value_t = 20)]
        runs: usize,
    },
    /// Recognises raw PCM (S16_LE) read on stdin until its end: one JSON
    /// line on stdout.
    Listen {
        #[arg(long, default_value = "/opt/nabz/share/kws/kws.onnx")]
        model: PathBuf,
        #[arg(long, default_value = "/opt/nabz/share/kws/kws.json")]
        classes: PathBuf,
        /// Sampling rate of the input (Hz).
        #[arg(long, default_value_t = 16_000)]
        rate: u32,
        /// Interleaved channels of the input.
        #[arg(long, default_value_t = 2)]
        channels: u16,
        /// Channel analysed (0 = left): the left one of the rabbit is noisy.
        #[arg(long, default_value_t = 1)]
        channel: u16,
    },
    /// Microphone check.
    Micro {
        #[command(subcommand)]
        action: Micro,
    },
}

#[derive(Subcommand)]
enum Micro {
    /// Levels of each channel of raw PCM (S16_LE, 16 kHz) read on stdin
    /// until its end (`MAX_MEASURED_SECONDS` at most).
    Measure {
        /// One JSON line (for nabd-rs), instead of a line per channel.
        #[arg(long)]
        json: bool,
        /// Interleaved channels of the input.
        #[arg(long, default_value_t = 2)]
        channels: u16,
    },
}

/// Longest input measured: a take lasts 3 or 4 s.
const MAX_MEASURED_SECONDS: u64 = 10;

/// `micro measure`: `{"seconds": 4.0, "channels": [{levels}, …]}`.
fn measure(json: bool, channels: u16) -> Result<()> {
    anyhow::ensure!(channels > 0, "at least one channel");
    let limit = MAX_MEASURED_SECONDS * u64::from(features::SAMPLE_RATE) * 2 * u64::from(channels);
    let mut pcm = Vec::new();
    std::io::stdin()
        .lock()
        .take(limit)
        .read_to_end(&mut pcm)
        .context("reading the recording")?;
    let levels = micro::measure(&pcm, usize::from(channels));
    let frames = pcm.len() / (2 * usize::from(channels));
    let seconds = frames as f64 / f64::from(features::SAMPLE_RATE);
    if json {
        let channels: Vec<_> = levels.iter().map(micro::Levels::to_json).collect();
        println!(
            "{}",
            serde_json::json!({"seconds": (seconds * 100.0).round() / 100.0, "channels": channels})
        );
    } else {
        println!("{seconds:.2} s");
        for (channel, levels) in levels.iter().enumerate() {
            println!(
                "canal {channel} : bruit {:.0} dBFS, pic {:.0} dBFS, 1,5 s les plus fortes {:.0} dBFS, \
                 décalage {:.1} %, sous 100 Hz {:.0} %, écrêtage {:.2} %",
                levels.rms_dbfs,
                levels.peak_dbfs,
                levels.loudest_dbfs,
                levels.offset * 100.0,
                levels.hum * 100.0,
                levels.clipped * 100.0
            );
        }
    }
    Ok(())
}

/// A line of /proc/self/status (VmRSS, VmHWM…), in kB.
fn status(field: &str) -> String {
    std::fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .find(|line| line.starts_with(field))
        .and_then(|line| line.split_whitespace().nth(1).map(str::to_owned))
        .unwrap_or_default()
}

/// `listen`: the model loads in a thread while the recording comes in.
fn listen(model: PathBuf, classes: PathBuf, format: listen::Format) -> Result<()> {
    let started = Instant::now();
    let loading = std::thread::Builder::new()
        .name("model".to_owned())
        .spawn(move || Model::load(&model))?;
    let classes = listen::classes(&classes)?;
    let samples = listen::read_channel(&mut std::io::stdin().lock(), format)?;
    let model = loading
        .join()
        .map_err(|_| anyhow::anyhow!("loading the model panicked"))??;
    let recognition = listen::recognise(&model, &classes, &samples, format.rate)?;
    // Loudest sample of the channel, in dBFS: to check the microphone.
    let peak = samples
        .iter()
        .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    eprintln!(
        "nabz-kws: {} ({:.2}), {:.1} s heard on channel {}, peak {:.0} dBFS, {:.0} ms",
        recognition.class,
        recognition.probability,
        samples.len() as f64 / f64::from(format.rate),
        format.channel,
        20.0 * peak.max(1e-6).log10(),
        started.elapsed().as_secs_f64() * 1000.0
    );
    println!("{}", recognition.to_json());
    Ok(())
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Micro {
            action: Micro::Measure { json, channels },
        } => measure(json, channels),
        Command::Listen {
            model,
            classes,
            rate,
            channels,
            channel,
        } => listen(
            model,
            classes,
            listen::Format {
                rate,
                channels,
                channel,
            },
        ),
        Command::Dataset {
            speech,
            background,
            out,
            variants,
            silences,
            seed,
        } => dataset::build(
            &speech,
            background.as_deref(),
            &out,
            &dataset::Options {
                variants,
                silences,
                seed,
            },
        ),
        Command::Classify { model, meta, files } => {
            let classes = listen::classes(&meta)?;
            let model = Model::load(&model)?;
            for file in files {
                let samples = audio::load(&file)?;
                let started = Instant::now();
                // As `listen`: the same window, the same hiss.
                let recognition =
                    listen::recognise(&model, &classes, &samples, features::SAMPLE_RATE)?;
                println!(
                    "{}: {} ({:.0} %, {:.0} ms)",
                    file.display(),
                    recognition.class,
                    recognition.probability * 100.0,
                    started.elapsed().as_secs_f64() * 1000.0
                );
            }
            Ok(())
        }
        Command::Bench { model, runs } => {
            let started = Instant::now();
            let model = Model::load(&model)?;
            println!(
                "chargement : {:.0} ms, RSS {} ko",
                started.elapsed().as_secs_f64() * 1000.0,
                status("VmRSS:")
            );
            let extractor = features::Extractor::default();
            let samples: Vec<f32> = (0..features::WINDOW)
                .map(|i| ((i % 97) as f32 / 97.0) - 0.5)
                .collect();
            let mut times = Vec::new();
            for _ in 0..runs.max(1) {
                let started = Instant::now();
                std::hint::black_box(model.classify(&extractor.log_mel(&samples))?);
                times.push(started.elapsed().as_secs_f64() * 1000.0);
            }
            times.sort_by(f64::total_cmp);
            println!(
                "caractéristiques + inférence : médiane {:.0} ms, min {:.0}, max {:.0}",
                times[times.len() / 2],
                times[0],
                times[times.len() - 1]
            );
            println!(
                "mémoire : RSS {} ko, pic {} ko",
                status("VmRSS:"),
                status("VmHWM:")
            );
            Ok(())
        }
    }
}
