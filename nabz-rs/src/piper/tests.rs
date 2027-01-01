//! Tests of the local voice: nabz-piper replaced by a script (its exit
//! codes, its deadline, what it receives), the download of a voice from a
//! fake server (resumed, checked, refused).

use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;

/// A fake nabz-piper in `dir`: notes its arguments (`args`) and its
/// standard input (`stdin`), writes `<output>.part` then, unless it sleeps
/// first, the WAV, and ends with `code`.
pub(crate) fn fake_piper(dir: &Path, code: u8, sleep: u32) -> std::io::Result<Piper> {
    let script = dir.join("nabz-piper");
    std::fs::write(
        &script,
        format!(
            "printf '%s\\n' \"$@\" > '{dir}/args'\n\
             cat > '{dir}/stdin'\n\
             while [ $# -gt 0 ]; do [ \"$1\" = --sortie ] && out=$2; shift; done\n\
             printf 'RIFF' > \"$out.part\"\n\
             sleep {sleep}\n\
             [ {code} = 0 ] && mv \"$out.part\" \"$out\"\n\
             exit {code}\n",
            dir = dir.display()
        ),
    )?;
    Ok(Piper::new([
        OsString::from("/bin/sh"),
        script.into_os_string(),
    ]))
}

/// Each exit code of nabz-piper, read; the text on its standard input, in
/// JSON with the settings of the tone, never in its arguments.
#[tokio::test]
async fn exit_codes_of_nabz_piper() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let (model, output) = (dir.path().join("voix.onnx"), dir.path().join("0123.wav"));
    for (code, computed) in [
        (0, Computed::Done),
        (2, Computed::Refused),
        (3, Computed::Unreadable),
        (4, Computed::NoEspeak),
        (1, Computed::Failed("exit code 1".to_owned())),
    ] {
        let piper = fake_piper(dir.path(), code, 0)?;
        let end = piper
            .say(&model, &output, "Bonne nuit Léa", Tone::Calme)
            .await;
        assert_eq!(end, computed, "code {code}");
        assert_eq!(output.exists(), code == 0);
        let _ = std::fs::remove_file(&output);
    }
    let arguments = std::fs::read_to_string(dir.path().join("args"))?;
    assert_eq!(
        arguments.lines().collect::<Vec<_>>(),
        [
            "--voix",
            &model.to_string_lossy(),
            "--sortie",
            &output.to_string_lossy()
        ]
    );
    let request: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("stdin"))?)?;
    let scales = Tone::Calme.scales();
    assert_eq!(
        request,
        serde_json::json!({
            "text": "Bonne nuit Léa",
            "length_scale": scales.length_scale,
            "noise_scale": scales.noise_scale,
            "noise_w": scales.noise_w,
        })
    );
    // Not installed: said, not a panic; not the text's fault.
    let absent = Piper::new(["/nabz-no-such-program"]);
    assert!(matches!(
        absent.say(&model, &output, "Coucou", Tone::Normal).await,
        Computed::NotRun(_)
    ));
    // Ended well, yet no WAV: a failure of this text.
    let silent = Piper::new(["/bin/sh", "-c", "cat > /dev/null"]);
    assert_eq!(
        silent.say(&model, &output, "Coucou", Tone::Normal).await,
        Computed::Failed("no WAV written".to_owned())
    );
    Ok(())
}

/// Past its deadline, nabz-piper is killed and its unfinished WAV
/// removed.
#[tokio::test]
async fn killed_past_its_deadline() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let output = dir.path().join("0123.wav");
    let piper = fake_piper(dir.path(), 0, 30)?;
    let started = tokio::time::Instant::now();
    let end = piper
        .say_within(
            &dir.path().join("voix.onnx"),
            &output,
            "Coucou",
            Tone::Normal,
            Duration::from_millis(500),
        )
        .await;
    assert_eq!(end, Computed::TooLong);
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(!output.exists() && !nabvoices::part_of(&output).exists());
    Ok(())
}

/// At least a quarter of an hour; twice the estimate for a long text.
#[test]
fn deadline_of_a_text() {
    assert_eq!(deadline("Coucou", Tone::Normal), MIN_DEADLINE);
    let long = "a".repeat(nabvoices::MAX_TEXT);
    let estimate = nabvoices::local_estimate(nabvoices::MAX_TEXT, Tone::Calme);
    assert!(estimate > MIN_DEADLINE / 2);
    assert_eq!(deadline(&long, Tone::Calme), 2 * estimate);
}

// ---------- The download ----------

