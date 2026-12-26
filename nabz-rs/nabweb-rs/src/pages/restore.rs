//! The restoration of a backup from the System page (new in nabz 1.9.3),
//! without SSH: `POST /system-info/restore`, the archive as the body (sent
//! by nabz.js, the CSRF token in its header), then
//! `GET /system-info/restore/now` until it is over.
//!
//! - The archive is written as it comes, never whole in memory, to
//!   [`Settings::restore_upload`] (`/var/lib/nabz/restauration`, a folder of
//!   nabweb alone; the file 0600), first under a name of its own
//!   ([`partial`]) renamed once complete: the service never takes half an
//!   archive. At most [`MAX_UPLOAD`] bytes (nginx lets 200 MiB through on
//!   this path only), its length given first (`Content-Length`), and room
//!   for it and for the copy of root ([`ROOM_KEPT`] besides); nabzctl
//!   checks the room of the database and of the folders itself.
//! - Then `nabweb-restore.service` is started through sudo (fixed words):
//!   as root, it copies the archive into a file of root alone, runs
//!   `nabzctl restore --yes` on it, removes both files, writes its log to
//!   [`Settings::restore_log`], and restarts the rabbit if it succeeded.
//!   nabzctl checks the whole archive before changing anything, and puts
//!   everything back if it fails after.
//! - The interface stops during the restoration (nabzctl stops the
//!   services), and a backup of another card brings another key of the
//!   sessions: nabz.js keeps asking, and takes the end of the session as
//!   the end of the restoration (a failed one changes nothing, the key
//!   included).
//! - Exit code 75 of nabzctl ([`EXIT_LOCK_HELD`], passed on by the
//!   service): an upgrade, a restore or a backup held the lock.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::http::header::CONTENT_LENGTH;
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use serde_json::json;
use tokio::io::AsyncWriteExt;

use crate::app::{App, json_error, page_lang};
use crate::commands::{EXIT_LOCK_HELD, error_tail, output_of};
use crate::pages::upgrade::{LAST_START, read_log, show_value};

/// The unit started by the page, and its rule in `nabweb.sudoers`.
const UNIT: &str = "nabweb-restore.service";
pub const START: [&str; 4] = ["/bin/systemctl", "start", "--no-block", UNIT];
const SYSTEMCTL: &str = "/bin/systemctl";
const COMMAND_WAIT: Duration = Duration::from_secs(30);
/// The largest archive taken (as `client_max_body_size` of nginx-site.conf).
pub const MAX_UPLOAD: u64 = 200 << 20;
/// Room left free on the disk besides the archive and its copy.
const ROOM_KEPT: u64 = 64 << 20;

const TOO_LARGE: &str = "This file is too large to be a backup of the rabbit (200 MB at most).";
const NO_LENGTH: &str = "The browser did not give the size of the file: try another browser.";
const NO_ROOM: &str = "Not enough room on the memory card of the rabbit for this backup.";
const CUT: &str = "The sending of the file was cut: try again.";
const BUSY: &str = "A restore is already in progress.";
const BACKUP_RUNNING: &str = "A backup is being downloaded: try again once it is over.";
const INSTALLING: &str = "A restore is possible once the rabbit has finished its installation.";
/// Said when nabzctl found the lock held.
pub const LOCKED: &str = "An upgrade is in progress: try again in a few minutes.";
const FAILED: &str = "The restore failed: nothing was changed.";
pub const DONE: &str = "Restored: the rabbit restarts.";

/// Where `nabweb-restore.service` is (pure: tested without systemd).
#[derive(Debug, PartialEq, Eq)]
enum RestoreState {
    /// Started by the page, not yet run by systemd: what it says is still
    /// about the previous run.
    Queued,
    Running,
    Done,
    Locked,
    Failed,
}

/// `queued`: the [`LAST_START`] read when the page started the unit,
/// while recent (`upgrade::StartMark`).
fn restore_state(show: &str, queued: Option<&str>) -> RestoreState {
    let value = |key: &str| show_value(show, key);
    match (value("ActiveState"), value("Result")) {
        ("activating" | "active" | "deactivating" | "reloading", _) => RestoreState::Running,
        _ if queued.is_some_and(|before| before == value(LAST_START)) => RestoreState::Queued,
        _ if value("ExecMainStatus").parse() == Ok(EXIT_LOCK_HELD) => RestoreState::Locked,
        // Nothing said: no systemd (tests), or the rabbit restarted since.
        (_, "" | "success") => RestoreState::Done,
        _ => RestoreState::Failed,
    }
}

async fn show() -> String {
    output_of(
        &[
            SYSTEMCTL,
            "show",
            "--property=ActiveState",
            "--property=Result",
            "--property=ExecMainStatus",
            &format!("--property={LAST_START}"),
            UNIT,
        ],
        COMMAND_WAIT,
    )
    .await
}

async fn state(app: &App) -> RestoreState {
    let queued = app.restore_start.queued();
    restore_state(&show().await, queued.as_deref())
}

