//! Microphone check, for the "Micro" page of nabweb-rs (packets
//! `mic_test`, `mic_apply` and `mic_restore`, PROTOCOL.md): nabweb-rs has
//! access neither to the sound card nor to the mixer settings, nabd-rs
//! does the hardware part.
//!
//! - A take (`mic_test`): the mixer set for the take if asked (amixer),
//!   arecord for 3 s (silence) or 4 s (speech), the mixer back as it was,
//!   mixerd paused meanwhile (SIGSTOP, then SIGCONT): it puts its own gains
//!   back as soon as they change;
//!   then the levels measured by `nabz-kws micro measure --json`, in a
//!   process of its own as for the voice commands. Nothing is kept.
//! - A setting (`mic_apply`): the microphone keys of mixerd's mixer.conf
//!   rewritten (the other lines kept as they are, a copy
//!   `mixer.conf.avant-calibration` made the first time), mixerd told to
//!   reload it (SIGUSR1), the channel of the voice commands written to
//!   `micro.json`.
//! - Back to the previous setting (`mic_restore`): the microphone keys of
//!   mixer.conf taken back from its copy (the other lines, such as the
//!   volume of the speaker, stay as they are now), the copy and micro.json
//!   removed, mixerd reloaded. Without a copy nothing was applied: the
//!   setting in place is already the one before.
//!
//! The channel of the voice commands is NABD_KWS_CHANNEL if set, else the
//! one of micro.json, else 1 (`VoiceChannel`, shared with voice.rs).
//!
//! Settings (environment of nabd-rs.service), all optional:
//!
//!   NABD_KWS           nabz-kws (/opt/nabz/bin/nabz-kws)
//!   NABD_MIXER_CONF    mixerd's settings (/var/lib/tagtagtag-sound/mixer.conf)
//!   NABD_MIXERD_PID    mixerd's pid file (/run/tagtagtag-mixerd.pid)
//!   NABD_MICRO_FILE    channel chosen on the page (/var/lib/nabz/micro.json)

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use kws::micro::{BOOST_MAX, CAPTURE_MAX};
use serde_json::{Map, Value, json};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use crate::voice;

/// The sound card of the TagTagTag (amixer -c).
pub const CARD: &str = "tagtagtagsound";
pub const MIXER_CONF: &str = "/var/lib/tagtagtag-sound/mixer.conf";
pub const MIXERD_PID: &str = "/run/tagtagtag-mixerd.pid";
/// Name of mixerd's process (`tagtagtag-mixerd`, cut to 15 characters by
/// the kernel), checked before it is signalled: a stale pid file must not
/// make us signal another process.
pub const MIXERD_NAME: &str = "tagtagtag-mixer";
pub const SETTINGS_FILE: &str = "/var/lib/nabz/micro.json";
/// Suffix of the copy of mixer.conf made before its first change.
pub const BACKUP_SUFFIX: &str = ".avant-calibration";
/// The channel of the voice commands by default: the right one (the left
/// one of the rabbit is noisy).
pub const DEFAULT_CHANNEL: u8 = 1;
/// Controls of the WM8960: the capture gain (stereo), the boost of the
/// INPUT1 inputs (one per side).
const CAPTURE_CONTROL: &str = "Capture Volume";
const BOOST_CONTROLS: [&str; 2] = [
    "Left Input Boost Mixer LINPUT1 Volume",
    "Right Input Boost Mixer RINPUT1 Volume",
];
/// Keys of the microphone in mixer.conf.
const ENABLED_KEY: &str = "microphone-enabled";
const BOOST_KEY: &str = "input1-base";
const CAPTURE_KEY: &str = "capture-base";
/// Longest wait for arecord beyond the length of the take.
const RECORD_MARGIN: Duration = Duration::from_secs(3);
/// Longest wait for one call of amixer (it answers at once).
const MIXER_TIMEOUT: Duration = Duration::from_secs(1);
/// Longest wait for the measure of a take.
const MEASURE_TIMEOUT: Duration = Duration::from_secs(3);
/// Longest take (`Micro::test`): the gains, the recording, the gains back,
/// the measure. With the start sound (`SIGNAL_LIMIT`), nabd-rs answers a
/// `mic_test` within 15 s: less than `TAKE_WAIT` (20 s), the wait of
/// nabweb-rs (pages/micro.rs).
pub const TAKE_LIMIT: Duration = Duration::from_secs(12);
/// Longest start sound of a take (asr/listen.mp3, under 1 s).
pub const SIGNAL_LIMIT: Duration = Duration::from_secs(3);
/// Longest answer read from amixer or nabz-kws.
const MAX_OUTPUT: usize = 64 * 1024;

/// The gains of the microphone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gains {
    /// `Capture Volume`, left and right (0 to `CAPTURE_MAX`, 39 = +12 dB).
    pub capture: [u8; 2],
    /// INPUT1 boost, left and right (0 to `BOOST_MAX`, 3 = +29 dB).
    pub boost: [u8; 2],
}

impl Gains {
    /// The same gains on both sides.
    pub fn both(capture: u8, boost: u8) -> Gains {
        Gains {
            capture: [capture; 2],
            boost: [boost; 2],
        }
    }

    pub fn to_json(self) -> Value {
        json!({"capture": self.capture, "boost": self.boost})
    }
}

/// A take of the check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Silence,
    Speech,
}

impl Step {
    /// Length of the take.
    pub fn seconds(self) -> u32 {
        match self {
            Step::Silence => 3,
            Step::Speech => 4,
        }
    }
}

/// A `mic_test` packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MicTest {
    pub step: Step,
    /// Gains for the take (None: those in place).
    pub gains: Option<Gains>,
}

/// An integer field of a packet in `0..=max`; Err: the message.
fn small_number(packet: &Map<String, Value>, name: &str, max: u8) -> Result<Option<u8>, String> {
    match packet.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .and_then(|number| u8::try_from(number).ok())
            .filter(|number| *number <= max)
            .map(Some)
            .ok_or_else(|| format!("Invalid {name} slot, expected an integer from 0 to {max}")),
    }
}

