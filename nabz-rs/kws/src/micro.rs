//! Microphone check, for the "Micro" page of nabweb-rs (nabd-rs records,
//! `nabz-kws micro measure` measures): the levels of each channel of a
//! recording, then, from a "silence" take and a "speech" take, a verdict
//! per channel, the best channel, and the best setting of a sweep of the
//! mixer. Pure functions, no hardware.
//!
//! The rabbits differ: on one of them, the left channel is clipped with a
//! DC offset, a strong hum lies between 8 and 25 Hz, and too much gain
//! saturates both channels.

use std::ops::RangeInclusive;

use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

use crate::audio::{self, HUM_CUTOFF};
use crate::features::{self, SAMPLE_RATE};

/// Highest `Capture` gain of the WM8960 (0.75 dB steps, 39 = +12 dB).
pub const CAPTURE_MAX: u8 = 63;
/// Highest boost of its INPUT1 inputs (3 = +29 dB).
pub const BOOST_MAX: u8 = 3;
/// Samples of this magnitude or more count as clipped.
pub const CLIP_LEVEL: u16 = 32_700;
/// Level of digital silence, dBFS (the floor of every level).
pub const FLOOR_DBFS: f32 = -120.0;
/// Share of clipped samples in the silence above which a channel is
/// unusable (0.1 %).
pub const MAX_CLIPPED: f32 = 0.001;
/// DC offset (share of full scale) above which a channel is unusable.
pub const MAX_OFFSET: f32 = 0.1;
/// Below this signal-to-noise ratio (dB), the voice is too faint.
pub const MIN_SNR_DB: f32 = 15.0;
/// Below this peak of the speech (dBFS), the gain is too low.
pub const MIN_PEAK_DBFS: f32 = -20.0;
/// Peak of the speech sought by the sweep: loud, with some headroom.
pub const TARGET_PEAK_DBFS: RangeInclusive<f32> = -12.0..=-3.0;
/// Start of a recording left out of every level (the click of the codec
/// when the capture starts), then out of the filtered levels (the time the
/// high-pass filter takes to settle): 0.1 s each.
const SETTLE: usize = SAMPLE_RATE as usize / 10;

/// Levels of one channel of a recording (16 kHz). Read back from the JSON
/// of `to_json` (the page of nabweb-rs sends them back): every field, a
/// finite number.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Levels {
    /// Mean of the samples (DC offset), share of full scale (-1..1).
    #[serde(deserialize_with = "finite")]
    pub offset: f32,
    /// RMS after the high-pass filter (`audio::HUM_CUTOFF`), dBFS: the
    /// noise of a silence take.
    #[serde(deserialize_with = "finite")]
    pub rms_dbfs: f32,
    /// Share of the energy below `HUM_CUTOFF` (0..1), the offset removed.
    #[serde(deserialize_with = "finite")]
    pub hum: f32,
    /// Loudest sample, dBFS, before any filter.
    #[serde(deserialize_with = "finite")]
    pub peak_dbfs: f32,
    /// Share of clipped samples (0..1).
    #[serde(deserialize_with = "finite")]
    pub clipped: f32,
    /// RMS of the loudest 1.5 s after the high-pass filter, dBFS: the
    /// voice of a speech take (what the recognition analyses).
    #[serde(deserialize_with = "finite")]
    pub loudest_dbfs: f32,
}

/// A number that fits an f32 (a JSON number may be too large for it).
fn finite<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f32, D::Error> {
    let number = f32::deserialize(deserializer)?;
    if number.is_finite() {
        Ok(number)
    } else {
        Err(serde::de::Error::custom("not a finite number"))
    }
}

/// Levels of an empty channel.
const SILENT: Levels = Levels {
    offset: 0.0,
    rms_dbfs: FLOOR_DBFS,
    hum: 0.0,
    peak_dbfs: FLOOR_DBFS,
    clipped: 0.0,
    loudest_dbfs: FLOOR_DBFS,
};

/// An amplitude (share of full scale) in dBFS, `FLOOR_DBFS` at least.
fn dbfs(amplitude: f64) -> f32 {
    // log10(0) is -inf, and `max` keeps the floor.
    ((20.0 * amplitude.log10()) as f32).max(FLOOR_DBFS)
}

