//! Voice commands (pynab: the ASR of nabd, Kaldi and Snips): a closed list
//! of keywords recognised on the rabbit by `nabz-kws` (crate kws).
//!
//! While the button is held, arecord writes the microphone (raw S16_LE,
//! 16 kHz, stereo) into a pipe read by `nabz-kws listen`; when the button
//! is released (or after `MAX_RECORDING`), arecord is stopped (SIGTERM),
//! nabz-kws sees the end of its input and writes one JSON line,
//! `{"class":"meteo","probability":0.97}`. Recognition in a process of its
//! own: tract is loaded only while listening, and a failure of the model
//! never takes nabd down. Nothing of the recording is kept.
//!
//! Settings (environment of nabd-rs.service), all optional:
//!
//!   NABD_KWS            program (/opt/nabz/bin/nabz-kws)
//!   NABD_KWS_MODEL      model (/opt/nabz/share/kws/kws.onnx)
//!   NABD_KWS_CLASSES    its classes (/opt/nabz/share/kws/kws.json)
//!   NABD_KWS_CHANNEL    microphone channel, 0 (left) or 1 (right); without
//!                       it, the one chosen on the "Micro" page of nabweb-rs
//!                       (micro.json, see micro.rs), else 1
//!   NABD_MICRO_FILE     that choice (/var/lib/nabz/micro.json)
//!   NABD_KWS_THRESHOLD  probability below which a word is not understood (0.6)
//!
//! Without the program, the model or its classes, the button's "hold"
//! goes to the services as before.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Map, Value, json};
use tokio::io::AsyncReadExt;
use tokio::process::{Child, Command};
use tokio_util::sync::CancellationToken;

use crate::hw::sound;
use crate::micro;

pub const PROGRAM: &str = "/opt/nabz/bin/nabz-kws";
pub const MODEL: &str = "/opt/nabz/share/kws/kws.onnx";
pub const CLASSES: &str = "/opt/nabz/share/kws/kws.json";
pub const THRESHOLD: f32 = 0.6;
/// Longest recording, even if the button stays down.
pub const MAX_RECORDING: Duration = Duration::from_secs(5);
/// Shortest recording, even if the button is released at once: people
/// release it while or just after saying the word, often during
/// listen.mp3 (seen on the rabbit: 10 ms recordings).
pub const MIN_RECORDING: Duration = Duration::from_secs(3);
/// Longest wait for the answer once the recording is over.
pub const MAX_RECOGNITION: Duration = Duration::from_secs(5);
/// Wait for arecord to leave after SIGTERM, before SIGKILL.
const RECORDER_EXIT: Duration = Duration::from_secs(1);
/// Longest answer read from nabz-kws (one short line is expected).
const MAX_ANSWER: u64 = 4096;

/// What nabz-kws heard.
#[derive(Debug, Clone, PartialEq)]
pub struct Heard {
    pub class: String,
    pub probability: f32,
}

/// The recogniser: how to record, how to recognise.
#[derive(Debug, Clone)]
pub struct Kws {
    /// Program and arguments writing raw PCM on stdout until SIGTERM.
    recorder: Vec<String>,
    /// Program and arguments reading it on stdin, answering on stdout
    /// (`--channel` is added).
    recogniser: Vec<String>,
    /// NABD_KWS_CHANNEL, else the choice of the "Micro" page (micro.json,
    /// read at each listening).
    channel: micro::VoiceChannel,
    pub threshold: f32,
    min_recording: Duration,
    max_recording: Duration,
    max_recognition: Duration,
}

impl Kws {
    /// From the environment (see the module); None, with a log line, when
    /// a file is missing.
    pub fn from_env() -> Option<Kws> {
        Kws::from_settings(|name| std::env::var(name).ok())
    }

