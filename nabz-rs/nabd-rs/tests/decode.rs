//! `nabd-rs decode`, the decoder of the sounds, as the daemon runs it: its
//! address space limited, a file or a pipe on its standard input, chunks of
//! PCM on its standard output (see src/hw/sound.rs).

use std::io::Write;
use std::os::unix::process::CommandExt;
use std::process::{Command, Output, Stdio};

use anyhow::{Context, Result};

fn testdata(name: &str) -> String {
    format!("{}/testdata/{name}", env!("CARGO_MANIFEST_DIR"))
}

/// Rate, channels and frames of each chunk of an output.
fn chunks(mut pcm: &[u8]) -> Result<Vec<(u32, u32, usize)>> {
    let mut found = Vec::new();
    while !pcm.is_empty() {
        let field = |index: usize| -> Result<u32> {
            let bytes = pcm.get(index..index + 4).context("header cut short")?;
            Ok(u32::from_le_bytes(bytes.try_into()?))
        };
        let (rate, channels, length) = (field(0)?, field(4)?, field(8)? as usize);
        anyhow::ensure!(pcm.len() >= 12 + length, "chunk cut short");
        found.push((rate, channels, length / 2 / channels as usize));
        pcm = &pcm[12 + length..];
    }
    Ok(found)
}

/// The user nobody, which the daemon gives the decoder when it runs as root.
const NOBODY: u32 = 65534;

/// The decoder refuses to run as root: under root (a CI container), the
/// tests run it as nobody, as the daemon does.
fn decoder(extension: Option<&str>) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nabd-rs"));
    if rustix::process::geteuid().is_root() {
        command.uid(NOBODY).gid(NOBODY);
    }
    command.arg("decode");
    if let Some(extension) = extension {
        command.args(["--extension", extension]);
    }
    command
}

fn frames(output: &Output) -> Result<usize> {
    Ok(chunks(&output.stdout)?
        .iter()
        .map(|(_, _, frames)| frames)
        .sum())
}

/// A file on the standard input (as the daemon opens it).
#[test]
fn fichier_decode() -> Result<()> {
    let output = decoder(Some("m4a"))
        .stdin(std::fs::File::open(testdata("son.m4a"))?)
        .output()?;
    assert!(output.status.success(), "{output:?}");
    assert!(
        chunks(&output.stdout)?
            .iter()
            .all(|(rate, channels, _)| (*rate, *channels) == (16_000, 1))
    );
    assert!((3000..6000).contains(&frames(&output)?));
    Ok(())
}

/// A stream through a pipe (as curl gives a radio): no seeking.
#[test]
fn flux_decode() -> Result<()> {
    for name in ["son.aac", "son.ogg"] {
        let mut child = decoder(None)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut input = child.stdin.take().context("stdin")?;
        let sound = std::fs::read(testdata(name))?;
        let writer = std::thread::spawn(move || input.write_all(&sound));
        let output = child.wait_with_output()?;
        // The decoder may stop reading early: its end is what counts.
        let _ = writer.join();
        assert!(output.status.success(), "{name}: {output:?}");
        assert!((3000..6000).contains(&frames(&output)?), "{name}");
    }
    Ok(())
}

/// Opus: decoded at 48 kHz within the limited address space.
#[test]
fn opus_decode() -> Result<()> {
    let output = decoder(Some("opus"))
        .stdin(std::fs::File::open(testdata("son.opus"))?)
        .output()?;
    assert!(output.status.success(), "{output:?}");
    assert!(
        chunks(&output.stdout)?
            .iter()
            .all(|(rate, channels, _)| (*rate, *channels) == (48_000, 1))
    );
    assert!((11_000..14_000).contains(&frames(&output)?));
    Ok(())
}

/// A file that is no sound: a failure, no PCM.
#[test]
fn pas_un_son_en_echec() -> Result<()> {
    let output = decoder(None)
        .stdin(std::fs::File::open(format!(
            "{}/Cargo.toml",
            env!("CARGO_MANIFEST_DIR")
        ))?)
        .output()?;
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    Ok(())
}

/// The output of the decoder from `start` seconds, the sound given as a
/// file or through a pipe (a chapter read as it downloads).
fn decoded_from(name: &str, start: &str, pipe: bool) -> Result<Output> {
    let mut command = decoder(Some("mp3"));
    command.args(["--start", start]).stdout(Stdio::piped());
    if !pipe {
        return Ok(command
            .stdin(std::fs::File::open(testdata(name))?)
            .output()?);
    }
    let mut child = command.stdin(Stdio::piped()).spawn()?;
    let mut input = child.stdin.take().context("stdin")?;
    let sound = std::fs::read(testdata(name))?;
    let writer = std::thread::spawn(move || input.write_all(&sound));
    let output = child.wait_with_output()?;
    let _ = writer.join();
    Ok(output)
}

/// 3 s of mp3 at 22 050 Hz, from 2 s: its last second, from a file as
/// from a pipe; from 0, all of it; past its end: nothing, and no failure.
#[test]
fn depart_plus_loin() -> Result<()> {
    for pipe in [false, true] {
        let output = decoded_from("son.mp3", "2", pipe)?;
        assert!(output.status.success(), "{output:?}");
        let frames = frames(&output)?;
        // A frame of mp3 is 1152 samples: within two of them.
        assert!(
            (22_050 - 2304..22_050 + 2304).contains(&frames),
            "{pipe}: {frames}"
        );
        let all = frames_of(&decoded_from("son.mp3", "0", pipe)?)?;
        assert!(
            (3 * 22_050 - 2304..3 * 22_050 + 2304).contains(&all),
            "{all}"
        );
        let past = decoded_from("son.mp3", "3600", pipe)?;
        assert!(past.status.success(), "{past:?}");
        assert!(past.stdout.is_empty());
    }
    Ok(())
}

fn frames_of(output: &Output) -> Result<usize> {
    anyhow::ensure!(output.status.success(), "{output:?}");
    frames(output)
}