/// The voice `name` whose model is `model` and settings `config`, at the
/// fake server `url` (its paths `/model` and `/config`).
pub(crate) fn voice_of(url: &str, name: &'static str, model: &[u8], config: &[u8]) -> PiperVoice {
    let download = |path: &str, body: &[u8]| Download {
        url: Box::leak(format!("{url}/{path}").into_boxed_str()),
        sha256: Box::leak(
            Sha256::digest(body)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
                .into_boxed_str(),
        ),
        size: body.len() as u64,
    };
    PiperVoice {
        language: "fr_FR",
        name,
        model: download("model", model),
        config: download("config", config),
    }
}

/// A fake server of `model` (`/model`) and `config` (`/config`), that
/// answers a `Range` with the rest (206) if `ranges`, else the whole file.
/// Returns its URL and the requests received (first line, then the range).
async fn files_server(
    model: Vec<u8>,
    config: Vec<u8>,
    ranges: bool,
) -> anyhow::Result<(String, Arc<Mutex<Vec<String>>>)> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}", listener.local_addr()?);
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut request = Vec::new();
            let mut byte = [0; 1];
            while !request.ends_with(b"\r\n\r\n") {
                match socket.read(&mut byte).await {
                    Ok(1) => request.push(byte[0]),
                    _ => break,
                }
            }
            let request = String::from_utf8_lossy(&request).into_owned();
            let line = request.lines().next().unwrap_or_default().to_owned();
            let from = request
                .lines()
                .find_map(|line| {
                    line.to_ascii_lowercase()
                        .strip_prefix("range: bytes=")
                        .map(str::to_owned)
                })
                .and_then(|range| range.trim_end_matches('-').parse::<usize>().ok());
            if let Ok(mut seen) = seen.lock() {
                seen.push(format!(
                    "{line} {}",
                    from.map(|from| from.to_string()).unwrap_or_default()
                ));
            }
            let body = if line.contains("/model ") {
                &model
            } else {
                &config
            };
            let answer = match from.filter(|from| ranges && *from < body.len()) {
                Some(from) => {
                    let mut answer = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{}/{}\r\n\
                         Content-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len() - 1,
                        body.len(),
                        body.len() - from
                    )
                    .into_bytes();
                    answer.extend_from_slice(&body[from..]);
                    answer
                }
                None => {
                    let mut answer = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    )
                    .into_bytes();
                    answer.extend_from_slice(body);
                    answer
                }
            };
            let _ = socket.write_all(&answer).await;
            let _ = socket.shutdown().await;
        }
    });
    Ok((url, requests))
}

fn model_bytes() -> Vec<u8> {
    (0..100_000u32).map(|index| (index % 251) as u8).collect()
}

const CONFIG: &[u8] = br#"{"audio": {"sample_rate": 22050}}"#;
const ROOM: u64 = u64::MAX;

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// Downloaded whole, checked, renamed: the voice is ready (its sizes);
/// then nothing more is asked.
#[tokio::test]
async fn a_voice_downloaded_and_checked() -> anyhow::Result<()> {
    let (url, requests) = files_server(model_bytes(), CONFIG.to_vec(), true).await?;
    let dir = tempfile::tempdir()?;
    let voice = voice_of(&url, "fr_FR-essai-medium", &model_bytes(), CONFIG);
    let client = reqwest::Client::new();
    fetch_with(&client, &voice, dir.path(), ROOM).await?;
    assert_eq!(
        names(dir.path()),
        ["fr_FR-essai-medium.onnx", "fr_FR-essai-medium.onnx.json"]
    );
    assert_eq!(std::fs::read(voice.model_path(dir.path()))?, model_bytes());
    assert!(intact(&voice, dir.path()).await);
    fetch_with(&client, &voice, dir.path(), ROOM).await?;
    assert_eq!(
        requests.lock().map(|seen| seen.len()).unwrap_or_default(),
        2
    );
    // A model of the right size but not this one (another commit of the
    // table): downloaded again.
    let mut other = model_bytes();
    other[10] ^= 1;
    std::fs::write(voice.model_path(dir.path()), &other)?;
    fetch_with(&client, &voice, dir.path(), ROOM).await?;
    assert_eq!(std::fs::read(voice.model_path(dir.path()))?, model_bytes());
    assert_eq!(
        requests.lock().map(|seen| seen.len()).unwrap_or_default(),
        3
    );
    Ok(())
}

/// Stopped at 99 % (nabz restarted, the network lost): only the rest is
/// asked, and the whole checked; a server that ignores the range sends it
/// all again, written from the start.
#[tokio::test]
async fn a_download_taken_up_again() -> anyhow::Result<()> {
    for ranges in [true, false] {
        let (url, requests) = files_server(model_bytes(), CONFIG.to_vec(), ranges).await?;
        let dir = tempfile::tempdir()?;
        let voice = voice_of(&url, "fr_FR-essai-medium", &model_bytes(), CONFIG);
        let kept = model_bytes().len() * 99 / 100;
        std::fs::write(voice.part_path(dir.path()), &model_bytes()[..kept])?;
        fetch_with(&reqwest::Client::new(), &voice, dir.path(), ROOM).await?;
        assert_eq!(
            std::fs::read(voice.model_path(dir.path()))?,
            model_bytes(),
            "{ranges}"
        );
        let seen = requests.lock().map(|seen| seen.clone()).unwrap_or_default();
        assert!(
            seen.iter().any(|request| request.starts_with("GET /model ")
                && request.ends_with(&format!(" {kept}"))),
            "{seen:?}"
        );
    }
    Ok(())
}