    fn from_settings(setting: impl Fn(&str) -> Option<String>) -> Option<Kws> {
        let path = |name: &str, default: &str| {
            PathBuf::from(setting(name).unwrap_or_else(|| default.to_owned()))
        };
        let program = path("NABD_KWS", PROGRAM);
        let model = path("NABD_KWS_MODEL", MODEL);
        let classes = path("NABD_KWS_CLASSES", CLASSES);
        if let Some(missing) = [&program, &model, &classes]
            .into_iter()
            .find(|path| !path.is_file())
        {
            tracing::info!(missing = %missing.display(), "no voice commands: the button's hold goes to the services");
            return None;
        }
        let threshold = match setting("NABD_KWS_THRESHOLD") {
            None => THRESHOLD,
            Some(text) => match parse_threshold(&text) {
                Some(threshold) => threshold,
                None => {
                    tracing::warn!(
                        text,
                        "NABD_KWS_THRESHOLD not a number in 0..1, {THRESHOLD} kept"
                    );
                    THRESHOLD
                }
            },
        };
        tracing::info!(program = %program.display(), model = %model.display(), threshold, "voice commands");
        Some(Kws {
            channel: micro::VoiceChannel::from_settings(&setting),
            ..Kws::new(
                recorder_command(),
                recogniser_command(&program, &model, &classes),
                threshold,
            )
        })
    }

    pub fn new(recorder: Vec<String>, recogniser: Vec<String>, threshold: f32) -> Kws {
        Kws {
            recorder,
            recogniser,
            channel: micro::VoiceChannel::default(),
            threshold,
            min_recording: MIN_RECORDING,
            max_recording: MAX_RECORDING,
            max_recognition: MAX_RECOGNITION,
        }
    }

    /// Another shortest recording (tests).
    #[cfg(test)]
    pub fn with_minimum(mut self, min_recording: Duration) -> Kws {
        self.min_recording = min_recording;
        self
    }

    /// Shorter limits (tests).
    #[cfg(test)]
    pub fn with_limits(mut self, max_recording: Duration, max_recognition: Duration) -> Kws {
        self.max_recording = max_recording;
        self.max_recognition = max_recognition;
        self
    }

    /// The microphone channel for nabz-kws now.
    pub fn channel(&self) -> u8 {
        self.channel.get()
    }

    /// Records until `stop` (released button, but `MIN_RECORDING` at
    /// least) or `MAX_RECORDING`; the
    /// recogniser then has the whole recording.
    pub async fn record(&self, stop: &CancellationToken) -> Result<Recognising> {
        let ([recogniser, recogniser_arguments @ ..], [recorder, recorder_arguments @ ..]) =
            (self.recogniser.as_slice(), self.recorder.as_slice())
        else {
            bail!("empty command");
        };
        let (pipe_output, pipe_input) = std::io::pipe().context("pipe")?;
        // Each Command keeps its end of the pipe until dropped: dropped
        // right after the spawn, so that the recogniser sees the end of
        // the recording when arecord leaves (the ends are close-on-exec).
        let recognising = {
            let mut command = Command::new(recogniser);
            command
                .args(recogniser_arguments)
                .args(["--channel", &self.channel().to_string()])
                .stdin(pipe_output)
                .stdout(Stdio::piped())
                .kill_on_drop(true);
            command
                .spawn()
                .with_context(|| format!("starting {recogniser}"))?
        };
        let mut recording = {
            let mut command = Command::new(recorder);
            command
                .args(recorder_arguments)
                .stdin(Stdio::null())
                .stdout(pipe_input)
                .kill_on_drop(true);
            command
                .spawn()
                .with_context(|| format!("starting {recorder}"))?
        };
        let started = tokio::time::Instant::now();
        let shortest = started + self.min_recording.min(self.max_recording);
        let early_end = tokio::select! {
            () = async {
                stop.cancelled().await;
                tokio::time::sleep_until(shortest).await;
            } => None,
            () = tokio::time::sleep(self.max_recording) => None,
            status = recording.wait() => Some(status),
        };
        match early_end {
            Some(status) => {
                tracing::warn!(?status, "recording ended before the button was released")
            }
            None => stop_recorder(&mut recording).await,
        }
        Ok(Recognising {
            child: recognising,
            timeout: self.max_recognition,
        })
    }
}

/// SIGTERM (arecord writes what it has and leaves), then SIGKILL if it
/// does not; reaped in both cases.
async fn stop_recorder(recording: &mut Child) {
    let pid = recording
        .id()
        .and_then(|id| i32::try_from(id).ok())
        .and_then(rustix::process::Pid::from_raw);
    if let Some(pid) = pid {
        let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
    }
    if tokio::time::timeout(RECORDER_EXIT, recording.wait())
        .await
        .is_err()
    {
        tracing::warn!("recorder still running after SIGTERM, killed");
        let _ = recording.kill().await;
    }
}

/// The recogniser at work, once the recording is over.
pub struct Recognising {
    child: Child,
    timeout: Duration,
}

