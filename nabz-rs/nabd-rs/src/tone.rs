//! The bass and treble of the speaker, in software: the WM8960 has no tone
//! control of its own (only its 3D, the gain of the speaker and its ALC).
//! Every sound of the rabbit goes through nabd-rs between its decoder and
//! aplay (`hw::sound`: the files, the radio streams, the podcasts, the
//! sounds of the choreographies): the filter is applied there, the one
//! place where all of them pass.
//!
//! Two shelving biquads (RBJ, Audio EQ Cookbook, S = 1): bass below
//! [`BASS_HZ`], treble above [`TREBLE_HZ`], each from −[`MAX_GAIN`] to
//! +[`MAX_GAIN`] dB in whole decibels. A band at 0 dB is not computed; both
//! at 0 dB (the default), the samples are not touched at all. Raising a
//! band first lowers the whole sound by as much (no shelf then goes over
//! 0 dB), and the samples are rounded back to 16 bits with saturation: no
//! digital clipping that wraps around.
//!
//! Cost on the Pi Zero (ARM1176, VFP): two biquads are 10 multiplications
//! and 8 additions per sample; 44.1 kHz stereo is 88,200 samples per
//! second, under 4 million cycles per second with the loads and the
//! conversions: well under 1 % of the 1 GHz of the CPU, against several
//! tens of % for the decoding of an AAC stream.
//!
//! The setting is kept in `/var/lib/nabz/tone.json` (`{"bass": 0,
//! "treble": 0}`; elsewhere with `NABD_TONE_FILE`), written by nabd-rs at
//! the `tone` packet (nabweb-rs), read at its start; a change applies to the
//! sound playing, at its next chunk, the filter carrying on from where it
//! was.

use std::f32::consts::PI;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::Result;
use serde_json::{Value, json};

/// Where the setting is kept, unless `NABD_TONE_FILE` says otherwise.
pub const SETTINGS_FILE: &str = "/var/lib/nabz/tone.json";
/// The largest gain of a band, in dB (and the largest cut).
pub const MAX_GAIN: i8 = 6;
/// The corner of the bass shelf.
pub const BASS_HZ: f32 = 200.0;
/// The corner of the treble shelf.
pub const TREBLE_HZ: f32 = 4000.0;
/// The highest corner, as a share of the rate: both corners are lowered to
/// it for a sound of a low rate, so that they stay under half of it.
const MAX_CORNER: f32 = 0.45;
/// Under this, a value of the state of a biquad is taken as 0: a sound that
/// ends in silence would otherwise leave it decaying through the subnormal
/// numbers, very slow on the VFP of the Pi Zero. 1e-15 of a 16-bit sample
/// is far below anything audible.
const SUBNORMAL_FLOOR: f32 = 1e-15;

/// The file of the setting: `NABD_TONE_FILE`, else [`SETTINGS_FILE`].
pub fn settings_file() -> PathBuf {
    std::env::var_os("NABD_TONE_FILE").map_or_else(|| PathBuf::from(SETTINGS_FILE), PathBuf::from)
}

/// Bass and treble, in dB.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tone {
    pub bass: i8,
    pub treble: i8,
}

impl Tone {
    /// `bass` and `treble` of a packet or of the file: whole numbers from
    /// −MAX_GAIN to MAX_GAIN. None: absent or out of bounds.
    pub fn from_json(value: &Value) -> Option<Tone> {
        let gain = |name: &str| {
            value
                .get(name)?
                .as_i64()
                .filter(|gain| (-i64::from(MAX_GAIN)..=i64::from(MAX_GAIN)).contains(gain))
                .and_then(|gain| i8::try_from(gain).ok())
        };
        Some(Tone {
            bass: gain("bass")?,
            treble: gain("treble")?,
        })
    }

    pub fn to_json(self) -> Value {
        json!({"bass": self.bass, "treble": self.treble})
    }
}

/// The setting, shared by nabd (which changes it) and the threads of the
/// sounds (which apply it).
#[derive(Debug, Clone, Default)]
pub struct ToneSetting {
    current: Arc<Mutex<Tone>>,
    /// Held while a change is kept then applied, so that two changes at
    /// once leave the file and `current` alike; apart from `current`, so
    /// that the threads of the sounds never wait for a sync.
    writing: Arc<Mutex<()>>,
    /// Where it is kept (None: not kept, the tests and `nabd-rs play`).
    file: Option<PathBuf>,
}

