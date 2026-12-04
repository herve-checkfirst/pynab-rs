//! Recognition of a recording on the rabbit (`nabz-kws listen`): raw PCM
//! (S16_LE, interleaved channels) read until its end, one channel kept,
//! the last seconds analysed, one JSON line written.

use std::collections::VecDeque;
use std::io::Read;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};

use crate::features::{self, Extractor, SAMPLE_RATE};
use crate::model::Model;
use crate::{audio, dataset};

/// Seconds of recording analysed at most: the last ones.
pub const MAX_SECONDS: u32 = 4;

/// Format of the raw PCM on the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Format {
    pub rate: u32,
    pub channels: u16,
    /// The channel kept (0 = left).
    pub channel: u16,
}

/// The best class and its probability.
#[derive(Debug, Clone, PartialEq)]
pub struct Recognition {
    pub class: String,
    pub probability: f32,
}

impl Recognition {
    /// The line written on stdout: `{"class":"meteo","probability":0.97}`
    /// (3 decimals: an f32 widened to f64 would show 0.9700000286…).
    pub fn to_json(&self) -> String {
        let probability = (f64::from(self.probability) * 1000.0).round() / 1000.0;
        serde_json::json!({"class": self.class, "probability": probability}).to_string()
    }
}

/// Reads the PCM until its end and keeps the last `MAX_SECONDS` of one
/// channel, as samples in -1..1 (at the input rate). An incomplete last
/// frame (truncated input) is ignored.
pub fn read_channel(input: &mut impl Read, format: Format) -> Result<Vec<f32>> {
    ensure!(format.rate > 0, "the rate must be positive");
    ensure!(
        format.channel < format.channels,
        "channel {} out of {} channels",
        format.channel,
        format.channels
    );
    let frame = usize::from(format.channels) * 2;
    let offset = usize::from(format.channel) * 2;
    let kept = usize::try_from(format.rate)?.saturating_mul(MAX_SECONDS as usize);
    let mut samples = VecDeque::with_capacity(kept.min(1 << 20));
    let mut pending: Vec<u8> = Vec::with_capacity(frame);
    let mut buffer = vec![0u8; 16 * 1024];
    loop {
        let read = match input.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error).context("reading the recording"),
        };
        pending.extend_from_slice(&buffer[..read]);
        let whole = pending.len() - pending.len() % frame;
        for bytes in pending[..whole].chunks_exact(frame) {
            let sample = i16::from_le_bytes([bytes[offset], bytes[offset + 1]]);
            if samples.len() == kept {
                samples.pop_front();
            }
            samples.push_back(f32::from(sample) / 32_768.0);
        }
        pending.drain(..whole);
    }
    Ok(samples.into())
}

/// Classes of the model, from its JSON file (`{"classes": [...]}`).
pub fn classes(path: &Path) -> Result<Vec<String>> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let meta: serde_json::Value =
        serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
    let classes: Vec<String> = meta["classes"]
        .as_array()
        .with_context(|| format!("no classes in {}", path.display()))?
        .iter()
        .filter_map(|class| class.as_str().map(str::to_owned))
        .collect();
    ensure!(!classes.is_empty(), "no classes in {}", path.display());
    Ok(classes)
}