fn energy(samples: &[f32]) -> f64 {
    samples.iter().map(|&x| f64::from(x) * f64::from(x)).sum()
}

fn rms(samples: &[f32]) -> f64 {
    if samples.is_empty() {
        0.0
    } else {
        (energy(samples) / samples.len() as f64).sqrt()
    }
}

/// A number rounded to `decimals`, for JSON.
fn rounded(value: f32, decimals: i32) -> f64 {
    let scale = 10f64.powi(decimals);
    (f64::from(value) * scale).round() / scale
}

impl Levels {
    /// As written by `nabz-kws micro measure --json` (read back by
    /// `Deserialize`).
    pub fn to_json(&self) -> Value {
        json!({
            "offset": rounded(self.offset, 5),
            "rms_dbfs": rounded(self.rms_dbfs, 2),
            "hum": rounded(self.hum, 4),
            "peak_dbfs": rounded(self.peak_dbfs, 2),
            "clipped": rounded(self.clipped, 6),
            "loudest_dbfs": rounded(self.loudest_dbfs, 2),
        })
    }
}

/// Levels of one channel (16 kHz samples).
pub fn levels(samples: &[i16]) -> Levels {
    // The codec clicks when the capture starts (up to full scale in the
    // first 30 ms on the production rabbit): not part of the measure. Too
    // short a recording keeps everything.
    let settle = if samples.len() > 2 * SETTLE {
        SETTLE
    } else {
        0
    };
    let samples = &samples[settle..];
    if samples.is_empty() {
        return SILENT;
    }
    let count = samples.len() as f64;
    let offset = (samples.iter().map(|&x| f64::from(x)).sum::<f64>() / count / 32_768.0) as f32;
    let centred: Vec<f32> = samples
        .iter()
        .map(|&sample| f32::from(sample) / 32_768.0 - offset)
        .collect();
    let filtered = audio::high_pass(&centred, SAMPLE_RATE, HUM_CUTOFF);
    let (centred, filtered) = (&centred[settle..], &filtered[settle..]);
    let total = energy(centred);
    let hum = if total > 0.0 {
        (1.0 - energy(filtered) / total).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let peak = samples
        .iter()
        .map(|sample| sample.unsigned_abs())
        .max()
        .unwrap_or(0);
    let clipped = samples
        .iter()
        .filter(|sample| sample.unsigned_abs() >= CLIP_LEVEL)
        .count();
    Levels {
        offset,
        rms_dbfs: dbfs(rms(filtered)),
        hum,
        peak_dbfs: dbfs(f64::from(peak) / 32_768.0),
        clipped: (clipped as f64 / count) as f32,
        // Padded with silence when shorter than 1.5 s.
        loudest_dbfs: dbfs(rms(&features::loudest_window(filtered))),
    }
}

/// The channels of interleaved S16_LE PCM; an incomplete last frame is
/// dropped.
pub fn split(pcm: &[u8], channels: usize) -> Vec<Vec<i16>> {
    if channels == 0 {
        return Vec::new();
    }
    let mut split = vec![Vec::with_capacity(pcm.len() / (2 * channels)); channels];
    for frame in pcm.chunks_exact(2 * channels) {
        for (samples, bytes) in split.iter_mut().zip(frame.chunks_exact(2)) {
            samples.push(i16::from_le_bytes([bytes[0], bytes[1]]));
        }
    }
    split
}

/// Levels of every channel of interleaved S16_LE PCM at 16 kHz.
pub fn measure(pcm: &[u8], channels: usize) -> Vec<Levels> {
    split(pcm, channels)
        .iter()
        .map(|samples| levels(samples))
        .collect()
}

/// Why a channel cannot be used, whatever the gain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// Clipped even in silence.
    Clipped,
    /// A large DC offset.
    Offset,
    /// Nothing at all (zeros).
    Mute,
}

/// What a channel is worth, from a silence take and a speech take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Whatever the gain (« Inutilisable »).
    Unusable(Fault),
    /// The voice clips: less gain (« Saturée »).
    Saturated,
    /// The voice is too faint, or too close to the noise (« Trop
    /// faible »).
    TooFaint,
    /// The voice is clear, well above the noise (« Nette »).
    Clear,
}