impl ToneSetting {
    /// The setting kept in `file` (missing, unreadable or invalid: flat).
    pub fn load(file: &Path) -> ToneSetting {
        let tone = match std::fs::read_to_string(file) {
            Ok(text) => serde_json::from_str(&text)
                .ok()
                .and_then(|value| Tone::from_json(&value))
                .unwrap_or_else(|| {
                    tracing::warn!(file = %file.display(), "tone setting invalid: flat");
                    Tone::default()
                }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Tone::default(),
            Err(error) => {
                tracing::warn!(%error, file = %file.display(), "tone setting unreadable: flat");
                Tone::default()
            }
        };
        ToneSetting {
            current: Arc::new(Mutex::new(tone)),
            writing: Arc::default(),
            file: Some(file.to_owned()),
        }
    }

    pub fn get(&self) -> Tone {
        *self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps `tone` (blocking: the file is synced), then applies it. The
    /// setting in force already: nothing written (the SD card wears out).
    pub fn apply(&self, tone: Tone) -> Result<()> {
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        if self.get() == tone {
            return Ok(());
        }
        if let Some(file) = &self.file {
            crate::settings::keep_setting(file, tone.to_json().to_string().as_bytes())?;
        }
        *self.current.lock().unwrap_or_else(PoisonError::into_inner) = tone;
        Ok(())
    }
}

/// One biquad, direct form I (robust in f32 with fixed coefficients),
/// with the state of each channel.
#[derive(Debug, Clone)]
struct Biquad {
    /// The bass shelf (else the treble one).
    low: bool,
    /// b0, b1, b2, a1, a2, divided by a0.
    coefficients: [f32; 5],
    /// x1, x2, y1, y2 of each channel.
    state: Vec<[f32; 4]>,
}

/// A shelf of `gain` dB at `corner` Hz, for `rate` and `channels` (RBJ, S = 1).
/// None if its coefficients are not all finite (a rate of 0).
fn shelf(low: bool, gain: i8, corner: f32, rate: u32, channels: usize) -> Option<Biquad> {
    let a = 10f32.powf(f32::from(gain) / 40.0);
    let w0 = 2.0 * PI * corner / rate as f32;
    let (sin, cos) = w0.sin_cos();
    // alpha = sin/2 · sqrt((A + 1/A)(1/S − 1) + 2), S = 1.
    let two_sqrt_a_alpha = 2.0 * a.sqrt() * sin / 2.0 * 2f32.sqrt();
    // The high shelf is the low one with cos negated, and b1, a1 negated.
    let (cos, sign) = if low { (cos, 1.0) } else { (-cos, -1.0) };
    let b0 = a * ((a + 1.0) - (a - 1.0) * cos + two_sqrt_a_alpha);
    let b1 = sign * 2.0 * a * ((a - 1.0) - (a + 1.0) * cos);
    let b2 = a * ((a + 1.0) - (a - 1.0) * cos - two_sqrt_a_alpha);
    let a0 = (a + 1.0) + (a - 1.0) * cos + two_sqrt_a_alpha;
    let a1 = sign * -2.0 * ((a - 1.0) + (a + 1.0) * cos);
    let a2 = (a + 1.0) + (a - 1.0) * cos - two_sqrt_a_alpha;
    let coefficients = [b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0];
    coefficients.iter().all(|c| c.is_finite()).then(|| Biquad {
        low,
        coefficients,
        state: vec![[0.0; 4]; channels],
    })
}

impl Biquad {
    fn run(&mut self, channel: usize, x: f32) -> f32 {
        let [b0, b1, b2, a1, a2] = self.coefficients;
        // Unreachable: `process` gives a channel under `channels`, the
        // length of `state`; no panic all the same.
        let Some(state) = self.state.get_mut(channel) else {
            return x;
        };
        let [x1, x2, y1, y2] = *state;
        let y = b0 * x + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
        let y = if y.abs() < SUBNORMAL_FLOOR { 0.0 } else { y };
        *state = [x, x1, y, y1];
        y
    }
}

/// The filter of one sound, at its format.
#[derive(Debug, Clone)]
pub struct Filter {
    tone: Tone,
    rate: u32,
    channels: usize,
    /// The lowering before the shelves (linear): the largest gain raised.
    headroom: f32,
    /// The bands not at 0 dB (none: the samples are not touched).
    shelves: Vec<Biquad>,
}

impl Filter {
    pub fn new(tone: Tone, rate: u32, channels: usize) -> Filter {
        let highest = MAX_CORNER * rate as f32;
        let shelves = [(true, tone.bass, BASS_HZ), (false, tone.treble, TREBLE_HZ)]
            .into_iter()
            .filter(|(_, gain, _)| *gain != 0)
            .filter_map(|(low, gain, corner)| shelf(low, gain, corner.min(highest), rate, channels))
            .collect();
        let raised = tone.bass.max(tone.treble).max(0);
        Filter {
            tone,
            rate,
            channels,
            headroom: 10f32.powf(-f32::from(raised) / 20.0),
            shelves,
        }
    }

    /// Made for this tone and this format?
    pub fn is_for(&self, tone: Tone, rate: u32, channels: usize) -> bool {
        (self.tone, self.rate, self.channels) == (tone, rate, channels)
    }

    /// Carries on from `previous`, for a change of tone during a sound: the
    /// state of each band set in both, at the same format (else no jump to
    /// avoid: aplay starts again).
    pub fn follow(&mut self, previous: &Filter) {
        if (self.rate, self.channels) != (previous.rate, previous.channels) {
            return;
        }
        for shelf in &mut self.shelves {
            if let Some(before) = previous
                .shelves
                .iter()
                .find(|before| before.low == shelf.low)
            {
                shelf.state.clone_from(&before.state);
            }
        }
    }

    /// Filters S16_LE samples, interleaved, in place; flat: untouched.
    pub fn process(&mut self, bytes: &mut [u8]) {
        if self.shelves.is_empty() || self.channels == 0 {
            return;
        }
        for frame in bytes.chunks_exact_mut(2 * self.channels) {
            for (channel, sample) in frame.chunks_exact_mut(2).enumerate() {
                let mut value =
                    f32::from(i16::from_le_bytes([sample[0], sample[1]])) * self.headroom;
                for shelf in &mut self.shelves {
                    value = shelf.run(channel, value);
                }
                // `as` saturates (and NaN gives 0): never a wrap-around.
                let value = value.round() as i16;
                sample.copy_from_slice(&value.to_le_bytes());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(samples: &[i16]) -> Vec<u8> {
        samples.iter().flat_map(|s| s.to_le_bytes()).collect()
    }

    fn samples(bytes: &[u8]) -> Vec<i16> {
        bytes
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect()
    }

    /// A sine of `hz` at `rate`, mono, of amplitude `peak`.
    fn sine(hz: f32, rate: u32, peak: f32, count: usize) -> Vec<i16> {
        (0..count)
            .map(|n| (peak * (2.0 * PI * hz * n as f32 / rate as f32).sin()).round() as i16)
            .collect()
    }

    fn peak(samples: &[i16]) -> i32 {
        samples
            .iter()
            .map(|s| i32::from(*s).abs())
            .max()
            .unwrap_or(0)
    }

    /// The gain at `hz`, in dB, measured on the second half of a sine.
    fn measured(tone: Tone, hz: f32) -> f32 {
        let rate = 44_100;
        let input = sine(hz, rate, 8000.0, 44_100);
        let mut data = bytes(&input);
        Filter::new(tone, rate, 1).process(&mut data);
        let output = samples(&data);
        let half = |s: &[i16]| peak(&s[s.len() / 2..]) as f32;
        20.0 * (half(&output) / half(&input)).log10()
    }

    #[test]
    fn flat_is_the_identity() {
        let input: Vec<i16> = (0..2000)
            .map(|n| ((n * 7919) % 65_536 - 32_768) as i16)
            .collect();
        let mut data = bytes(&input);
        let mut filter = Filter::new(Tone::default(), 44_100, 2);
        assert!(filter.shelves.is_empty());
        filter.process(&mut data);
        assert_eq!(samples(&data), input);
    }

    /// A band at 0 dB is not computed; the other one is.
    #[test]
    fn only_the_bands_set_are_computed() {
        let bass = Filter::new(Tone { bass: 3, treble: 0 }, 44_100, 2);
        assert_eq!(bass.shelves.len(), 1);
        let both = Filter::new(
            Tone {
                bass: -2,
                treble: 5,
            },
            48_000,
            1,
        );
        assert_eq!(both.shelves.len(), 2);
    }

    /// The shelves do what they say: the bass band moves the bass, not the
    /// treble, and the other way round (headroom included).
    #[test]
    fn shelves_move_their_band() {
        let cut_bass = Tone {
            bass: -6,
            treble: 0,
        };
        assert!(
            (measured(cut_bass, 50.0) + 6.0).abs() < 0.7,
            "{}",
            measured(cut_bass, 50.0)
        );
        assert!(measured(cut_bass, 10_000.0).abs() < 0.3);
        let cut_treble = Tone {
            bass: 0,
            treble: -6,
        };
        assert!((measured(cut_treble, 15_000.0) + 6.0).abs() < 0.7);
        assert!(measured(cut_treble, 60.0).abs() < 0.3);
        // Raised by 6 dB, lowered first by 6 dB: the bass at 0 dB, the rest
        // at −6 dB.
        let more_bass = Tone { bass: 6, treble: 0 };
        assert!(
            measured(more_bass, 50.0).abs() < 0.7,
            "{}",
            measured(more_bass, 50.0)
        );
        assert!((measured(more_bass, 10_000.0) + 6.0).abs() < 0.3);
    }

    /// Every setting, at every usual rate, is stable: a full-scale impulse
    /// dies away, the output stays bounded.
    #[test]
    fn stable_at_every_setting() {
        for rate in [
            300, 1_000, 8_000, 16_000, 22_050, 44_100, 48_000, 96_000, 192_000, 384_000,
        ] {
            for bass in -MAX_GAIN..=MAX_GAIN {
                for treble in -MAX_GAIN..=MAX_GAIN {
                    let mut input = vec![0i16; 4096];
                    input[0] = i16::MAX;
                    let mut data = bytes(&input);
                    Filter::new(Tone { bass, treble }, rate, 1).process(&mut data);
                    let output = samples(&data);
                    assert!(
                        output[2048..].iter().all(|s| s.abs() <= 1),
                        "{rate} Hz, {bass}/{treble} dB"
                    );
                }
            }
        }
    }

    /// After a sound, the state goes back to exactly 0 instead of decaying
    /// through the subnormal numbers.
    #[test]
    fn the_state_comes_back_to_zero() {
        let mut input = vec![0i16; 20_001];
        input[0] = i16::MAX;
        let mut data = bytes(&input);
        let mut filter = Filter::new(
            Tone {
                bass: -6,
                treble: 6,
            },
            44_100,
            1,
        );
        filter.process(&mut data);
        assert_eq!(filter.shelves.len(), 2);
        for shelf in &filter.shelves {
            assert_eq!(shelf.state, vec![[0.0; 4]], "{}", shelf.low);
        }
    }

    /// A rate of 0 gives no finite coefficient: no band, the samples are
    /// left as they are.
    #[test]
    fn no_band_without_a_rate() {
        let tone = Tone { bass: 3, treble: 3 };
        let mut filter = Filter::new(tone, 0, 1);
        assert!(filter.shelves.is_empty());
        let mut data = bytes(&[1000, -1000]);
        filter.process(&mut data);
        assert_eq!(samples(&data), [1000, -1000]);
    }

    /// A change of tone during a sound carries the state of the bands set
    /// before and after; at another format, nothing is carried.
    #[test]
    fn a_change_carries_on() {
        let before = Tone {
            bass: -4,
            treble: 0,
        };
        let after = Tone {
            bass: -4,
            treble: -2,
        };
        let input = sine(100.0, 44_100, 5000.0, 2000);
        let mut first = Filter::new(before, 44_100, 1);
        let mut head = bytes(&input[..1000]);
        first.process(&mut head);
        let mut second = Filter::new(after, 44_100, 1);
        second.follow(&first);
        let carried = second
            .shelves
            .iter()
            .find(|shelf| shelf.low)
            .map(|shelf| shelf.state.clone());
        let kept = first.shelves.first().map(|shelf| shelf.state.clone());
        assert_eq!(carried, kept);
        assert!(carried.is_some_and(|state| state != vec![[0.0; 4]]));
        // Another format: nothing carried.
        let mut other = Filter::new(after, 48_000, 1);
        other.follow(&first);
        assert!(
            other
                .shelves
                .iter()
                .all(|shelf| shelf.state == vec![[0.0; 4]])
        );
    }

    /// Raised to the top on a full-scale square: saturated at worst, never
    /// wrapped around (a wrap would flip the sign of a sample).
    #[test]
    fn never_wraps_around() {
        let input: Vec<i16> = (0..8000)
            .map(|n| {
                if (n / 50) % 2 == 0 {
                    i16::MAX
                } else {
                    i16::MIN
                }
            })
            .collect();
        let tone = Tone {
            bass: MAX_GAIN,
            treble: MAX_GAIN,
        };
        let mut data = bytes(&input);
        Filter::new(tone, 44_100, 1).process(&mut data);
        let output = samples(&data);
        for (n, (before, after)) in input.iter().zip(&output).enumerate().skip(10) {
            // A sample deep in a half period keeps its sign.
            if n % 50 > 10 && n % 50 < 40 {
                assert_eq!(before.signum(), after.signum(), "sample {n}");
            }
        }
    }

    #[test]
    fn the_channels_are_filtered_apart() {
        let tone = Tone {
            bass: 4,
            treble: -3,
        };
        let left = sine(100.0, 44_100, 5000.0, 4000);
        let interleaved: Vec<i16> = left.iter().flat_map(|s| [*s, 0]).collect();
        let mut data = bytes(&interleaved);
        Filter::new(tone, 44_100, 2).process(&mut data);
        let output = samples(&data);
        assert!(
            output.iter().skip(1).step_by(2).all(|s| *s == 0),
            "right stays silent"
        );
        let mut mono = bytes(&left);
        Filter::new(tone, 44_100, 1).process(&mut mono);
        assert_eq!(
            output.iter().step_by(2).copied().collect::<Vec<_>>(),
            samples(&mono)
        );
    }

    #[test]
    fn bounds_of_the_setting() {
        let tone = |text: &str| Tone::from_json(&serde_json::from_str(text).unwrap_or_default());
        assert_eq!(
            tone(r#"{"bass": 6, "treble": -6}"#),
            Some(Tone {
                bass: 6,
                treble: -6
            })
        );
        assert_eq!(tone(r#"{"bass": 0, "treble": 0}"#), Some(Tone::default()));
        for refused in [
            r#"{"bass": 7, "treble": 0}"#,
            r#"{"bass": 0, "treble": -7}"#,
            r#"{"bass": 1.5, "treble": 0}"#,
            r#"{"bass": "1", "treble": 0}"#,
            r#"{"bass": 1}"#,
            r#"{"bass": 300, "treble": 0}"#,
            r#"{"bass": -9223372036854775808, "treble": 0}"#,
            "[]",
        ] {
            assert_eq!(tone(refused), None, "{refused}");
        }
    }

    #[test]
    fn kept_and_read_again() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let file = folder.path().join("nabz/tone.json");
        let setting = ToneSetting::load(&file);
        assert_eq!(setting.get(), Tone::default());
        let tone = Tone {
            bass: -4,
            treble: 2,
        };
        setting.apply(tone)?;
        assert_eq!(setting.get(), tone);
        assert_eq!(ToneSetting::load(&file).get(), tone);
        std::fs::write(&file, r#"{"bass": 9, "treble": 0}"#)?;
        assert_eq!(
            ToneSetting::load(&file).get(),
            Tone::default(),
            "invalid: flat"
        );
        // The same again: nothing written.
        std::fs::remove_file(&file)?;
        let setting = ToneSetting::load(&file);
        setting.apply(Tone::default())?;
        assert!(!file.exists(), "flat, as in force: not written");
        setting.apply(tone)?;
        std::fs::remove_file(&file)?;
        setting.apply(tone)?;
        assert!(!file.exists(), "unchanged: not written");
        // Not kept: applied only.
        let unkept = ToneSetting::default();
        unkept.apply(tone)?;
        assert_eq!(unkept.get(), tone);
        Ok(())
    }

    /// Changes at once, from several threads: the file and the setting in
    /// force end alike.
    #[test]
    fn changes_at_once_end_alike() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let file = folder.path().join("tone.json");
        let setting = ToneSetting::load(&file);
        let threads: Vec<_> = (-MAX_GAIN..=MAX_GAIN)
            .map(|bass| {
                let setting = setting.clone();
                std::thread::spawn(move || {
                    (0..5).try_for_each(|treble| setting.apply(Tone { bass, treble }))
                })
            })
            .collect();
        for thread in threads {
            thread
                .join()
                .map_err(|_| anyhow::anyhow!("a thread panicked"))??;
        }
        assert_eq!(ToneSetting::load(&file).get(), setting.get());
        Ok(())
    }
}
