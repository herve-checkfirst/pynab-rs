//! Training set: every spoken example, several times with random changes
//! (volume, speed, place in the window, background sounds), turned into
//! features. Written as NumPy files for the training script:
//!
//!   features.npy  float32 (N, FRAMES, MELS)
//!   labels.npy    int64 (N,)
//!   meta.json     classes, and the speaker of each example (the test set
//!                 must hold voices never seen in training)
//!
//! Examples are `<speech>/<class>/<speaker>-<anything>.wav`. The class
//! "silence" is made here, from background sounds only.

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::audio;
use crate::features::{Extractor, FRAMES, MELS, WINDOW};

pub const SILENCE: &str = "silence";

pub struct Options {
    pub variants: usize,
    pub silences: usize,
    pub seed: u64,
}

fn files(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in
        std::fs::read_dir(folder).with_context(|| format!("reading {}", folder.display()))?
    {
        let path = entry?.path();
        if path.is_dir() {
            found.extend(files(&path)?);
        } else if path.extension().is_some_and(|e| e == "wav" || e == "mp3") {
            found.push(path);
        }
    }
    found.sort();
    Ok(found)
}

/// Gain to bring `noise` to `snr_db` below `signal` (by power).
fn gain_for_snr(signal: &[f32], noise: &[f32], snr_db: f32) -> f32 {
    let power = |s: &[f32]| s.iter().map(|x| x * x).sum::<f32>() / s.len().max(1) as f32;
    let (signal, noise) = (power(signal), power(noise));
    if noise <= 0.0 || signal <= 0.0 {
        return 0.0;
    }
    (signal / noise / 10f32.powf(snr_db / 10.0)).sqrt()
}

/// One randomly changed copy of a spoken example, as a WINDOW of samples.
fn augment(speech: &[f32], backgrounds: &[Vec<f32>], rng: &mut fastrand::Rng) -> Vec<f32> {
    // Speed (and pitch) ±10 %.
    let speed = 0.9 + rng.f32() * 0.2;
    let mut voice = audio::resample(speech, (16_000.0 * speed) as u32, 16_000);
    voice.truncate(WINDOW);
    // Volume, then a random place in the window.
    let gain = 0.3 + rng.f32() * 1.2;
    let mut window = vec![0.0; WINDOW];
    let offset = rng.usize(..=WINDOW - voice.len());
    for (slot, sample) in window[offset..].iter_mut().zip(&voice) {
        *slot = sample * gain;
    }
    // A background sound most of the time, 5 to 25 dB below the voice.
    if !backgrounds.is_empty() && rng.f32() < 0.7 {
        let background = &backgrounds[rng.usize(..backgrounds.len())];
        let start = rng.usize(..=background.len().saturating_sub(WINDOW));
        let noise = &background[start..(start + WINDOW).min(background.len())];
        let scale = gain_for_snr(
            &window[offset..offset + voice.len()],
            noise,
            5.0 + rng.f32() * 20.0,
        );
        for (slot, n) in window.iter_mut().zip(noise) {
            *slot += n * scale;
        }
    }
    // A little hiss, as the microphone has.
    for slot in &mut window {
        *slot += hiss(rng);
    }
    window
}

/// The high-pass filter of the recognition (`audio::HUM_CUTOFF`), so
/// that examples recorded by the rabbit's microphone are seen as at
/// recognition.
fn without_hum(samples: &[f32]) -> Vec<f32> {
    audio::high_pass(samples, crate::features::SAMPLE_RATE, audio::HUM_CUTOFF)
}

/// One sample of the faint hiss added to every example (±0.001), and to
/// the recordings at recognition (`listen::recognise`).
pub fn hiss(rng: &mut fastrand::Rng) -> f32 {
    (rng.f32() - 0.5) * HISS
}

/// Peak-to-peak amplitude of the hiss.
pub const HISS: f32 = 0.002;

/// A window of background only (class "silence"), quiet or loud.
fn silence(backgrounds: &[Vec<f32>], rng: &mut fastrand::Rng) -> Vec<f32> {
    let mut window: Vec<f32> = (0..WINDOW).map(|_| hiss(rng)).collect();
    if !backgrounds.is_empty() && rng.f32() < 0.8 {
        let background = &backgrounds[rng.usize(..backgrounds.len())];
        let start = rng.usize(..=background.len().saturating_sub(WINDOW));
        let gain = 0.05 + rng.f32() * 0.6;
        for (slot, n) in window.iter_mut().zip(&background[start..]) {
            *slot += n * gain;
        }
    }
    window
}

fn npy_header(descr: &str, shape: &str) -> Vec<u8> {
    let mut header = format!("{{'descr': '{descr}', 'fortran_order': False, 'shape': {shape}, }}");
    // Magic (6) + version (2) + length (2) + header, a multiple of 64.
    while (10 + header.len() + 1) % 64 != 0 {
        header.push(' ');
    }
    header.push('\n');
    let mut bytes = b"\x93NUMPY\x01\x00".to_vec();
    bytes.extend_from_slice(
        &u16::try_from(header.len())
            .unwrap_or(u16::MAX)
            .to_le_bytes(),
    );
    bytes.extend_from_slice(header.as_bytes());
    bytes
}