/// The best class of a recording (at `rate`): its loudest 1.5 s, with
/// the faint hiss of every training example (`dataset::HISS`).
///
/// Without it, digital silence (an empty input, the padding of a short
/// recording, a dead microphone) is unlike anything seen in training: the
/// model took it for "meteo" at 99 %.
pub fn recognise(
    model: &Model,
    classes: &[String],
    samples: &[f32],
    rate: u32,
) -> Result<Recognition> {
    let samples = audio::high_pass(
        &audio::resample(samples, rate, SAMPLE_RATE),
        SAMPLE_RATE,
        audio::HUM_CUTOFF,
    );
    let mut window = features::loudest_window(&samples);
    // Fixed seed: the same recording always gives the same answer.
    let mut rng = fastrand::Rng::with_seed(0);
    for sample in &mut window {
        *sample += dataset::hiss(&mut rng);
    }
    let probabilities = model.classify(&Extractor::default().log_mel(&window))?;
    if probabilities.len() != classes.len() {
        bail!(
            "the model gives {} scores for {} classes",
            probabilities.len(),
            classes.len()
        );
    }
    let (best, probability) =
        probabilities
            .iter()
            .copied()
            .enumerate()
            .fold(
                (0, f32::MIN),
                |best, (index, p)| if p > best.1 { (index, p) } else { best },
            );
    let class = classes.get(best).context("no class")?.clone();
    Ok(Recognition { class, probability })
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEREO: Format = Format {
        rate: 16_000,
        channels: 2,
        channel: 1,
    };

    /// Interleaved stereo PCM: left and right sample of each frame.
    fn pcm(frames: &[(i16, i16)]) -> Vec<u8> {
        frames
            .iter()
            .flat_map(|(left, right)| [left.to_le_bytes(), right.to_le_bytes()])
            .flatten()
            .collect()
    }

    #[test]
    fn the_chosen_channel_is_kept() {
        let input = pcm(&[(1000, -16_384), (2000, 16_384)]);
        assert_eq!(
            read_channel(&mut input.as_slice(), STEREO).ok(),
            Some(vec![-0.5, 0.5])
        );
        let left = Format {
            channel: 0,
            ..STEREO
        };
        let samples = read_channel(&mut input.as_slice(), left).unwrap_or_default();
        assert_eq!(samples.len(), 2);
        assert!((samples[0] - 1000.0 / 32_768.0).abs() < 1e-6);
        let mono = Format {
            channels: 1,
            channel: 0,
            ..STEREO
        };
        assert_eq!(
            read_channel(&mut input.as_slice(), mono)
                .map(|s| s.len())
                .ok(),
            Some(4)
        );
    }

    #[test]
    fn a_missing_channel_is_refused() {
        let bad = Format {
            channel: 2,
            ..STEREO
        };
        assert!(read_channel(&mut [0u8; 8].as_slice(), bad).is_err());
        let no_rate = Format { rate: 0, ..STEREO };
        assert!(read_channel(&mut [0u8; 8].as_slice(), no_rate).is_err());
    }

    #[test]
    fn empty_or_truncated_input() {
        assert_eq!(
            read_channel(&mut [0u8; 0].as_slice(), STEREO).ok(),
            Some(vec![])
        );
        // One frame and three bytes of the next one: the end is dropped.
        let mut input = pcm(&[(0, 16_384)]);
        input.extend_from_slice(&[1, 2, 3]);
        assert_eq!(
            read_channel(&mut input.as_slice(), STEREO).ok(),
            Some(vec![0.5])
        );
        assert_eq!(
            read_channel(&mut [7u8].as_slice(), STEREO).ok(),
            Some(vec![])
        );
    }

    /// A reader giving one byte at a time: frames cut across reads.
    struct Trickle<'a>(&'a [u8]);

    impl Read for Trickle<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            match (self.0.split_first(), buffer.first_mut()) {
                (Some((byte, rest)), Some(slot)) => {
                    *slot = *byte;
                    self.0 = rest;
                    Ok(1)
                }
                _ => Ok(0),
            }
        }
    }

    #[test]
    fn frames_cut_across_reads() {
        let input = pcm(&[(0, 16_384), (0, -16_384), (0, 8_192)]);
        assert_eq!(
            read_channel(&mut Trickle(&input), STEREO).ok(),
            Some(vec![0.5, -0.5, 0.25])
        );
    }

    #[test]
    fn only_the_last_seconds_are_kept() {
        // 6 s: the first 2 s at 1000, the last 4 s at -1000.
        let rate = 16_000usize;
        let mut frames = vec![(0, 1000); 2 * rate];
        frames.extend(vec![(0, -1000); 4 * rate]);
        let samples = read_channel(&mut pcm(&frames).as_slice(), STEREO).unwrap_or_default();
        assert_eq!(samples.len(), MAX_SECONDS as usize * rate);
        assert!(samples.iter().all(|s| *s < 0.0));
        // Shorter than the limit: all kept.
        let short = read_channel(&mut pcm(&frames[..rate]).as_slice(), STEREO).unwrap_or_default();
        assert_eq!(short.len(), rate);
    }

    #[test]
    fn json_line() {
        let recognition = Recognition {
            class: "meteo".to_owned(),
            probability: 0.97,
        };
        assert_eq!(
            recognition.to_json(),
            r#"{"class":"meteo","probability":0.97}"#
        );
    }

    #[test]
    fn classes_file() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("kws.json");
        std::fs::write(&path, r#"{"classes": ["autre", "meteo", "silence"]}"#)?;
        assert_eq!(classes(&path)?, ["autre", "meteo", "silence"]);
        std::fs::write(&path, r#"{"classes": []}"#)?;
        assert!(classes(&path).is_err());
        std::fs::write(&path, "[]")?;
        assert!(classes(&path).is_err());
        Ok(())
    }
}
