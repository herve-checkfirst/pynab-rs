//! The upgrade, a section of the System page: the version installed (`/opt/nabz/VERSION`), the last one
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

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::app::{App, json_error, page_lang};
use crate::commands::{EXIT_LOCK_HELD, error_tail, output_of};
use crate::dates::timesince;
use crate::i18n::{Html, Lang};

const UNIT: &str = "nabweb-upgrade.service";
const SYSTEMCTL: &str = "/bin/systemctl";
const COMMAND_WAIT: Duration = Duration::from_secs(90);
/// How long the System page waits for `nabz-upgrade verifier` (which may
/// wait [`COMMAND_WAIT`] without network): past it, the page says the check
/// is in progress, and the check goes on. On the rabbit (curl over TLS on
/// a Pi Zero), a check with network takes a few seconds.
const PAGE_WAIT: Duration = Duration::from_secs(5);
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

/// The last release for the System page, never waiting more than
/// [`PAGE_WAIT`]: by a task of its own, which reads the cache, or waits
/// for the check running (another page, the badge, Check now), or asks;
/// `None` while a check runs past [`PAGE_WAIT`] (it goes on).
async fn release_for_page(app: &Arc<App>) -> Option<(Release, Duration)> {
    let app = Arc::clone(app);
    let check = tokio::spawn(async move { release(&app, false).await });
    tokio::time::timeout(PAGE_WAIT, check).await.ok()?.ok()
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

/// What the System page shows of the upgrade.
pub struct UpgradeSection {
    /// The version installed, empty if unknown.
    pub installed: String,
    /// `None` while `nabz-upgrade verifier` runs.
    pub release: Option<Release>,
    /// How long ago it was asked.
    pub last_check: Option<Html>,
    /// The end of the log of the last upgrade.
    pub log: String,
}

pub async fn section(app: &Arc<App>, lang: Lang) -> UpgradeSection {
    let checked = release_for_page(app).await;
    let last_check = checked.as_ref().map(|(_, age)| {
        let since = timesince(lang, i64::try_from(age.as_secs()).unwrap_or(i64::MAX));
        lang.blocktrans(
            "%(last_check_since)s ago",
            [("last_check_since", since.as_str())],
        )
    });
    UpgradeSection {
        installed: installed(&app.settings.version_file).await,
        release: checked.map(|(release, _)| release),
        last_check,
        log: tail(&upgrade_log(app).await, LOG_LINES),
    }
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
/// -p Result -p ExecMainStatus` and the last line of the log (pure: tested
/// without systemd).
#[derive(Debug, PartialEq, Eq)]
enum UpgradeState {
    /// Started from the page, but systemd has not run it yet (`start
    /// --no-block`): what it says is still about the previous run.
    Queued,
    Running,
    Done,
    /// The last run did not start: the lock of the upgrades was held (an
    /// upgrade, a restore or a backup by nabzctl). nabz-upgrade then
    /// exits with [`EXIT_LOCK_HELD`] before writing its log, which still
    /// ends as the previous upgrade did.
    Locked,
    /// The last run failed: `Result` is not `success`, or the log ends with
    /// the failure line of nabz-upgrade.
    Failed,
}

/// Said when the lock was held.
const LOCKED: &str = "An upgrade, a restore or a backup was running: the upgrade did not start. Try again once it is over.";
/// Said when a backup is being downloaded (`App::backups`).
const BACKUP_RUNNING: &str =
    "A backup is being downloaded: the upgrade waits until it is over. Try again then.";

/// How nabz-upgrade starts the last line of its log when it fails
/// (« Échec à l'étape n : … »).
const FAILURE_LINE: &str = "Échec";

/// The value of `key` in the output of `systemctl show`, empty if absent.
fn show_value<'a>(show: &'a str, key: &str) -> &'a str {
    show.lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
        .map(str::trim)
        .unwrap_or_default()
}

