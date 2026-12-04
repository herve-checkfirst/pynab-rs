//! Features of the keyword model: log-mel spectrogram of a 1.5 s window,
//! the same code for training (on the server) and recognition (on the
//! rabbit), so that both see exactly the same numbers.
//!
//! 16 kHz mono; frames of 25 ms (400 samples) every 10 ms (160), FFT of
//! 512, 40 mel bands from 20 Hz to 8 kHz, natural log of the power.

use std::sync::Arc;

use rustfft::{Fft, FftPlanner, num_complex::Complex32};

pub const SAMPLE_RATE: u32 = 16_000;
/// Samples analysed by the model: 1.5 s.
pub const WINDOW: usize = 24_000;
const FRAME: usize = 400;
const HOP: usize = 160;
const FFT_SIZE: usize = 512;
pub const MELS: usize = 40;
/// Frames of a window: 1 + (24000 - 400) / 160.
pub const FRAMES: usize = 1 + (WINDOW - FRAME) / HOP;
const MIN_HZ: f32 = 20.0;
const MAX_HZ: f32 = 8_000.0;
/// Floor of the power before the log (silence).
const FLOOR: f32 = 1e-6;

fn hz_to_mel(hz: f32) -> f32 {
    2595.0 * (1.0 + hz / 700.0).log10()
}

fn mel_to_hz(mel: f32) -> f32 {
    700.0 * (10f32.powf(mel / 2595.0) - 1.0)
}

/// Triangular mel filters over the FFT bins (HTK formula).
fn filterbank() -> Vec<Vec<(usize, f32)>> {
    let bins = FFT_SIZE / 2 + 1;
    let (low, high) = (hz_to_mel(MIN_HZ), hz_to_mel(MAX_HZ));
    let points: Vec<f32> = (0..MELS + 2)
        .map(|i| {
            mel_to_hz(low + (high - low) * i as f32 / (MELS + 1) as f32) * FFT_SIZE as f32
                / SAMPLE_RATE as f32
        })
        .collect();
    (0..MELS)
        .map(|band| {
            let (left, centre, right) = (points[band], points[band + 1], points[band + 2]);
            (0..bins)
                .filter_map(|bin| {
                    let x = bin as f32;
                    let weight = if x <= left || x >= right {
                        0.0
                    } else if x <= centre {
                        (x - left) / (centre - left)
                    } else {
                        (right - x) / (right - centre)
                    };
                    (weight > 0.0).then_some((bin, weight))
                })
                .collect()
        })
        .collect()
}

/// Computes features; keeps its FFT plan and filters (build once).
pub struct Extractor {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    filters: Vec<Vec<(usize, f32)>>,
}

impl Default for Extractor {
    fn default() -> Self {
        let window = (0..FRAME)
            .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / FRAME as f32).cos())
            .collect();
        Extractor {
            fft: FftPlanner::new().plan_fft_forward(FFT_SIZE),
            window,
            filters: filterbank(),
        }
    }
}

impl Extractor {
    /// Log-mel features of exactly WINDOW samples: FRAMES × MELS, row by row.
    pub fn log_mel(&self, samples: &[f32]) -> Vec<f32> {
        let mut features = Vec::with_capacity(FRAMES * MELS);
        let mut buffer = vec![Complex32::default(); FFT_SIZE];
        let mut power = vec![0f32; FFT_SIZE / 2 + 1];
        for frame in 0..FRAMES {
            let start = frame * HOP;
            for (i, slot) in buffer.iter_mut().enumerate() {
                let sample = if i < FRAME {
                    samples.get(start + i).copied().unwrap_or(0.0) * self.window[i]
                } else {
                    0.0
                };
                *slot = Complex32::new(sample, 0.0);
            }
            self.fft.process(&mut buffer);
            for (bin, value) in power.iter_mut().enumerate() {
                *value = buffer[bin].norm_sqr();
            }
            features.extend(self.filters.iter().map(|filter| {
                let energy: f32 = filter
                    .iter()
                    .map(|(bin, weight)| power[*bin] * weight)
                    .sum();
                (energy + FLOOR).ln()
            }));
        }
        features
    }
}

/// The WINDOW samples to analyse in a recording: the 1.5 s with the most
/// energy (the spoken word), padded with silence around a short recording.
pub fn loudest_window(samples: &[f32]) -> Vec<f32> {
    if samples.len() <= WINDOW {
        let mut window = vec![0.0; WINDOW];
        let offset = (WINDOW - samples.len()) / 2;
        window[offset..offset + samples.len()].copy_from_slice(samples);
        return window;
    }
    // Energy per hop, then the best run of WINDOW / HOP hops.
    let energies: Vec<f32> = samples
        .chunks(HOP)
        .map(|chunk| chunk.iter().map(|s| s * s).sum())
        .collect();
    let span = WINDOW / HOP;
    let mut best = (0, f32::MIN);
    let mut sum: f32 = energies.iter().take(span).sum();
    for start in 0..=energies.len().saturating_sub(span) {
        if start > 0 {
            sum += energies.get(start + span - 1).copied().unwrap_or(0.0) - energies[start - 1];
        }
        if sum > best.1 {
            best = (start, sum);
        }
    }
    let begin = (best.0 * HOP).min(samples.len() - WINDOW);
    samples[begin..begin + WINDOW].to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shape_and_silence() {
        assert_eq!(FRAMES, 148);
        let features = Extractor::default().log_mel(&vec![0.0; WINDOW]);
        assert_eq!(features.len(), FRAMES * MELS);
        assert!(features.iter().all(|v| (*v - FLOOR.ln()).abs() < 1e-3));
    }

    #[test]
    fn a_tone_lights_its_band() {
        // 1 kHz: the band whose centre is nearest must be the strongest.
        let tone: Vec<f32> = (0..WINDOW)
            .map(|i| (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 16_000.0).sin())
            .collect();
        let features = Extractor::default().log_mel(&tone);
        let frame = &features[70 * MELS..71 * MELS];
        let strongest = frame
            .iter()
            .enumerate()
            .fold(
                (0, f32::MIN),
                |b, (i, v)| if *v > b.1 { (i, *v) } else { b },
            )
            .0;
        let centre = |band: usize| {
            mel_to_hz(
                hz_to_mel(MIN_HZ)
                    + (hz_to_mel(MAX_HZ) - hz_to_mel(MIN_HZ)) * (band + 1) as f32
                        / (MELS + 1) as f32,
            )
        };
        let nearest = (0..MELS)
            .min_by(|a, b| {
                (centre(*a) - 1000.0)
                    .abs()
                    .total_cmp(&(centre(*b) - 1000.0).abs())
            })
            .unwrap_or(0);
        assert!(strongest.abs_diff(nearest) <= 1, "{strongest} vs {nearest}");
    }

    #[test]
    fn loudest_window_finds_the_word() {
        let mut recording = vec![0.0; 64_000];
        for sample in &mut recording[40_000..48_000] {
            *sample = 0.5;
        }
        let window = loudest_window(&recording);
        assert_eq!(window.len(), WINDOW);
        assert_eq!(window.iter().filter(|s| **s == 0.5).count(), 8_000);
        let short = loudest_window(&[1.0; 1_000]);
        assert_eq!(short.len(), WINDOW);
        assert_eq!(short[11_500], 1.0);
    }
}
