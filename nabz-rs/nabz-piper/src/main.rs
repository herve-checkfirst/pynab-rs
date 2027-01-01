//! nabz-piper: the local voice of the rabbit (1.23). Says one text with a
//! voice of Piper, into a WAV: phonemes from espeak-ng (the program, as
//! piper1-gpl does with its library: src/phonemes.rs), then the model run by
//! rten, phrase by phrase (the memory grows with the length of a phrase: a
//! long one is cut, `phonemes::MAX_PHRASE`).
//!
//! ```text
//! nabz-piper --voix VOICE.onnx --sortie OUTPUT.wav    the WAV (16 bits, mono)
//! nabz-piper --voix VOICE.onnx --identifiants         the phonemes and their ids
//!                                                     (JSON), without the model
//! nabz-piper --version
//! ```
//!
//! The settings of the voice are next to its model (`VOICE.onnx.json`). The
//! request is ONE line of JSON on the standard input, `{"text": …,
//! "length_scale": …, "noise_scale": …, "noise_w": …}`: the text is never an
//! argument, nor written in a log. Exit codes: 0 said, 2 request refused
//! (text empty, longer than `nabvoices::MAX_TEXT` characters, holding a NUL,
//! nothing to say; settings out of range; not JSON), 3 voice unreadable,
//! 4 espeak-ng absent, 64 wrong usage, 1 any other error.
//!
//! Started by nabz at the lowest priority (nice, ionice), killed past a
//! deadline; it offers itself first to the OOM killer of the kernel
//! (oom_score_adj 1000): a radio that plays matters more than a voice that
//! will be computed again.

mod phonemes;
mod voice;

use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use nabvoices::Scales;
use serde::Deserialize;

use phonemes::{EspeakError, Phrase, ids, phonemize};
use voice::{Settings, Unreadable, Voice};

/// The request, longest: [`nabvoices::MAX_TEXT`] characters escaped in JSON
/// (6 bytes each at most) and the settings.
const MAX_REQUEST: u64 = 4096;

/// The request read on the standard input.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    text: String,
    length_scale: f32,
    noise_scale: f32,
    noise_w: f32,
}

/// Why nothing is said, and its exit code.
#[derive(Debug)]
enum Failure {
    Refused(String),
    Voice(String),
    NoEspeak,
    Usage,
    Other(String),
}

impl Failure {
    fn code(&self) -> u8 {
        match self {
            Failure::Other(_) => 1,
            Failure::Refused(_) => 2,
            Failure::Voice(_) => 3,
            Failure::NoEspeak => 4,
            Failure::Usage => 64,
        }
    }
}

impl From<Unreadable> for Failure {
    fn from(Unreadable(reason): Unreadable) -> Failure {
        Failure::Voice(reason)
    }
}

impl From<EspeakError> for Failure {
    fn from(error: EspeakError) -> Failure {
        match error {
            EspeakError::Missing => Failure::NoEspeak,
            EspeakError::Failed(reason) => Failure::Other(format!("espeak-ng: {reason}")),
        }
    }
}

/// What the arguments ask.
#[derive(Debug, PartialEq, Eq)]
enum Task {
    Version,
    Wav { model: PathBuf, output: PathBuf },
    Ids { model: PathBuf },
}

fn task(arguments: &[String]) -> Option<Task> {
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match arguments[..] {
        ["--version"] => Some(Task::Version),
        ["--voix", model, "--sortie", output] | ["--sortie", output, "--voix", model] => {
            Some(Task::Wav {
                model: model.into(),
                output: output.into(),
            })
        }
        ["--voix", model, "--identifiants"] | ["--identifiants", "--voix", model] => {
            Some(Task::Ids {
                model: model.into(),
            })
        }
        _ => None,
    }
}

fn main() -> ExitCode {
    offer_to_the_oom_killer();
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match run(task(&arguments)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            match &failure {
                Failure::Usage => eprintln!(
                    "nabz-piper {}: the local voice of the rabbit. Usage: nabz-piper --voix \
                     VOICE.onnx (--sortie OUTPUT.wav | --identifiants) | --version; the request \
                     in JSON on the standard input",
                    env!("CARGO_PKG_VERSION")
                ),
                Failure::NoEspeak => eprintln!("nabz-piper: {} not found", nabvoices::ESPEAK),
                Failure::Refused(reason) | Failure::Voice(reason) | Failure::Other(reason) => {
                    eprintln!("nabz-piper: {reason}")
                }
            }
            ExitCode::from(failure.code())
        }
    }
}

/// First to be killed when the memory runs out (the kernel lets any
/// process raise its own score).
fn offer_to_the_oom_killer() {
    if let Err(error) = std::fs::write("/proc/self/oom_score_adj", "1000") {
        eprintln!("nabz-piper: oom_score_adj not written: {error}");
    }
}

