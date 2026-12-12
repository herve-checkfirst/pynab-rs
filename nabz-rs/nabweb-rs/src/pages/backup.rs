//! The backup of the System page (new in nabz 1.4): `POST /system-info/backup`,
//! the password of the interface given again, answered with the archive of
//! `nabzctl backup -` (by `sudo -n`, rule of fixed words in `nabweb.sudoers`;
//! nothing of the request reaches the command), sent as nabzctl writes it.
//!
//! - nabzctl writes nothing on its standard output before the end of the
//!   dump of the database: its first byte decides. None (nabzctl refused or
//!   failed): the browser goes back to the System page, which gives a
//!   short translated reason (`pages/system.rs`, `?refus=`); the error
//!   output of nabzctl goes to the log only (it names paths of the
//!   rabbit). nabzctl tells the lock of the upgrades held by its exit
//!   code ([`EXIT_LOCK_HELD`]).
//! - Then the archive goes out in pieces of at most [`PIECE`] bytes, never
//!   whole in memory. A failure meanwhile (nabzctl fails, or says nothing
//!   for [`SILENCE_LIMIT`]) cuts the body: the answer, chunked, lacks its
//!   end, and the browser marks the download failed (nginx passes the cut
//!   on: `proxy_http_version 1.1` in nginx-site.conf); the gzip would not
//!   read anyway.
//! - A browser that leaves drops the answer: before the first byte, the
//!   handler itself (hyper drops it with the connection); after, the body.
//!   nabzctl, not over, then gets SIGTERM, through sudo, which relays it
//!   (sudo keeps the real user nabweb: the kernel lets nabweb signal it;
//!   sudo runs in a process group of its own, else it would relay nothing),
//!   during the dump too; SIGKILL after [`STOP_GRACE`] (sudo then cannot
//!   relay it: nabzctl stops at its next write, the read end of the pipe
//!   being closed). Stopped by SIGTERM, nabzctl removes its private folder
//!   in /var/backups (pg_dump stopped too); killed, it leaves it: the next
//!   backup removes it.
//! - One backup at a time (a permit of [`App::backups`], held until
//!   nabzctl ends); nabzctl also takes the lock of the upgrades. The server
//!   does not stop for idleness meanwhile, nor while nabzctl stops (it
//!   counts as a request in progress). If no signal reaches nabzctl (both
//!   failed, logged), the permit is given back while it may still run: the
//!   next backup then finds the lock held.

use std::io;
use std::process::ExitStatus;
use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::{Form, State};
use axum::http::StatusCode;
use axum::http::header::{
    CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS,
};
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use serde::Deserialize;
use tokio::io::AsyncReadExt;
use tokio::process::{Child, ChildStderr, ChildStdout};
use tokio::sync::OwnedSemaphorePermit;
use tokio::task::JoinHandle;

use crate::app::{ActiveRequest, App};
use crate::auth::MAXIMUM_PASSWORD_CHARS;
use crate::commands::{BACKUP, EXIT_LOCK_HELD};
use crate::pages::system::{BACKUP_SECTION, Refusal, refused};

/// The longest wait for nabzctl to write: for its first byte (the dump of
/// the database), then for each piece. Not a limit on the whole download:
/// a browser that stops reading is left by nginx (`send_timeout`).
const SILENCE_LIMIT: Duration = Duration::from_secs(15 * 60);
/// Bytes read from nabzctl at a time, at most, and sent as one piece.
const PIECE: usize = 64 * 1024;
/// Bytes of the error output of nabzctl kept for the log (its end).
const ERRORS_KEPT: usize = 4096;
/// How long nabzctl has to stop after SIGTERM, before SIGKILL.
const STOP_GRACE: Duration = Duration::from_secs(10);

#[derive(Deserialize)]
pub struct BackupForm {
    #[serde(default)]
    password: String,
}

