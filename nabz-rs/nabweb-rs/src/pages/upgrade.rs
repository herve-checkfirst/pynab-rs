//! Upgrade page: the version installed (`/opt/nabz/VERSION`), the last one
//! published (`nabz-upgrade verifier`, which reads the releases), and the
//! log of the last upgrade. The upgrade itself is `nabz-upgrade
//! installer`, run as root by `nabweb-upgrade.service` (started through
//! sudo, it survives the restart of the interface); its log
//! (`/var/lib/nabz/nabz-upgrade.log`; up to 0.1.1 `/var/log/nabz-upgrade.log`,
//! read if more recent and not empty) ends with the step in progress.
//!
//! No git repository on the rabbit any more: Django's page (`GitInfo`,
//! commits of each repository) is replaced.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use askama::Template;
use axum::Extension;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::app::{App, AppError, Page, html, json_error};
use crate::auth::Session;
use crate::commands::{error_tail, output_of};
use crate::dates::timesince;
use crate::i18n::Html;

const UNIT: &str = "nabweb-upgrade.service";
const SYSTEMCTL: &str = "/bin/systemctl";
const COMMAND_WAIT: Duration = Duration::from_secs(90);
/// The answer is kept a day, an error ten minutes.
const KEEP_OK: Duration = Duration::from_secs(86_400);
const KEEP_ERROR: Duration = Duration::from_secs(600);
/// Lines of the log shown on the page.
const LOG_LINES: usize = 40;

/// What `nabz-upgrade verifier` said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Release {
    /// The last version published, and whether it is newer.
    Known { latest: String, newer: bool },
    /// The releases could not be read: the message of nabz-upgrade, or
    /// None if it said nothing (the page shows a translated message).
    Unknown(Option<String>),
}

impl Release {
    /// Whether a newer version is published (the upgrade button).
    pub fn newer(&self) -> bool {
        matches!(self, Release::Known { newer: true, .. })
    }
}

/// `nabz-upgrade verifier` output: `disponible=X` and `etat=nouvelle` or
/// `etat=a-jour` lines (pure: tested without the tool).
pub fn parse_check(success: bool, stdout: &str, stderr: &str) -> Release {
    let value = |key: &str| {
        stdout
            .lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
            .map(str::trim)
    };
    match (success, value("disponible"), value("etat")) {
        (true, Some(latest), Some(state)) if !latest.is_empty() => Release::Known {
            latest: latest.to_owned(),
            newer: state == "nouvelle",
        },
        _ => {
            let message = stderr.trim();
            Release::Unknown((!message.is_empty()).then(|| message.to_owned()))
        }
    }
}

/// An answer of `nabz-upgrade verifier`, and when it was given.
#[derive(Debug, Clone)]
struct Checked {
    release: Release,
    at: Instant,
}

impl Checked {
    /// Still valid: a day for a version, ten minutes for an error.
    fn fresh(&self) -> bool {
        let keep = match self.release {
            Release::Known { .. } => KEEP_OK,
            Release::Unknown(_) => KEEP_ERROR,
        };
        self.at.elapsed() < keep
    }
}

/// The last answer of `nabz-upgrade verifier`. The lock is held while the
/// tool runs: concurrent pages wait for the same answer instead of running
/// it again.
#[derive(Default)]
pub struct ReleaseCache(tokio::sync::Mutex<Option<Checked>>);

/// The last release, and how long ago it was asked: from the cache, unless
/// `force` (then asked again, unless an answer came while waiting).
async fn release(app: &App, force: bool) -> (Release, Duration) {
    let asked = Instant::now();
    let mut cache = app.releases.0.lock().await;
    if let Some(checked) = cache.as_ref()
        && (checked.at >= asked || (!force && checked.fresh()))
    {
        return (checked.release.clone(), checked.at.elapsed());
    }
    let tool = app.settings.upgrade_tool.to_string_lossy().into_owned();
    let release = match crate::commands::spawn(&[&tool, "verifier"], None, COMMAND_WAIT).await {
        Ok(output) => parse_check(
            output.status.success(),
            &String::from_utf8_lossy(&output.stdout),
            &String::from_utf8_lossy(&output.stderr),
        ),
        Err(error) => Release::Unknown(Some(format!("{error:#}"))),
    };
    *cache = Some(Checked {
        release: release.clone(),
        at: Instant::now(),
    });
    (release, Duration::ZERO)
}