impl MicTest {
    /// Err: the message of the MalformedPacket answer.
    pub fn parse(packet: &Map<String, Value>) -> Result<MicTest, String> {
        let step = match packet.get("step").and_then(Value::as_str) {
            Some("silence") => Step::Silence,
            Some("speech") => Step::Speech,
            _ => return Err("Invalid step slot, expected silence or speech".to_owned()),
        };
        let capture = small_number(packet, "capture", CAPTURE_MAX)?;
        let boost = small_number(packet, "boost", BOOST_MAX)?;
        let gains = match (capture, boost) {
            (Some(capture), Some(boost)) => Some(Gains::both(capture, boost)),
            (None, None) => None,
            _ => {
                return Err("Invalid capture and boost slots, expected both or neither".to_owned());
            }
        };
        Ok(MicTest { step, gains })
    }
}

/// A `mic_apply` packet: the setting to keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MicApply {
    pub capture: u8,
    pub boost: u8,
    /// Channel of the voice commands.
    pub channel: u8,
}

impl MicApply {
    /// Err: the message of the MalformedPacket answer.
    pub fn parse(packet: &Map<String, Value>) -> Result<MicApply, String> {
        let required = |name: &str, max: u8| {
            small_number(packet, name, max)?.ok_or_else(|| format!("Missing required {name} slot"))
        };
        Ok(MicApply {
            capture: required("capture", CAPTURE_MAX)?,
            boost: required("boost", BOOST_MAX)?,
            channel: required("channel", 1)?,
        })
    }
}

/// The channel of the voice commands: NABD_KWS_CHANNEL if it is 0 or 1
/// (read once, at start), else the one of micro.json (read each time: the
/// page may change it), else `DEFAULT_CHANNEL`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceChannel {
    /// NABD_KWS_CHANNEL, when it is a channel.
    variable: Option<u8>,
    /// micro.json.
    file: PathBuf,
}

impl Default for VoiceChannel {
    fn default() -> VoiceChannel {
        VoiceChannel {
            variable: None,
            file: PathBuf::from(SETTINGS_FILE),
        }
    }
}

impl VoiceChannel {
    /// From NABD_KWS_CHANNEL and NABD_MICRO_FILE.
    pub fn from_settings(setting: &impl Fn(&str) -> Option<String>) -> VoiceChannel {
        VoiceChannel {
            variable: setting("NABD_KWS_CHANNEL").and_then(|text| channel_of(&text)),
            file: setting("NABD_MICRO_FILE")
                .map_or_else(|| PathBuf::from(SETTINGS_FILE), PathBuf::from),
        }
    }

    /// The channel now.
    pub fn get(&self) -> u8 {
        self.variable
            .or_else(|| saved_channel(&std::fs::read_to_string(&self.file).ok()?))
            .unwrap_or(DEFAULT_CHANNEL)
    }

    /// NABD_KWS_CHANNEL decides the channel: micro.json is not read.
    pub fn fixed(&self) -> bool {
        self.variable.is_some()
    }

    /// micro.json, written by `Micro::apply`.
    pub fn file(&self) -> &Path {
        &self.file
    }
}

/// A channel written as text ("0" or "1").
fn channel_of(text: &str) -> Option<u8> {
    match text.trim() {
        "0" => Some(0),
        "1" => Some(1),
        _ => None,
    }
}

/// The channel of micro.json, `{"channel": 0}`.
fn saved_channel(text: &str) -> Option<u8> {
    let settings: Value = serde_json::from_str(text).ok()?;
    match settings["channel"].as_u64() {
        Some(0) => Some(0),
        Some(1) => Some(1),
        _ => None,
    }
}

/// The value of a key of mixer.conf (`key=value` lines, `;` comments).
pub fn conf_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().rev().find_map(|line| {
        let line = line.trim();
        if line.starts_with(';') {
            return None;
        }
        let (name, value) = line.split_once('=')?;
        (name.trim() == key).then(|| value.trim())
    })
}

/// mixer.conf with these keys set: their lines rewritten in place, the
/// missing ones added at the end; every other line (comments, other keys)
/// kept as it is.
pub fn conf_with(text: &str, entries: &[(&str, String)]) -> String {
    let mut written = vec![false; entries.len()];
    let mut result = String::with_capacity(text.len() + 64);
    for line in text.split_inclusive('\n') {
        let content = line.trim_end_matches(['\n', '\r']);
        let ending = &line[content.len()..];
        let trimmed = content.trim_start();
        let entry = if trimmed.starts_with(';') {
            None
        } else {
            trimmed
                .split_once('=')
                .and_then(|(name, _)| entries.iter().position(|(key, _)| *key == name.trim()))
        };
        match entry {
            Some(index) => {
                let (key, value) = &entries[index];
                result.push_str(&format!("{key}={value}{ending}"));
                written[index] = true;
            }
            None => result.push_str(line),
        }
    }
    for ((key, value), _) in entries.iter().zip(&written).filter(|(_, done)| !**done) {
        if !result.is_empty() && !result.ends_with('\n') {
            result.push('\n');
        }
        result.push_str(&format!("{key}={value}\n"));
    }
    result
}

/// mixer.conf without these keys: every other line kept as it is.
pub fn conf_without(text: &str, keys: &[&str]) -> String {
    text.split_inclusive('\n')
        .filter(|line| {
            let line = line.trim_start();
            line.starts_with(';')
                || line
                    .split_once('=')
                    .is_none_or(|(name, _)| !keys.contains(&name.trim()))
        })
        .collect()
}

/// mixer.conf now (`current`) with the microphone keys of `saved` (its
/// copy before the first change): those keys set as in the copy, removed
/// if the copy has none; every other line kept as it is now.
pub fn conf_restored(current: &str, saved: &str) -> String {
    let mut kept = Vec::new();
    let mut absent = Vec::new();
    for key in MICROPHONE_KEYS {
        match conf_value(saved, key) {
            Some(value) => kept.push((key, value.to_owned())),
            None => absent.push(key),
        }
    }
    conf_with(&conf_without(current, &absent), &kept)
}

/// The keys of the microphone in mixer.conf.
const MICROPHONE_KEYS: [&str; 3] = [ENABLED_KEY, BOOST_KEY, CAPTURE_KEY];

/// The microphone keys of mixer.conf for a setting.
fn microphone_entries(capture: u8, boost: u8) -> [(&'static str, String); 3] {
    [
        (ENABLED_KEY, "true".to_owned()),
        (BOOST_KEY, boost.to_string()),
        (CAPTURE_KEY, capture.to_string()),
    ]
}

/// The values of an `amixer cget` answer (`  : values=39,39`).
pub fn control_values(output: &str) -> Option<Vec<u8>> {
    let values = output
        .lines()
        .find_map(|line| line.trim().strip_prefix(": values="))?;
    values
        .split(',')
        .map(|value| value.trim().parse::<u8>().ok())
        .collect()
}

/// The copy of `path` made before its first change.
pub fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(BACKUP_SUFFIX);
    PathBuf::from(name)
}