/// Why no archive is sent: said by the System page.
const WRONG_PASSWORD: Refusal = refusal("backup-password", "Wrong password.");
const ALREADY_DOWNLOADING: Refusal = refusal(
    "backup-busy",
    "Another backup is being downloaded: try again once it is over.",
);
const LOCKED: Refusal = refusal(
    "backup-locked",
    "An upgrade, a restore or another backup is running: try again once it is over.",
);
const FAILED: Refusal = refusal(
    "backup-failed",
    "The backup failed. Try again in a moment; if it fails again, the log of the interface says why (journalctl -u nabweb).",
);
const TOO_LONG: Refusal = refusal(
    "backup-too-long",
    "The backup took too long and was stopped.",
);
/// Every refusal of the backup (`?refus=` of the System page).
pub const REFUSALS: [Refusal; 5] = [
    WRONG_PASSWORD,
    ALREADY_DOWNLOADING,
    LOCKED,
    FAILED,
    TOO_LONG,
];

const fn refusal(code: &'static str, msgid: &'static str) -> Refusal {
    Refusal {
        code,
        section: BACKUP_SECTION,
        msgid,
        count: None,
    }
}

/// POST `/system-info/backup` (form: `password`): the archive, or back to
/// the System page, which says why not.
pub async fn download(State(app): State<Arc<App>>, Form(form): Form<BackupForm>) -> Response {
    // As at the login: the same check, a wrong password delayed.
    if form.password.chars().count() > MAXIMUM_PASSWORD_CHARS
        || !app.auth.check_password(form.password).await
    {
        tracing::warn!("backup: wrong password");
        return refused(WRONG_PASSWORD);
    }
    let Ok(permit) = Arc::clone(&app.backups).try_acquire_owned() else {
        return refused(ALREADY_DOWNLOADING);
    };
    let name = file_name(&app);
    match start(&app, permit).await {
        Ok((first, archive)) => answer(first, archive, &name),
        Err(refusal) => refused(refusal),
    }
}

/// `nabz-sauvegarde-YYYYMMDD-HHMM.tar.gz`, in the time of the rabbit.
fn file_name(app: &App) -> String {
    let zone = crate::dates::rabbit_zone(&app.settings.timezone_file);
    let now = jiff::Timestamp::now().to_zoned(zone);
    format!("nabz-sauvegarde-{}.tar.gz", now.strftime("%Y%m%d-%H%M"))
}

/// sudo, then nabzctl, the permit of [`App::backups`] and the request in
/// progress: dropped before its end, it is stopped (see the top of this
/// module), the permit and the request given back once it is.
struct Nabzctl {
    /// `None` once handed to the task that stops it.
    child: Option<Child>,
    /// The end of its error output, read meanwhile.
    errors: Option<JoinHandle<String>>,
    permit: Option<OwnedSemaphorePermit>,
    active: Option<ActiveRequest>,
}

impl Nabzctl {
    /// Its end (`None`: not in [`SILENCE_LIMIT`], or not known), and the
    /// end of its error output.
    async fn wait(&mut self) -> (Option<ExitStatus>, String) {
        let status = match self.child.as_mut() {
            Some(child) => match tokio::time::timeout(SILENCE_LIMIT, child.wait()).await {
                Ok(Ok(status)) => Some(status),
                Ok(Err(error)) => {
                    tracing::error!("backup: waiting for nabzctl: {error}");
                    None
                }
                Err(_) => None,
            },
            None => None,
        };
        let errors = match self.errors.take() {
            Some(errors) => tokio::time::timeout(SILENCE_LIMIT, errors)
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default(),
            None => String::new(),
        };
        (status, errors)
    }
}

impl Drop for Nabzctl {
    fn drop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        // SIGTERM to sudo, which relays it to nabzctl.
        if let Some(pid) = child
            .id()
            .and_then(|pid| i32::try_from(pid).ok())
            .and_then(rustix::process::Pid::from_raw)
            && let Err(error) = rustix::process::kill_process(pid, rustix::process::Signal::TERM)
        {
            tracing::warn!("backup: SIGTERM to sudo failed: {error}");
        }
        // Waited for, then killed, by a task of its own, which gives the
        // permit and the request back; without a runtime (never in the
        // server), the child dropped here is killed at once
        // (`kill_on_drop`).
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let permit = self.permit.take();
        let active = self.active.take();
        runtime.spawn(async move {
            if tokio::time::timeout(STOP_GRACE, child.wait())
                .await
                .is_err()
            {
                tracing::warn!(
                    "backup: nabzctl still running {} s after SIGTERM: killed",
                    STOP_GRACE.as_secs()
                );
                if let Err(error) = child.kill().await {
                    tracing::warn!("backup: SIGKILL to sudo failed: {error}");
                }
            }
            drop(permit);
            drop(active);
        });
    }
}

