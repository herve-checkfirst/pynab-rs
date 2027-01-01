//! A voice of Piper: its settings (`<voice>.onnx.json`), its model
//! (`<voice>.onnx`, run by rten), and the WAV it says a text in.

use std::path::{Path, PathBuf};

use nabvoices::Scales;
use rten::Model;
use rten_tensor::{NdTensor, Tensor};
use serde::Deserialize;

use crate::phonemes::{Clusters, IdMap, Phrase, ids};

/// What nabz-piper reads in the settings of a voice.
#[derive(Debug, Deserialize)]
pub struct Settings {
    audio: Audio,
    espeak: Espeak,
    /// Only "espeak" is known here (as every voice of voix-piper.tsv).
    #[serde(default)]
    phoneme_type: Option<String>,
    #[serde(default = "one")]
    num_speakers: u32,
    pub phoneme_id_map: IdMap,
    #[serde(default)]
    vowel_clusters: Vec<Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct Audio {
    sample_rate: u32,
}

#[derive(Debug, Deserialize)]
struct Espeak {
    voice: String,
}

fn one() -> u32 {
    1
}

/// Why a voice cannot be used.
#[derive(Debug)]
pub struct Unreadable(pub String);

impl Settings {
    /// The settings next to the model `model` (`<model>.json`, as Piper).
    pub fn read(model: &Path) -> Result<Settings, Unreadable> {
        let path = settings_path(model);
        let text = std::fs::read_to_string(&path)
            .map_err(|error| Unreadable(format!("{}: {error}", path.display())))?;
        let settings: Settings = serde_json::from_str(&text)
            .map_err(|error| Unreadable(format!("{}: {error}", path.display())))?;
        // A name of espeak-ng (fr, en-gb-x-rp), never an option.
        let voice = &settings.espeak.voice;
        if voice.is_empty()
            || !voice
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_+".contains(&b))
        {
            return Err(Unreadable(format!("voice of espeak-ng {voice:?}")));
        }
        if settings
            .phoneme_type
            .as_deref()
            .is_some_and(|kind| kind != "espeak")
        {
            return Err(Unreadable("phonemes other than espeak-ng's".to_owned()));
        }
        if settings.num_speakers != 1 {
            return Err(Unreadable("a voice of several speakers".to_owned()));
        }
        if ids(&[], &settings.phoneme_id_map).is_none() {
            return Err(Unreadable("no ids for ^, _ or $".to_owned()));
        }
        Ok(settings)
    }

    /// The voice of espeak-ng that gives its phonemes.
    pub fn espeak_voice(&self) -> &str {
        &self.espeak.voice
    }

    pub fn clusters(&self) -> Clusters {
        self.vowel_clusters.iter().cloned().collect()
    }
}

fn settings_path(model: &Path) -> PathBuf {
    let mut path = model.as_os_str().to_owned();
    path.push(".json");
    PathBuf::from(path)
}

/// A model of Piper, loaded.
pub struct Voice {
    model: Model,
    settings: Settings,
}

impl Voice {
    pub fn load(model: &Path, settings: Settings) -> Result<Voice, Unreadable> {
        let model = Model::load_file(model)
            .map_err(|error| Unreadable(format!("{}: {error}", model.display())))?;
        Ok(Voice { model, settings })
    }

    /// The sound of one phrase, between -1 and 1.
    fn say(&self, phrase: &Phrase, scales: Scales) -> Result<Vec<f32>, String> {
        let ids = ids(phrase, &self.settings.phoneme_id_map)
            .ok_or_else(|| "no ids for ^, _ or $".to_owned())?;
        let length = ids.len();
        let lengths = NdTensor::from([i32::try_from(length).map_err(|error| error.to_string())?]);
        let input = NdTensor::from_data([1, length], ids);
        // The order of Piper: noise, length, noise of the widths.
        let scales = NdTensor::from([scales.noise_scale, scales.length_scale, scales.noise_w]);
        let node = |name| self.model.node_id(name).map_err(|error| error.to_string());
        let [output] = self
            .model
            .run_n(
                [
                    (node("input")?, input.into()),
                    (node("input_lengths")?, lengths.into()),
                    (node("scales")?, scales.into()),
                ]
                .into(),
                [node("output")?],
                None,
            )
            .map_err(|error| error.to_string())?;
        let samples: Tensor<f32> = output.try_into().map_err(|error| format!("{error:?}"))?;
        Ok(samples.into_data())
    }

