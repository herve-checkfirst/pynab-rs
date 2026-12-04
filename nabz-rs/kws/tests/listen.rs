//! `nabz-kws` end to end, with the model of the repository (modele/):
//! what nabd-rs runs on the rabbit, fed with generated sound. The public
//! tree has no model yet (trained on a private corpus): without it, these
//! tests say so and pass.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use anyhow::{Context, Result};

fn model_file(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("modele")
        .join(name)
}

/// False (and a note on stderr) when the tree has no model.
fn model_present() -> bool {
    let present = ["kws-v1.onnx", "kws-v1.json"]
        .iter()
        .all(|name| model_file(name).is_file());
    if !present {
        eprintln!("no model in kws/modele: test skipped");
    }
    present
}

fn classes() -> Result<Vec<String>> {
    kws::listen::classes(&model_file("kws-v1.json"))
}

/// Runs `nabz-kws listen` with `pcm` on stdin.
fn listen(pcm: &[u8], extra: &[&str]) -> Result<Output> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_nabz-kws"))
        .arg("listen")
        .arg("--model")
        .arg(model_file("kws-v1.onnx"))
        .arg("--classes")
        .arg(model_file("kws-v1.json"))
        .args(extra)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    child.stdin.take().context("stdin")?.write_all(pcm)?;
    Ok(child.wait_with_output()?)
}

/// The JSON line of a successful run: (class, probability).
fn answer(output: &Output) -> Result<(String, f64)> {
    anyhow::ensure!(
        output.status.success(),
        "{:?}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout.clone())?;
    anyhow::ensure!(text.lines().count() == 1, "one line expected: {text:?}");
    let line: serde_json::Value = serde_json::from_str(text.trim())?;
    let class = line["class"].as_str().context("class")?.to_owned();
    let probability = line["probability"].as_f64().context("probability")?;
    Ok((class, probability))
}

/// Interleaved stereo S16_LE: `seconds` of a quiet hiss on both channels.
fn hiss(seconds: f32, seed: u64) -> Vec<u8> {
    let mut rng = fastrand::Rng::with_seed(seed);
    let frames = (seconds * 16_000.0) as usize;
    (0..frames * 2)
        .flat_map(|_| rng.i16(-30..30).to_le_bytes())
        .collect()
}

#[test]
fn silence_is_not_a_command() -> Result<()> {
    if !model_present() {
        return Ok(());
    }
    let (class, probability) = answer(&listen(&vec![0u8; 2 * 2 * 16_000 * 2], &[])?)?;
    assert!(classes()?.contains(&class));
    assert!((0.0..=1.0).contains(&probability));
    // Digital silence: the silence class, or no confident command.
    assert!(
        class == "silence" || probability < 0.6,
        "{class} {probability}"
    );
    Ok(())
}

#[test]
fn hiss_longer_than_the_limit() -> Result<()> {
    if !model_present() {
        return Ok(());
    }
    let (class, probability) = answer(&listen(&hiss(6.0, 1), &[])?)?;
    assert!(classes()?.contains(&class));
    assert!((0.0..=1.0).contains(&probability));
    Ok(())
}

#[test]
fn empty_and_truncated_inputs_still_answer() -> Result<()> {
    if !model_present() {
        return Ok(());
    }
    answer(&listen(&[], &[])?)?;
    let mut odd = hiss(0.5, 2);
    odd.push(0x7F);
    answer(&listen(&odd, &[])?)?;
    // Mono at 8 kHz (resampled), left channel.
    answer(&listen(
        &hiss(1.0, 3),
        &["--rate", "8000", "--channels", "1", "--channel", "0"],
    )?)?;
    Ok(())
}

#[test]
fn bad_options_fail() -> Result<()> {
    if !model_present() {
        return Ok(());
    }
    let output = listen(&hiss(0.5, 4), &["--channel", "2"])?;
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let output = listen(&hiss(0.5, 4), &["--classes", "/nonexistent.json"])?;
    assert!(!output.status.success());
    Ok(())
}

/// `classify` on a WAV file: the same model through symphonia.
#[test]
fn classify_a_wav_file() -> Result<()> {
    if !model_present() {
        return Ok(());
    }
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("bruit.wav");
    let data = hiss(1.0, 5);
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&2u16.to_le_bytes()); // channels
    wav.extend_from_slice(&16_000u32.to_le_bytes());
    wav.extend_from_slice(&(16_000u32 * 4).to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
    wav.extend_from_slice(&data);
    std::fs::write(&path, wav)?;
    let output = Command::new(env!("CARGO_BIN_EXE_nabz-kws"))
        .arg("classify")
        .arg(model_file("kws-v1.onnx"))
        .arg(model_file("kws-v1.json"))
        .arg(&path)
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout)?;
    assert!(
        classes()?
            .iter()
            .any(|class| text.contains(&format!(": {class} ("))),
        "{text}"
    );
    Ok(())
}