/// How `write_file` puts the file in place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placing {
    /// Over the file, if any.
    Replace,
    /// Only if there is no file (the copy before the first change).
    IfAbsent,
}

/// Numbers the temporary files of this process.
static TEMPORARY: AtomicU64 = AtomicU64::new(0);

/// Writes a file at once, as root: a new temporary file of a unique name
/// in its folder (never a file or a link already there), synced, then
/// renamed over the file (`Replace`, its permissions kept) or linked to it
/// only if there is none (`IfAbsent`: false if there was one), and the
/// folder synced.
fn write_file(path: &Path, contents: &[u8], placing: Placing) -> Result<bool> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let folder = match path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    };
    let name = path
        .file_name()
        .with_context(|| format!("no file name in {}", path.display()))?;
    let mut temporary = std::ffi::OsString::from(".");
    temporary.push(name);
    temporary.push(format!(
        ".{}.{}",
        std::process::id(),
        TEMPORARY.fetch_add(1, Ordering::Relaxed)
    ));
    let temporary = folder.join(temporary);
    let placed = (|| -> Result<bool> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o644)
            .open(&temporary)
            .with_context(|| format!("creating {}", temporary.display()))?;
        file.write_all(contents)
            .and_then(|()| file.sync_all())
            .with_context(|| format!("writing {}", temporary.display()))?;
        match placing {
            Placing::Replace => {
                if let Ok(metadata) = std::fs::metadata(path) {
                    std::fs::set_permissions(&temporary, metadata.permissions())
                        .with_context(|| format!("permissions of {}", temporary.display()))?;
                }
                std::fs::rename(&temporary, path)
                    .with_context(|| format!("replacing {}", path.display()))?;
                Ok(true)
            }
            Placing::IfAbsent => match std::fs::hard_link(&temporary, path) {
                Ok(()) => Ok(true),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
                Err(error) => Err(error).with_context(|| format!("making {}", path.display())),
            },
        }
    })();
    // Gone after a rename; left after a link or a failure.
    if let Err(error) = std::fs::remove_file(&temporary)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(%error, file = %temporary.display(), "temporary file left");
    }
    let placed = placed?;
    std::fs::File::open(folder)
        .and_then(|folder| folder.sync_all())
        .with_context(|| format!("syncing {}", folder.display()))?;
    Ok(placed)
}

/// Makes the folder of micro.json (/var/lib/nabz), mode 0755, if needed.
fn make_folder(path: &Path) -> Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    match path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o755)
            .create(folder)
            .with_context(|| format!("making {}", folder.display())),
        _ => Ok(()),
    }
}

/// The text of a file, None if it does not exist.
fn read_if_present(path: &Path) -> Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
    }
}

/// mixerd paused during a take: resumed (SIGCONT) when dropped, also when
/// the take is abandoned (task aborted, runtime stopped). mixerd then puts
/// its own gains back.
struct PausedMixerd<'a> {
    micro: &'a Micro,
}

impl Drop for PausedMixerd<'_> {
    fn drop(&mut self) {
        if let Err(error) = self.micro.signal_mixerd(rustix::process::Signal::CONT) {
            tracing::error!(
                error = format!("{error:#}"),
                "mixerd not resumed: it stays paused"
            );
        }
    }
}

/// The microphone of the rabbit: how to record, measure, set the mixer.
#[derive(Debug, Clone)]
pub struct Micro {
    /// arecord writing raw PCM (S16_LE, 16 kHz, stereo) on stdout; `-d`
    /// and the length of the take are added.
    recorder: Vec<String>,
    /// nabz-kws micro measure --json: the PCM on stdin, a JSON line out.
    measurer: Vec<String>,
    /// amixer; `-c CARD cget|cset …` is added.
    mixer: Vec<String>,
    mixer_conf: PathBuf,
    mixerd_pid: PathBuf,
    mixerd_name: String,
    channel: VoiceChannel,
    /// One `apply` or `restore` at a time (shared by the clones).
    writing: Arc<Mutex<()>>,
}

impl Micro {
    /// From the environment (see the module).
    pub fn from_env() -> Micro {
        Micro::from_settings(|name| std::env::var(name).ok())
    }

    fn from_settings(setting: impl Fn(&str) -> Option<String>) -> Micro {
        let path = |name: &str, default: &str| {
            PathBuf::from(setting(name).unwrap_or_else(|| default.to_owned()))
        };
        let program = path("NABD_KWS", voice::PROGRAM);
        Micro {
            recorder: voice::recorder_command(),
            measurer: vec![
                program.to_string_lossy().into_owned(),
                "micro".to_owned(),
                "measure".to_owned(),
                "--json".to_owned(),
            ],
            mixer: vec!["amixer".to_owned()],
            mixer_conf: path("NABD_MIXER_CONF", MIXER_CONF),
            mixerd_pid: path("NABD_MIXERD_PID", MIXERD_PID),
            mixerd_name: MIXERD_NAME.to_owned(),
            channel: VoiceChannel::from_settings(&setting),
            writing: Arc::default(),
        }
    }

    /// The channel of the voice commands.
    pub fn channel(&self) -> &VoiceChannel {
        &self.channel
    }