    /// `phrases` said one after the other into a WAV of 16 bits, mono, at
    /// the rate of the voice, in `output`. As piper1-gpl
    /// (`PiperVoice.synthesize_wav`): each phrase brought to the full range
    /// on its own (its peak at 1), no silence between them.
    pub fn write_wav(
        &self,
        phrases: &[Phrase],
        scales: Scales,
        output: &Path,
    ) -> Result<(), String> {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: self.settings.audio.sample_rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut wav = hound::WavWriter::create(output, spec).map_err(|error| error.to_string())?;
        for phrase in phrases.iter().filter(|phrase| !phrase.is_empty()) {
            for sample in to_pcm(&self.say(phrase, scales)?) {
                wav.write_sample(sample)
                    .map_err(|error| error.to_string())?;
            }
        }
        wav.finalize().map_err(|error| error.to_string())
    }
}

/// The largest sample of 16 bits, as Piper (`_MAX_WAV_VALUE`).
const MAX_SAMPLE: f32 = 32767.0;

/// A phrase brought to its peak, in samples of 16 bits (Piper:
/// `normalize_audio`, then `audio_int16_array`): a silence stays one.
fn to_pcm(samples: &[f32]) -> impl Iterator<Item = i16> + '_ {
    let peak = samples
        .iter()
        .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    let scale = if peak < 1e-8 { 0.0 } else { peak.recip() };
    // `as` cuts toward zero, as numpy's astype.
    samples
        .iter()
        .map(move |sample| ((sample * scale).clamp(-1.0, 1.0) * MAX_SAMPLE) as i16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brought_to_the_peak() {
        let pcm: Vec<i16> = to_pcm(&[0.0, 0.25, -0.5, 0.1]).collect();
        assert_eq!(pcm, [0, 16383, -32767, 6553]);
        // A silence, and a sound too faint to be one: zeros, not a division by zero.
        assert_eq!(to_pcm(&[0.0, 0.0]).collect::<Vec<_>>(), [0, 0]);
        assert_eq!(to_pcm(&[1e-9, -1e-9]).collect::<Vec<_>>(), [0, 0]);
        assert_eq!(to_pcm(&[]).count(), 0);
        // Not a number: no panic (0 from `as`).
        assert_eq!(to_pcm(&[f32::NAN, 0.5]).collect::<Vec<_>>(), [0, 32767]);
    }

    fn settings(json: &str) -> Result<Settings, Unreadable> {
        let dir = tempfile::tempdir().map_err(|error| Unreadable(error.to_string()))?;
        let model = dir.path().join("v.onnx");
        std::fs::write(dir.path().join("v.onnx.json"), json)
            .map_err(|error| Unreadable(error.to_string()))?;
        Settings::read(&model)
    }

    const MAP: &str = r#""phoneme_id_map": {"^": [1], "_": [0], "$": [2], "aɪ": [161]}"#;

    #[test]
    fn settings_read_or_refused() -> Result<(), Unreadable> {
        let good = settings(&format!(
            r#"{{"audio": {{"sample_rate": 22050}}, "espeak": {{"voice": "en-gb-x-rp"}},
               "phoneme_type": "espeak", "num_speakers": 1, {MAP},
               "vowel_clusters": [["a", "ɪ"]]}}"#
        ))?;
        assert_eq!(good.espeak_voice(), "en-gb-x-rp");
        assert!(
            good.clusters()
                .contains(&vec!["a".to_owned(), "ɪ".to_owned()])
        );
        assert_eq!(good.phoneme_id_map["aɪ"], [161]);
        // An old voice: no type, no speakers, no clusters.
        let old = settings(&format!(
            r#"{{"audio": {{"sample_rate": 16000}}, "espeak": {{"voice": "it"}}, {MAP}}}"#
        ))?;
        assert!(old.clusters().is_empty());
        for wrong in [
            r#"{"audio": {"sample_rate": 1}, "espeak": {"voice": "--path=/"}, "phoneme_id_map": {}}"#,
            r#"{"audio": {"sample_rate": 1}, "espeak": {"voice": "fr"}, "phoneme_id_map": {"^": [1]}}"#,
            r#"{"audio": {"sample_rate": 1}, "espeak": {"voice": "fr"}, "phoneme_type": "text"}"#,
            "pas du JSON",
        ] {
            assert!(settings(wrong).is_err(), "{wrong}");
        }
        let several = format!(
            r#"{{"audio": {{"sample_rate": 1}}, "espeak": {{"voice": "fr"}}, "num_speakers": 2, {MAP}}}"#
        );
        assert!(settings(&several).is_err());
        assert!(Settings::read(Path::new("/nabz/sans/voix.onnx")).is_err());
        Ok(())
    }

    #[test]
    fn settings_next_to_the_model() {
        assert_eq!(
            settings_path(Path::new("/v/fr_FR-siwis-medium.onnx")),
            Path::new("/v/fr_FR-siwis-medium.onnx.json")
        );
    }
}
