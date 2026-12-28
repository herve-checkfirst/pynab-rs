//! Privileged actions: nabweb-rs runs as the user nabweb, and goes through
//! `sudo -n` with the rules of `nabweb.sudoers`, which name the commands
//! exactly as they are written here.

use std::process::{Output, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, Command};

/// Time zone of the system, read on its standard input (`nabclockd`).
pub const TIMEZONE_TOOL: &str = "/usr/local/sbin/nabweb-timezone";
/// Password of the interface: its Argon2id hash read on the standard input,
/// never the password itself (`nabweb-password`, System page). Its rule is
/// `nabweb-password.sudoers`, installed by `bascule.sh installer`.
pub const PASSWORD_TOOL: &str = "/usr/local/sbin/nabweb-password";
/// Advanced access (System page): the password of root and dietpi, the
/// public SSH keys, read on the standard input of `nabweb-ssh` (its rule,
/// `nabweb-ssh.sudoers`, names the four actions).
pub const SSH_TOOL: &str = "/usr/local/sbin/nabweb-ssh";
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
/// Bluetooth speaker card: turns it on (`nabz-enceinte-allumer.service`,
/// which installs BlueALSA the first time, then enables its bluetoothd).
pub const SPEAKER_ON: &[&str] = &[
    "/bin/systemctl",
    "start",
    "--no-block",
    "nabz-enceinte-allumer.service",
];
/// Bluetooth speaker card: turns it off, and no longer at boot (BlueALSA
/// follows its bluetoothd).
pub const SPEAKER_OFF: &[&str] = &[
    "/bin/systemctl",
    "disable",
    "--now",
    "nabz-enceinte-bluetoothd.service",
];
/// The tool of the third-party applications and of SSH (cards of the
/// Services, Connections and System pages): the line `ACTION ARGUMENT` read
/// on its standard input (the rule takes no argument), then what the
/// action needs (a publication); see `nabweb-appli` and `crate::appli_tool`.
pub const APPLI_TOOL: &str = "/usr/local/sbin/nabweb-appli";
/// The backup of the System page: the archive of nabzctl on the standard
/// output (`pages/backup.rs`). Fixed words: nothing of the request.
pub const BACKUP: [&str; 3] = ["/opt/nabz/bin/nabzctl", "backup", "-"];
/// The name of the access point and whether it has a password, in JSON
/// (`nabz-wifi access-point`, as root: its configuration is root's), for
/// the hand-over of the System page. Fixed words; reads only.
pub const ACCESS_POINT: [&str; 2] = ["/opt/nabz/bin/nabz-wifi", "access-point"];
/// Hand the rabbit over to someone else (System page, section Power):
/// nabweb-hand-over.service, as root and out of the interface, forgets
/// every Wi-Fi network, then powers the rabbit off (`nabz-wifi hand-over`).
/// Fixed words: nothing of the request.
pub const HAND_OVER: [&str; 4] = [
    "/bin/systemctl",
    "start",
    "--no-block",
    "nabweb-hand-over.service",
];
/// The exit code of nabzctl and of nabz-upgrade when the lock of the
/// upgrades is held (`nabzctl::system::EXIT_LOCK_HELD`, EX_TEMPFAIL of
/// sysexits.h); sudo passes it on.
pub const EXIT_LOCK_HELD: i32 = 75;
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
        input: Option<&[u8]>,
        wait: Duration,
    ) -> Result<Output> {
        self.output_of_pieces(command, input.map(|input| vec![input.to_vec()]), wait)
            .await
    }

    /// [`Privileged::output`], the input given in pieces, written one after
    /// the other and freed once written.
    async fn output_of_pieces(
        &self,
        command: &[&str],
        input: Option<Vec<Vec<u8>>>,
        wait: Duration,
    ) -> Result<Output> {
        let words: Vec<&str> = self
            .prefix
            .iter()
            .map(String::as_str)
            .chain(command.iter().copied())
            .collect();
        spawn_with_pieces(&words, input, wait).await
    }

    /// A request to the tool of the third-party applications
    /// ([`APPLI_TOOL`]): the line `request`, then `pieces` (a publication,
    /// `externes::encode`). Its failure, as the cards show it: the end of
    /// its error output, or why it could not run in time.
    pub async fn appli_tool(
        &self,
        request: &str,
        pieces: Vec<Vec<u8>>,
        wait: Duration,
    ) -> std::result::Result<(), String> {
        let mut input = Vec::with_capacity(pieces.len() + 1);
        input.push(format!("{request}\n").into_bytes());
        input.extend(pieces);
        match self
            .output_of_pieces(&[APPLI_TOOL], Some(input), wait)
            .await
        {
            Ok(output) if output.status.success() => Ok(()),
            Ok(output) => Err(error_tail(&output.stderr)),
            Err(error) => Err(format!("{error:#}")),
        }
    }

    /// Starts a privileged command whose output is read as it comes
    /// (the backup): nothing on its standard input, its two outputs piped,
    /// killed if dropped before its end. In a process group of its own:
    /// sudo relays no signal sent from the group of the command it runs,
    /// which would otherwise be the group of nabweb.
    pub fn start(&self, command: &[&str]) -> Result<Child> {
        let mut words = self
            .prefix
            .iter()
            .map(String::as_str)
            .chain(command.iter().copied());
        let program = words.next().context("empty command")?;
        Command::new(program)
            .args(words)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .process_group(0)
            .spawn()
            .with_context(|| format!("{command:?}"))
    }

    /// Standard output of a command, if it succeeds in time.
    pub async fn run(&self, command: &[&str], input: Option<&str>) -> Result<String> {
        let output = self
            .output(command, input.map(str::as_bytes), TIMEOUT)
            .await?;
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

/// Runs `words` (program and arguments), `input` on its standard input,
/// stopped after `wait`. A program that does not read all of its input
/// (it refused the request) is judged on its status, not on the write.
pub async fn spawn(words: &[&str], input: Option<&[u8]>, wait: Duration) -> Result<Output> {
    spawn_with_pieces(words, input.map(|input| vec![input.to_vec()]), wait).await
}

/// [`spawn`], the input given in pieces: each one is freed once written,
/// before the program ends.
async fn spawn_with_pieces(
    words: &[&str],
    input: Option<Vec<Vec<u8>>>,
    wait: Duration,
) -> Result<Output> {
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
    let stdin = child.stdin.take();
    let write = async move {
        if let (Some(pieces), Some(mut stdin)) = (input, stdin) {
            for piece in pieces {
                if stdin.write_all(&piece).await.is_err() {
                    break;
                }
            }
            // Closed at the end of this block: the program reads its end.
        }
    };
    let ((), output) = tokio::time::timeout(wait, async {
        tokio::join!(write, child.wait_with_output())
    })
    .await
    .with_context(|| format!("{words:?}: too long"))?;
    output.with_context(|| format!("{words:?}"))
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
        // A program that refuses before reading a large input: its status.
        let refusal = shell
            .output(&["exit 2"], Some(&vec![b'x'; 1 << 20]), TIMEOUT)
            .await?;
        assert_eq!(refusal.status.code(), Some(2));
        // The tool: its line, then the pieces; its failure, the end of its
        // error output.
        let tool = Privileged::new(&[
            "sh".to_owned(),
            "-c".to_owned(),
            "cat > \"$0.entree\"; echo refusé >&2; exit 1".to_owned(),
        ]);
        let directory = tempfile::tempdir()?;
        let input = directory.path().join("outil");
        let tool = Privileged {
            prefix: tool
                .prefix
                .iter()
                .cloned()
                .chain([input.to_string_lossy().into_owned()])
                .collect(),
        };
        let refused = tool
            .appli_tool("install x", vec![b"a".to_vec(), b"bc".to_vec()], TIMEOUT)
            .await;
        assert_eq!(refused, Err("refusé".to_owned()));
        assert_eq!(
            std::fs::read(directory.path().join("outil.entree"))?,
            b"install x\nabc"
        );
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