/// A restore is being received, or started and not over: the hand-over
/// refuses then (`system::hand_over`).
pub(crate) async fn running(app: &App) -> bool {
    app.restores.try_lock().is_err()
        || matches!(
            state(app).await,
            RestoreState::Running | RestoreState::Queued
        )
}

/// Is there room for an archive of `length` bytes and its copy?
fn enough_room(free: u64, length: u64) -> bool {
    length
        .checked_mul(2)
        .and_then(|both| both.checked_add(ROOM_KEPT))
        .is_some_and(|needed| needed <= free)
}

/// Free bytes of the disk of `folder`, for an ordinary user.
fn free_space(folder: &Path) -> std::io::Result<u64> {
    let stat = rustix::fs::statvfs(folder)?;
    Ok(stat.f_bavail.saturating_mul(stat.f_frsize))
}

/// The archive being received, renamed once complete.
fn partial(upload: &Path) -> PathBuf {
    let mut name = upload.as_os_str().to_owned();
    name.push(".partiel");
    PathBuf::from(name)
}

/// POST `/system-info/restore`: the archive received, then the service
/// started; `{"status": "ok"}`, or an error with its message.
pub async fn upload(State(app): State<Arc<App>>, request: Request) -> Response {
    let lang = page_lang(&app).await;
    let refuse = |status: StatusCode, msgid: &str| json_error(status, lang.t(msgid));
    if app.installing() {
        return refuse(StatusCode::CONFLICT, INSTALLING);
    }
    if app.backups.available_permits() == 0 {
        return refuse(StatusCode::CONFLICT, BACKUP_RUNNING);
    }
    let Ok(_receiving) = app.restores.try_lock() else {
        return refuse(StatusCode::CONFLICT, BUSY);
    };
    let before = show().await;
    if matches!(
        restore_state(&before, app.restore_start.queued().as_deref()),
        RestoreState::Running | RestoreState::Queued
    ) {
        return refuse(StatusCode::CONFLICT, BUSY);
    }
    let length = request
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|length| length.to_str().ok()?.parse::<u64>().ok());
    let Some(length) = length else {
        return refuse(StatusCode::LENGTH_REQUIRED, NO_LENGTH);
    };
    if length == 0 || length > MAX_UPLOAD {
        return refuse(StatusCode::PAYLOAD_TOO_LARGE, TOO_LARGE);
    }
    let upload = &app.settings.restore_upload;
    let folder = upload.parent().unwrap_or(Path::new("/"));
    match free_space(folder) {
        Ok(free) if enough_room(free, length) => {}
        Ok(_) => return refuse(StatusCode::INSUFFICIENT_STORAGE, NO_ROOM),
        Err(error) => {
            tracing::error!("restore: free space of {}: {error}", folder.display());
            return refuse(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    }
    if let Err(error) = receive(request.into_body(), upload, length).await {
        tracing::warn!("restore: archive not received: {error:#}");
        let _ = tokio::fs::remove_file(partial(upload)).await;
        return refuse(StatusCode::BAD_REQUEST, CUT);
    }
    match app.privileged.output(&START, None, COMMAND_WAIT).await {
        Ok(output) if output.status.success() => {
            app.restore_start.set(&before);
            axum::Json(json!({"status": "ok"})).into_response()
        }
        failed => {
            let message = match failed {
                Ok(output) => error_tail(&output.stderr),
                Err(error) => format!("{error:#}"),
            };
            tracing::error!("restore: {UNIT} not started: {message}");
            let _ = tokio::fs::remove_file(upload).await;
            refuse(StatusCode::INTERNAL_SERVER_ERROR, FAILED)
        }
    }
}

/// Writes `body`, exactly `length` bytes, to `upload` (through
/// [`partial`]), synced; a longer or shorter body is refused.
async fn receive(body: Body, upload: &Path, length: u64) -> anyhow::Result<()> {
    let partial = partial(upload);
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .open(&partial)
        .await?;
    let mut received = 0u64;
    let mut stream = body.into_data_stream();
    while let Some(piece) = stream.next().await {
        let piece = piece?;
        received += piece.len() as u64;
        anyhow::ensure!(received <= length, "more than the {length} bytes announced");
        file.write_all(&piece).await?;
    }
    anyhow::ensure!(received == length, "{received} bytes of {length}");
    file.sync_all().await?;
    drop(file);
    tokio::fs::rename(&partial, upload).await?;
    Ok(())
}

/// GET `/system-info/restore/now`: in progress, done, or failed with the
/// last line of the log of the service (what nabzctl said).
pub async fn progress(State(app): State<Arc<App>>) -> Response {
    let lang = page_lang(&app).await;
    let body = match state(&app).await {
        RestoreState::Queued => json!({"status": "starting"}),
        RestoreState::Running => json!({"status": "ok"}),
        RestoreState::Done => json!({"status": "done", "message": lang.t(DONE)}),
        RestoreState::Locked => json!({"status": "error", "message": lang.t(LOCKED)}),
        RestoreState::Failed => {
            let log = read_log(&app.settings.restore_log).await;
            let last = log.lines().last().unwrap_or_default().trim();
            json!({"status": "error", "message": format!("{} {last}", lang.t(FAILED)).trim_end()})
        }
    };
    axum::Json(body).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_json};
    use axum::http::header::{CONTENT_TYPE, COOKIE, ORIGIN};

    #[test]
    fn etats_de_la_restauration() {
        let show = |active: &str, result: &str, status: &str| {
            format!(
                "ActiveState={active}\nResult={result}\nExecMainStatus={status}\n{LAST_START}=42\n"
            )
        };
        let state = |text: &str| restore_state(text, None);
        assert_eq!(
            state(&show("activating", "success", "0")),
            RestoreState::Running
        );
        assert_eq!(
            restore_state(&show("inactive", "success", "0"), Some("42")),
            RestoreState::Queued
        );
        assert_eq!(
            restore_state(&show("activating", "success", "0"), Some("42")),
            RestoreState::Running
        );
        assert_eq!(
            state(&show("failed", "exit-code", "75")),
            RestoreState::Locked
        );
        assert_eq!(
            state(&show("failed", "exit-code", "1")),
            RestoreState::Failed
        );
        assert_eq!(state(&show("inactive", "success", "0")), RestoreState::Done);
        assert_eq!(state(""), RestoreState::Done);
        for msgid in [
            TOO_LARGE,
            NO_LENGTH,
            NO_ROOM,
            CUT,
            BUSY,
            BACKUP_RUNNING,
            INSTALLING,
            LOCKED,
            FAILED,
            DONE,
        ] {
            assert!(crate::i18n::has_french(msgid), "{msgid}");
        }
    }

    #[test]
    fn place_pour_l_archive_et_sa_copie() {
        let mib = 1 << 20;
        assert!(enough_room(2 * 10 * mib + ROOM_KEPT, 10 * mib));
        assert!(!enough_room(2 * 10 * mib + ROOM_KEPT - 1, 10 * mib));
        assert!(!enough_room(u64::MAX, u64::MAX));
    }

    fn sending(app: &TestApp, body: Vec<u8>, length: Option<&str>) -> anyhow::Result<Request> {
        let (cookie, token) = app.login()?;
        let mut request = Request::post("/system-info/restore")
            .header(ORIGIN, "http://lapin.local")
            .header(COOKIE, cookie)
            .header("x-csrftoken", token)
            .header(CONTENT_TYPE, "application/gzip");
        if let Some(length) = length {
            request = request.header(CONTENT_LENGTH, length);
        }
        Ok(request.body(Body::from(body))?)
    }

    /// The archive written whole, 0600, then the service asked (sudo of the
    /// tests absent: refused, the archive removed); refusals before
    /// anything is written; never a partial file left.
    #[tokio::test]
    async fn envoi_de_l_archive() -> anyhow::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let app = TestApp::new(|settings| {
            settings.restore_upload = settings.data_dir.join("envoi.tar.gz");
        })?;
        let upload = app.directory.path().join("envoi.tar.gz");
        // Too large, without length, or empty: refused, nothing written.
        let too_large = (MAX_UPLOAD + 1).to_string();
        for (length, status) in [
            (Some(too_large.as_str()), StatusCode::PAYLOAD_TOO_LARGE),
            (None, StatusCode::LENGTH_REQUIRED),
            (Some("0"), StatusCode::PAYLOAD_TOO_LARGE),
        ] {
            let response = app.send(sending(&app, Vec::new(), length)?).await?;
            assert_eq!(response.status(), status);
            assert!(!upload.exists() && !partial(&upload).exists());
        }
        // Shorter than announced: cut, nothing left.
        let response = app
            .send(sending(&app, b"abc".to_vec(), Some("10"))?)
            .await?;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(!upload.exists() && !partial(&upload).exists());
        // Without the CSRF token: refused by the server.
        let (cookie, _) = app.login()?;
        let forged = Request::post("/system-info/restore")
            .header(ORIGIN, "http://lapin.local")
            .header(COOKIE, cookie)
            .header(CONTENT_LENGTH, "3")
            .body(Body::from("abc"))?;
        assert_eq!(app.send(forged).await?.status(), StatusCode::FORBIDDEN);
        // Received whole: written 0600, then the service could not start
        // (no sudo in the tests): said, and the archive removed.
        let response = app.send(sending(&app, b"abc".to_vec(), Some("3"))?).await?;
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let answer = body_json(response).await?;
        let french = crate::i18n::Lang::of_locale(crate::i18n::DEFAULT_LOCALE);
        assert_eq!(answer["message"], french.t(FAILED));
        assert!(!upload.exists() && !partial(&upload).exists());
        // What the service finds: the whole archive, 0600.
        receive(Body::from("abc"), &upload, 3).await?;
        assert_eq!(std::fs::read(&upload)?, b"abc");
        assert_eq!(
            std::fs::metadata(&upload)?.permissions().mode() & 0o777,
            0o600
        );
        Ok(())
    }
}