/// The version installed (`VERSION` of the installation), empty if unknown.
async fn installed(file: &Path) -> String {
    tokio::fs::read_to_string(file)
        .await
        .map(|text| text.trim().to_owned())
        .unwrap_or_default()
}

/// The last lines of a log.
fn tail(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

#[derive(Template)]
#[template(path = "upgrade.html")]
struct Upgrade {
    page: Page,
    installed: String,
    release: Release,
    last_check: Html,
    log: String,
}

pub async fn page(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let page = app.page(&locale, &session, "/upgrade/");
    let lang = page.lang;
    let (release, age) = release(&app, false).await;
    let since = timesince(lang, i64::try_from(age.as_secs()).unwrap_or(i64::MAX));
    let log = tail(&upgrade_log(app.as_ref()).await, LOG_LINES);
    let upgrade = Upgrade {
        installed: installed(&app.settings.version_file).await,
        release,
        last_check: lang.blocktrans(
            "%(last_check_since)s ago",
            [("last_check_since", since.as_str())],
        ),
        log,
        page,
    };
    html(&upgrade, &locale)
}

/// GET `/upgrade/status`: the badge of every page (`base.html`). Without
/// `message`, the badge shows its own translated message.
pub async fn status(State(app): State<Arc<App>>) -> Response {
    let (release, _) = release(&app, false).await;
    let body = match release {
        Release::Known { latest, newer } => json!({
            "status": "ok",
            "installed": installed(&app.settings.version_file).await,
            "latest": latest,
            "newer": newer,
        }),
        Release::Unknown(message) => json!({"status": "error", "message": message}),
    };
    axum::Json(body).into_response()
}

/// POST `/upgrade/checknow`: asks again.
pub async fn check_now(State(app): State<Arc<App>>) -> Response {
    release(&app, true).await;
    axum::Json(json!({"status": "ok"})).into_response()
}

/// Where `nabweb-upgrade.service` is, from `systemctl show -p ActiveState
/// -p Result` and the last line of the log (pure: tested without systemd).
#[derive(Debug, PartialEq, Eq)]
enum UpgradeState {
    Running,
    Done,
    /// The last run failed: `Result` is not `success`, or the log ends with
    /// the failure line of nabz-upgrade.
    Failed,
}

/// How nabz-upgrade starts the last line of its log when it fails
/// (« Échec à l'étape n : … »).
const FAILURE_LINE: &str = "Échec";

fn upgrade_state(show: &str, last_log_line: &str) -> UpgradeState {
    let value = |key: &str| {
        show.lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
            .map(str::trim)
            .unwrap_or_default()
    };
    match (value("ActiveState"), value("Result")) {
        ("activating" | "active" | "deactivating" | "reloading", _) => UpgradeState::Running,
        _ if last_log_line.starts_with(FAILURE_LINE) => UpgradeState::Failed,
        // Nothing said (no systemd: tests) is not a failure.
        (_, "" | "success") => UpgradeState::Done,
        _ => UpgradeState::Failed,
    }
}

async fn state(app: &App) -> UpgradeState {
    let show = output_of(
        &[
            SYSTEMCTL,
            "show",
            "--property=ActiveState",
            "--property=Result",
            UNIT,
        ],
        COMMAND_WAIT,
    )
    .await;
    upgrade_state(&show, &last_log_line(app).await)
}

/// The last line of the log of the upgrade: its step, or how it ended.
async fn last_log_line(app: &App) -> String {
    let log = upgrade_log(app).await;
    log.lines().last().unwrap_or_default().trim().to_owned()
}

/// The end of an upgrade log (its last LOG_BYTES): enough for the page.
const LOG_BYTES: u64 = 32 * 1024;

/// The end of the log at `path`, without the NUL bytes of a log emptied
/// while written (RAMlog of DietPi); empty if absent or blank.
async fn read_log(path: &Path) -> String {
    use tokio::io::{AsyncReadExt, AsyncSeekExt};
    let read = async {
        let mut file = tokio::fs::File::open(path).await?;
        let length = file.metadata().await?.len();
        file.seek(std::io::SeekFrom::Start(length.saturating_sub(LOG_BYTES)))
            .await?;
        let mut bytes = Vec::new();
        file.take(LOG_BYTES).read_to_end(&mut bytes).await?;
        Ok::<_, std::io::Error>(bytes)
    };
    let text = read
        .await
        .map(|bytes| String::from_utf8_lossy(&bytes).replace('\0', ""))
        .unwrap_or_default();
    if text.trim().is_empty() {
        String::new()
    } else {
        text
    }
}

/// The log of the last upgrade: the more recent of its two places (an
/// upgrade from 0.1.1 runs the old script, which writes the old one), but
/// never a blank one: the RAMlog of DietPi empties /var/log every hour,
/// which makes the old log the more recent one. To remove once no rabbit
/// upgrades from 0.1.1 any more.
async fn upgrade_log(app: &App) -> String {
    let settings = &app.settings;
    let modified = |path: &Path| {
        let path = path.to_owned();
        async move {
            tokio::fs::metadata(path)
                .await
                .and_then(|metadata| metadata.modified())
                .ok()
        }
    };
    let (old, new) = (
        read_log(&settings.old_upgrade_log).await,
        read_log(&settings.upgrade_log).await,
    );
    let old_is_newer =
        modified(&settings.old_upgrade_log).await > modified(&settings.upgrade_log).await;
    if !old.is_empty() && (old_is_newer || new.is_empty()) {
        old
    } else {
        new
    }
}

/// GET `/upgrade/now`: the step of the upgrade in progress (the last line
/// of its log), done, or failed (with the last line of its log, which
/// nabz-upgrade ends with the failure). It reads the log and asks systemd,
/// never the database: during an upgrade, the new nabweb-rs may answer it
/// before `nabweb-rs migrate` has run (installer-paquet.sh starts
/// nabweb.socket again as it exits), and serving never changes the schema
/// (only `nabweb-rs migrate` does).
pub async fn progress(State(app): State<Arc<App>>) -> Response {
    let body = match state(&app).await {
        UpgradeState::Running => json!({"status": "ok", "message": last_log_line(&app).await}),
        UpgradeState::Done => json!({"status": "done"}),
        UpgradeState::Failed => json!({"status": "error", "message": last_log_line(&app).await}),
    };
    axum::Json(body).into_response()
}

/// POST `/upgrade/now`: starts the upgrade; the next check asks again.
pub async fn start(State(app): State<Arc<App>>) -> Response {
    if state(&app).await == UpgradeState::Running {
        return axum::Json(json!({"status": "ok"})).into_response();
    }
    *app.releases.0.lock().await = None;
    let command = [SYSTEMCTL, "start", "--no-block", UNIT];
    let message = match app.privileged.output(&command, None, COMMAND_WAIT).await {
        Ok(output) if output.status.success() => {
            return axum::Json(json!({"status": "ok"})).into_response();
        }
        Ok(output) => error_tail(&output.stderr),
        Err(error) => format!("{error:#}"),
    };
    json_error(StatusCode::INTERNAL_SERVER_ERROR, &message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_json};
    use axum::body::Body;

    fn known(latest: &str, newer: bool) -> Release {
        Release::Known {
            latest: latest.to_owned(),
            newer,
        }
    }

    #[test]
    fn reponse_de_verifier() {
        assert_eq!(
            parse_check(
                true,
                "installee=0.1.0\ndisponible=0.2.0\netat=nouvelle\n",
                ""
            ),
            known("0.2.0", true)
        );
        assert_eq!(
            parse_check(true, "installee=0.2.0\ndisponible=0.2.0\netat=a-jour\n", ""),
            known("0.2.0", false)
        );
        assert_eq!(
            parse_check(
                false,
                "installee=0.2.0\n",
                "API des versions injoignable : x\n"
            ),
            Release::Unknown(Some("API des versions injoignable : x".to_owned()))
        );
        assert_eq!(parse_check(false, "", " \n"), Release::Unknown(None));
        assert!(matches!(
            parse_check(true, "disponible=\netat=a-jour", ""),
            Release::Unknown(_)
        ));
    }

    #[test]
    fn etat_de_la_mise_a_jour() {
        let state = |show: &str| upgrade_state(show, "Fin - 7/7");
        assert_eq!(
            state("ActiveState=active\nResult=success\n"),
            UpgradeState::Running
        );
        assert_eq!(
            state("Result=success\nActiveState=activating\n"),
            UpgradeState::Running
        );
        assert_eq!(
            state("ActiveState=inactive\nResult=success\n"),
            UpgradeState::Done
        );
        assert_eq!(
            state("ActiveState=failed\nResult=exit-code\n"),
            UpgradeState::Failed
        );
        assert_eq!(
            state("ActiveState=inactive\nResult=timeout\n"),
            UpgradeState::Failed
        );
        assert_eq!(state(""), UpgradeState::Done, "no systemd");
        // The failure line of nabz-upgrade, whatever systemd says.
        let failure = "Échec à l'étape 5 : installation";
        assert_eq!(upgrade_state("", failure), UpgradeState::Failed);
        assert_eq!(
            upgrade_state("ActiveState=inactive\nResult=success\n", failure),
            UpgradeState::Failed
        );
        assert_eq!(
            upgrade_state("ActiveState=active\nResult=success\n", failure),
            UpgradeState::Running,
            "a new run"
        );
    }

    #[test]
    fn nouvelle_version() {
        assert!(known("0.2.0", true).newer());
        assert!(!known("0.2.0", false).newer());
        assert!(!Release::Unknown(None).newer());
    }

    #[test]
    fn fin_du_journal() {
        assert_eq!(tail("a\nb\nc\n", 2), "b\nc");
        assert_eq!(tail("a", 5), "a");
        assert_eq!(tail("", 5), "");
    }

    /// A fake nabz-upgrade, a VERSION and a log.
    fn tools(directory: &Path, verifier: &str) -> anyhow::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let tool = directory.join("nabz-upgrade");
        std::fs::write(&tool, format!("#!/bin/sh\n{verifier}\n"))?;
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755))?;
        std::fs::write(directory.join("VERSION"), "0.1.0\n")?;
        std::fs::write(
            directory.join("upgrade.log"),
            "Mise à jour\nTéléchargement de la version 0.2.0 - 2/7\n",
        )?;
        let sudo = directory.join("fake-sudo");
        std::fs::write(
            &sudo,
            "#!/bin/sh\necho \"sudo: a password is required\" >&2\nexit 1\n",
        )?;
        std::fs::set_permissions(&sudo, std::fs::Permissions::from_mode(0o755))?;
        Ok(())
    }

    fn adjust(directory: &Path) -> impl FnOnce(&mut crate::settings::Settings) {
        let directory = directory.to_owned();
        move |settings| {
            settings.upgrade_tool = directory.join("nabz-upgrade");
            settings.version_file = directory.join("VERSION");
            settings.upgrade_log = directory.join("upgrade.log");
            settings.old_upgrade_log = directory.join("old-upgrade.log");
            settings.sudo = vec![directory.join("fake-sudo").to_string_lossy().into_owned()];
        }
    }

    /// The log is read where the last upgrade wrote it: the old place
    /// (scripts up to 0.1.1) when it is the more recent; the NUL bytes of a
    /// log emptied while written (RAMlog of DietPi) are left out.
    #[tokio::test]
    async fn journal_le_plus_recent() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let test = TestApp::new(adjust(directory.path()))?;
        assert_eq!(upgrade_log(&test.app).await, "");
        std::fs::write(directory.path().join("upgrade.log"), "nouveau - 7/7\n")?;
        assert_eq!(last_log_line(&test.app).await, "nouveau - 7/7");
        let old = directory.path().join("old-upgrade.log");
        std::fs::write(&old, "\0\0\0Version 0.1.2 installée - 7/7\n")?;
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
        std::fs::File::options()
            .write(true)
            .open(&old)?
            .set_modified(later)?;
        assert_eq!(
            last_log_line(&test.app).await,
            "Version 0.1.2 installée - 7/7"
        );
        // Emptied by the RAMlog an hour later (more recent, blank): the new
        // one is read, its failure kept.
        std::fs::write(
            directory.path().join("upgrade.log"),
            "Échec à l'étape 3 : signature\n",
        )?;
        std::fs::write(&old, "\0\0\0\n")?;
        std::fs::File::options()
            .write(true)
            .open(&old)?
            .set_modified(later)?;
        assert_eq!(
            last_log_line(&test.app).await,
            "Échec à l'étape 3 : signature"
        );
        // A long log: its end only.
        let long = format!("{}\nDernière - 7/7\n", "x".repeat(100_000));
        std::fs::write(directory.path().join("upgrade.log"), long)?;
        std::fs::remove_file(&old)?;
        assert_eq!(last_log_line(&test.app).await, "Dernière - 7/7");
        Ok(())
    }

    #[tokio::test]
    async fn etat_et_lancement() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        tools(
            directory.path(),
            "echo installee=0.1.0; echo disponible=0.2.0; echo etat=nouvelle",
        )?;
        let test = TestApp::new(adjust(directory.path()))?;
        let status = body_json(test.get("/upgrade/status").await?).await?;
        assert_eq!(
            status,
            json!({"status": "ok", "installed": "0.1.0", "latest": "0.2.0", "newer": true})
        );
        // Kept: a tool that would now fail is not asked again.
        tools(directory.path(), "exit 1")?;
        let status = body_json(test.get("/upgrade/status").await?).await?;
        assert_eq!(status["latest"], "0.2.0");
        let check = test
            .send(
                test.request("POST", "/upgrade/checknow")?
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(body_json(check).await?, json!({"status": "ok"}));
        let status = body_json(test.get("/upgrade/status").await?).await?;
        assert_eq!(status["status"], "error", "{status}");

        let done = body_json(test.get("/upgrade/now").await?).await?;
        assert_eq!(done, json!({"status": "done"}));
        let log = directory.path().join("upgrade.log");
        std::fs::write(&log, "Mise à jour\nÉchec à l'étape 5 : installation\n")?;
        let failed = body_json(test.get("/upgrade/now").await?).await?;
        assert_eq!(
            failed,
            json!({"status": "error", "message": "Échec à l'étape 5 : installation"})
        );
        std::fs::write(&log, "Mise à jour\n")?;
        let start = test
            .send(test.request("POST", "/upgrade/now")?.body(Body::empty())?)
            .await?;
        assert_eq!(start.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(
            body_json(start).await?,
            json!({"status": "error", "message": "sudo: a password is required"})
        );
        Ok(())
    }

    #[tokio::test]
    async fn une_seule_verification_a_la_fois() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let count = directory.path().join("count");
        tools(
            directory.path(),
            &format!(
                "echo x >> '{}'; sleep 1; echo disponible=0.2.0; echo etat=nouvelle",
                count.display()
            ),
        )?;
        let test = TestApp::new(adjust(directory.path()))?;
        let (first, second) =
            tokio::join!(test.get("/upgrade/status"), test.get("/upgrade/status"));
        assert_eq!(body_json(first?).await?["latest"], "0.2.0");
        assert_eq!(body_json(second?).await?["latest"], "0.2.0");
        assert_eq!(std::fs::read_to_string(&count)?.lines().count(), 1);
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn page_versions_et_journal() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        tools(
            directory.path(),
            "echo installee=0.1.0; echo disponible=0.2.0; echo etat=nouvelle",
        )?;
        let test = TestApp::with_database(adjust(directory.path())).await?;
        let page = test.get("/upgrade/").await?;
        assert_eq!(page.status(), StatusCode::OK);
        let body = crate::app::tests::body_text(page).await?;
        assert!(body.contains("0.1.0"), "{body}");
        assert!(body.contains("0.2.0"), "{body}");
        assert!(
            body.contains("Téléchargement de la version 0.2.0 - 2/7"),
            "{body}"
        );
        assert!(!body.contains("upgrade-button disabled"), "{body}");
        Ok(())
    }
}
