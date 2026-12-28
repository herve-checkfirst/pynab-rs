//! The client of nabz-bt: one question per connection on its socket
//! (`nabpresence::protocol`): Welcome home asks whether a phone is in
//! range, the Bluetooth speaker hides the rabbit.

use std::io::ErrorKind;
use std::path::Path;

use nabpresence::Address;
use nabpresence::protocol::{ANSWER_WAIT, Answer, HIDE, MAX_LINE, Outcome, question};
use nabpresence::status::Problem;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

/// The problem of a connection that failed: no socket (Bluetooth not set
/// up), a socket whose service refuses, or no right to it.
fn connection_problem(kind: ErrorKind) -> Problem {
    match kind {
        ErrorKind::NotFound => Problem::NotSetUp,
        ErrorKind::PermissionDenied => Problem::NoAccess,
        _ => Problem::ServiceDown,
    }
}

/// Asks nabz-bt, on its socket at `socket`, whether `address` answers.
pub async fn ask_daemon(socket: &Path, address: Address) -> Result<Outcome, Problem> {
    match exchange(socket, &question(address)).await? {
        Answer::Outcome(outcome) => Ok(outcome),
        Answer::Hidden | Answer::Visible | Answer::BadRequest => Err(Problem::NoAnswer),
    }
}

/// Asks nabz-bt, on its socket at `socket`, to hide the rabbit (the
/// speaker): `Hidden`, `Visible` (read back, still visible), or the failure
/// of the chip.
pub async fn hide(socket: &Path) -> Result<Answer, Problem> {
    match exchange(socket, HIDE).await? {
        Answer::BadRequest => Err(Problem::NoAnswer),
        answer => Ok(answer),
    }
}

/// One question, its answer.
async fn exchange(socket: &Path, line: &str) -> Result<Answer, Problem> {
    let mut stream = UnixStream::connect(socket)
        .await
        .map_err(|error| connection_problem(error.kind()))?;
    let exchange = async {
        stream.write_all(line.as_bytes()).await?;
        let mut line = Vec::new();
        (&mut stream)
            .take(MAX_LINE as u64)
            .read_to_end(&mut line)
            .await?;
        Ok::<_, std::io::Error>(line)
    };
    let line = tokio::time::timeout(ANSWER_WAIT, exchange)
        .await
        .map_err(|_| Problem::NoAnswer)?
        .map_err(|_| Problem::NoAnswer)?;
    std::str::from_utf8(&line)
        .ok()
        .and_then(|line| line.strip_suffix('\n'))
        .and_then(Answer::parse)
        .ok_or(Problem::NoAnswer)
}

#[cfg(test)]
mod tests {
    use nabpresence::protocol::Failure;
    use tokio::io::{AsyncBufReadExt, BufReader};
    use tokio::net::UnixListener;

    use super::*;

    /// A fake nabz-bt that answers `answer` to one question, and gives the
    /// question back.
    async fn fake_daemon(listener: UnixListener, answer: &'static str) -> anyhow::Result<String> {
        let (stream, _) = listener.accept().await?;
        let mut stream = BufReader::new(stream);
        let mut question = String::new();
        stream.read_line(&mut question).await?;
        stream.get_mut().write_all(answer.as_bytes()).await?;
        Ok(question)
    }

    #[tokio::test]
    async fn questions_and_answers() -> anyhow::Result<()> {
        let folder = tempfile::tempdir()?;
        let socket = folder.path().join("nabz-bt.sock");
        let alice: Address = "AA:BB:CC:DD:EE:01".parse()?;
        assert_eq!(ask_daemon(&socket, alice).await, Err(Problem::NotSetUp));
        for (answer, expected) in [
            ("present\n", Ok(Outcome::Present)),
            ("absent\n", Ok(Outcome::Absent)),
            (
                "error no-controller\n",
                Ok(Outcome::Failed(Failure::NoController)),
            ),
            ("error request\n", Err(Problem::NoAnswer)),
            ("hidden\n", Err(Problem::NoAnswer)),
            ("present", Err(Problem::NoAnswer)),
            ("peut-être\n", Err(Problem::NoAnswer)),
        ] {
            let _ = std::fs::remove_file(&socket);
            let listener = UnixListener::bind(&socket)?;
            let daemon = tokio::spawn(fake_daemon(listener, answer));
            assert_eq!(ask_daemon(&socket, alice).await, expected, "{answer:?}");
            assert_eq!(daemon.await??, "probe AA:BB:CC:DD:EE:01\n");
        }
        // The speaker's question, and its answers.
        for (answer, expected) in [
            ("hidden\n", Ok(Answer::Hidden)),
            ("visible\n", Ok(Answer::Visible)),
            (
                "error controller\n",
                Ok(Answer::Outcome(Outcome::Failed(Failure::Controller))),
            ),
            ("error request\n", Err(Problem::NoAnswer)),
        ] {
            let _ = std::fs::remove_file(&socket);
            let listener = UnixListener::bind(&socket)?;
            let daemon = tokio::spawn(fake_daemon(listener, answer));
            assert_eq!(hide(&socket).await, expected, "{answer:?}");
            assert_eq!(daemon.await??, "hide\n");
        }
        // The socket is there, nobody listens (service stopped).
        let _ = std::fs::remove_file(&socket);
        drop(std::os::unix::net::UnixListener::bind(&socket)?);
        assert_eq!(ask_daemon(&socket, alice).await, Err(Problem::ServiceDown));
        Ok(())
    }

    #[test]
    fn connection_problems() {
        assert_eq!(connection_problem(ErrorKind::NotFound), Problem::NotSetUp);
        assert_eq!(
            connection_problem(ErrorKind::ConnectionRefused),
            Problem::ServiceDown
        );
        assert_eq!(
            connection_problem(ErrorKind::PermissionDenied),
            Problem::NoAccess
        );
    }
}