/// The property that tells a new run from the previous one: when the unit
/// last left the inactive or failed state.
const LAST_START: &str = "InactiveExitTimestampMonotonic";

/// `queued`: the [`LAST_START`] read when the page started the upgrade
/// ([`StartMark`]), while it is recent.
fn upgrade_state(show: &str, last_log_line: &str, queued: Option<&str>) -> UpgradeState {
    let value = |key: &str| show_value(show, key);
    match (value("ActiveState"), value("Result")) {
        ("activating" | "active" | "deactivating" | "reloading", _) => UpgradeState::Running,
        _ if queued.is_some_and(|before| before == value(LAST_START)) => UpgradeState::Queued,
        _ if value("ExecMainStatus").parse() == Ok(EXIT_LOCK_HELD) => UpgradeState::Locked,
        _ if last_log_line.starts_with(FAILURE_LINE) => UpgradeState::Failed,
        // Nothing said (no systemd: tests) is not a failure.
        (_, "" | "success") => UpgradeState::Done,
        _ => UpgradeState::Failed,
    }
}

/// `systemctl show` of the unit, empty without systemd.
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

async fn state(app: &App) -> UpgradeState {
    let show = show().await;
    let queued = app.upgrade_start.queued();
    upgrade_state(&show, &last_log_line(app).await, queued.as_deref())
}

/// How long a start from the page may wait for systemd before what it says
/// counts again: a start that never runs (a condition of the unit not met)
/// must not leave the page waiting.
const QUEUED_AT_MOST: Duration = Duration::from_secs(30);

/// The [`LAST_START`] of the unit when the page last started it, and when:
/// until it changes, the state read is the previous run's (`start
/// --no-block` returns before the run begins). Without systemd (tests),
/// nothing is kept.
#[derive(Default)]
pub struct StartMark(std::sync::Mutex<Option<(String, Instant)>>);

impl StartMark {
    fn set(&self, show: &str) {
        let last_start = show_value(show, LAST_START);
        let mark = (!last_start.is_empty()).then(|| (last_start.to_owned(), Instant::now()));
        *self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = mark;
    }

    fn queued(&self) -> Option<String> {
        let mark = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        mark.as_ref()
            .filter(|(_, at)| at.elapsed() < QUEUED_AT_MOST)
            .map(|(last_start, _)| last_start.clone())
    }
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
        // Neither a step nor a result yet: the page asks again.
        UpgradeState::Queued => json!({"status": "starting"}),
        UpgradeState::Running => json!({"status": "ok", "message": last_log_line(&app).await}),
        UpgradeState::Done => json!({"status": "done"}),
        UpgradeState::Locked => {
            json!({"status": "error", "message": page_lang(&app).await.t(LOCKED)})
        }
        UpgradeState::Failed => json!({"status": "error", "message": last_log_line(&app).await}),
    };
    axum::Json(body).into_response()
}