impl Verdict {
    /// Order of preference of the channels (0: never chosen).
    fn rank(self) -> u8 {
        match self {
            Verdict::Clear => 2,
            Verdict::Saturated | Verdict::TooFaint => 1,
            Verdict::Unusable(_) => 0,
        }
    }
}

/// A channel judged from its two takes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Report {
    pub silence: Levels,
    pub speech: Levels,
    /// Loudest 1.5 s of the speech against the noise of the silence, dB.
    pub snr_db: f32,
    pub verdict: Verdict,
}

/// Judges a channel from its silence take and its speech take.
pub fn report(silence: &Levels, speech: &Levels) -> Report {
    let snr_db = speech.loudest_dbfs - silence.rms_dbfs;
    let verdict = if silence.clipped > MAX_CLIPPED {
        Verdict::Unusable(Fault::Clipped)
    } else if silence.offset.abs() > MAX_OFFSET {
        Verdict::Unusable(Fault::Offset)
    } else if silence.peak_dbfs <= FLOOR_DBFS && speech.peak_dbfs <= FLOOR_DBFS {
        Verdict::Unusable(Fault::Mute)
    } else if speech.clipped > 0.0 {
        Verdict::Saturated
    } else if snr_db < MIN_SNR_DB || speech.peak_dbfs < MIN_PEAK_DBFS {
        Verdict::TooFaint
    } else {
        Verdict::Clear
    };
    Report {
        silence: *silence,
        speech: *speech,
        snr_db,
        verdict,
    }
}

/// Reports of the channels present in both takes.
pub fn reports(silence: &[Levels], speech: &[Levels]) -> Vec<Report> {
    silence
        .iter()
        .zip(speech)
        .map(|(silence, speech)| report(silence, speech))
        .collect()
}

/// The channel to recognise: the best verdict, then the best
/// signal-to-noise ratio (the first one on a tie); None if all are
/// unusable.
pub fn best_channel(reports: &[Report]) -> Option<usize> {
    let mut best: Option<(usize, u8, f32)> = None;
    for (channel, report) in reports.iter().enumerate() {
        let rank = report.verdict.rank();
        if rank == 0 {
            continue;
        }
        let better = best
            .is_none_or(|(_, best_rank, best_snr)| (rank, report.snr_db) > (best_rank, best_snr));
        if better {
            best = Some((channel, rank, report.snr_db));
        }
    }
    best.map(|(channel, ..)| channel)
}