/// The archive being written by nabzctl, after its first piece.
struct Archive {
    output: ChildStdout,
    nabzctl: Nabzctl,
    /// Where each piece is read.
    buffer: Box<[u8]>,
    sent: u64,
    finished: bool,
}

/// Starts nabzctl and waits for the first piece of the archive.
async fn start(app: &App, permit: OwnedSemaphorePermit) -> Result<(Bytes, Archive), Refusal> {
    let mut child = app.privileged.start(&BACKUP).map_err(|error| {
        tracing::error!("backup: {error:#}");
        FAILED
    })?;
    let (Some(mut output), Some(errors)) = (child.stdout.take(), child.stderr.take()) else {
        tracing::error!("backup: nabzctl without its outputs");
        return Err(FAILED);
    };
    let nabzctl = Nabzctl {
        child: Some(child),
        errors: Some(tokio::spawn(error_end(errors))),
        permit: Some(permit),
        active: Some(app.activity.begin()),
    };
    let mut buffer = vec![0; PIECE].into_boxed_slice();
    let first = match tokio::time::timeout(SILENCE_LIMIT, piece(&mut output, &mut buffer)).await {
        Ok(Ok(Some(first))) => first,
        Ok(Ok(None)) => return Err(no_archive(nabzctl).await),
        Ok(Err(error)) => {
            tracing::error!("backup: reading nabzctl: {error}");
            return Err(FAILED);
        }
        Err(_) => {
            tracing::error!(
                "backup: nothing from nabzctl in {} s: stopped",
                SILENCE_LIMIT.as_secs()
            );
            return Err(TOO_LONG);
        }
    };
    let sent = first.len() as u64;
    let archive = Archive {
        output,
        nabzctl,
        buffer,
        sent,
        finished: false,
    };
    Ok((first, archive))
}

/// nabzctl closed its output without writing: why, from its exit code
/// (the lock held) and its error output (logged whole).
async fn no_archive(mut nabzctl: Nabzctl) -> Refusal {
    let (status, errors) = nabzctl.wait().await;
    match status {
        Some(status) => tracing::error!("backup: no archive from nabzctl ({status}): {errors}"),
        None => tracing::error!("backup: no archive from nabzctl: {errors}"),
    }
    if status.and_then(|status| status.code()) == Some(EXIT_LOCK_HELD) {
        LOCKED
    } else {
        FAILED
    }
}

impl Archive {
    /// The next piece; `None` once nabzctl ended well; an error cuts the
    /// download.
    async fn next(&mut self) -> Option<io::Result<Bytes>> {
        if self.finished {
            return None;
        }
        let read =
            tokio::time::timeout(SILENCE_LIMIT, piece(&mut self.output, &mut self.buffer)).await;
        match read {
            Ok(Ok(Some(piece))) => {
                self.sent += piece.len() as u64;
                Some(Ok(piece))
            }
            Ok(Ok(None)) => {
                self.finished = true;
                self.end().await.err().map(Err)
            }
            Ok(Err(error)) => {
                self.finished = true;
                tracing::error!("backup: reading nabzctl after {} bytes: {error}", self.sent);
                Some(Err(error))
            }
            Err(_) => {
                self.finished = true;
                tracing::error!(
                    "backup: nothing from nabzctl in {} s after {} bytes: stopped",
                    SILENCE_LIMIT.as_secs(),
                    self.sent
                );
                Some(Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "nabzctl silent",
                )))
            }
        }
    }

    /// The output is closed: the archive is whole only if nabzctl succeeds.
    async fn end(&mut self) -> io::Result<()> {
        match self.nabzctl.wait().await {
            (Some(status), errors) if status.success() => {
                // Its summary: files, size, version of nabz.
                tracing::info!("backup downloaded, {} bytes: {errors}", self.sent);
                Ok(())
            }
            (Some(status), errors) => {
                tracing::error!(
                    "backup: nabzctl failed ({status}) after {} bytes: {errors}",
                    self.sent
                );
                Err(io::Error::other("nabzctl failed"))
            }
            (None, errors) => {
                tracing::error!(
                    "backup: nabzctl does not end after {} bytes: {errors}",
                    self.sent
                );
                Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "nabzctl does not end",
                ))
            }
        }
    }
}