pub fn build(
    speech: &Path,
    background: Option<&Path>,
    out: &Path,
    options: &Options,
) -> Result<()> {
    let mut classes: Vec<String> = std::fs::read_dir(speech)?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    classes.sort();
    if classes.is_empty() {
        bail!("no class folder in {}", speech.display());
    }
    classes.push(SILENCE.to_owned());
    let backgrounds: Vec<Vec<f32>> = match background {
        Some(folder) => files(folder)?
            .iter()
            .filter_map(|path| audio::load(path).ok())
            .filter(|samples| samples.len() >= WINDOW)
            .map(|samples| without_hum(&samples))
            .collect(),
        None => Vec::new(),
    };
    eprintln!(
        "{} classes, {} background sounds",
        classes.len(),
        backgrounds.len()
    );

    std::fs::create_dir_all(out)?;
    let extractor = Extractor::default();
    let mut rng = fastrand::Rng::with_seed(options.seed);
    let mut features: Vec<f32> = Vec::new();
    let mut labels: Vec<i64> = Vec::new();
    let mut speakers: Vec<String> = Vec::new();
    for (label, class) in classes.iter().enumerate() {
        if class == SILENCE {
            continue;
        }
        let examples = files(&speech.join(class))?;
        eprintln!("{class}: {} examples", examples.len());
        for path in examples {
            let Ok(samples) = audio::load(&path) else {
                eprintln!("unreadable: {}", path.display());
                continue;
            };
            let samples = without_hum(&samples);
            let speaker = path
                .file_stem()
                .map(|s| {
                    s.to_string_lossy()
                        .split('-')
                        .next()
                        .unwrap_or_default()
                        .to_owned()
                })
                .unwrap_or_default();
            // Trimmed to the loudest 1.5 s: some examples have a long tail.
            let spoken = crate::features::loudest_window(&samples);
            let spoken = trim_silence(&spoken);
            for _ in 0..options.variants {
                features.extend(extractor.log_mel(&augment(spoken, &backgrounds, &mut rng)));
                labels.push(label as i64);
                speakers.push(speaker.clone());
            }
        }
    }
    let silence_label = classes.len() - 1;
    for _ in 0..options.silences {
        features.extend(extractor.log_mel(&silence(&backgrounds, &mut rng)));
        labels.push(silence_label as i64);
        speakers.push(SILENCE.to_owned());
    }

    let count = labels.len();
    let mut file = std::io::BufWriter::new(std::fs::File::create(out.join("features.npy"))?);
    file.write_all(&npy_header("<f4", &format!("({count}, {FRAMES}, {MELS})")))?;
    for value in &features {
        file.write_all(&value.to_le_bytes())?;
    }
    file.flush()?;
    let mut file = std::io::BufWriter::new(std::fs::File::create(out.join("labels.npy"))?);
    file.write_all(&npy_header("<i8", &format!("({count},)")))?;
    for label in &labels {
        file.write_all(&label.to_le_bytes())?;
    }
    file.flush()?;
    let meta = serde_json::json!({"classes": classes, "speakers": speakers, "frames": FRAMES, "mels": MELS});
    std::fs::write(out.join("meta.json"), meta.to_string())?;
    eprintln!("{count} examples written to {}", out.display());
    Ok(())
}

/// The voice part of a window: from the first to the last sample above 2 %
/// of the peak (the augmentation places it again in the window).
fn trim_silence(window: &[f32]) -> &[f32] {
    let peak = window.iter().fold(0f32, |m, s| m.max(s.abs()));
    let threshold = peak * 0.02;
    let first = window.iter().position(|s| s.abs() > threshold).unwrap_or(0);
    let last = window
        .iter()
        .rposition(|s| s.abs() > threshold)
        .map_or(window.len(), |i| i + 1);
    &window[first..last.max(first)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn npy_header_is_aligned() {
        let header = npy_header("<f4", "(10, 148, 40)");
        assert_eq!(header.len() % 64, 0);
        assert!(header.ends_with(b"\n"));
    }

    #[test]
    fn snr_gain() {
        let signal = vec![1.0; 100];
        let noise = vec![1.0; 100];
        assert!((gain_for_snr(&signal, &noise, 20.0) - 0.1).abs() < 1e-4);
    }

    #[test]
    fn augmented_window_has_the_right_size() {
        let mut rng = fastrand::Rng::with_seed(1);
        let voice = vec![0.5; 20_000];
        for _ in 0..20 {
            assert_eq!(
                augment(&voice, &[vec![0.1; 40_000]], &mut rng).len(),
                WINDOW
            );
        }
        assert_eq!(trim_silence(&[0.0, 0.0, 0.5, 0.2, 0.0]), &[0.5, 0.2]);
    }
}
