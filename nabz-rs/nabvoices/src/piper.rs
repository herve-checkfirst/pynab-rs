//! The local voice (1.23): when no message server says its texts, the
//! rabbit computes them itself with Piper (the program nabz-piper), in the
//! voice of its language. What nabz (who computes) and nabweb-rs (the cards
//! that tell when a voice will be ready) must know alike: the settings of
//! each tone, the voices and where they are kept, how long a text takes,
//! and whether the rabbit can compute at all.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::Tone;

/// The settings of Piper for a tone: `length_scale` (the duration: larger
/// is slower), `noise_scale` and `noise_w` (the variations of the timbre
/// and of the rhythm).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scales {
    pub length_scale: f32,
    pub noise_scale: f32,
    pub noise_w: f32,
}

impl Tone {
    /// Its settings of Piper: the same as the message server's (the table
    /// `tons` of nabz-voix/config.yaml, `TONS_DEFAUT` of its config.py, where
    /// `noise_w` is `noise_w_scale`), so that a voice sounds alike from both;
    /// nabz-voix/tests/test_tons_lapin.py checks it.
    pub fn scales(self) -> Scales {
        match self {
            Tone::Normal => Scales {
                length_scale: 1.0,
                noise_scale: 0.667,
                noise_w: 0.8,
            },
            Tone::Enjoue => Scales {
                length_scale: 0.9,
                noise_scale: 0.8,
                noise_w: 0.9,
            },
            Tone::Calme => Scales {
                length_scale: 1.15,
                noise_scale: 0.5,
                noise_w: 0.6,
            },
        }
    }
}

/// The folder of the voices of Piper under the data directory of the
/// services (`/opt/nabz/donnees`): `<name>.onnx` and `<name>.onnx.json` of
/// [`PiperVoice`], apart from the prepared voices ([`crate::VOICES_DIR`]).
pub const PIPER_DIR: &str = "voix-piper";

/// The mark left in [`PIPER_DIR`] by nabz while its message server has not
/// answered for hours, the rabbit preparing its voices itself though
/// enrolled; removed as soon as the server answers again. Read by the web
/// interface ([`server_quiet`]), which cannot know it otherwise.
pub const SERVER_QUIET: &str = "serveur-injoignable";

/// Whether nabz marked its message server as not answering ([`SERVER_QUIET`]
/// in `piper_dir`, the [`PIPER_DIR`] of the data directory).
pub fn server_quiet(piper_dir: &Path) -> bool {
    piper_dir.join(SERVER_QUIET).exists()
}

/// The program that turns a text into phonemes for Piper (a package of the
/// system, never a voice here), looked for in the `PATH`.
pub const ESPEAK: &str = "espeak-ng";

/// The voices, one per language: the data file `voix-piper.tsv`, also read
/// by the scripts of the image. A header line, then one line per language,
/// separated by tabulations: language, name, then the URL, SHA-256 and size
/// of the model (`.onnx`), then of its settings (`.onnx.json`). The URLs
/// name a commit of the repository of Hugging Face, so the files never
/// change under the same address.
const PIPER_VOICES: &str = include_str!("../voix-piper.tsv");

/// The voice of the languages that have none of their own (as the sounds
/// without a language: docs/sons.md).
const FALLBACK_LANGUAGE: &str = "en";

/// A file to download once: its address, its SHA-256 (hexadecimal) and its
/// size in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Download {
    pub url: &'static str,
    pub sha256: &'static str,
    pub size: u64,
}

/// A voice of Piper: its language (`fr_FR`), its name (the start of its file
/// names, `fr_FR-siwis-medium`), its model and its settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PiperVoice {
    pub language: &'static str,
    pub name: &'static str,
    pub model: Download,
    pub config: Download,
}

impl PiperVoice {
    /// Its model in `dir` (the [`PIPER_DIR`] of the data directory): what
    /// nabz-piper takes as `--voix`.
    pub fn model_path(&self, dir: &Path) -> PathBuf {
        dir.join(format!("{}.onnx", self.name))
    }

    /// Its settings, next to the model (as Piper looks for them).
    pub fn config_path(&self, dir: &Path) -> PathBuf {
        dir.join(format!("{}.onnx.json", self.name))
    }

    /// The model while it is downloaded, renamed to [`Self::model_path`]
    /// once complete and checked.
    pub fn part_path(&self, dir: &Path) -> PathBuf {
        crate::part_of(&self.model_path(dir))
    }
}

