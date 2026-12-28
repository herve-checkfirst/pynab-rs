//! The fake tools of the tests (systemctl, sudo, runuser…): shell scripts
//! the code under test runs.
//!
//! nabweb-rs only: nabd-rs, nabz-wifi and nabzctl still write theirs with
//! `write` then `chmod`, and may meet ETXTBSY ([`executable`]); a crate of
//! the tests shared by all would end that.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, ensure};

/// Writes `script` to `path`, executable (0755), ready to be run at once.
///
/// The file is written by another process (`cat`), never opened for
/// writing here: the tests run in threads, and a child forked by another
/// test inherits every descriptor open at that instant until its `exec`.
/// Had this process written the file, running it right after could fail
/// with ETXTBSY ("text file busy") while such a child still held it.
pub fn executable(path: &Path, script: &str) -> anyhow::Result<()> {
    let mut writer = Command::new("sh")
        .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()?;
    writer
        .stdin
        .take()
        .context("stdin of sh")?
        .write_all(script.as_bytes())?;
    let status = writer.wait()?;
    ensure!(status.success(), "{}: {status}", path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Written, executable, and run at once, many times in a row while
    /// other threads fork: never "text file busy".
    #[test]
    fn written_then_run_at_once() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let forkers: Vec<_> = (0..4)
            .map(|_| {
                let stop = stop.clone();
                std::thread::spawn(move || {
                    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                        let _ = Command::new("true").status();
                    }
                })
            })
            .collect();
        let mut result = Ok(());
        for round in 0..200 {
            let path = directory.path().join(format!("outil-{round}"));
            result = executable(&path, &format!("#!/bin/sh\necho {round}\n")).and_then(|()| {
                let output = Command::new(&path).output()?;
                ensure!(
                    output.stdout == format!("{round}\n").as_bytes(),
                    "{round}: {output:?}"
                );
                Ok(())
            });
            if result.is_err() {
                break;
            }
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        for forker in forkers {
            let _ = forker.join();
        }
        result
    }
}