impl Recognising {
    /// Its answer, within `MAX_RECOGNITION` (killed and reaped otherwise).
    pub async fn answer(mut self) -> Result<Heard> {
        let Some(stdout) = self.child.stdout.take() else {
            bail!("no output of the recogniser");
        };
        let mut output = String::new();
        let child = &mut self.child;
        let finished = tokio::time::timeout(self.timeout, async {
            stdout.take(MAX_ANSWER).read_to_string(&mut output).await?;
            child.wait().await
        })
        .await;
        match finished {
            Ok(Ok(status)) if status.success() => parse_answer(&output),
            Ok(Ok(status)) => bail!("recogniser failed ({status})"),
            Ok(Err(error)) => Err(error).context("reading the recogniser"),
            Err(_) => {
                let _ = self.child.kill().await;
                bail!("no answer of the recogniser within {:?}", self.timeout)
            }
        }
    }
}

/// arecord on the card of the TagTagTag: what `nabz-kws listen` expects
/// by default (16 kHz, 2 channels, S16_LE).
pub(crate) fn recorder_command() -> Vec<String> {
    [
        "arecord",
        "-q",
        "-D",
        sound::DEVICE,
        "-f",
        "S16_LE",
        "-r",
        "16000",
        "-c",
        "2",
        "-t",
        "raw",
    ]
    .map(str::to_owned)
    .to_vec()
}

fn recogniser_command(program: &Path, model: &Path, classes: &Path) -> Vec<String> {
    vec![
        program.to_string_lossy().into_owned(),
        "listen".to_owned(),
        "--model".to_owned(),
        model.to_string_lossy().into_owned(),
        "--classes".to_owned(),
        classes.to_string_lossy().into_owned(),
    ]
}

fn parse_threshold(text: &str) -> Option<f32> {
    text.trim()
        .parse::<f32>()
        .ok()
        .filter(|threshold| (0.0..=1.0).contains(threshold))
}

/// The answer of nabz-kws: its last line, `{"class":…,"probability":…}`.
pub fn parse_answer(output: &str) -> Result<Heard> {
    let line = output
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .context("no answer")?;
    let answer: Value =
        serde_json::from_str(line).with_context(|| format!("unreadable answer: {line}"))?;
    let class = answer["class"].as_str().context("no class in the answer")?;
    let probability = answer["probability"]
        .as_f64()
        .context("no probability in the answer")?;
    if !(0.0..=1.0).contains(&probability) {
        bail!("probability out of 0..1: {probability}");
    }
    Ok(Heard {
        class: class.to_owned(),
        probability: probability as f32,
    })
}

/// The intent of a class, in pynab's names, and the day it is about (0:
/// today, 1: tomorrow) for the weather. The classes, plus `climate`, are
/// the actions of the gestures (`nabclient::gestures::ACTIONS`) but
/// `ears_home`, done by nabd-rs without a command.
fn intent(class: &str) -> Option<(&'static str, Option<i64>)> {
    Some(match class {
        "dis_moi" => ("nab8balld/8ball", None),
        "dodo" => ("nabclockd/sleep", None),
        "heure" => ("nabclockd/clock", None),
        "meteo" => ("nabweatherd/forecast", Some(0)),
        "meteo_demain" => ("nabweatherd/forecast", Some(1)),
        "pollution" => ("nabairqualityd/forecast", None),
        "radio" => ("nabradio/play", None),
        "surprise" => ("nabsurprised/surprise", None),
        "taichi" => ("nabtaichid/taichi", None),
        // A gesture only (nabz 1.12): the temperature of the room, said by nabz.
        "climate" => (nabclient::climate::INTENT, None),
        // "autre", "silence", and any class of a future model.
        _ => return None,
    })
}

/// The `nlu` of the asr_event of what was heard, None if not understood
/// (below `threshold`, or not a command). The weather gets the date of
/// the day asked for, at midnight (ISO 8601, as pynab's Snips).
pub fn understood(heard: &Heard, threshold: f32, now: &jiff::Zoned) -> Option<Map<String, Value>> {
    if heard.probability < threshold {
        return None;
    }
    nlu(&heard.class, now)
}