    async fn amixer(&self, arguments: &[&str]) -> Result<String> {
        let [program, prefix @ ..] = self.mixer.as_slice() else {
            bail!("no mixer command");
        };
        let mut command = Command::new(program);
        command
            .args(prefix)
            .args(["-c", CARD])
            .args(arguments)
            .stdin(Stdio::null())
            .kill_on_drop(true);
        let output = tokio::time::timeout(MIXER_TIMEOUT, command.output())
            .await
            .with_context(|| format!("{program} {arguments:?}: no answer"))?
            .with_context(|| format!("running {program}"))?;
        if !output.status.success() {
            bail!(
                "{program} {arguments:?} failed ({}): {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        let text = output.stdout.get(..MAX_OUTPUT).unwrap_or(&output.stdout);
        Ok(String::from_utf8_lossy(text).into_owned())
    }

    async fn control(&self, name: &str) -> Result<Vec<u8>> {
        let id = format!("name='{name}'");
        let output = self.amixer(&["cget", &id]).await?;
        control_values(&output)
            .filter(|values| !values.is_empty())
            .with_context(|| format!("no values of {name} in: {output}"))
    }

    /// The gains in place.
    pub async fn gains(&self) -> Result<Gains> {
        let capture = self.control(CAPTURE_CONTROL).await?;
        let left = self.control(BOOST_CONTROLS[0]).await?;
        let right = self.control(BOOST_CONTROLS[1]).await?;
        // One value (mono control) or two; the boosts are mono.
        let capture = match capture[..] {
            [left, right, ..] => [left, right],
            [both] => [both; 2],
            [] => bail!("no capture gain"),
        };
        let (Some(&left), Some(&right)) = (left.first(), right.first()) else {
            bail!("no boost gain");
        };
        Ok(Gains {
            capture,
            boost: [left, right],
        })
    }

    /// Sets the gains, and checks that they hold.
    pub async fn set_gains(&self, gains: Gains) -> Result<()> {
        let [left, right] = gains.capture;
        let set = |name: &str, value: String| {
            let id = format!("name='{name}'");
            async move { self.amixer(&["cset", &id, &value]).await.map(drop) }
        };
        set(CAPTURE_CONTROL, format!("{left},{right}")).await?;
        set(BOOST_CONTROLS[0], gains.boost[0].to_string()).await?;
        set(BOOST_CONTROLS[1], gains.boost[1].to_string()).await?;
        let now = self.gains().await?;
        ensure!(now == gains, "the mixer keeps {now:?}, not {gains:?}");
        Ok(())
    }

    /// Records a take of `seconds`: the raw PCM.
    async fn record(&self, seconds: u32) -> Result<Vec<u8>> {
        let [program, arguments @ ..] = self.recorder.as_slice() else {
            bail!("no recorder command");
        };
        let mut command = Command::new(program);
        command
            .args(arguments)
            .args(["-d", &seconds.to_string()])
            .stdin(Stdio::null())
            .kill_on_drop(true);
        let wait = Duration::from_secs(seconds.into()) + RECORD_MARGIN;
        let output = tokio::time::timeout(wait, command.output())
            .await
            .context("the recording does not end")?
            .with_context(|| format!("running {program}"))?;
        if !output.status.success() {
            let error = String::from_utf8_lossy(&output.stderr);
            if error.contains("busy") {
                bail!("the microphone is busy (is something recording?)");
            }
            bail!("{program} failed ({}): {}", output.status, error.trim());
        }
        Ok(output.stdout)
    }

    /// The levels of a take, by nabz-kws.
    async fn measure(&self, pcm: &[u8]) -> Result<Value> {
        let [program, arguments @ ..] = self.measurer.as_slice() else {
            bail!("no measuring command");
        };
        let mut child = Command::new(program)
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .with_context(|| format!("starting {program}"))?;
        let mut input = child.stdin.take().context("no input of the measure")?;
        let output = tokio::time::timeout(MEASURE_TIMEOUT, async move {
            input.write_all(pcm).await?;
            drop(input);
            child.wait_with_output().await
        })
        .await
        .context("no measure in time")?
        .context("measuring")?;
        ensure!(
            output.status.success(),
            "{program} failed ({})",
            output.status
        );
        let text =
            String::from_utf8_lossy(output.stdout.get(..MAX_OUTPUT).unwrap_or(&output.stdout))
                .into_owned();
        parse_levels(&text)
    }

    /// A take: the mixer set for it if asked, then back as it was (even
    /// after a failure); the levels, the gains of the take, the channel of
    /// the voice commands. `TAKE_LIMIT` at most.
    pub async fn test(&self, test: &MicTest) -> Result<Map<String, Value>> {
        tokio::time::timeout(TAKE_LIMIT, self.take(test))
            .await
            .context("the take does not end in time")?
    }

    async fn take(&self, test: &MicTest) -> Result<Map<String, Value>> {
        let original = self.gains().await?;
        let gains = test.gains.unwrap_or(original);
        let changed = gains != original;
        let recorded = if changed {
            // Resumed when dropped, even if the take is abandoned.
            let paused = self.pause_mixerd();
            let recorded = async {
                self.set_gains(gains).await?;
                self.record(test.step.seconds()).await
            }
            .await;
            let restored = self.set_gains(original).await;
            drop(paused);
            if let Err(error) = restored {
                tracing::error!(
                    error = format!("{error:#}"),
                    ?original,
                    "microphone gains not restored"
                );
                return Err(
                    error.context(format!("the gains of the take may stay, not {original:?}"))
                );
            }
            recorded
        } else {
            self.record(test.step.seconds()).await
        };
        let levels = self.measure(&recorded?).await?;
        Ok(Map::from_iter([
            ("levels".to_owned(), levels),
            ("gains".to_owned(), gains.to_json()),
            ("channel".to_owned(), json!(self.channel.get())),
            ("channel_fixed".to_owned(), json!(self.channel.fixed())),
        ]))
    }

    /// Keeps a setting: mixer.conf (copied first: an empty copy when there
    /// was no file), micro.json, mixerd.
    /// Blocks (fsync): to run off the runtime.
    pub fn apply(&self, apply: &MicApply) -> Result<()> {
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let text = read_if_present(&self.mixer_conf)?.unwrap_or_default();
        let backup = backup_path(&self.mixer_conf);
        if write_file(&backup, text.as_bytes(), Placing::IfAbsent)? {
            tracing::info!(copy = %backup.display(), "mixer.conf copied");
        }
        let entries = microphone_entries(apply.capture, apply.boost);
        let text = conf_with(&text, &entries);
        write_file(&self.mixer_conf, text.as_bytes(), Placing::Replace)?;
        make_folder(self.channel.file())?;
        let settings = json!({"channel": apply.channel}).to_string();
        write_file(self.channel.file(), settings.as_bytes(), Placing::Replace)?;
        tracing::info!(?apply, "microphone setting kept");
        self.reload_mixerd()
    }

    /// Back to the previous setting, before the first `apply`: the keys of
    /// the microphone in mixer.conf from its copy, the copy and micro.json
    /// removed. false
    /// when there was nothing to restore (no copy, no micro.json).
    /// Blocks (fsync): to run off the runtime.
    pub fn restore(&self) -> Result<bool> {
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let backup = backup_path(&self.mixer_conf);
        let saved = read_if_present(&backup)?;
        let removed = match std::fs::remove_file(self.channel.file()) {
            Ok(()) => true,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("removing {}", self.channel.file().display()));
            }
        };
        let Some(saved) = saved else {
            tracing::info!(
                removed,
                "microphone setting: nothing applied, nothing to restore"
            );
            return Ok(removed);
        };
        let current = read_if_present(&self.mixer_conf)?.unwrap_or_default();
        let text = conf_restored(&current, &saved);
        write_file(&self.mixer_conf, text.as_bytes(), Placing::Replace)?;
        std::fs::remove_file(&backup).with_context(|| format!("removing {}", backup.display()))?;
        tracing::info!("microphone setting restored");
        self.reload_mixerd()?;
        Ok(true)
    }

