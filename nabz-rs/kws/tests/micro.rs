//! `nabz-kws micro measure`, as nabd-rs runs it for the "Micro" page: raw
//! PCM on stdin, one JSON line out.

use std::io::Write;
use std::process::{Command, Output, Stdio};

use anyhow::{Context, Result};
use serde_json::Value;

fn run_measure(pcm: &[u8], extra: &[&str]) -> Result<Output> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_nabz-kws"))
        .args(["micro", "measure"])
        .args(extra)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    child.stdin.take().context("stdin")?.write_all(pcm)?;
    Ok(child.wait_with_output()?)
}

/// 1 s of stereo: the left channel clipped, the right one a faint hiss.
fn clipped_left() -> Vec<u8> {
    let mut rng = fastrand::Rng::with_seed(1);
    (0..16_000)
        .flat_map(|_| [i16::MAX, rng.i16(-30..30)])
        .flat_map(i16::to_le_bytes)
        .collect()
}

#[test]
fn json_levels_of_each_channel() -> Result<()> {
    let output = run_measure(&clipped_left(), &["--json"])?;
    anyhow::ensure!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout)?;
    assert_eq!(text.lines().count(), 1, "{text}");
    let measure: Value = serde_json::from_str(text.trim())?;
    assert_eq!(measure["seconds"], 1.0);
    let channels = measure["channels"].as_array().context("channels")?;
    assert_eq!(channels.len(), 2);
    assert_eq!(channels[0]["clipped"], 1.0);
    assert_eq!(channels[1]["clipped"], 0.0);
    assert!(
        channels[1]["rms_dbfs"]
            .as_f64()
            .is_some_and(|db| db < -60.0)
    );
    for levels in channels {
        assert!(
            serde_json::from_value::<kws::micro::Levels>(levels.clone()).is_ok(),
            "{levels}"
        );
    }
    Ok(())
}

#[test]
fn empty_truncated_and_bad_inputs() -> Result<()> {
    let output = run_measure(&[], &["--json"])?;
    anyhow::ensure!(output.status.success(), "{output:?}");
    let measure: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(measure["channels"][1]["peak_dbfs"], -120.0);
    // Mono, an odd number of bytes; the text output.
    let output = run_measure(&[1, 2, 3], &["--channels", "1"])?;
    anyhow::ensure!(output.status.success(), "{output:?}");
    assert!(String::from_utf8(output.stdout)?.contains("canal 0"));
    assert!(!run_measure(&[], &["--channels", "0"])?.status.success());
    Ok(())
}