/// The `nlu` of the asr_event of a keyword (a class of the model, or the
/// action of a gesture), None if it is not a command.
pub fn nlu(word: &str, now: &jiff::Zoned) -> Option<Map<String, Value>> {
    let (intent, day) = intent(word)?;
    let mut nlu = Map::from_iter([("intent".to_owned(), json!(intent))]);
    if let Some(days) = day {
        let date = now.date().checked_add(jiff::Span::new().days(days)).ok()?;
        let midnight = date.to_zoned(now.time_zone().clone()).ok()?;
        nlu.insert(
            "date".to_owned(),
            json!(midnight.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string()),
        );
    }
    Some(nlu)
}

/// Event type of an intent: `asr/<app>` (pynab: `asr/*` without app).
pub fn event_type(nlu: &Map<String, Value>) -> String {
    match nlu
        .get("intent")
        .and_then(Value::as_str)
        .and_then(|intent| intent.split_once('/'))
    {
        Some((app, _)) => format!("asr/{app}"),
        None => "asr/*".to_owned(),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A recogniser answering `answer` once its input is over.
    pub fn fake(answer: &str) -> Kws {
        Kws::new(
            ["sh", "-c", "exec cat /dev/zero"]
                .map(str::to_owned)
                .to_vec(),
            vec![
                "sh".to_owned(),
                "-c".to_owned(),
                format!("cat > /dev/null; echo '{answer}'"),
            ],
            THRESHOLD,
        )
    }

    fn heard(class: &str, probability: f32) -> Heard {
        Heard {
            class: class.to_owned(),
            probability,
        }
    }

    fn paris(text: &str) -> Result<jiff::Zoned> {
        Ok(text
            .parse::<jiff::civil::DateTime>()?
            .in_tz("Europe/Paris")?)
    }

    #[test]
    fn classes_to_intents() -> Result<()> {
        let now = paris("2026-12-31T23:30")?;
        let intent_of = |class: &str| {
            understood(&heard(class, 0.9), THRESHOLD, &now)
                .and_then(|nlu| nlu.get("intent").and_then(Value::as_str).map(str::to_owned))
        };
        for (class, expected) in [
            ("dis_moi", "nab8balld/8ball"),
            ("dodo", "nabclockd/sleep"),
            ("heure", "nabclockd/clock"),
            ("meteo", "nabweatherd/forecast"),
            ("meteo_demain", "nabweatherd/forecast"),
            ("pollution", "nabairqualityd/forecast"),
            ("radio", "nabradio/play"),
            ("surprise", "nabsurprised/surprise"),
            ("taichi", "nabtaichid/taichi"),
            ("climate", nabclient::climate::INTENT),
        ] {
            assert_eq!(intent_of(class).as_deref(), Some(expected), "{class}");
        }
        for class in ["autre", "silence", "inconnu", ""] {
            assert_eq!(intent_of(class), None, "{class}");
        }
        Ok(())
    }

    /// Every action of a gesture is a command, the same `nlu` as the word,
    /// but `ears_home`, done by nabd-rs itself.
    #[test]
    fn gesture_actions_are_commands() -> Result<()> {
        let now = paris("2026-12-31T23:30")?;
        assert_eq!(nlu(nabclient::gestures::EARS_HOME, &now), None);
        for action in nabclient::gestures::ACTIONS
            .into_iter()
            .filter(|action| *action != nabclient::gestures::EARS_HOME)
        {
            assert!(nlu(action, &now).is_some(), "{action}");
            assert_eq!(
                nlu(action, &now),
                understood(&heard(action, 0.9), THRESHOLD, &now),
                "{action}"
            );
        }
        Ok(())
    }

    #[test]
    fn weather_dates() -> Result<()> {
        // The last evening of the year: tomorrow is in the next one.
        let now = paris("2026-12-31T23:30")?;
        let date = |class: &str| {
            understood(&heard(class, 0.9), THRESHOLD, &now).and_then(|nlu| nlu.get("date").cloned())
        };
        assert_eq!(date("meteo"), Some(json!("2026-12-31T00:00:00+01:00")));
        assert_eq!(
            date("meteo_demain"),
            Some(json!("2027-01-01T00:00:00+01:00"))
        );
        assert_eq!(date("pollution"), None);
        // Summer time.
        let now = paris("2026-07-14T08:00")?;
        let nlu = understood(&heard("meteo", 0.9), THRESHOLD, &now);
        assert_eq!(
            nlu.and_then(|nlu| nlu.get("date").cloned()),
            Some(json!("2026-07-14T00:00:00+02:00"))
        );
        Ok(())
    }

    #[test]
    fn threshold() -> Result<()> {
        let now = paris("2026-07-14T08:00")?;
        assert!(understood(&heard("heure", 0.6), 0.6, &now).is_some());
        assert!(understood(&heard("heure", 0.59), 0.6, &now).is_none());
        assert!(understood(&heard("heure", 0.2), 0.1, &now).is_some());
        assert_eq!(parse_threshold(" 0.75 "), Some(0.75));
        assert_eq!(parse_threshold("1.5"), None);
        assert_eq!(parse_threshold("-0.1"), None);
        assert_eq!(parse_threshold("NaN"), None);
        assert_eq!(parse_threshold("beaucoup"), None);
        Ok(())
    }

    #[test]
    fn answers() {
        assert_eq!(
            parse_answer("{\"class\":\"meteo\",\"probability\":0.97}\n").ok(),
            Some(heard("meteo", 0.97))
        );
        // The last line counts.
        assert_eq!(
            parse_answer("notice\n{\"class\":\"radio\",\"probability\":1}\n\n").ok(),
            Some(heard("radio", 1.0))
        );
        for bad in [
            "",
            "\n",
            "meteo",
            "{\"class\":\"meteo\"}",
            "{\"probability\":0.5}",
            "{\"class\":3,\"probability\":0.5}",
            "{\"class\":\"meteo\",\"probability\":1.5}",
            "{\"class\":\"meteo\",\"probability\":\"0.5\"}",
        ] {
            assert!(parse_answer(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn event_types() {
        let nlu = |intent: &str| Map::from_iter([("intent".to_owned(), json!(intent))]);
        assert_eq!(event_type(&nlu("nabradio/play")), "asr/nabradio");
        assert_eq!(event_type(&nlu("nabclockd/clock")), "asr/nabclockd");
        assert_eq!(event_type(&nlu("orphan")), "asr/*");
    }

    #[test]
    fn settings() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let file = |name: &str| -> Result<String> {
            let path = folder.path().join(name);
            std::fs::write(&path, "")?;
            Ok(path.to_string_lossy().into_owned())
        };
        let (program, model, classes) = (file("nabz-kws")?, file("kws.onnx")?, file("kws.json")?);
        let choice = folder.path().join("micro.json");
        std::fs::write(&choice, r#"{"channel": 1}"#)?;
        let choice = choice.to_string_lossy().into_owned();
        let all = |name: &str| match name {
            "NABD_KWS" => Some(program.clone()),
            "NABD_KWS_MODEL" => Some(model.clone()),
            "NABD_KWS_CLASSES" => Some(classes.clone()),
            "NABD_KWS_THRESHOLD" => Some("0.8".to_owned()),
            "NABD_KWS_CHANNEL" => Some("0".to_owned()),
            "NABD_MICRO_FILE" => Some(choice.clone()),
            _ => None,
        };
        let kws = Kws::from_settings(all).context("kws")?;
        assert_eq!(kws.threshold, 0.8);
        assert_eq!(
            kws.recogniser,
            recogniser_command(Path::new(&program), Path::new(&model), Path::new(&classes))
        );
        // The variable wins over the choice of the page, then the page.
        assert_eq!(kws.channel(), 0);
        let no_variable = |name: &str| {
            if name == "NABD_KWS_CHANNEL" {
                None
            } else {
                all(name)
            }
        };
        assert_eq!(
            Kws::from_settings(no_variable).map(|kws| kws.channel()),
            Some(1)
        );
        std::fs::write(&choice, r#"{"channel": 0}"#)?;
        assert_eq!(
            Kws::from_settings(no_variable).map(|kws| kws.channel()),
            Some(0)
        );
        assert_eq!(kws.recorder[0], "arecord");
        assert!(
            kws.recorder
                .windows(2)
                .any(|pair| pair == ["-D", sound::DEVICE])
        );
        // A bad threshold keeps the default.
        let bad = |name: &str| {
            if name == "NABD_KWS_THRESHOLD" {
                Some("2".to_owned())
            } else {
                all(name)
            }
        };
        assert_eq!(
            Kws::from_settings(bad).map(|kws| kws.threshold),
            Some(THRESHOLD)
        );
        // A missing file: no voice commands.
        let no_model = |name: &str| {
            if name == "NABD_KWS_MODEL" {
                Some("/nonexistent/kws.onnx".to_owned())
            } else {
                all(name)
            }
        };
        assert!(Kws::from_settings(no_model).is_none());
        Ok(())
    }

    #[tokio::test]
    async fn recording_then_answer() -> Result<()> {
        let kws = fake(r#"{"class":"meteo","probability":0.9}"#).with_minimum(Duration::ZERO);
        let stop = CancellationToken::new();
        let stopper = stop.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            stopper.cancel();
        });
        let started = std::time::Instant::now();
        let heard = kws.record(&stop).await?.answer().await?;
        assert_eq!(
            heard,
            Heard {
                class: "meteo".to_owned(),
                probability: 0.9
            }
        );
        assert!(started.elapsed() < Duration::from_secs(3));
        Ok(())
    }

    #[tokio::test]
    async fn stopped_before_the_start() -> Result<()> {
        // Released during listen.mp3: the recording ends at once.
        let stop = CancellationToken::new();
        stop.cancel();
        let started = std::time::Instant::now();
        let heard = fake(r#"{"class":"radio","probability":0.7}"#)
            .with_minimum(Duration::ZERO)
            .record(&stop)
            .await?
            .answer()
            .await?;
        assert_eq!(heard.class, "radio");
        assert!(started.elapsed() < Duration::from_secs(3));
        Ok(())
    }

    #[tokio::test]
    async fn released_at_once_the_recording_lasts_the_minimum() -> Result<()> {
        // Seen on the rabbit: released during listen.mp3, 10 ms recorded.
        let stop = CancellationToken::new();
        stop.cancel();
        let started = std::time::Instant::now();
        let heard = fake(r#"{"class":"radio","probability":0.7}"#)
            .with_minimum(Duration::from_millis(400))
            .record(&stop)
            .await?
            .answer()
            .await?;
        assert_eq!(heard.class, "radio");
        assert!(started.elapsed() >= Duration::from_millis(400));
        Ok(())
    }

    #[tokio::test]
    async fn the_recording_has_a_limit() -> Result<()> {
        let kws = fake(r#"{"class":"heure","probability":0.9}"#)
            .with_limits(Duration::from_millis(300), Duration::from_secs(5));
        // Never stopped: the limit ends it.
        let started = std::time::Instant::now();
        let heard = kws
            .record(&CancellationToken::new())
            .await?
            .answer()
            .await?;
        assert_eq!(heard.class, "heure");
        assert!(started.elapsed() < Duration::from_secs(3));
        Ok(())
    }

    #[tokio::test]
    async fn a_silent_recogniser_is_killed() -> Result<()> {
        let kws = Kws::new(
            ["sh", "-c", "exec cat /dev/zero"]
                .map(str::to_owned)
                .to_vec(),
            ["sh", "-c", "exec sleep 30"].map(str::to_owned).to_vec(),
            THRESHOLD,
        )
        .with_limits(Duration::from_secs(5), Duration::from_millis(300))
        .with_minimum(Duration::ZERO);
        let stop = CancellationToken::new();
        stop.cancel();
        let started = std::time::Instant::now();
        assert!(kws.record(&stop).await?.answer().await.is_err());
        assert!(started.elapsed() < Duration::from_secs(3));
        Ok(())
    }

    #[tokio::test]
    async fn failures_of_the_recogniser() -> Result<()> {
        let stop = CancellationToken::new();
        stop.cancel();
        let failing = Kws::new(
            ["sh", "-c", "exec cat /dev/zero"]
                .map(str::to_owned)
                .to_vec(),
            [
                "sh",
                "-c",
                "cat > /dev/null; echo '{\"class\":\"meteo\",\"probability\":0.9}'; exit 2",
            ]
            .map(str::to_owned)
            .to_vec(),
            THRESHOLD,
        );
        assert!(failing.record(&stop).await?.answer().await.is_err());
        let missing = Kws::new(
            ["sh", "-c", "exec cat /dev/zero"]
                .map(str::to_owned)
                .to_vec(),
            vec!["/nonexistent/nabz-kws".to_owned()],
            THRESHOLD,
        );
        assert!(missing.record(&stop).await.is_err());
        // No recorder: an error (the recogniser started first is killed).
        let no_recorder = Kws::new(
            vec!["/nonexistent/arecord".to_owned()],
            [
                "sh",
                "-c",
                "cat > /dev/null; echo '{\"class\":\"silence\",\"probability\":0.9}'",
            ]
            .map(str::to_owned)
            .to_vec(),
            THRESHOLD,
        );
        assert!(no_recorder.record(&stop).await.is_err());
        Ok(())
    }
}
