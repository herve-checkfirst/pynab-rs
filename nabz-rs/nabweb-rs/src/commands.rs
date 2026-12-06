//! Privileged actions: nabweb-rs runs as the user nabweb, and goes through
//! `sudo -n` with the rules of `nabweb.sudoers`, which name the commands
//! exactly as they are written here.

use std::process::{Output, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

/// Speaker volume (0-100) through tagtagtag-mixerd (pynab: nabweb/nabz.py).
pub const VOLUME_TOOL: &str = "/usr/local/sbin/nabz-volume";
/// Time zone of the system, read on its standard input (`nabclockd`).
pub const TIMEZONE_TOOL: &str = "/usr/local/sbin/nabweb-timezone";
/// Password of the interface: its Argon2id hash read on the standard input,
/// never the password itself (`nabweb-password`, home page). Its rule is
/// `nabweb-password.sudoers`, installed by `bascule.sh installer`.
pub const PASSWORD_TOOL: &str = "/usr/local/sbin/nabweb-password";
/// nabz reads the settings of all its services again on SIGUSR1.
pub const RELOAD: [&str; 5] = [
    "/bin/systemctl",
    "kill",
    "--signal=SIGUSR1",
    "--kill-who=main",
    "nabz.service",
];
/// nabblockly card: starts nabblockly, and at every boot of the rabbit.
pub const NABBLOCKLY_START: &[&str] = &["/bin/systemctl", "enable", "--now", "nabblockly.service"];
/// nabblockly card: stops nabblockly, and no longer at boot (its memory is
/// freed).
pub const NABBLOCKLY_STOP: &[&str] = &["/bin/systemctl", "disable", "--now", "nabblockly.service"];
/// nabblockly card: restarts nabblockly.
pub const NABBLOCKLY_RESTART: &[&str] = &["/bin/systemctl", "restart", "nabblockly.service"];
/// Third-party applications (cards of the Services page): starts or stops
/// one, the line `start NAME` or `stop NAME` read on its standard input
/// (the rule takes no argument); the tool checks NAME against the
/// installed applications.
pub const APPLI_TOOL: &str = "/usr/local/sbin/nabweb-appli";
const TIMEOUT: Duration = Duration::from_secs(10);
/// Characters of the error output of a failed command kept in its message
/// (the end: the reason is usually there).
pub const ERROR_TAIL_CHARS: usize = 200;

/// The last `ERROR_TAIL_CHARS` characters of an error output, trimmed.
pub fn error_tail(stderr: &[u8]) -> String {
    let error = String::from_utf8_lossy(stderr);
    let error = error.trim();
    let start = error
        .char_indices()
        .rev()
        .nth(ERROR_TAIL_CHARS - 1)
        .map_or(0, |(index, _)| index);
    error[start..].to_owned()
}

/// Runs the privileged commands.
#[derive(Debug, Clone)]
pub struct Privileged {
    /// `sudo -n` on the rabbit; tests replace it.
    prefix: Vec<String>,
}

impl Privileged {
    pub fn new(prefix: &[String]) -> Privileged {
        Privileged {
            prefix: prefix.to_vec(),
        }
    }

    /// Runs a privileged command; its output, whatever its status.
    pub async fn output(
        &self,
        command: &[&str],
        input: Option<&str>,
        wait: Duration,
    ) -> Result<Output> {
        let words: Vec<&str> = self
            .prefix
            .iter()
            .map(String::as_str)
            .chain(command.iter().copied())
            .collect();
        spawn(&words, input, wait).await
    }

    /// Standard output of a command, if it succeeds in time.
    pub async fn run(&self, command: &[&str], input: Option<&str>) -> Result<String> {
        let output = self.output(command, input, TIMEOUT).await?;
        if !output.status.success() {
            bail!("{command:?}: {}", error_tail(&output.stderr));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    /// Asks nabz to read the settings of `service` again (all of its
    /// services, in fact). Failures are logged: nabz may not run.
    pub async fn reload(&self, service: &str) {
        if let Err(error) = self.run(&RELOAD, None).await {
            tracing::warn!(service, "reloading: {error:#}");
        }
    }
}

/// Runs `words` (program and arguments), stopped after `wait`.
pub async fn spawn(words: &[&str], input: Option<&str>, wait: Duration) -> Result<Output> {
    let (program, arguments) = words.split_first().context("empty command")?;
    let mut child = Command::new(program)
        .args(arguments)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("{words:?}"))?;
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        stdin.write_all(input.as_bytes()).await?;
    }
    tokio::time::timeout(wait, child.wait_with_output())
        .await
        .with_context(|| format!("{words:?}: too long"))?
        .with_context(|| format!("{words:?}"))
}

/// Standard output of an unprivileged command without the final spaces,
/// or "" if it cannot run, fails or takes longer than `wait`.
pub async fn output_of(words: &[&str], wait: Duration) -> String {
    match spawn(words, None, wait).await {
        Ok(output) if output.status.success() => String::from_utf8_lossy(&output.stdout)
            .trim_end()
            .to_owned(),
        _ => String::new(),
    }
}

/// Exit status of an unprivileged command, -1 if it cannot run in time.
pub async fn status_of(words: &[&str], wait: Duration) -> i32 {
    match spawn(words, None, wait).await {
        Ok(output) => output.status.code().unwrap_or(-1),
        Err(_) => -1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn output_input_and_failures() -> Result<()> {
        let shell = Privileged::new(&["sh".to_owned(), "-c".to_owned()]);
        assert_eq!(shell.run(&["echo 42"], None).await?, "42\n");
        assert_eq!(
            shell.run(&["cat"], Some("Europe/Paris\n")).await?,
            "Europe/Paris\n"
        );
        let failure = shell.run(&["echo oops >&2; exit 3"], None).await;
        assert!(format!("{failure:?}").contains("oops"));
        let missing = Privileged::new(&["/nonexistent/sudo".to_owned()]);
        assert!(missing.run(&["true"], None).await.is_err());
        Ok(())
    }

    #[test]
    fn fin_de_l_erreur() {
        assert_eq!(error_tail(b"  oops\n"), "oops");
        assert_eq!(error_tail(b""), "");
        // Characters, not bytes: no cut in the middle of an accent.
        let long = "é".repeat(ERROR_TAIL_CHARS + 10);
        assert_eq!(error_tail(long.as_bytes()), "é".repeat(ERROR_TAIL_CHARS));
        let exact = "a".repeat(ERROR_TAIL_CHARS);
        assert_eq!(error_tail(exact.as_bytes()), exact);
    }
}