impl Drop for Archive {
    fn drop(&mut self) {
        if !self.finished {
            tracing::warn!(
                "backup: download left after {} bytes: stopping nabzctl",
                self.sent
            );
        }
    }
}

/// The next piece of `output`, read in `buffer`; `None` at its end.
async fn piece(output: &mut ChildStdout, buffer: &mut [u8]) -> io::Result<Option<Bytes>> {
    let length = output.read(buffer).await?;
    Ok((length > 0).then(|| Bytes::copy_from_slice(&buffer[..length])))
}

/// The last [`ERRORS_KEPT`] bytes of an error output, trimmed. Read to its
/// end, also after a failed read (the rest thrown away): a full pipe would
/// block nabzctl.
async fn error_end(mut errors: ChildStderr) -> String {
    let mut kept = Vec::new();
    let mut buffer = [0; 1024];
    loop {
        match errors.read(&mut buffer).await {
            Ok(0) => break,
            Ok(length) => {
                kept.extend_from_slice(&buffer[..length]);
                if kept.len() > 2 * ERRORS_KEPT {
                    kept.drain(..kept.len() - ERRORS_KEPT);
                }
            }
            Err(error) => {
                tracing::warn!("backup: reading the errors of nabzctl: {error}");
                let _ = tokio::io::copy(&mut errors, &mut tokio::io::sink()).await;
                break;
            }
        }
    }
    let start = kept.len().saturating_sub(ERRORS_KEPT);
    String::from_utf8_lossy(&kept[start..]).trim().to_owned()
}