fn run(task: Option<Task>) -> Result<(), Failure> {
    let (model, output) = match task.ok_or(Failure::Usage)? {
        Task::Version => {
            println!("nabz-piper {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Task::Wav { model, output } => (model, Some(output)),
        Task::Ids { model } => (model, None),
    };
    let request = read_request(std::io::stdin().lock())?;
    let scales = checked_scales(&request)?;
    let settings = Settings::read(&model)?;
    let phrases = phonemize(settings.espeak_voice(), &request.text, &settings.clusters())?;
    let Some(output) = output else {
        return print_ids(&phrases, &settings);
    };
    if phrases.iter().all(Vec::is_empty) {
        return Err(Failure::Refused("nothing to say".to_owned()));
    }
    let voice = Voice::load(&model, settings)?;
    write_atomically(&output, |part| voice.write_wav(&phrases, scales, part))
}

/// The one line of the request, refused if it does not read or if its text
/// may not be said ([`nabvoices::sayable`], the rule of the web interface);
/// its text trimmed. No reason tells anything of the text: serde would
/// quote a value, only where it stopped is said.
fn read_request(input: impl BufRead) -> Result<Request, Failure> {
    let mut line = String::new();
    input
        .take(MAX_REQUEST)
        .read_line(&mut line)
        .map_err(|error| Failure::Refused(format!("request: {}", error.kind())))?;
    let mut request: Request = serde_json::from_str(&line).map_err(|error| {
        Failure::Refused(format!(
            "request: not read ({:?}, column {})",
            error.classify(),
            error.column()
        ))
    })?;
    let chars = request.text.chars().count();
    request.text = nabvoices::sayable(&request.text)
        .map_err(|_| Failure::Refused(format!("text of {chars} characters refused")))?
        .to_owned();
    Ok(request)
}

/// The settings of the request, if in a range Piper can say (those of the
/// tones, `nabvoices::Tone::scales`, and much around).
fn checked_scales(request: &Request) -> Result<Scales, Failure> {
    let scales = Scales {
        length_scale: request.length_scale,
        noise_scale: request.noise_scale,
        noise_w: request.noise_w,
    };
    let length = (0.1..=10.0).contains(&scales.length_scale);
    let noises = [scales.noise_scale, scales.noise_w]
        .iter()
        .all(|noise| (0.0..=10.0).contains(noise));
    if length && noises {
        Ok(scales)
    } else {
        Err(Failure::Refused(format!("settings {scales:?} refused")))
    }
}

/// The phonemes of each phrase, then the ids of those that say something,
/// in JSON on the standard output (test-piper.sh compares them with
/// Piper's).
fn print_ids(phrases: &[Phrase], settings: &Settings) -> Result<(), Failure> {
    let ids = phrases
        .iter()
        .filter(|phrase| !phrase.is_empty())
        .map(|phrase| ids(phrase, &settings.phoneme_id_map))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| Failure::Voice("no ids for ^, _ or $".to_owned()))?;
    let phonemes: Vec<String> = phrases.iter().map(|phrase| phrase.concat()).collect();
    println!(
        "{}",
        serde_json::json!({ "phonemes": phonemes, "identifiants": ids })
    );
    Ok(())
}

/// `write` into a file next to `output` ([`nabvoices::part_of`]), renamed
/// to it once complete: a voice is never half there. The file is removed
/// if `write` fails. The name of `output` is never in a reason: it is made
/// from the text (`nabvoices::key`).
fn write_atomically(
    output: &Path,
    write: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), Failure> {
    let part = nabvoices::part_of(output);
    let written = write(&part).and_then(|()| {
        std::fs::rename(&part, output).map_err(|error| format!("WAV not renamed: {error}"))
    });
    written.map_err(|reason| {
        // Nothing to remove if it was never made: no matter.
        let _ = std::fs::remove_file(&part);
        Failure::Other(reason)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn arguments_read() {
        assert_eq!(task(&arguments(&["--version"])), Some(Task::Version));
        let wav = Some(Task::Wav {
            model: "v.onnx".into(),
            output: "o.wav".into(),
        });
        assert_eq!(
            task(&arguments(&["--voix", "v.onnx", "--sortie", "o.wav"])),
            wav
        );
        assert_eq!(
            task(&arguments(&["--sortie", "o.wav", "--voix", "v.onnx"])),
            wav
        );
        assert_eq!(
            task(&arguments(&["--identifiants", "--voix", "v.onnx"])),
            Some(Task::Ids {
                model: "v.onnx".into()
            })
        );
        for wrong in [
            &[][..],
            &["--voix", "v.onnx"],
            &["--voix", "v.onnx", "--sortie"],
            &["Bonjour", "--voix", "v.onnx", "--sortie", "o.wav"],
        ] {
            assert_eq!(task(&arguments(wrong)), None, "{wrong:?}");
        }
        assert_eq!(Failure::Usage.code(), 64);
    }

    fn request(line: &str) -> Result<Request, Failure> {
        read_request(line.as_bytes())
    }

    fn with_text(text: &str) -> Result<Request, Failure> {
        let text = serde_json::Value::from(text);
        request(&format!(
            r#"{{"text": {text}, "length_scale": 1, "noise_scale": 0.5, "noise_w": 0.5}}"#
        ))
    }

    #[test]
    fn requests_read_or_refused() {
        let line =
            r#"{"text": "Bonjour !", "length_scale": 1.0, "noise_scale": 0.667, "noise_w": 0.8}"#;
        let read = request(&format!("{line}\nautre chose"));
        assert!(
            read.as_ref().is_ok_and(|read| read.text == "Bonjour !"),
            "{read:?}"
        );
        let longest = "é".repeat(nabvoices::MAX_TEXT);
        assert!(with_text(&longest).is_ok());
        // Trimmed first, as the web interface does.
        let spaced = with_text(&format!("  {longest}\n"));
        assert!(
            spaced.as_ref().is_ok_and(|read| read.text == longest),
            "{spaced:?}"
        );
        // Escaped (\u0001), the longest text still fits in a request.
        assert!(with_text(&"\u{1}".repeat(nabvoices::MAX_TEXT)).is_ok());
        for refused in [" \n\t", "a\0b", &format!("{longest}é")] {
            assert!(
                matches!(with_text(refused), Err(Failure::Refused(_))),
                "{refused:?}"
            );
        }
        // Nothing of the text in a reason, even in a field of another type.
        let secret = "Joyeux anniversaire Élise";
        for line in [
            format!(
                r#"{{"text": "{secret}", "length_scale": "{secret}", "noise_scale": 0.5, "noise_w": 0.5}}"#
            ),
            format!(r#"{{"text": "{secret}", "{secret}": 1}}"#),
            format!(
                r#"{{"text": "{}", "length_scale": 1, "noise_scale": 0.5, "noise_w": 0.5}}"#,
                "é".repeat(nabvoices::MAX_TEXT + 1)
            ),
        ] {
            let reason = match request(&line) {
                Err(Failure::Refused(reason)) => reason,
                other => format!("not refused: {other:?}"),
            };
            assert!(
                reason.starts_with("request") || reason.starts_with("text of"),
                "{reason}"
            );
            assert!(
                !reason.contains("Joyeux") && !reason.contains('é'),
                "{reason}"
            );
        }
        for wrong in [
            "",
            "pas du JSON",
            r#"{"text": "Bonjour", "length_scale": 1, "noise_scale": 0.5}"#,
            r#"{"text": "Bonjour", "length_scale": 1, "noise_scale": 0.5, "noise_w": 0.5, "voix": "x"}"#,
        ] {
            assert!(
                matches!(request(wrong), Err(Failure::Refused(_))),
                "{wrong}"
            );
        }
    }

    #[test]
    fn scales_in_range() {
        let with = |length_scale, noise_scale| Request {
            text: String::new(),
            length_scale,
            noise_scale,
            noise_w: 0.8,
        };
        for tone in nabvoices::Tone::ALL {
            let scales = tone.scales();
            assert_eq!(
                checked_scales(&with(scales.length_scale, scales.noise_scale)).ok(),
                Some(Scales {
                    noise_w: 0.8,
                    ..scales
                })
            );
        }
        for (length, noise) in [
            (0.0, 0.5),
            (1.0, -0.1),
            (f32::NAN, 0.5),
            (1.0, f32::INFINITY),
            (11.0, 0.5),
        ] {
            assert!(
                checked_scales(&with(length, noise)).is_err(),
                "{length} {noise}"
            );
        }
    }

    #[test]
    fn written_whole_or_not_at_all() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let output = dir.path().join("voix.wav");
        let failed = write_atomically(&output, |part| {
            std::fs::write(part, b"moitie").map_err(|error| error.to_string())?;
            Err("coupé".to_owned())
        });
        assert!(matches!(failed, Err(Failure::Other(_))));
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 0, "nothing left");
        let done = write_atomically(&output, |part| {
            std::fs::write(part, b"entier").map_err(|error| error.to_string())
        });
        assert!(done.is_ok());
        assert_eq!(std::fs::read(&output)?, b"entier");
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 1);
        Ok(())
    }

    /// A WAV that cannot take its name: the reason does not tell the name
    /// (made from the text).
    #[test]
    fn the_name_of_the_voice_never_told() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let output = dir.path().join("0123456789abcdef.wav");
        // A folder in its place: the renaming fails.
        std::fs::create_dir_all(output.join("plein"))?;
        let failed = write_atomically(&output, |part| {
            std::fs::write(part, b"RIFF").map_err(|error| error.to_string())
        });
        let reason = match failed {
            Err(Failure::Other(reason)) => reason,
            other => format!("0123456789abcdef: not refused: {other:?}"),
        };
        assert!(!reason.contains("0123456789abcdef"), "{reason}");
        assert!(!nabvoices::part_of(&output).exists());
        Ok(())
    }
}