/// The best (trial, channel) of a sweep, each trial a setting of the
/// mixer with its reports: no clipping (`Clear` or `TooFaint`), the speech
/// peaking in `TARGET_PEAK_DBFS`, the best signal-to-noise ratio (the first
/// trial on a tie). None if no trial fits. A `TooFaint` channel may win:
/// at the right level, its voice is only close to the noise (under
/// `MIN_SNR_DB`), and no other setting does better.
pub fn choose(trials: &[Vec<Report>]) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize, f32)> = None;
    for (trial, reports) in trials.iter().enumerate() {
        for (channel, report) in reports.iter().enumerate() {
            let fits = matches!(report.verdict, Verdict::Clear | Verdict::TooFaint)
                && TARGET_PEAK_DBFS.contains(&report.speech.peak_dbfs);
            if fits && best.is_none_or(|(.., snr)| report.snr_db > snr) {
                best = Some((trial, channel, report.snr_db));
            }
        }
    }
    best.map(|(trial, channel, _)| (trial, channel))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = SAMPLE_RATE as f32;

    fn noise(seconds: f32, amplitude: i16, seed: u64) -> Vec<f32> {
        let mut rng = fastrand::Rng::with_seed(seed);
        (0..(seconds * RATE) as usize)
            .map(|_| f32::from(rng.i16(-amplitude..=amplitude)))
            .collect()
    }

    fn tone(seconds: f32, hz: f32, amplitude: f32) -> Vec<f32> {
        (0..(seconds * RATE) as usize)
            .map(|i| amplitude * 32_767.0 * (std::f32::consts::TAU * hz * i as f32 / RATE).sin())
            .collect()
    }

    /// Simulated speech: 12 tones from 300 to 3000 Hz, in syllables (4 per
    /// second) from 1 s to 2.5 s, peaking at `peak` (share of full scale).
    fn speech(seconds: f32, peak: f32, seed: u64) -> Vec<f32> {
        let mut rng = fastrand::Rng::with_seed(seed);
        let phases: Vec<f32> = (0..12).map(|_| rng.f32() * std::f32::consts::TAU).collect();
        let signal: Vec<f32> = (0..(seconds * RATE) as usize)
            .map(|i| {
                let t = i as f32 / RATE;
                if !(1.0..2.5).contains(&t) {
                    return 0.0;
                }
                let syllables = (std::f32::consts::PI * 4.0 * (t - 1.0)).sin().powi(2);
                let tones: f32 = phases
                    .iter()
                    .enumerate()
                    .map(|(k, phase)| {
                        (std::f32::consts::TAU * (300.0 + 245.0 * k as f32) * t + phase).sin()
                    })
                    .sum();
                syllables * tones
            })
            .collect();
        let top = signal.iter().fold(0.0f32, |top, x| top.max(x.abs()));
        signal.iter().map(|x| x / top * peak * 32_767.0).collect()
    }

    /// Sum of signals of the same length, as samples (clamped).
    fn mix(signals: &[Vec<f32>]) -> Vec<i16> {
        let length = signals.iter().map(Vec::len).min().unwrap_or(0);
        (0..length)
            .map(|i| {
                let sum: f32 = signals.iter().map(|signal| signal[i]).sum();
                sum.round().clamp(-32_768.0, 32_767.0) as i16
            })
            .collect()
    }

    fn quiet_room(seconds: f32) -> Vec<f32> {
        noise(seconds, 100, 1)
    }

    #[test]
    fn digital_silence_is_a_mute_channel() {
        let zeros = vec![0i16; 48_000];
        assert_eq!(levels(&zeros), SILENT);
        assert_eq!(levels(&[]), SILENT);
        let report = report(&levels(&zeros), &levels(&zeros));
        assert_eq!(report.verdict, Verdict::Unusable(Fault::Mute));
        assert_eq!(best_channel(&[report]), None);
    }

    #[test]
    fn faint_white_noise() {
        let levels = levels(&mix(&[quiet_room(3.0)]));
        // ±100 uniform: RMS 57.7, -55 dBFS.
        assert!((-58.0..-52.0).contains(&levels.rms_dbfs), "{levels:?}");
        assert!(levels.hum < 0.05, "{levels:?}");
        assert!(levels.offset.abs() < 0.001);
        assert_eq!(levels.clipped, 0.0);
        assert!((-53.0..-49.0).contains(&levels.peak_dbfs), "{levels:?}");
    }

    #[test]
    fn a_strong_hum_is_not_noise() {
        // 15 Hz at -10 dBFS: the energy is in the hum, the filtered noise
        // stays low.
        let hum = levels(&mix(&[tone(3.0, 15.0, 0.3), quiet_room(3.0)]));
        assert!(hum.hum > 0.95, "{hum:?}");
        assert!(hum.rms_dbfs < -40.0, "{hum:?}");
        assert!((-11.0..-9.0).contains(&hum.peak_dbfs), "{hum:?}");
        // The voice over the hum is still heard.
        let voice = levels(&mix(&[
            tone(4.0, 15.0, 0.3),
            speech(4.0, 0.3, 2),
            quiet_room(4.0),
        ]));
        assert_eq!(report(&hum, &voice).verdict, Verdict::Clear);
    }

    #[test]
    fn speech_at_a_good_level() {
        let silence = levels(&mix(&[quiet_room(3.0)]));
        let speech = levels(&mix(&[speech(4.0, 0.3, 3), quiet_room(4.0)]));
        let report = report(&silence, &speech);
        assert_eq!(report.verdict, Verdict::Clear, "{report:?}");
        assert!(report.snr_db > 25.0, "{report:?}");
        assert!(TARGET_PEAK_DBFS.contains(&speech.peak_dbfs), "{speech:?}");
        assert!(speech.loudest_dbfs > speech.rms_dbfs, "{speech:?}");
    }

    #[test]
    fn the_click_at_the_start_is_left_out() {
        // As on the production rabbit: full scale for a few samples, 21 ms
        // into the capture.
        let mut clicked = speech(4.0, 0.3, 3);
        for sample in &mut clicked[340..344] {
            *sample = -40_000.0;
        }
        let silence = levels(&mix(&[quiet_room(3.0)]));
        let speech = levels(&mix(&[clicked, quiet_room(4.0)]));
        assert_eq!(speech.clipped, 0.0, "{speech:?}");
        assert!(TARGET_PEAK_DBFS.contains(&speech.peak_dbfs), "{speech:?}");
        assert_eq!(report(&silence, &speech).verdict, Verdict::Clear);
    }

    /// About 4000 samples (0.25 s): the click is cut once, the filter
    /// settles once (0.1 s each), both measured on the whole recording.
    #[test]
    fn a_short_take_is_cut_once_each_way() {
        let mut loud = vec![0.0; SETTLE];
        loud.extend(tone(0.1, 1000.0, 0.9));
        loud.resize(4000, 0.0);
        let mut samples = mix(&[loud, quiet_room(0.25)]);
        assert_eq!(samples.len(), 4000);
        // A click at the start, then a loud tone from 0.1 to 0.2 s: the
        // filtered levels leave it out (the filter settles over it), the
        // others keep it.
        for sample in &mut samples[..100] {
            *sample = i16::MAX;
        }
        let measured = levels(&samples);
        assert_eq!(measured.clipped, 0.0, "{measured:?}");
        assert!(measured.peak_dbfs > -2.0, "{measured:?}");
        assert!(measured.rms_dbfs < -30.0, "{measured:?}");
    }

    #[test]
    fn speech_too_faint_or_saturated() {
        let silence = levels(&mix(&[quiet_room(3.0)]));
        let faint = levels(&mix(&[speech(4.0, 0.03, 4), quiet_room(4.0)]));
        assert_eq!(report(&silence, &faint).verdict, Verdict::TooFaint);
        let loud = levels(&mix(&[speech(4.0, 1.5, 5), quiet_room(4.0)]));
        assert!(loud.clipped > 0.0, "{loud:?}");
        assert_eq!(report(&silence, &loud).verdict, Verdict::Saturated);
    }

    #[test]
    fn a_clipped_channel_is_unusable() {
        let square: Vec<f32> = (0..48_000)
            .map(|i| if i % 320 < 160 { 40_000.0 } else { -40_000.0 })
            .collect();
        let clipped = levels(&mix(&[square]));
        assert!(clipped.clipped > 0.99, "{clipped:?}");
        let speech = levels(&mix(&[speech(4.0, 0.3, 6)]));
        assert_eq!(
            report(&clipped, &speech).verdict,
            Verdict::Unusable(Fault::Clipped)
        );
        // 0.2 % of clipped samples in the silence: unusable; 0.05 %: not.
        let some_clipped = |every: usize| {
            let mut samples = mix(&[quiet_room(3.0)]);
            for sample in samples.iter_mut().step_by(every) {
                *sample = i16::MAX;
            }
            report(&levels(&samples), &speech).verdict
        };
        assert_eq!(some_clipped(500), Verdict::Unusable(Fault::Clipped));
        assert_ne!(some_clipped(2000), Verdict::Unusable(Fault::Clipped));
    }

    #[test]
    fn a_channel_with_an_offset() {
        let offset: Vec<f32> = quiet_room(3.0).iter().map(|x| x + 8000.0).collect();
        let silence = levels(&mix(&[offset]));
        assert!(
            (silence.offset - 8000.0 / 32_768.0).abs() < 0.001,
            "{silence:?}"
        );
        // Removed before the filter: neither hum nor noise.
        assert!(silence.hum < 0.1, "{silence:?}");
        assert!(silence.rms_dbfs < -50.0, "{silence:?}");
        let speech = levels(&mix(&[speech(4.0, 0.3, 7)]));
        assert_eq!(
            report(&silence, &speech).verdict,
            Verdict::Unusable(Fault::Offset)
        );
    }

    #[test]
    fn truncated_or_short_input() {
        assert_eq!(split(&[1, 2, 3], 2), vec![Vec::<i16>::new(), Vec::new()]);
        // One whole stereo frame, then a byte.
        assert_eq!(split(&[1, 0, 2, 0, 9], 2), vec![vec![1], vec![2]]);
        assert!(split(&[1, 2], 0).is_empty());
        assert!(measure(&[], 2).iter().all(|levels| *levels == SILENT));
        // 0.2 s: shorter than the filter's settling and the 1.5 s window.
        let short = levels(&mix(&[speech(1.2, 0.3, 8)])[16_000..]);
        for value in [
            short.rms_dbfs,
            short.loudest_dbfs,
            short.hum,
            short.peak_dbfs,
        ] {
            assert!(value.is_finite(), "{short:?}");
        }
        let one = levels(&[1000]);
        assert!(one.peak_dbfs > FLOOR_DBFS);
    }

    #[test]
    fn channels_are_measured_apart() {
        let left = mix(&[quiet_room(1.0)]);
        let right = vec![i16::MAX; left.len()];
        let pcm: Vec<u8> = left
            .iter()
            .zip(&right)
            .flat_map(|(l, r)| [l.to_le_bytes(), r.to_le_bytes()])
            .flatten()
            .collect();
        let clipped: Vec<f32> = measure(&pcm, 2)
            .iter()
            .map(|levels| levels.clipped)
            .collect();
        assert_eq!(clipped, [0.0, 1.0]);
    }

    #[test]
    fn json_round_trip() {
        let read = |json: Value| serde_json::from_value::<Levels>(json).ok();
        let levels = levels(&mix(&[speech(4.0, 0.3, 9), quiet_room(4.0)]));
        let json = levels.to_json();
        assert_eq!(
            read(json.clone()).map(|levels| levels.to_json()),
            Some(json)
        );
        assert_eq!(read(json!({"offset": 0})), None);
        let mut text = levels.to_json();
        text["hum"] = json!("0.5");
        assert_eq!(read(text), None);
        // Too large for an f32.
        let mut huge = levels.to_json();
        huge["rms_dbfs"] = json!(1e300);
        assert_eq!(read(huge), None);
    }

    /// A report with these speech peak, clipping and ratio, judged good
    /// unless said otherwise.
    fn judged(peak_dbfs: f32, clipped: f32, snr_db: f32, verdict: Verdict) -> Report {
        let speech = Levels {
            peak_dbfs,
            clipped,
            ..SILENT
        };
        Report {
            silence: SILENT,
            speech,
            snr_db,
            verdict,
        }
    }

    #[test]
    fn the_best_channel() {
        let unusable = judged(-6.0, 0.0, 40.0, Verdict::Unusable(Fault::Clipped));
        let good = judged(-6.0, 0.0, 30.0, Verdict::Clear);
        let better = judged(-6.0, 0.0, 35.0, Verdict::Clear);
        let faint = judged(-30.0, 0.0, 50.0, Verdict::TooFaint);
        assert_eq!(best_channel(&[unusable, good]), Some(1));
        assert_eq!(best_channel(&[good, better]), Some(1));
        assert_eq!(best_channel(&[good, good]), Some(0));
        assert_eq!(best_channel(&[faint, good]), Some(1));
        assert_eq!(best_channel(&[faint, unusable]), Some(0));
        assert_eq!(best_channel(&[unusable, unusable]), None);
        assert_eq!(best_channel(&[]), None);
    }

    #[test]
    fn the_best_setting_of_a_sweep() {
        let unusable = judged(-6.0, 0.0, 45.0, Verdict::Unusable(Fault::Offset));
        let trials = vec![
            // Too faint for the target.
            vec![unusable, judged(-20.0, 0.0, 25.0, Verdict::Clear)],
            vec![unusable, judged(-9.0, 0.0, 30.0, Verdict::Clear)],
            // A better ratio, but clipped.
            vec![unusable, judged(-0.1, 0.0001, 40.0, Verdict::Saturated)],
            // Over the target.
            vec![unusable, judged(-2.0, 0.0, 38.0, Verdict::Clear)],
            // The same ratio as trial 1: the first one wins.
            vec![unusable, judged(-5.0, 0.0, 30.0, Verdict::Clear)],
        ];
        assert_eq!(choose(&trials), Some((1, 1)));
        assert_eq!(choose(&trials[2..4]), None);
        assert_eq!(choose(&[]), None);
        // Faint against the noise but at the right level: still chosen.
        let noisy = vec![vec![judged(-6.0, 0.0, 10.0, Verdict::TooFaint)]];
        assert_eq!(choose(&noisy), Some((0, 0)));
    }
}