/// Every voice of [`PIPER_VOICES`]; a line that does not read is left out
/// (a test reads them all).
fn piper_voices() -> impl Iterator<Item = PiperVoice> {
    PIPER_VOICES.lines().skip(1).filter_map(|line| {
        let mut fields = line.split('\t');
        let mut next = || fields.next();
        let (language, name) = (next()?, next()?);
        let model = Download {
            url: next()?,
            sha256: next()?,
            size: next()?.parse().ok()?,
        };
        let config = Download {
            url: next()?,
            sha256: next()?,
            size: next()?.parse().ok()?,
        };
        next().is_none().then_some(PiperVoice {
            language,
            name,
            model,
            config,
        })
    })
}

/// The voice of a rabbit in `locale` (`fr_FR`, `en_US`…): the one of its
/// language (the first two letters), or the English one.
pub fn piper_voice(locale: &str) -> Option<PiperVoice> {
    let of = |wanted: &str| {
        piper_voices().find(|voice| {
            voice
                .language
                .get(..2)
                .zip(wanted.get(..2))
                .is_some_and(|(own, wanted)| own.eq_ignore_ascii_case(wanted))
        })
    };
    of(locale).or_else(|| of(FALLBACK_LANGUAGE))
}

/// Seconds of speech of one character, in the normal tone (siwis, in
/// French: about 14 characters a second).
const SECONDS_PER_CHAR: f64 = 1.0 / 14.0;
/// How many times longer than the speech the Pi Zero W computes it (medium
/// voice, measured from 40 to 47 times, a radio playing or not: the worse).
const REAL_TIME_FACTOR: f64 = 47.0;
/// The loading of the model and of espeak-ng, before the first phrase.
const LOADING: Duration = Duration::from_secs(20);

/// About how long the rabbit takes to compute a text of `chars` characters
/// said in `tone` (slower in a slower tone): minutes, rather too much than
/// too little, for « ready in about … ».
pub fn local_estimate(chars: usize, tone: Tone) -> Duration {
    let speech = chars as f64 * SECONDS_PER_CHAR * f64::from(tone.scales().length_scale);
    LOADING + Duration::from_secs_f64(speech * REAL_TIME_FACTOR)
}

/// Can the rabbit say a text with its own voice? Else, why not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalState {
    /// Its voice is there (model and settings of the right sizes) and
    /// [`ESPEAK`] is installed.
    Ready,
    /// Its voice is being downloaded: the part of the model received, in
    /// percent (0 to 99).
    Downloading(u8),
    /// Its voice is not there (nor being downloaded).
    Missing,
    /// Its voice is there, but not [`ESPEAK`].
    NoEspeak,
}

/// The [`LocalState`] of a rabbit in `locale` whose voices are in `dir`
/// (the [`PIPER_DIR`] of the data directory). Only looks at the sizes of
/// the files (the downloader checks their SHA-256) and at the `PATH`.
pub fn local_ready(dir: &Path, locale: &str) -> LocalState {
    local_state(dir, locale, in_path(ESPEAK))
}

fn local_state(dir: &Path, locale: &str, espeak: bool) -> LocalState {
    let Some(voice) = piper_voice(locale) else {
        return LocalState::Missing;
    };
    let size = |path: PathBuf| std::fs::metadata(path).ok().map(|file| file.len());
    let there = size(voice.model_path(dir)) == Some(voice.model.size)
        && size(voice.config_path(dir)) == Some(voice.config.size);
    match (there, size(voice.part_path(dir))) {
        (true, _) if espeak => LocalState::Ready,
        (true, _) => LocalState::NoEspeak,
        (false, Some(received)) => {
            let percent = received.saturating_mul(100) / voice.model.size.max(1);
            LocalState::Downloading(u8::try_from(percent.min(99)).unwrap_or(99))
        }
        (false, None) => LocalState::Missing,
    }
}

