//! The local voice of the rabbit (1.23), the part of nabz: nabz-piper
//! started for one text ([`Piper::say`]), and the Piper model of the
//! rabbit's language downloaded once ([`fetch`]). What to compute, and
//! when, is decided by the voices prepared (`messages::prepare`).
//!
//! nabz-piper takes minutes and up to 300 MB for a phrase on a Pi Zero W:
//! one at a time, at the lowest priority of the processor and of the card,
//! killed past a deadline ([`deadline`]), and when nabz stops. A reload of
//! the settings (SIGUSR1, sent to nabz alone: `--kill-who=main`) does not
//! stop it. The text goes on its standard input, never in its arguments
//! nor in a log.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use nabvoices::{Download, PiperVoice, Tone};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

/// The program, as the package installs it (paquet/fabriquer-paquet.sh).
const PROGRAM: &str = "/opt/nabz/bin/nabz-piper";

/// The shortest deadline of a computation (the loading of the model alone
/// may take a minute on a busy rabbit)…
const MIN_DEADLINE: Duration = Duration::from_secs(15 * 60);
/// … else this many times [`nabvoices::local_estimate`], itself rather too
/// much than too little (about 90 times the speech).
const DEADLINE_FACTOR: u32 = 2;

/// How long nabz-piper may compute `text` said in `tone`.
pub fn deadline(text: &str, tone: Tone) -> Duration {
    (DEADLINE_FACTOR * nabvoices::local_estimate(text.chars().count(), tone)).max(MIN_DEADLINE)
}

/// How a computation ended: the exit codes of nabz-piper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Computed {
    /// 0: the WAV is written.
    Done,
    /// 2: the text may not be said (as the server refusing it).
    Refused,
    /// 3: the Piper model does not read (damaged, or not a model).
    Unreadable,
    /// 4: espeak-ng is not installed.
    NoEspeak,
    /// Killed past its [`deadline`].
    TooLong,
    /// Any other end once it ran (another code, a signal: the kernel short
    /// of memory; no WAV written): this text, tried again later.
    Failed(String),
    /// Not started, or not followed (the program, the card): not the text.
    NotRun(String),
}

impl std::fmt::Display for Computed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Computed::Done => "done",
            Computed::Refused => "text refused",
            Computed::Unreadable => "Piper model unreadable",
            Computed::NoEspeak => "espeak-ng missing",
            Computed::TooLong => "past its deadline",
            Computed::Failed(reason) | Computed::NotRun(reason) => reason,
        })
    }
}

/// How nabz-piper is started: the program, after what lowers its priority.
#[derive(Debug, Clone)]
pub struct Piper {
    command: Vec<OsString>,
}

impl Default for Piper {
    /// The installed program, at the lowest priority of the processor
    /// (nice 19) and of the card (ionice, idle class).
    fn default() -> Piper {
        Piper::new(["nice", "-n", "19", "ionice", "-c", "3", PROGRAM])
    }
}

impl Piper {
    /// `command` (its program first), to which the arguments of nabz-piper
    /// are added.
    pub fn new<S: Into<OsString>>(command: impl IntoIterator<Item = S>) -> Piper {
        Piper {
            command: command.into_iter().map(Into::into).collect(),
        }
    }

    /// Says `text` in `tone` with the voice `model` into the WAV `output`,
    /// within its [`deadline`].
    pub async fn say(&self, model: &Path, output: &Path, text: &str, tone: Tone) -> Computed {
        self.say_within(model, output, text, tone, deadline(text, tone))
            .await
    }