/// The answer that downloads the archive: its first piece, then the rest.
fn answer(first: Bytes, archive: Archive, name: &str) -> Response {
    let rest = futures_util::stream::unfold(archive, |mut archive| async move {
        archive.next().await.map(|piece| (piece, archive))
    });
    let pieces = futures_util::stream::once(async { Ok::<_, io::Error>(first) }).chain(rest);
    (
        StatusCode::OK,
        [
            (CONTENT_TYPE, "application/gzip".to_owned()),
            (
                CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            ),
            (CACHE_CONTROL, "no-store".to_owned()),
            (X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
        ],
        Body::from_stream(pieces),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_text};
    use crate::auth::tests::PASSWORD;
    use axum::extract::Request;
    use axum::http::header::{COOKIE, HOST, ORIGIN};
    use http_body_util::BodyExt;
    use std::path::Path;

    /// The application, nabzctl replaced by `script` (sh): the words of the
    /// command come after `$0`, as sudo would get them. The script first
    /// leaves the file `lance` in the data directory of the test.
    fn with_nabzctl(script: &str) -> anyhow::Result<TestApp> {
        TestApp::new(|settings| {
            let script = format!(
                "[ \"$*\" = '/opt/nabz/bin/nabzctl backup -' ] || exit 9; touch '{}'; {script}",
                settings.data_dir.join("lance").display()
            );
            settings.sudo = vec!["sh".into(), "-c".into(), script, "sudo".into()];
        })
    }

    fn launched(test: &TestApp) -> bool {
        test.directory.path().join("lance").exists()
    }

    async fn ask(test: &TestApp, password: &str) -> anyhow::Result<Response> {
        test.post_form("/system-info/backup", &[("password", password)])
            .await
    }

    /// A refusal: back to the System page (303), its code in the address,
    /// never the password; and that page.
    async fn refusal(test: &TestApp, response: Response) -> anyhow::Result<(String, String)> {
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        let location = response.headers()[axum::http::header::LOCATION].to_str()?;
        let code = location
            .strip_prefix("/system-info/?refus=")
            .and_then(|rest| rest.strip_suffix("#backup"))
            .ok_or_else(|| anyhow::anyhow!("{location}"))?
            .to_owned();
        assert!(!location.contains(PASSWORD) && !location.contains("navets"));
        let page = body_text(test.get(location).await?).await?;
        Ok((code, page))
    }

    /// The rule of `nabweb.sudoers` names the command exactly, and it is the
    /// only one that names nabzctl.
    #[test]
    fn regle_sudo() -> anyhow::Result<()> {
        let rules =
            std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("nabweb.sudoers"))?;
        let rule = format!("nabweb ALL=(root) NOPASSWD: {}", BACKUP.join(" "));
        let naming: Vec<&str> = rules
            .lines()
            .filter(|line| !line.starts_with('#') && line.contains("nabzctl"))
            .collect();
        assert_eq!(naming, [rule.as_str()]);
        Ok(())
    }

    #[tokio::test]
    async fn refused_without_session_token_or_password() -> anyhow::Result<()> {
        let test = with_nabzctl("printf archive")?;
        let form = format!("password={PASSWORD}");
        let anonymous = Request::post("/system-info/backup")
            .header(HOST, "lapin.local")
            .header(ORIGIN, "http://lapin.local")
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(form.clone()))?;
        assert_eq!(
            test.send(anonymous).await?.status(),
            StatusCode::UNAUTHORIZED
        );
        let (cookie, _) = test.login()?;
        let without_token = Request::post("/system-info/backup")
            .header(HOST, "lapin.local")
            .header(ORIGIN, "http://lapin.local")
            .header(COOKIE, &cookie)
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(form))?;
        assert_eq!(
            test.send(without_token).await?.status(),
            StatusCode::FORBIDDEN
        );
        let wrong = ask(&test, "navets-456").await?;
        let (code, page) = refusal(&test, wrong).await?;
        assert_eq!(code, "backup-password");
        // No database: the page is in French, the default locale.
        assert!(
            page.contains(
                "<p class=\"alert bad\" role=\"alert\" data-refusal>Mot de passe incorrect.</p>"
            ),
            "{page}"
        );
        // The form of the dialog, again.
        assert!(
            page.contains("action=\"/system-info/backup#backup\"")
                && page.contains("data-dialog=\"backup-dialog\""),
            "{page}"
        );
        let empty = ask(&test, "").await?;
        assert_eq!(refusal(&test, empty).await?.0, "backup-password");
        let long = "r".repeat(MAXIMUM_PASSWORD_CHARS + 1);
        let long = ask(&test, &long).await?;
        assert_eq!(refusal(&test, long).await?.0, "backup-password");
        let get = test.get("/system-info/backup").await?;
        assert_eq!(get.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert!(!launched(&test), "nabzctl started");
        Ok(())
    }

    /// Enter in the password field submits the form with its first submit
    /// button: Download, never Cancel (a plain button of the dialog).
    #[tokio::test]
    async fn entree_telecharge() -> anyhow::Result<()> {
        let test = with_nabzctl("printf archive")?;
        let page = body_text(test.get("/system-info/").await?).await?;
        let form = page
            .split_once("data-download>")
            .and_then(|(_, rest)| rest.split_once("</form>"))
            .map(|(form, _)| form)
            .ok_or_else(|| anyhow::anyhow!("no form[data-download]: {page}"))?;
        let first_submit = form
            .split("<button")
            .skip(1)
            .find(|button| button.contains("type=\"submit\""))
            .unwrap_or_default();
        assert!(
            first_submit.contains("class=\"btn primary\"") && !first_submit.contains("formmethod"),
            "{form}"
        );
        assert!(
            form.contains("type=\"button\" class=\"btn\" data-close"),
            "{form}"
        );
        assert!(!page.contains("formmethod=\"dialog\""), "{page}");
        Ok(())
    }

    /// A browser that leaves while nabzctl dumps the database (before the
    /// first byte): the handler is dropped with the connection, nabzctl is
    /// stopped at once (not at its first write) and the next backup may
    /// start. Through a real server: `oneshot` cannot close a connection.
    #[tokio::test]
    async fn depart_avant_le_premier_octet() -> anyhow::Result<()> {
        use tokio::io::AsyncWriteExt;
        let directory = tempfile::tempdir()?;
        let pid = directory.path().join("pid");
        let test = with_nabzctl(&format!(
            "echo $$ > '{}'; sleep 2; printf debut; exec sleep 30",
            pid.display()
        ))?;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let routes = crate::app::router(Arc::clone(&test.app));
        let server = tokio::spawn(async move { axum::serve(listener, routes).await });
        let (cookie, token) = test.login()?;
        let form = format!("csrfmiddlewaretoken={token}&password={PASSWORD}");
        let mut browser = tokio::net::TcpStream::connect(address).await?;
        browser
            .write_all(
                format!(
                    "POST /system-info/backup HTTP/1.1\r\nHost: lapin.local\r\n\
                     Origin: http://lapin.local\r\nCookie: {cookie}\r\n\
                     Content-Type: application/x-www-form-urlencoded\r\n\
                     Content-Length: {}\r\n\r\n{form}",
                    form.len()
                )
                .as_bytes(),
            )
            .await?;
        let pid = pid_of(&pid).await?;
        assert!(running(&pid));
        assert_eq!(test.app.backups.available_permits(), 0);
        drop(browser);
        let left = std::time::Instant::now();
        while running(&pid) || test.app.backups.available_permits() == 0 {
            assert!(
                left.elapsed() < Duration::from_millis(1500),
                "nabzctl still running, or the backup still held"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        server.abort();
        Ok(())
    }

    #[tokio::test]
    async fn the_archive_as_nabzctl_writes_it() -> anyhow::Result<()> {
        // More than one piece, the summary on the error output; stdin closed.
        let test = with_nabzctl(
            "read -r line && exit 8; printf debut; head -c 200000 /dev/zero; printf fin; \
             echo '-: 3 files, 196 KiB' >&2",
        )?;
        std::fs::write(&test.app.settings.timezone_file, "Europe/Paris")?;
        let response = ask(&test, PASSWORD).await?;
        assert_eq!(response.status(), StatusCode::OK);
        let headers = response.headers().clone();
        assert_eq!(headers[CONTENT_TYPE], "application/gzip");
        assert_eq!(headers[CACHE_CONTROL], "no-store");
        assert_eq!(headers[X_CONTENT_TYPE_OPTIONS], "nosniff");
        let disposition = headers[CONTENT_DISPOSITION].to_str()?;
        let name = disposition
            .strip_prefix("attachment; filename=\"nabz-sauvegarde-")
            .and_then(|rest| rest.strip_suffix(".tar.gz\""))
            .unwrap_or_default();
        let (day, time) = name.split_once('-').unwrap_or_default();
        assert!(
            day.len() == 8
                && time.len() == 4
                && (day.to_owned() + time).bytes().all(|b| b.is_ascii_digit()),
            "{disposition}"
        );
        let body = response.into_body().collect().await?.to_bytes();
        assert_eq!(body.len(), 5 + 200_000 + 3);
        assert!(body.starts_with(b"debut") && body.ends_with(b"fin"));
        assert!(launched(&test));
        assert!(test.app.activity.idle_for().is_some());
        // Over: the next one may start.
        assert_eq!(ask(&test, PASSWORD).await?.status(), StatusCode::OK);
        Ok(())
    }

    #[tokio::test]
    async fn no_archive_the_page_says_why() -> anyhow::Result<()> {
        let test = with_nabzctl(
            "echo 'Error: not enough space in /var/backups/.nabzctl-x: 12 MiB free' >&2; exit 1",
        )?;
        let failed = ask(&test, PASSWORD).await?;
        let (code, page) = refusal(&test, failed).await?;
        assert_eq!(code, "backup-failed");
        assert!(page.contains("La sauvegarde a échoué."), "{page}");
        assert!(!page.contains("/var/backups"), "{page}");

        // The lock held: told by the exit code of nabzctl, not by its words.
        let test = with_nabzctl("echo 'Error: the lock is held' >&2; exit 75")?;
        let locked = ask(&test, PASSWORD).await?;
        let (code, page) = refusal(&test, locked).await?;
        assert_eq!(code, "backup-locked");
        assert!(
            page.contains("Une mise à jour, une restauration ou une autre sauvegarde est en cours"),
            "{page}"
        );
        let test = with_nabzctl(
            "echo 'Error: an upgrade, a restoration or a backup is running: try again once it is over' >&2; exit 1",
        )?;
        let words = ask(&test, PASSWORD).await?;
        assert_eq!(refusal(&test, words).await?.0, "backup-failed");
        // sudo refused (no rule): as a failure.
        let test = with_nabzctl("echo 'sudo: a password is required' >&2; exit 1")?;
        let sudo = ask(&test, PASSWORD).await?;
        assert_eq!(refusal(&test, sudo).await?.0, "backup-failed");
        Ok(())
    }

    #[tokio::test]
    async fn a_failure_while_sending_cuts_the_download() -> anyhow::Result<()> {
        let test =
            with_nabzctl("printf debut; echo 'Error: reading /opt/nabz/donnees' >&2; exit 1")?;
        let response = ask(&test, PASSWORD).await?;
        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            response.into_body().collect().await.is_err(),
            "a cut archive must not end as a whole one"
        );
        assert!(test.app.activity.idle_for().is_some());
        Ok(())
    }

    /// The pid nabzctl wrote, once it did.
    async fn pid_of(file: &Path) -> anyhow::Result<String> {
        for _ in 0..100 {
            if let Ok(pid) = std::fs::read_to_string(file)
                && !pid.trim().is_empty()
            {
                return Ok(pid.trim().to_owned());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        anyhow::bail!("no pid")
    }

    /// Running: absent, or a zombie waiting to be reaped.
    fn running(pid: &str) -> bool {
        std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
            !stat
                .rsplit(')')
                .next()
                .unwrap_or_default()
                .trim_start()
                .starts_with('Z')
        })
    }

    #[tokio::test]
    async fn one_at_a_time_and_stopped_when_left() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let pid = directory.path().join("pid");
        let test = with_nabzctl(&format!(
            "printf debut; echo $$ > '{}'; exec sleep 30",
            pid.display()
        ))?;
        let first = ask(&test, PASSWORD).await?;
        assert_eq!(first.status(), StatusCode::OK);
        let second = ask(&test, PASSWORD).await?;
        let (code, page) = refusal(&test, second).await?;
        assert_eq!(code, "backup-busy");
        assert!(
            page.contains("Une autre sauvegarde est en cours de téléchargement"),
            "{page}"
        );
        // The browser leaves: nabzctl is stopped, the next backup may start.
        let pid = pid_of(&pid).await?;
        assert!(running(&pid));
        // The download counts as a request in progress: no stop for idleness.
        assert_eq!(test.app.activity.idle_for(), None);
        drop(first);
        let mut stopped = false;
        for _ in 0..100 {
            if !running(&pid) {
                stopped = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(stopped, "nabzctl still running");
        released(&test).await?;
        assert!(test.app.activity.idle_for().is_some());
        Ok(())
    }

    /// The permit of the backup given back (by the task that stops
    /// nabzctl), within 5 s of real time: the clock of tokio may be paused
    /// (its sleeps then end at once).
    async fn released(test: &TestApp) -> anyhow::Result<()> {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            if test.app.backups.available_permits() == 1 {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        anyhow::bail!("the backup is still held")
    }

    /// A nabzctl (through sudo) that ignores SIGTERM: left by the browser,
    /// it is killed after STOP_GRACE; meanwhile the permit stays held and
    /// the server does not count itself idle. (Time paused once the
    /// grace begins: it passes at once.)
    #[tokio::test]
    async fn depart_pendant_la_grace_puis_sigkill() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let pid = directory.path().join("pid");
        // An ignored signal stays ignored across exec.
        let test = with_nabzctl(&format!(
            "trap '' TERM; printf debut; echo $$ > '{}'; exec sleep 30",
            pid.display()
        ))?;
        let response = ask(&test, PASSWORD).await?;
        assert_eq!(response.status(), StatusCode::OK);
        let pid = pid_of(&pid).await?;
        drop(response);
        // SIGTERM ignored: still running, still held, still active.
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(running(&pid));
        assert_eq!(test.app.backups.available_permits(), 0);
        assert_eq!(test.app.activity.idle_for(), None);
        tokio::time::pause();
        released(&test).await?;
        assert!(!running(&pid), "nabzctl not killed");
        assert!(test.app.activity.idle_for().is_some());
        Ok(())
    }

    /// Dropped without a runtime (never in the server): no panic, the
    /// child killed at once (`kill_on_drop`), the permit given back.
    #[test]
    fn drop_nabzctl_hors_runtime() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let pid = directory.path().join("pid");
        let test = with_nabzctl(&format!("echo $$ > '{}'; exec sleep 30", pid.display()))?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let nabzctl = {
            let _inside = runtime.enter();
            Nabzctl {
                child: Some(test.app.privileged.start(&BACKUP)?),
                errors: None,
                permit: Some(Arc::clone(&test.app.backups).try_acquire_owned()?),
                active: None,
            }
        };
        let pid = runtime.block_on(pid_of(&pid))?;
        assert!(running(&pid));
        assert_eq!(test.app.backups.available_permits(), 0);
        drop(nabzctl);
        assert_eq!(test.app.backups.available_permits(), 1);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while running(&pid) {
            assert!(std::time::Instant::now() < deadline, "nabzctl not killed");
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    }

    /// Nothing from nabzctl for SILENCE_LIMIT before its first byte: the
    /// page says so, nabzctl is stopped, the permit given back. (Time paused:
    /// the limit passes at once.)
    #[tokio::test(start_paused = true)]
    async fn silence_avant_le_premier_octet() -> anyhow::Result<()> {
        let test = with_nabzctl("exec sleep 30")?;
        let response = ask(&test, PASSWORD).await?;
        let (code, page) = refusal(&test, response).await?;
        assert_eq!(code, "backup-too-long");
        assert!(
            page.contains("La sauvegarde a pris trop de temps"),
            "{page}"
        );
        released(&test).await?;
        assert!(test.app.activity.idle_for().is_some());
        Ok(())
    }

    /// Silence in the middle: the body is cut, the permit given back. (Time
    /// paused once the first piece is read: before, the limit could pass
    /// before nabzctl starts.)
    #[tokio::test]
    async fn silence_au_milieu() -> anyhow::Result<()> {
        let test = with_nabzctl("printf debut; exec sleep 30")?;
        let response = ask(&test, PASSWORD).await?;
        assert_eq!(response.status(), StatusCode::OK);
        tokio::time::pause();
        assert!(response.into_body().collect().await.is_err());
        released(&test).await?;
        assert!(test.app.activity.idle_for().is_some());
        Ok(())
    }

    /// The name of the file: the date and time of the rabbit (its zone,
    /// far from the one of the test machine), to the minute.
    #[tokio::test]
    async fn nom_a_l_heure_du_lapin() -> anyhow::Result<()> {
        let test = with_nabzctl("printf archive")?;
        std::fs::write(&test.app.settings.timezone_file, "Pacific/Kiritimati\n")?;
        let zone = jiff::tz::TimeZone::get("Pacific/Kiritimati")?;
        let at = || {
            jiff::Timestamp::now()
                .to_zoned(zone.clone())
                .strftime("%Y%m%d-%H%M")
                .to_string()
        };
        let before = at();
        let response = ask(&test, PASSWORD).await?;
        let after = at();
        let disposition = response.headers()[CONTENT_DISPOSITION].to_str()?.to_owned();
        assert!(
            [before, after].iter().any(|time| disposition
                == format!("attachment; filename=\"nabz-sauvegarde-{time}.tar.gz\"")),
            "{disposition}"
        );
        body_text(response).await?;
        Ok(())
    }
}