    /// SIGUSR1 to mixerd: it reads mixer.conf again.
    fn reload_mixerd(&self) -> Result<()> {
        self.signal_mixerd(rustix::process::Signal::USR1)
            .context("mixerd not reloaded")
    }

    /// Pauses mixerd for a take with other gains, until the guard is
    /// dropped; None when it could not be paused (not running…): the gains
    /// are then checked anyway.
    fn pause_mixerd(&self) -> Option<PausedMixerd<'_>> {
        match self.signal_mixerd(rustix::process::Signal::STOP) {
            Ok(()) => Some(PausedMixerd { micro: self }),
            Err(error) => {
                tracing::warn!(error = format!("{error:#}"), "mixerd not paused");
                None
            }
        }
    }

    /// Lets mixerd run again, at start, in case nabd-rs stopped during a
    /// take: harmless when mixerd runs (the unit does it too when nabd-rs
    /// stops, `ExecStopPost`).
    pub fn resume_mixerd(&self) {
        if let Err(error) = self.signal_mixerd(rustix::process::Signal::CONT) {
            tracing::debug!(error = format!("{error:#}"), "mixerd not resumed");
        }
    }

    /// A signal to mixerd, after checking that the pid is still its own.
    fn signal_mixerd(&self, signal: rustix::process::Signal) -> Result<()> {
        let text = std::fs::read_to_string(&self.mixerd_pid)
            .with_context(|| format!("reading {}", self.mixerd_pid.display()))?;
        let pid = text
            .trim()
            .parse::<i32>()
            .ok()
            .and_then(rustix::process::Pid::from_raw)
            .with_context(|| format!("no pid in {}", self.mixerd_pid.display()))?;
        let name = std::fs::read_to_string(format!("/proc/{}/comm", pid.as_raw_nonzero()))
            .unwrap_or_default();
        ensure!(
            name.trim() == self.mixerd_name,
            "process {} is {:?}, not {}",
            pid.as_raw_nonzero(),
            name.trim(),
            self.mixerd_name
        );
        rustix::process::kill_process(pid, signal).with_context(|| format!("{signal:?} to mixerd"))
    }
}