/// A file that is not the voice (its SHA-256, or its size): refused,
/// removed, nothing renamed; the next try starts from nothing.
#[tokio::test]
async fn a_wrong_file_refused() -> anyhow::Result<()> {
    let (url, _) = files_server(model_bytes(), CONFIG.to_vec(), true).await?;
    let dir = tempfile::tempdir()?;
    let mut other = model_bytes();
    other[10] ^= 1;
    let voice = voice_of(&url, "fr_FR-essai-medium", &other, CONFIG);
    let refused = fetch_with(&reqwest::Client::new(), &voice, dir.path(), ROOM).await;
    assert!(
        matches!(refused, Err(FetchError::Mismatch("SHA-256"))),
        "{refused:?}"
    );
    assert_eq!(names(dir.path()), ["fr_FR-essai-medium.onnx.json"]);
    // Longer than announced: refused as it arrives.
    let shorter = voice_of(&url, "fr_FR-essai-medium", &model_bytes()[..1000], CONFIG);
    let refused = fetch_with(&reqwest::Client::new(), &shorter, dir.path(), ROOM).await;
    assert!(
        matches!(refused, Err(FetchError::Mismatch("size"))),
        "{refused:?}"
    );
    assert!(!shorter.model_path(dir.path()).exists());
    Ok(())
}

/// Not enough room for the voice and 50 MB: nothing downloaded, nothing
/// asked.
#[tokio::test]
async fn a_full_card() -> anyhow::Result<()> {
    let (url, requests) = files_server(model_bytes(), CONFIG.to_vec(), true).await?;
    let dir = tempfile::tempdir()?;
    let voice = voice_of(&url, "fr_FR-essai-medium", &model_bytes(), CONFIG);
    let needed = KEEP_FREE + model_bytes().len() as u64 + CONFIG.len() as u64;
    let refused = fetch_with(&reqwest::Client::new(), &voice, dir.path(), needed - 1).await;
    assert!(
        matches!(refused, Err(FetchError::NoRoom { .. })),
        "{refused:?}"
    );
    assert!(names(dir.path()).is_empty());
    assert!(
        requests
            .lock()
            .map(|seen| seen.is_empty())
            .unwrap_or_default()
    );
    // What is already received counts: at 99 %, the rest is enough.
    let kept = model_bytes().len() * 99 / 100;
    std::fs::write(voice.part_path(dir.path()), &model_bytes()[..kept])?;
    fetch_with(
        &reqwest::Client::new(),
        &voice,
        dir.path(),
        needed - kept as u64,
    )
    .await?;
    // The voice of another language counts too: it goes once the new one
    // is there.
    let dir = tempfile::tempdir()?;
    let old = dir.path().join("fr_FR-siwis-medium.onnx");
    std::fs::write(&old, vec![0; 5000])?;
    fetch_with(&reqwest::Client::new(), &voice, dir.path(), needed - 5000).await?;
    assert!(!old.exists() && voice.model_path(dir.path()).exists());
    Ok(())
}

/// A new language: its voice downloaded, then the other one removed (not
/// before).
#[tokio::test]
async fn the_voice_of_a_new_language() -> anyhow::Result<()> {
    let (url, _) = files_server(model_bytes(), CONFIG.to_vec(), true).await?;
    let dir = tempfile::tempdir()?;
    for old in [
        "fr_FR-siwis-medium.onnx",
        "fr_FR-siwis-medium.onnx.json",
        "LISEZMOI.txt",
    ] {
        std::fs::write(dir.path().join(old), b"ancienne")?;
    }
    let voice = voice_of(&url, "de_DE-essai-medium", &model_bytes(), CONFIG);
    let mut wrong = voice;
    wrong.model.sha256 = voice.config.sha256;
    assert!(
        fetch_with(&reqwest::Client::new(), &wrong, dir.path(), ROOM)
            .await
            .is_err()
    );
    assert!(
        dir.path().join("fr_FR-siwis-medium.onnx").exists(),
        "kept while the new one fails"
    );
    fetch_with(&reqwest::Client::new(), &voice, dir.path(), ROOM).await?;
    assert_eq!(
        names(dir.path()),
        [
            "LISEZMOI.txt",
            "de_DE-essai-medium.onnx",
            "de_DE-essai-medium.onnx.json"
        ]
    );
    Ok(())
}