    async fn say_within(
        &self,
        model: &Path,
        output: &Path,
        text: &str,
        tone: Tone,
        deadline: Duration,
    ) -> Computed {
        let Some((program, arguments)) = self.command.split_first() else {
            return Computed::NotRun("no program".to_owned());
        };
        let scales = tone.scales();
        let request = serde_json::json!({
            "text": text,
            "length_scale": scales.length_scale,
            "noise_scale": scales.noise_scale,
            "noise_w": scales.noise_w,
        });
        let mut child = match tokio::process::Command::new(program)
            .args(arguments)
            .arg("--voix")
            .arg(model)
            .arg("--sortie")
            .arg(output)
            // One thread: rayon would start one a core, each with its
            // memory (a Zero 2 W has four, and 512 MB).
            .env("RAYON_NUM_THREADS", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            // Its reasons, in the journal of nabz: never the text.
            .stderr(Stdio::inherit())
            .kill_on_drop(true)
            .spawn()
        {
            Ok(child) => child,
            Err(error) => return Computed::NotRun(format!("not started: {error}")),
        };
        if let Some(mut stdin) = child.stdin.take() {
            // A program that ended at once (its code tells why) does not
            // read: no matter.
            let _ = stdin.write_all(format!("{request}\n").as_bytes()).await;
        }
        let status = match tokio::time::timeout(deadline, child.wait()).await {
            Ok(Ok(status)) => status,
            Ok(Err(error)) => return Computed::NotRun(format!("not followed: {error}")),
            Err(_) => {
                let _ = child.kill().await;
                // Its unfinished WAV (nabz-piper writes `<output>.part`).
                let _ = tokio::fs::remove_file(nabvoices::part_of(output)).await;
                return Computed::TooLong;
            }
        };
        match status.code() {
            // A code 0 without its WAV (a renaming lost): as a failure, not
            // computed again at once.
            Some(0) if !output.exists() => Computed::Failed("no WAV written".to_owned()),
            Some(0) => Computed::Done,
            Some(2) => Computed::Refused,
            Some(3) => Computed::Unreadable,
            Some(4) => Computed::NoEspeak,
            Some(code) => Computed::Failed(format!("exit code {code}")),
            None => Computed::Failed("killed by a signal".to_owned()),
        }
    }
}

// ---------- The download of the voice ----------

/// Kept free on the card beyond the voice.
const KEEP_FREE: u64 = 50 * 1024 * 1024;

/// Why the voice was not downloaded.
#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error("{needed} bytes needed on the card, {free} free")]
    NoRoom { needed: u64, free: u64 },
    #[error("download: {0}")]
    Network(String),
    /// A file of another size or SHA-256 than the voice's (removed).
    #[error("the file is not the voice ({0})")]
    Mismatch(&'static str),
    #[error("cannot write the voice: {0}")]
    Write(#[from] std::io::Error),
}

/// Downloads `voice` into `dir` (the [`nabvoices::PIPER_DIR`] of the data
/// directory), its settings then its model, if there is room for both and
/// [`KEEP_FREE`] (the other voices of the folder counted as room: they go):
/// through `.part` files, taken up again where they stopped (a restart, a
/// network lost), checked by size and SHA-256 before they are renamed. Then
/// any other voice of the folder is removed.
pub async fn fetch(
    http: &reqwest::Client,
    voice: &PiperVoice,
    dir: &Path,
) -> Result<(), FetchError> {
    tokio::fs::create_dir_all(dir).await?;
    let free = crate::podcasts::free_bytes(dir).await;
    fetch_with(http, voice, dir, free).await
}

async fn fetch_with(
    http: &reqwest::Client,
    voice: &PiperVoice,
    dir: &Path,
    free: u64,
) -> Result<(), FetchError> {
    let files = [
        (voice.config, voice.config_path(dir)),
        (voice.model, voice.model_path(dir)),
    ];
    let mut needed = KEEP_FREE;
    for (download, path) in &files {
        needed = needed.saturating_add(left(download, path).await);
    }
    let others = others(dir, voice).await?;
    let free = others
        .iter()
        .fold(free, |free, (_, size)| free.saturating_add(*size));
    if free < needed {
        return Err(FetchError::NoRoom { needed, free });
    }
    for (download, path) in &files {
        fetch_file(http, download, path).await?;
    }
    for (path, _) in others {
        tokio::fs::remove_file(path).await?;
    }
    Ok(())
}

/// The size of a file, if it is there.
async fn size(path: &Path) -> Option<u64> {
    tokio::fs::metadata(path).await.ok().map(|file| file.len())
}

/// What is left to download of `download` to `path`: nothing once there
/// (of its size), else what its `.part` lacks.
async fn left(download: &Download, path: &Path) -> u64 {
    if size(path).await == Some(download.size) {
        return 0;
    }
    let part = nabvoices::part_of(path);
    download
        .size
        .saturating_sub(size(&part).await.unwrap_or(0).min(download.size))
}

/// Downloads `download` to `path` through its `.part`, from where it stops
/// (a `Range` request: a server that sends the whole file again is read
/// from the start), then checked and renamed. A file already at `path` is
/// kept if it is the one of `download` (its size and SHA-256: the table of
/// the voices may name another commit one day).
async fn fetch_file(
    http: &reqwest::Client,
    download: &Download,
    path: &Path,
) -> Result<(), FetchError> {
    if size(path).await == Some(download.size) {
        if sha256(path).await? == download.sha256 {
            return Ok(());
        }
        tokio::fs::remove_file(path).await?;
    }
    let part = &nabvoices::part_of(path);
    let mut have = size(part).await.unwrap_or(0);
    if have > download.size {
        tokio::fs::remove_file(part).await?;
        have = 0;
    }
    if have < download.size {
        receive(http, download, part, have).await?;
    }
    if size(part).await != Some(download.size) {
        tokio::fs::remove_file(part).await?;
        return Err(FetchError::Mismatch("size"));
    }
    if sha256(part).await? != download.sha256 {
        tokio::fs::remove_file(part).await?;
        return Err(FetchError::Mismatch("SHA-256"));
    }
    tokio::fs::rename(part, path).await?;
    Ok(())
}

/// Receives the bytes of `download` from `have` on, appended to `part`.
async fn receive(
    http: &reqwest::Client,
    download: &Download,
    part: &Path,
    have: u64,
) -> Result<(), FetchError> {
    let network = |error: reqwest::Error| FetchError::Network(error.without_url().to_string());
    let mut request = http.get(download.url);
    if have > 0 {
        request = request.header(reqwest::header::RANGE, format!("bytes={have}-"));
    }
    let mut response = request.send().await.map_err(network)?;
    let resumed = response.status() == reqwest::StatusCode::PARTIAL_CONTENT
        && response
            .headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|range| range.to_str().ok())
            .is_some_and(|range| range.starts_with(&format!("bytes {have}-")));
    let from = if resumed {
        have
    } else {
        response = response.error_for_status().map_err(network)?;
        0
    };
    let file = tokio::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(resumed)
        .truncate(!resumed)
        .open(part)
        .await?;
    let mut file = tokio::io::BufWriter::with_capacity(256 * 1024, file);
    nabhttp::copy_limited(&mut response, download.size - from, &mut file, |_| {})
        .await
        .map_err(|error| match error {
            nabhttp::CopyError::Body(crate::http::BodyError::TooLarge) => {
                FetchError::Mismatch("size")
            }
            nabhttp::CopyError::Body(error) => FetchError::Network(format!("{error:?}")),
            nabhttp::CopyError::Write(error) => FetchError::Write(error),
        })?;
    file.get_ref().sync_all().await?;
    Ok(())
}

/// The SHA-256 of a file, in hexadecimal: read on a thread of its own,
/// piece by piece (a model is tens of MB, seconds of a Pi Zero W).
async fn sha256(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || {
        let mut file = std::fs::File::open(path)?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0; 64 * 1024];
        loop {
            let read = file.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
        }
        Ok(hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect())
    })
    .await?
}