/// POST `/upgrade/now`: starts the upgrade; the next check asks again.
/// Refused while a backup is being downloaded (nabz-upgrade would find the
/// lock held by nabzctl).
pub async fn start(State(app): State<Arc<App>>) -> Response {
    if app.backups.available_permits() == 0 {
        let lang = page_lang(&app).await;
        return json_error(StatusCode::CONFLICT, lang.t(BACKUP_RUNNING));
    }
    if matches!(
        state(&app).await,
        UpgradeState::Running | UpgradeState::Queued
    ) {
        return axum::Json(json!({"status": "ok"})).into_response();
    }
    *app.releases.0.lock().await = None;
    let before = show().await;
    let command = [SYSTEMCTL, "start", "--no-block", UNIT];
    let message = match app.privileged.output(&command, None, COMMAND_WAIT).await {
        Ok(output) if output.status.success() => {
            app.upgrade_start.set(&before);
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
        let state = |show: &str| upgrade_state(show, "Fin - 7/7", None);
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
        // The lock held: not the end of the previous log.
        assert_eq!(
            state("ActiveState=failed\nResult=exit-code\nExecMainStatus=75\n"),
            UpgradeState::Locked
        );
        assert_eq!(
            state("ActiveState=failed\nResult=exit-code\nExecMainStatus=1\n"),
            UpgradeState::Failed
        );
        // The failure line of nabz-upgrade, whatever systemd says.
        let failure = "Échec à l'étape 5 : installation";
        assert_eq!(upgrade_state("", failure, None), UpgradeState::Failed);
        assert_eq!(
            upgrade_state("ActiveState=inactive\nResult=success\n", failure, None),
            UpgradeState::Failed
        );
        assert_eq!(
            upgrade_state("ActiveState=active\nResult=success\n", failure, None),
            UpgradeState::Running,
            "a new run"
        );
    }

    /// Right after `start --no-block`, systemd still shows the previous
    /// run: a lock held then (75), or a failure, is not this run's.
    #[test]
    fn etat_verrou_perime_juste_apres_le_depart() {
        let previous = "ActiveState=failed\nResult=exit-code\nExecMainStatus=75\n\
            InactiveExitTimestampMonotonic=1000\n";
        assert_eq!(
            upgrade_state(previous, "Fin - 7/7", Some("1000")),
            UpgradeState::Queued
        );
        assert_eq!(
            upgrade_state(previous, "Échec à l'étape 5 : x", Some("1000")),
            UpgradeState::Queued
        );
        // The new run already over, held by the lock too.
        let again = previous.replace("=1000", "=2000");
        assert_eq!(
            upgrade_state(&again, "Fin - 7/7", Some("1000")),
            UpgradeState::Locked
        );
        assert_eq!(
            upgrade_state(previous, "Fin - 7/7", None),
            UpgradeState::Locked,
            "the mark too old"
        );
        let running = "ActiveState=activating\nInactiveExitTimestampMonotonic=2000\n";
        assert_eq!(
            upgrade_state(running, "Fin - 7/7", Some("1000")),
            UpgradeState::Running
        );
    }

    #[test]
    fn marque_du_depart() -> anyhow::Result<()> {
        let mark = StartMark::default();
        mark.set("ActiveState=failed\nInactiveExitTimestampMonotonic=1000\n");
        assert_eq!(mark.queued().as_deref(), Some("1000"));
        mark.set("");
        assert_eq!(mark.queued(), None, "no systemd: nothing kept");
        let too_old = Instant::now()
            .checked_sub(QUEUED_AT_MOST)
            .ok_or_else(|| anyhow::anyhow!("clock too young"))?;
        *mark
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(("1000".to_owned(), too_old));
        assert_eq!(mark.queued(), None, "too old");
        Ok(())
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

    fn adjust(directory: &Path) -> impl FnOnce(&mut nabweb_settings::Settings) {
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

    /// No upgrade while a backup is being downloaded: refused, with why,
    /// and nothing started.
    #[tokio::test]
    async fn refusee_pendant_une_sauvegarde() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        tools(
            directory.path(),
            "echo disponible=0.2.0; echo etat=nouvelle",
        )?;
        let started = directory.path().join("started");
        let test = TestApp::new(|settings| {
            adjust(directory.path())(settings);
            settings.sudo = vec![
                "sh".into(),
                "-c".into(),
                format!("touch '{}'", started.display()),
            ];
        })?;
        let backup = Arc::clone(&test.app.backups).try_acquire_owned()?;
        let refused = test
            .send(test.request("POST", "/upgrade/now")?.body(Body::empty())?)
            .await?;
        assert_eq!(refused.status(), StatusCode::CONFLICT);
        let answer = body_json(refused).await?;
        assert_eq!(answer["status"], "error");
        assert!(
            answer["message"]
                .as_str()
                .is_some_and(|message| message.contains("sauvegarde")),
            "{answer}"
        );
        assert!(!started.exists());
        drop(backup);
        let start = test
            .send(test.request("POST", "/upgrade/now")?.body(Body::empty())?)
            .await?;
        assert_eq!(start.status(), StatusCode::OK);
        assert!(started.exists());
        Ok(())
    }

    /// Without network, `nabz-upgrade verifier` waits: the System page does
    /// not wait more than [`PAGE_WAIT`], it says the check is in progress
    /// (twice: the second page finds the check still running).
    #[tokio::test]
    async fn page_systeme_sans_reseau() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        tools(
            directory.path(),
            "sleep 30; echo disponible=0.2.0; echo etat=nouvelle",
        )?;
        let test = TestApp::new(adjust(directory.path()))?;
        for _ in 0..2 {
            let asked = Instant::now();
            let page = test.get("/system-info/").await?;
            assert_eq!(page.status(), StatusCode::OK);
            let body = crate::app::tests::body_text(page).await?;
            assert!(
                asked.elapsed() < PAGE_WAIT + Duration::from_secs(2),
                "{:?}",
                asked.elapsed()
            );
            assert!(
                body.contains("Vérification des versions publiées"),
                "{body}"
            );
            assert!(!body.contains("id=\"upgrade-start\""), "{body}");
        }
        Ok(())
    }

    /// A check slower than a second but within [`PAGE_WAIT`] (curl on the
    /// rabbit): the page waits for it and shows its result.
    #[tokio::test]
    async fn page_systeme_verification_lente_puis_resultat() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        tools(
            directory.path(),
            "sleep 2; echo disponible=0.2.0; echo etat=nouvelle",
        )?;
        let test = TestApp::new(adjust(directory.path()))?;
        let page = test.get("/system-info/").await?;
        let body = crate::app::tests::body_text(page).await?;
        assert!(
            !body.contains("Vérification des versions publiées"),
            "{body}"
        );
        // A newer version known: its button.
        assert!(body.contains("id=\"upgrade-start\""), "{body}");
        Ok(())
    }

    /// The cache fresh but its lock held a moment (another page reading
    /// it): the page reads it once free, not "check in progress".
    #[tokio::test]
    async fn page_systeme_cache_frais_lu_pendant_une_autre_lecture() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        tools(
            directory.path(),
            "echo disponible=0.2.0; echo etat=nouvelle",
        )?;
        let test = TestApp::new(adjust(directory.path()))?;
        let status = body_json(test.get("/upgrade/status").await?).await?;
        assert_eq!(status["latest"], "0.2.0");
        // From now on, a check would fail: the page can only read the cache.
        tools(directory.path(), "exit 1")?;
        let app = Arc::clone(&test.app);
        let (locked, is_locked) = tokio::sync::oneshot::channel();
        let holding = tokio::spawn(async move {
            let _held = app.releases.0.lock().await;
            let _ = locked.send(());
            tokio::time::sleep(Duration::from_millis(300)).await;
        });
        is_locked.await?;
        let page = test.get("/system-info/").await?;
        holding.await?;
        let body = crate::app::tests::body_text(page).await?;
        assert!(
            !body.contains("Vérification des versions publiées"),
            "{body}"
        );
        // A newer version known: its button.
        assert!(body.contains("id=\"upgrade-start\""), "{body}");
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
        // The old page leads to the section of the System page, at once.
        for old in ["/upgrade/", "/upgrade"] {
            let moved = test.get(old).await?;
            assert_eq!(moved.status(), StatusCode::MOVED_PERMANENTLY);
            assert_eq!(
                moved.headers()[axum::http::header::LOCATION],
                "/system-info/#upgrade"
            );
        }
        let page = test.get("/system-info/").await?;
        assert_eq!(page.status(), StatusCode::OK);
        let body = crate::app::tests::body_text(page).await?;
        assert!(body.contains("0.1.0"), "{body}");
        assert!(body.contains("0.2.0"), "{body}");
        assert!(
            body.contains("Téléchargement de la version 0.2.0 - 2/7"),
            "{body}"
        );
        assert!(body.contains("id=\"upgrade-start\""), "{body}");
        Ok(())
    }
}