/// Is `program` an executable file of a folder of the `PATH`?
fn in_path(program: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::env::var_os("PATH").is_some_and(|folders| {
        std::env::split_paths(&folders).any(|folder| {
            std::fs::metadata(folder.join(program))
                .is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The six voices of the message server, each read whole: a commit of
    /// Hugging Face in each URL, SHA-256 in hexadecimal, a model then its
    /// settings.
    #[test]
    fn every_voice_reads() {
        let voices: Vec<PiperVoice> = piper_voices().collect();
        assert_eq!(
            voices.len(),
            PIPER_VOICES.lines().count() - 1,
            "a line does not read"
        );
        let names: Vec<&str> = voices.iter().map(|voice| voice.name).collect();
        assert_eq!(
            names,
            [
                "fr_FR-siwis-medium",
                "en_GB-cori-medium",
                "de_DE-thorsten-medium",
                "es_ES-davefx-medium",
                "it_IT-riccardo-x_low",
                "pt_BR-faber-medium"
            ]
        );
        for voice in voices {
            assert!(voice.name.starts_with(voice.language), "{voice:?}");
            for (file, extension) in [(voice.model, ".onnx"), (voice.config, ".onnx.json")] {
                let prefix = "https://huggingface.co/rhasspy/piper-voices/resolve/";
                let commit = file
                    .url
                    .strip_prefix(prefix)
                    .and_then(|rest| rest.get(..40));
                assert!(
                    commit.is_some_and(|commit| commit.bytes().all(|b| b.is_ascii_hexdigit())),
                    "{}",
                    file.url
                );
                assert!(file.url.ends_with(&format!("/{}{extension}", voice.name)));
                assert_eq!(file.sha256.len(), 64);
                assert!(
                    file.sha256
                        .bytes()
                        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
                );
                assert!(file.size > 1000, "{}", file.url);
            }
        }
    }

    #[test]
    fn the_voice_of_each_language() {
        let name = |locale| piper_voice(locale).map(|voice| voice.name);
        assert_eq!(name("fr_FR"), Some("fr_FR-siwis-medium"));
        assert_eq!(name("fr_CA"), Some("fr_FR-siwis-medium"));
        assert_eq!(name("DE_de"), Some("de_DE-thorsten-medium"));
        assert_eq!(name("pt_PT"), Some("pt_BR-faber-medium"));
        assert_eq!(name("it_IT"), Some("it_IT-riccardo-x_low"));
        assert_eq!(name("es_ES"), Some("es_ES-davefx-medium"));
        // English, and the languages without a voice of their own.
        for locale in ["en_US", "en_GB", "ja_JP", "", "f"] {
            assert_eq!(name(locale), Some("en_GB-cori-medium"), "{locale}");
        }
    }

    /// The server's: nabz-voix/config.yaml.
    #[test]
    fn the_tones_of_the_server() {
        assert_eq!(
            Tone::Calme.scales(),
            Scales {
                length_scale: 1.15,
                noise_scale: 0.5,
                noise_w: 0.6
            }
        );
        assert!(Tone::Enjoue.scales().length_scale < Tone::Normal.scales().length_scale);
    }

    #[test]
    fn minutes_for_a_message() {
        let minutes = |chars, tone| local_estimate(chars, tone).as_secs() / 60;
        // « Il le dira dans 5 minutes environ » : a message of 100 characters.
        assert_eq!(minutes(100, Tone::Normal), 5);
        assert!(local_estimate(100, Tone::Calme) > local_estimate(100, Tone::Normal));
        assert_eq!(local_estimate(0, Tone::Normal), LOADING);
        // The longest message: under twenty minutes.
        assert!(minutes(crate::MAX_TEXT, Tone::Calme) < 20);
    }

    #[test]
    fn ready_downloading_or_missing() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let voice = piper_voice("fr_FR").ok_or(std::io::ErrorKind::NotFound)?;
        let sized = |path: PathBuf, size: u64| std::fs::File::create(path)?.set_len(size);
        assert_eq!(local_state(dir.path(), "fr_FR", true), LocalState::Missing);
        sized(voice.part_path(dir.path()), voice.model.size / 4)?;
        assert_eq!(
            local_state(dir.path(), "fr_FR", true),
            LocalState::Downloading(25)
        );
        // A part longer than the model (a wrong download): never 100 %.
        sized(voice.part_path(dir.path()), voice.model.size + 1)?;
        assert_eq!(
            local_state(dir.path(), "fr_FR", true),
            LocalState::Downloading(99)
        );
        // A model cut short is not there.
        sized(voice.model_path(dir.path()), voice.model.size - 1)?;
        sized(voice.config_path(dir.path()), voice.config.size)?;
        std::fs::remove_file(voice.part_path(dir.path()))?;
        assert_eq!(local_state(dir.path(), "fr_FR", true), LocalState::Missing);
        sized(voice.model_path(dir.path()), voice.model.size)?;
        assert_eq!(local_state(dir.path(), "fr_FR", true), LocalState::Ready);
        assert_eq!(
            local_state(dir.path(), "fr_FR", false),
            LocalState::NoEspeak
        );
        // Another language: another voice, not there.
        assert_eq!(local_state(dir.path(), "de_DE", true), LocalState::Missing);
        Ok(())
    }

    #[test]
    fn programs_of_the_path() {
        assert!(in_path("sh"));
        assert!(!in_path("nabz-no-such-program"));
    }
}
