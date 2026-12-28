//! Audio files to 16 kHz mono samples (-1..1): wav and mp3 decoded by
//! symphonia, other rates resampled linearly (enough for 16 kHz speech).

use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::features::SAMPLE_RATE;

pub fn load(path: &Path) -> Result<Vec<f32>> {
    use symphonia::core::codecs::audio::AudioDecoderOptions;
    use symphonia::core::formats::probe::Hint;
    use symphonia::core::formats::{FormatOptions, TrackType};
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;

    let file = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(extension) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(extension);
    }
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .with_context(|| format!("probing {}", path.display()))?;
    let Some(track) = format.default_track(TrackType::Audio) else {
        bail!("no audio track in {}", path.display())
    };
    let track_id = track.id;
    let Some(parameters) = track.codec_params.as_ref().and_then(|p| p.audio()) else {
        bail!("no audio parameters in {}", path.display())
    };
    let mut rate = parameters.sample_rate;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(parameters, &AudioDecoderOptions::default())?;
    let mut mono = Vec::new();
    let mut samples: Vec<f32> = Vec::new();
    while let Ok(Some(packet)) = format.next_packet() {
        if packet.track_id != track_id {
            continue;
        }
        let Ok(decoded) = decoder.decode(&packet) else {
            continue;
        };
        let spec = decoded.spec();
        rate = rate.or(Some(spec.rate()));
        let channels = spec.channels().count().max(1);
        decoded.copy_to_vec_interleaved(&mut samples);
        mono.extend(
            samples
                .chunks(channels)
                .map(|frame| frame.iter().sum::<f32>() / channels as f32),
        );
    }
    Ok(resample(&mono, rate.unwrap_or(SAMPLE_RATE), SAMPLE_RATE))
}

/// Linear resampling (also used for speed changes).
pub fn resample(samples: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || samples.is_empty() {
        return samples.to_vec();
    }
    let ratio = f64::from(from) / f64::from(to);
    let length = (samples.len() as f64 / ratio) as usize;
    (0..length)
        .map(|i| {
            let position = i as f64 * ratio;
            let index = position as usize;
            let fraction = (position - index as f64) as f32;
            let a = samples.get(index).copied().unwrap_or(0.0);
            let b = samples.get(index + 1).copied().unwrap_or(a);
            a + (b - a) * fraction
        })
        .collect()
}

/// Below this (Hz), the microphone's hum is cut (`high_pass`).
pub const HUM_CUTOFF: f32 = 100.0;

/// Second-order Butterworth high-pass filter at `cutoff` Hz.
///
/// The rabbit's microphone hums below 100 Hz (8-25 Hz peaks, as loud as
/// the voice): the hum would drive `loudest_window` and the low mel bands,
/// while the voice (and the training examples) has almost nothing there.
pub fn high_pass(samples: &[f32], rate: u32, cutoff: f32) -> Vec<f32> {
    let omega = std::f32::consts::TAU * cutoff / rate as f32;
    let alpha = omega.sin() / std::f32::consts::SQRT_2;
    let cos = omega.cos();
    let a0 = 1.0 + alpha;
    let (b0, b1, b2) = (
        (1.0 + cos) / 2.0 / a0,
        -(1.0 + cos) / a0,
        (1.0 + cos) / 2.0 / a0,
    );
    let (a1, a2) = (-2.0 * cos / a0, (1.0 - alpha) / a0);
    let (mut x1, mut x2, mut y1, mut y2) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    samples
        .iter()
        .map(|&x| {
            let y = b0 * x + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
            (x2, x1, y2, y1) = (x1, x, y1, y);
            y
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampling_keeps_the_duration() {
        assert_eq!(resample(&vec![0.0; 24_000], 24_000, 16_000).len(), 16_000);
        assert_eq!(resample(&[0.0, 1.0], 1, 2), vec![0.0, 0.5, 1.0, 1.0]);
    }

    #[test]
    fn the_hum_goes_the_voice_stays() {
        let tone = |hz: f32| -> Vec<f32> {
            (0..16000)
                .map(|i| (std::f32::consts::TAU * hz * i as f32 / 16000.0).sin())
                .collect()
        };
        let rms = |x: &[f32]| {
            (x[4000..].iter().map(|v| v * v).sum::<f32>() / (x.len() - 4000) as f32).sqrt()
        };
        let hum = high_pass(&tone(15.0), 16000, 100.0);
        let voice = high_pass(&tone(500.0), 16000, 100.0);
        assert!(rms(&hum) < 0.03, "hum {}", rms(&hum));
        assert!(rms(&voice) > 0.68, "voice {}", rms(&voice));
        assert!(high_pass(&[], 16000, 100.0).is_empty());
    }
}