/// Whether the files of `voice` in `dir` are the voice's (their SHA-256):
/// once a start of nabz before its first computation, and after nabz-piper
/// said it does not read.
pub async fn intact(voice: &PiperVoice, dir: &Path) -> bool {
    for (download, path) in [
        (voice.model, voice.model_path(dir)),
        (voice.config, voice.config_path(dir)),
    ] {
        if sha256(&path).await.ok().as_deref() != Some(download.sha256) {
            return false;
        }
    }
    true
}

/// Removes the files of `voice` from `dir`: it is downloaded again.
pub async fn remove(voice: &PiperVoice, dir: &Path) {
    for path in [voice.model_path(dir), voice.config_path(dir)] {
        let _ = tokio::fs::remove_file(path).await;
    }
}

/// The files in `dir` of the voices other than `voice` (models, settings,
/// unfinished downloads), and their sizes: removed once `voice` is there.
/// Anything else is left.
async fn others(dir: &Path, voice: &PiperVoice) -> std::io::Result<Vec<(PathBuf, u64)>> {
    let own: Vec<PathBuf> = [voice.model_path(dir), voice.config_path(dir)]
        .into_iter()
        .flat_map(|path| [nabvoices::part_of(&path), path])
        .collect();
    let mut others = Vec::new();
    let mut entries = tokio::fs::read_dir(dir).await?;
    while let Some(entry) = entries.next_entry().await? {
        let name = entry.file_name().to_string_lossy().into_owned();
        let of_a_voice = [".onnx", ".onnx.json", ".part"]
            .iter()
            .any(|end| name.ends_with(end));
        if of_a_voice && !own.contains(&entry.path()) {
            others.push((entry.path(), entry.metadata().await?.len()));
        }
    }
    Ok(others)
}

#[cfg(test)]
pub(crate) mod tests;