/// The answer of nabz-kws micro measure: its last line, a JSON object
/// with the levels of each channel.
pub fn parse_levels(output: &str) -> Result<Value> {
    let line = output
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .context("no measure")?;
    let levels: Value =
        serde_json::from_str(line).with_context(|| format!("unreadable measure: {line}"))?;
    ensure!(
        levels["channels"]
            .as_array()
            .is_some_and(|channels| !channels.is_empty()),
        "no channels in the measure: {line}"
    );
    Ok(levels)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    const CONF: &str = "; mixerd settings\n\
        speaker-enabled=true\n\
        speaker-base=90\n\
        ;capture-base=10\n\
        input1-base = 2\n\
        capture-base=45\r\n\
        headphones=false";

    /// (capture, boost) of a mixer.conf.
    fn saved_gains(text: &str) -> (Option<&str>, Option<&str>) {
        (conf_value(text, CAPTURE_KEY), conf_value(text, BOOST_KEY))
    }

    #[test]
    fn mixer_conf_keys_rewritten() {
        let entries = microphone_entries(39, 3);
        let rewritten = conf_with(CONF, &entries);
        assert_eq!(
            rewritten,
            "; mixerd settings\n\
             speaker-enabled=true\n\
             speaker-base=90\n\
             ;capture-base=10\n\
             input1-base=3\n\
             capture-base=39\r\n\
             headphones=false\n\
             microphone-enabled=true\n"
        );
        assert_eq!(saved_gains(&rewritten), (Some("39"), Some("3")));
        // Twice: the same.
        assert_eq!(conf_with(&rewritten, &entries), rewritten);
    }

    #[test]
    fn mixer_conf_without_the_keys() {
        assert_eq!(
            conf_with("", &microphone_entries(20, 1)),
            "microphone-enabled=true\ninput1-base=1\ncapture-base=20\n"
        );
        assert_eq!(
            conf_with("speaker-base=90\n", &microphone_entries(20, 1)),
            "speaker-base=90\nmicrophone-enabled=true\ninput1-base=1\ncapture-base=20\n"
        );
    }

    #[test]
    fn mixer_conf_values() {
        assert_eq!(conf_value(CONF, "capture-base"), Some("45"));
        assert_eq!(conf_value(CONF, "input1-base"), Some("2"));
        assert_eq!(conf_value(CONF, "microphone-enabled"), None);
        assert_eq!(
            conf_value("capture-base=1\ncapture-base=2", "capture-base"),
            Some("2")
        );
        assert_eq!(saved_gains(CONF), (Some("45"), Some("2")));
    }

    #[test]
    fn mixer_conf_restored_from_its_copy() {
        let now = conf_with(
            &CONF.replace("speaker-base=90", "speaker-base=40"),
            &microphone_entries(23, 1),
        );
        // Only the keys of the microphone come back; the volume set since
        // stays.
        let restored = conf_restored(&now, CONF);
        assert_eq!(saved_gains(&restored), (Some("45"), Some("2")));
        assert_eq!(conf_value(&restored, "speaker-base"), Some("40"));
        assert_eq!(conf_value(&restored, ENABLED_KEY), None);
        assert!(restored.contains(";capture-base=10\n"), "{restored}");
        // A copy without them (no mixer.conf before): they go.
        let restored = conf_restored(&now, "");
        assert_eq!(saved_gains(&restored), (None, None));
        assert_eq!(conf_value(&restored, ENABLED_KEY), None);
        assert_eq!(conf_value(&restored, "speaker-base"), Some("40"));
        assert_eq!(
            conf_without("a=1\n;b=2\nb = 3\nc=4", &["b", "c"]),
            "a=1\n;b=2\n"
        );
    }

    #[test]
    fn files_written_at_once() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("mixer.conf");
        // The copy: made once, never replaced.
        assert!(write_file(&path, b"a=1\n", Placing::IfAbsent)?);
        assert!(!write_file(&path, b"a=2\n", Placing::IfAbsent)?);
        assert_eq!(std::fs::read_to_string(&path)?, "a=1\n");
        // Replaced, its permissions kept.
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        assert!(write_file(&path, b"a=3\n", Placing::Replace)?);
        assert_eq!(std::fs::read_to_string(&path)?, "a=3\n");
        assert_eq!(
            std::fs::metadata(&path)?.permissions().mode() & 0o777,
            0o600
        );
        // No temporary file left.
        assert_eq!(std::fs::read_dir(folder.path())?.count(), 1);
        // The folder of micro.json, made in 0755.
        let settings = folder.path().join("nabz/micro.json");
        make_folder(&settings)?;
        let mode = std::fs::metadata(folder.path().join("nabz"))?
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o755);
        assert!(write_file(&settings, b"{}", Placing::Replace)?);
        assert_eq!(
            std::fs::metadata(&settings)?.permissions().mode() & 0o777,
            0o644
        );
        Ok(())
    }

    #[test]
    fn amixer_answers() {
        let capture = "numid=10,iface=MIXER,name='Capture Volume'\n  ; type=INTEGER,access=rw---R--,values=2,min=0,max=63,step=0\n  : values=39,40\n  | dBscale-min=-17.25dB,step=0.75dB,mute=0\n";
        assert_eq!(control_values(capture), Some(vec![39, 40]));
        assert_eq!(control_values("  : values=3\n"), Some(vec![3]));
        assert_eq!(control_values("  : values=on\n"), None);
        assert_eq!(control_values("numid=1\n"), None);
    }

    /// The channel of these NABD_KWS_CHANNEL and micro.json.
    fn voice_channel(variable: Option<&str>, settings: Option<&str>) -> Result<u8> {
        let folder = tempfile::tempdir()?;
        let file = folder.path().join("micro.json");
        if let Some(settings) = settings {
            std::fs::write(&file, settings)?;
        }
        let channel = VoiceChannel {
            variable: variable.and_then(channel_of),
            file,
        };
        Ok(channel.get())
    }

    #[test]
    fn channels() -> Result<()> {
        assert_eq!(voice_channel(None, None)?, 1);
        assert_eq!(voice_channel(None, Some(r#"{"channel": 0}"#))?, 0);
        assert_eq!(voice_channel(Some("1"), Some(r#"{"channel": 0}"#))?, 1);
        assert_eq!(voice_channel(Some("0"), None)?, 0);
        assert_eq!(voice_channel(Some(" 0\n"), None)?, 0);
        // A bad variable or file: the next source.
        assert_eq!(voice_channel(Some("2"), Some(r#"{"channel": 0}"#))?, 0);
        assert_eq!(voice_channel(None, Some(r#"{"channel": 5}"#))?, 1);
        assert_eq!(voice_channel(None, Some("not json"))?, 1);
        let fixed = VoiceChannel::from_settings(&|name: &str| {
            (name == "NABD_KWS_CHANNEL").then(|| "0".to_owned())
        });
        assert!(fixed.fixed());
        assert_eq!(fixed.file(), Path::new(SETTINGS_FILE));
        assert!(!VoiceChannel::default().fixed());
        Ok(())
    }

    #[test]
    fn packets() {
        let parse = |packet: Value| MicTest::parse(packet.as_object().unwrap_or(&Map::new()));
        assert_eq!(
            parse(json!({"step": "silence"})),
            Ok(MicTest {
                step: Step::Silence,
                gains: None
            })
        );
        assert_eq!(
            parse(json!({"step": "speech", "capture": 31, "boost": 2})),
            Ok(MicTest {
                step: Step::Speech,
                gains: Some(Gains::both(31, 2))
            })
        );
        for bad in [
            json!({}),
            json!({"step": "shout"}),
            json!({"step": "speech", "capture": 31}),
            json!({"step": "speech", "capture": 64, "boost": 2}),
            json!({"step": "speech", "capture": 31, "boost": 4}),
            json!({"step": "speech", "capture": -1, "boost": 2}),
            json!({"step": "speech", "capture": "31", "boost": 2}),
        ] {
            assert!(parse(bad.clone()).is_err(), "{bad}");
        }
        let apply = |packet: Value| MicApply::parse(packet.as_object().unwrap_or(&Map::new()));
        assert_eq!(
            apply(json!({"capture": 39, "boost": 3, "channel": 1})),
            Ok(MicApply {
                capture: 39,
                boost: 3,
                channel: 1
            })
        );
        assert!(apply(json!({"capture": 39, "boost": 3})).is_err());
        assert!(apply(json!({"capture": 39, "boost": 3, "channel": 2})).is_err());
    }

    #[test]
    fn measures() {
        let line = r#"{"seconds":3.0,"channels":[{"rms_dbfs":-60}]}"#;
        assert_eq!(
            parse_levels(&format!("notice\n{line}\n")).ok(),
            serde_json::from_str(line).ok()
        );
        for bad in ["", "{}", r#"{"channels":[]}"#, "levels"] {
            assert!(parse_levels(bad).is_err(), "{bad:?}");
        }
    }

    /// A rabbit of shell scripts in `folder`: an amixer keeping its
    /// controls in files (starting at capture 39, boost 3), an arecord
    /// writing `pcm` zeros, a measure answering `measure`.
    pub fn fake(folder: &Path, pcm: usize, measure: &str) -> Result<Micro> {
        let amixer = folder.join("amixer.sh");
        // amixer -c CARD cget|cset name='…' [value]: one file per control.
        std::fs::write(
            &amixer,
            r#"state="$(dirname "$0")/$(printf %s "$4" | tr -c 'A-Za-z0-9' _)"
echo "$3 $4 $5" >> "$(dirname "$0")/journal"
case "$3" in
  cget) printf "numid=1,iface=MIXER,%s\n  ; type=INTEGER\n  : values=%s\n" "$4" "$(cat "$state")" ;;
  cset) printf %s "$5" > "$state" ;;
  *) exit 1 ;;
esac
"#,
        )?;
        let state = |name: &str, value: &str| {
            let file: String = format!("name='{name}'")
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect();
            std::fs::write(folder.join(file), value)
        };
        state(CAPTURE_CONTROL, "39,39")?;
        state(BOOST_CONTROLS[0], "3")?;
        state(BOOST_CONTROLS[1], "3")?;
        let text = |path: &Path| path.to_string_lossy().into_owned();
        Ok(Micro {
            recorder: vec![
                "sh".to_owned(),
                "-c".to_owned(),
                format!("head -c {pcm} /dev/zero"),
            ],
            measurer: vec![
                "sh".to_owned(),
                "-c".to_owned(),
                format!("cat > /dev/null; echo '{measure}'"),
            ],
            mixer: vec!["sh".to_owned(), text(&amixer)],
            mixer_conf: folder.join("mixer.conf"),
            mixerd_pid: folder.join("mixerd.pid"),
            mixerd_name: "sleep".to_owned(),
            channel: VoiceChannel {
                variable: None,
                file: folder.join("nabz/micro.json"),
            },
            writing: Arc::default(),
        })
    }

    /// A fake rabbit whose recordings last `delay` (seconds, for sh's
    /// sleep).
    pub fn fake_slow(folder: &Path, delay: &str) -> Result<Micro> {
        let mut micro = fake(folder, 0, MEASURE)?;
        micro.recorder = vec![
            "sh".to_owned(),
            "-c".to_owned(),
            format!("sleep {delay}; head -c 64000 /dev/zero"),
        ];
        Ok(micro)
    }

    pub const MEASURE: &str = r#"{"seconds":3.0,"channels":[{"rms_dbfs":-60},{"rms_dbfs":-70}]}"#;

    fn journal(folder: &Path) -> Result<Vec<String>> {
        Ok(std::fs::read_to_string(folder.join("journal"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect())
    }

    #[tokio::test]
    async fn a_take_with_other_gains_restores_them() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let micro = fake(folder.path(), 64_000, MEASURE)?;
        assert_eq!(micro.gains().await?, Gains::both(39, 3));
        let test = MicTest {
            step: Step::Silence,
            gains: Some(Gains::both(23, 1)),
        };
        let answer = micro.test(&test).await?;
        assert_eq!(answer["levels"]["channels"][1]["rms_dbfs"], -70);
        assert_eq!(
            answer["gains"],
            json!({"capture": [23, 23], "boost": [1, 1]})
        );
        assert_eq!(answer["channel"], 1);
        assert_eq!(answer["channel_fixed"], false);
        assert_eq!(micro.gains().await?, Gains::both(39, 3));
        let sets: Vec<String> = journal(folder.path())?
            .into_iter()
            .filter(|line| line.starts_with("cset"))
            .collect();
        assert_eq!(
            sets,
            [
                "cset name='Capture Volume' 23,23",
                "cset name='Left Input Boost Mixer LINPUT1 Volume' 1",
                "cset name='Right Input Boost Mixer RINPUT1 Volume' 1",
                "cset name='Capture Volume' 39,39",
                "cset name='Left Input Boost Mixer LINPUT1 Volume' 3",
                "cset name='Right Input Boost Mixer RINPUT1 Volume' 3",
            ]
        );
        Ok(())
    }

    /// State letter of a process (/proc/PID/stat): T when stopped.
    fn process_state(pid: u32) -> Result<char> {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat"))?;
        let (_, after) = stat.rsplit_once(')').context("no state")?;
        after.trim_start().chars().next().context("no state")
    }

    #[tokio::test]
    async fn mixerd_is_paused_during_a_take_with_other_gains() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut micro = fake(folder.path(), 64_000, MEASURE)?;
        let mut mixerd = std::process::Command::new("sleep").arg("30").spawn()?;
        std::fs::write(&micro.mixerd_pid, mixerd.id().to_string())?;
        // The recording fails unless mixerd is stopped while it runs.
        micro.recorder = vec![
            "sh".to_owned(),
            "-c".to_owned(),
            format!(
                "s=$(cat /proc/{}/stat); case \"${{s##*) }}\" in T*) head -c 64000 /dev/zero ;; *) exit 3 ;; esac",
                mixerd.id()
            ),
        ];
        let test = MicTest {
            step: Step::Silence,
            gains: Some(Gains::both(23, 1)),
        };
        let answer = micro.test(&test).await;
        let state = process_state(mixerd.id());
        mixerd.kill()?;
        mixerd.wait()?;
        answer?;
        assert_ne!(state?, 'T');
        Ok(())
    }

    /// Waits for a file (made by a fake program), 5 s at most.
    async fn wait_for_file(path: &Path) -> Result<()> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while !path.exists() {
            anyhow::ensure!(
                tokio::time::Instant::now() < deadline,
                "no {}",
                path.display()
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        Ok(())
    }

    #[tokio::test]
    async fn an_abandoned_take_resumes_mixerd() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut micro = fake(folder.path(), 0, MEASURE)?;
        let mut mixerd = std::process::Command::new("sleep").arg("30").spawn()?;
        std::fs::write(&micro.mixerd_pid, mixerd.id().to_string())?;
        // A slow recording, abandoned while it runs (nabd-rs stopped…).
        let started = folder.path().join("recording");
        micro.recorder = vec![
            "sh".to_owned(),
            "-c".to_owned(),
            format!("touch '{}'; exec sleep 10", started.display()),
        ];
        let test = MicTest {
            step: Step::Speech,
            gains: Some(Gains::both(23, 1)),
        };
        let task = tokio::spawn(async move { micro.test(&test).await.map(drop) });
        let waited = wait_for_file(&started).await;
        let during = process_state(mixerd.id());
        task.abort();
        let aborted = task.await;
        let after = process_state(mixerd.id());
        mixerd.kill()?;
        mixerd.wait()?;
        waited?;
        assert!(aborted.is_err_and(|error| error.is_cancelled()));
        assert_eq!(during?, 'T');
        assert_ne!(after?, 'T');
        Ok(())
    }

    #[tokio::test]
    async fn gains_not_restored_is_an_error() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut micro = fake(folder.path(), 0, MEASURE)?;
        // amixer refuses to set anything once the take is recorded.
        let recorded = folder.path().join("recorded");
        let amixer = folder.path().join("failing-amixer.sh");
        std::fs::write(
            &amixer,
            r#"[ "$3" = cset ] && [ -e "$(dirname "$0")/recorded" ] && { echo refused >&2; exit 1; }
exec sh "$(dirname "$0")/amixer.sh" "$@"
"#,
        )?;
        micro.mixer = vec!["sh".to_owned(), amixer.to_string_lossy().into_owned()];
        micro.recorder = vec![
            "sh".to_owned(),
            "-c".to_owned(),
            format!("touch '{}'; head -c 64000 /dev/zero", recorded.display()),
        ];
        let test = MicTest {
            step: Step::Silence,
            gains: Some(Gains::both(23, 1)),
        };
        let error = micro.test(&test).await.err().context("an error expected")?;
        let message = format!("{error:#}");
        assert!(message.contains("gains of the take"), "{message}");
        assert!(message.contains("refused"), "{message}");
        Ok(())
    }

    #[tokio::test]
    async fn a_take_without_gains_changes_nothing() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let micro = fake(folder.path(), 64_000, MEASURE)?;
        let test = MicTest {
            step: Step::Speech,
            gains: None,
        };
        let answer = micro.test(&test).await?;
        assert_eq!(
            answer["gains"],
            json!({"capture": [39, 39], "boost": [3, 3]})
        );
        assert!(
            journal(folder.path())?
                .iter()
                .all(|line| line.starts_with("cget"))
        );
        Ok(())
    }

    #[tokio::test]
    async fn a_failed_recording_still_restores_the_gains() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut micro = fake(folder.path(), 0, MEASURE)?;
        micro.recorder = [
            "sh",
            "-c",
            "echo 'audio open error: Device or resource busy' >&2; exit 1",
        ]
        .map(str::to_owned)
        .to_vec();
        let test = MicTest {
            step: Step::Speech,
            gains: Some(Gains::both(31, 2)),
        };
        let error = micro.test(&test).await.map(drop);
        let message = format!("{:#}", error.err().context("an error expected")?);
        assert!(message.contains("busy"), "{message}");
        assert_eq!(micro.gains().await?, Gains::both(39, 3));
        // A failed measure too.
        let mut micro = fake(folder.path(), 1000, "not json")?;
        micro.channel.variable = Some(0);
        assert!(micro.test(&test).await.is_err());
        assert_eq!(micro.gains().await?, Gains::both(39, 3));
        assert!(micro.channel.fixed());
        Ok(())
    }

    #[test]
    fn apply_then_restore() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let micro = fake(folder.path(), 0, MEASURE)?;
        std::fs::write(&micro.mixer_conf, CONF)?;
        // A process standing for mixerd (named "sleep" for the test).
        let mut mixerd = std::process::Command::new("sleep").arg("30").spawn()?;
        std::fs::write(&micro.mixerd_pid, mixerd.id().to_string())?;
        let applied = micro.apply(&MicApply {
            capture: 31,
            boost: 2,
            channel: 0,
        });
        let status = mixerd.wait()?;
        applied?;
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(
            status.signal(),
            Some(rustix::process::Signal::USR1.as_raw())
        );
        let conf = std::fs::read_to_string(&micro.mixer_conf)?;
        assert_eq!(saved_gains(&conf), (Some("31"), Some("2")));
        assert!(conf.starts_with("; mixerd settings\nspeaker-enabled=true\n"));
        assert_eq!(
            std::fs::read_to_string(backup_path(&micro.mixer_conf))?,
            CONF
        );
        assert_eq!(micro.channel.get(), 0);

        // A second setting: the copy is still the first file.
        let mut mixerd = std::process::Command::new("sleep").arg("30").spawn()?;
        std::fs::write(&micro.mixerd_pid, mixerd.id().to_string())?;
        let applied = micro.apply(&MicApply {
            capture: 23,
            boost: 3,
            channel: 1,
        });
        mixerd.wait()?;
        applied?;
        assert_eq!(
            std::fs::read_to_string(backup_path(&micro.mixer_conf))?,
            CONF
        );

        // The volume of the speaker changed since (nabz-volume rewrites
        // the same file): the restoration keeps it.
        let now = std::fs::read_to_string(&micro.mixer_conf)?;
        std::fs::write(
            &micro.mixer_conf,
            now.replace("speaker-base=90", "speaker-base=40"),
        )?;
        let mut mixerd = std::process::Command::new("sleep").arg("30").spawn()?;
        std::fs::write(&micro.mixerd_pid, mixerd.id().to_string())?;
        let restored = micro.restore();
        mixerd.wait()?;
        assert!(restored?);
        assert_eq!(
            std::fs::read_to_string(&micro.mixer_conf)?,
            "; mixerd settings\n\
             speaker-enabled=true\n\
             speaker-base=40\n\
             ;capture-base=10\n\
             input1-base=2\n\
             capture-base=45\r\n\
             headphones=false\n"
        );
        assert!(!micro.channel.file().exists());
        assert!(!backup_path(&micro.mixer_conf).exists());
        assert_eq!(micro.channel.get(), DEFAULT_CHANNEL);
        // Again: nothing to restore.
        assert!(!micro.restore()?);
        Ok(())
    }

    #[test]
    fn nothing_applied_nothing_restored() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let micro = fake(folder.path(), 0, MEASURE)?;
        std::fs::write(&micro.mixer_conf, CONF)?;
        assert!(!micro.restore()?);
        assert_eq!(std::fs::read_to_string(&micro.mixer_conf)?, CONF);
        Ok(())
    }

    #[test]
    fn mixerd_is_checked_before_the_signal() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut micro = fake(folder.path(), 0, MEASURE)?;
        // No pid file: written, but an error says mixerd was not told.
        let applied = micro.apply(&MicApply {
            capture: 31,
            boost: 2,
            channel: 1,
        });
        assert!(format!("{:#}", applied.err().context("an error expected")?).contains("mixerd"));
        assert_eq!(
            saved_gains(&std::fs::read_to_string(&micro.mixer_conf)?),
            (Some("31"), Some("2"))
        );
        // No file before: an empty copy, so that the restoration removes
        // the keys of the microphone (and says it restored).
        assert_eq!(std::fs::read_to_string(backup_path(&micro.mixer_conf))?, "");
        std::fs::write(
            &micro.mixer_conf,
            std::fs::read_to_string(&micro.mixer_conf)? + "speaker-base=60\n",
        )?;
        let restored = micro.restore();
        assert!(format!("{:#}", restored.err().context("an error expected")?).contains("mixerd"));
        assert_eq!(
            std::fs::read_to_string(&micro.mixer_conf)?,
            "speaker-base=60\n"
        );
        assert!(!micro.restore()?);
        // A pid that is not mixerd's: not signalled.
        let mut other = std::process::Command::new("sleep").arg("30").spawn()?;
        std::fs::write(&micro.mixerd_pid, other.id().to_string())?;
        micro.mixerd_name = "tagtagtag-mixer".to_owned();
        assert!(micro.reload_mixerd().is_err());
        assert_eq!(other.try_wait()?, None);
        other.kill()?;
        other.wait()?;
        Ok(())
    }
}
