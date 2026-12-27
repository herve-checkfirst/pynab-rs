//! The upgrade, a section of the System page: the version installed (`/opt/nabz/VERSION`), the last one
//! published (`nabz-upgrade verifier`, which reads the releases), and the
//! log of the last upgrade. The upgrade itself is `nabz-upgrade
//! installer`, run as root by `nabweb-upgrade.service` (started through
//! sudo, it survives the restart of the interface); its log
//! (`/var/lib/nabz/nabz-upgrade.log`; up to 0.1.1 `/var/log/nabz-upgrade.log`,
//! read if more recent and not empty) tells the step in progress by a code
//! ([`STEPS`]), which the progress window translates.
//!
//! No git repository on the rabbit any more: Django's page (`GitInfo`,
//! commits of each repository) is replaced.
//!
//! While DietPi installs itself (the image of nabz, `App::installing`), no
//! check and no upgrade: the button is greyed, the badge says nothing (an
//! upgrade then would compete with DietPi's own). After an upgrade that
//! could not be done (`Settings::upgrade_failure`, written by
//! nabz-upgrade), the page says plainly what happened, and the same version
//! is no longer announced as new: it is offered again as « Try again ».
//! Once that version (or a later one) is installed, by hand for instance,
//! the failure is forgotten. A failure before the checks (no Internet, a
//! download cut) is not written: the page says to check the router.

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
    /// nabz-upgrade could not be started (missing, not executable): the
    /// detail goes to the log, the page says it plainly ([`TOOL_MISSING`]).
    ToolMissing,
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
            Release::Unknown(_) | Release::ToolMissing => KEEP_ERROR,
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
        Err(error) => {
            tracing::warn!(
                error = format!("{error:#}"),
                "release check: nabz-upgrade not started"
            );
            Release::ToolMissing
        }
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

/// What happened to an upgrade that could not be done (`etat=` of the
/// failure file).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureState {
    /// Refused before the installation (`rien-installe`).
    NothingInstalled,
    /// The new version does not recognise the database (`base-refusee`).
    DatabaseRefused,
    /// Installed, then undone (`revenu`; also a file without `etat=`,
    /// written before 1.5).
    WentBack,
    /// Going back is not finished: done at the next start (`retour-en-attente`).
    BackPending,
}

/// An upgrade that could not be done, as nabz-upgrade wrote it
/// (`version=` the version asked, `revenu=` the one the rabbit is at).
#[derive(Debug, PartialEq, Eq)]
pub struct Failure {
    pub version: String,
    pub back: String,
    pub state: FailureState,
}

/// The failure file (pure: tested without the file); None without the
/// version or the version the rabbit is at.
pub fn parse_failure(text: &str) -> Option<Failure> {
    let value = |key: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    let state = match value("etat").as_deref() {
        Some("rien-installe") => FailureState::NothingInstalled,
        Some("base-refusee") => FailureState::DatabaseRefused,
        Some("retour-en-attente") => FailureState::BackPending,
        _ => FailureState::WentBack,
    };
    Some(Failure {
        version: value("version")?,
        back: value("revenu")?,
        state,
    })
}

/// The failure, unless the version installed is already the one that
/// failed or a later one (installed by hand since, for instance).
fn current_failure(text: &str, installed: &str) -> Option<Failure> {
    let failure = parse_failure(text)?;
    match crate::externes::is_newer(&failure.version, installed) {
        Some(false) => None,
        _ => Some(failure),
    }
}

async fn failure(app: &App) -> Option<Failure> {
    let text = tokio::fs::read_to_string(&app.settings.upgrade_failure)
        .await
        .ok()?;
    current_failure(&text, &installed(&app.settings.version_file).await)
}

/// Said after an upgrade that could not be done, for each [`FailureState`].
const STAYED: &str = "The upgrade to version %(version)s could not be done: the rabbit stayed at version %(back)s, nothing is lost.";
const DATABASE_REFUSED: &str = "Version %(version)s does not recognise the database of this rabbit: nothing was installed, the rabbit stayed at version %(back)s.";
const FAILED: &str = "The upgrade to version %(version)s could not be done: the rabbit went back to version %(back)s, nothing is lost.";
const BACK_PENDING: &str = "The upgrade to version %(version)s could not be done, and going back to version %(back)s is not finished: it will be done by itself at the next start of the rabbit.";
/// Said when the upgrade stopped before the checks (steps 1 and 2: the
/// releases read, the download), with no failure written.
/// The page and the badge when nabz-upgrade cannot be started.
pub const TOOL_MISSING: &str = "The rabbit cannot check the published versions: its upgrade tool is missing. Reinstalling nabz repairs it.";
const NO_INTERNET: &str = "The rabbit could not reach the Internet: check that the router is on and connected, then try again.";
/// Said while DietPi installs itself.
const INSTALLING: &str = "Upgrades are possible once the rabbit has finished its installation.";

fn failure_message(lang: Lang, failure: &Failure) -> Html {
    let msgid = match failure.state {
        FailureState::NothingInstalled => STAYED,
        FailureState::DatabaseRefused => DATABASE_REFUSED,
        FailureState::WentBack => FAILED,
        FailureState::BackPending => BACK_PENDING,
    };
    lang.blocktrans(
        msgid,
        [
            ("version", failure.version.as_str()),
            ("back", failure.back.as_str()),
        ],
    )
}

/// The failure of the upgrade to `latest`, if that is the last one tried.
fn failed_for(failure: Option<Failure>, release: Option<&Release>) -> Option<Failure> {
    let failure = failure?;
    match release {
        Some(Release::Known { latest, .. }) if *latest != failure.version => None,
        _ => Some(failure),
    }
}

/// What the System page shows of the upgrade.
pub struct UpgradeSection {
    /// DietPi still installing: no check, the button greyed.
    pub installing: bool,
    /// The last upgrade, to the version published, could not be done.
    pub failure: Option<Html>,
    /// It was refused by the database: the page links to the help.
    pub database_refused: bool,
    /// The version installed, empty if unknown.
    pub installed: String,
    /// `None` while `nabz-upgrade verifier` runs.
    pub release: Option<Release>,
    /// How long ago it was asked.
    pub last_check: Option<Html>,
    /// The end of the log of the last upgrade.
    pub log: String,
}

/// How long ago the last check was: « just now » under a minute (never
/// « 0 minutes ago »).
fn checked_ago(lang: Lang, age: Duration) -> Html {
    if age < Duration::from_secs(60) {
        return Html(lang.t("just now").to_owned());
    }
    let since = timesince(lang, i64::try_from(age.as_secs()).unwrap_or(i64::MAX));
    lang.blocktrans(
        "%(last_check_since)s ago",
        [("last_check_since", since.as_str())],
    )
}

pub async fn section(app: &Arc<App>, lang: Lang) -> UpgradeSection {
    let installing = app.installing();
    let checked = if installing {
        None
    } else {
        release_for_page(app).await
    };
    let last_check = checked.as_ref().map(|(_, age)| checked_ago(lang, *age));
    let failure = failed_for(
        failure(app).await,
        checked.as_ref().map(|(release, _)| release),
    );
    UpgradeSection {
        installing,
        database_refused: failure
            .as_ref()
            .is_some_and(|failure| failure.state == FailureState::DatabaseRefused),
        failure: failure.map(|failure| failure_message(lang, &failure)),
        installed: installed(&app.settings.version_file).await,
        release: checked.map(|(release, _)| release),
        last_check,
        log: tail(&upgrade_log(app).await, LOG_LINES),
    }
}

/// GET `/upgrade/status`: the badge of every page (`base.html`). Without
/// `message`, the badge shows its own translated message.
/// While DietPi installs itself, `{"status": "installing"}` (nothing asked);
/// a version whose upgrade could not be done is not `newer` (`failed`).
pub async fn status(State(app): State<Arc<App>>) -> Response {
    if app.installing() {
        return axum::Json(json!({"status": "installing"})).into_response();
    }
    let (release, _) = release(&app, false).await;
    let failed = failed_for(failure(&app).await, Some(&release)).is_some();
    let body = match release {
        Release::Known { latest, newer } => json!({
            "status": "ok",
            "installed": installed(&app.settings.version_file).await,
            "latest": latest,
            "newer": newer && !failed,
            "failed": failed,
        }),
        Release::Unknown(message) => json!({"status": "error", "message": message}),
        Release::ToolMissing => {
            json!({"status": "error", "message": page_lang(&app).await.t(TOOL_MISSING)})
        }
    };
    axum::Json(body).into_response()
}

/// POST `/upgrade/checknow`: asks again (not while DietPi installs itself).
pub async fn check_now(State(app): State<Arc<App>>) -> Response {
    if app.installing() {
        let lang = page_lang(&app).await;
        return json_error(StatusCode::CONFLICT, lang.t(INSTALLING));
    }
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

/// Said when the upgrade failed after the download without writing what
/// happened (the check of the database could not be done, for instance).
const FAILED_UNEXPLAINED: &str = "The upgrade could not be done. Try again later; the log of the last upgrade, on this page, tells why.";

/// The steps of nabz-upgrade, by the code of their line in the log
/// (`[2/7 telechargement] Téléchargement de la version 1.10.0`), and what
/// the progress window says of each. The same codes as the header of
/// nabz-upgrade; the line of a code missing here is shown as it is.
const STEPS: [(&str, &str); 9] = [
    ("recherche", "Looking for the latest version"),
    ("telechargement", "Downloading the new version"),
    ("verification", "Checking the new version"),
    ("sauvegarde", "Saving the current version"),
    ("installation", "Installing the new version"),
    ("redemarrage", "Restarting the rabbit's programs"),
    (
        "pilotes",
        "Almost done: the rabbit is rebuilding its drivers (sound, ears, tag reader). This can take up to 30 minutes: do not unplug it.",
    ),
    ("fini", "New version installed"),
    ("retour", "Going back to the previous version"),
];

/// The codes of steps 1 to 7 for the lines of nabz-upgrade up to 1.9.3
/// (« texte - n/7 », no code): the new interface reads them once, at the
/// end of the upgrade that installs it (steps 6 and 7).
const NUMBERED_STEPS: [&str; 7] = [
    "recherche",
    "telechargement",
    "verification",
    "sauvegarde",
    "installation",
    "redemarrage",
    "pilotes",
];

/// A step line of the log of nabz-upgrade.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Step<'a> {
    pub number: usize,
    pub steps: usize,
    pub code: &'a str,
    /// The French text, for whoever reads the log.
    pub text: &'a str,
}

/// The step of a line of the log (pure: tested without the log): `[n/m
/// code] texte`, or `texte - n/7` (up to 1.9.3); None for any other line
/// (what nabz-upgrade says between two steps), and for a step out of its
/// range (the window draws its bar at n/m).
pub(crate) fn parse_step(line: &str) -> Option<Step<'_>> {
    let fraction = |fraction: &str| -> Option<(usize, usize)> {
        let (number, steps) = fraction.split_once('/')?;
        let (number, steps) = (number.parse().ok()?, steps.parse().ok()?);
        (1..=steps).contains(&number).then_some((number, steps))
    };
    let line = line.trim();
    if let Some(rest) = line.strip_prefix('[') {
        let (head, text) = rest.split_once(']')?;
        let (numbers, code) = head.split_once(' ')?;
        let (number, steps) = fraction(numbers)?;
        let code = code.trim();
        return (!code.is_empty()).then_some(Step {
            number,
            steps,
            code,
            text: text.trim(),
        });
    }
    let (text, numbers) = line.rsplit_once(" - ")?;
    let (number, steps) = fraction(numbers)?;
    let code = NUMBERED_STEPS.get(number - 1)?;
    (steps == NUMBERED_STEPS.len()).then_some(Step {
        number,
        steps,
        code,
        text,
    })
}

/// What the progress window shows of the last step of the log: its
/// translation and where it is, `Téléchargement de la nouvelle version -
/// 2/7` (the form the script of the page reads, also that of the pages
/// opened before the upgrade restarted the interface); None before the
/// first step. `steps`: the codes and their msgids ([`STEPS`] here, those
/// of `system_update` for nabz-systeme).
pub(crate) fn step_message(lang: Lang, log: &str, steps: &[(&str, &str)]) -> Option<String> {
    let step = log.lines().rev().find_map(parse_step)?;
    let label = steps
        .iter()
        .find(|(code, _)| *code == step.code)
        .map_or(step.text, |(_, msgid)| lang.t(msgid));
    Some(format!("{label} - {}/{}", step.number, step.steps))
}

/// Whether the last line of the log is a failure at step 1 or 2 (the
/// releases read, the download): the Internet was not reached.
fn failed_before_checks(last_log_line: &str) -> bool {
    ["Échec à l'étape 1 :", "Échec à l'étape 2 :"]
        .iter()
        .any(|start| last_log_line.starts_with(start))
}

/// The value of `key` in the output of `systemctl show`, empty if absent.
pub(crate) fn show_value<'a>(show: &'a str, key: &str) -> &'a str {
    show.lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
        .map(str::trim)
        .unwrap_or_default()
}

/// The property that tells a new run from the previous one: when the unit
/// last left the inactive or failed state.
pub(crate) const LAST_START: &str = "InactiveExitTimestampMonotonic";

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

/// An upgrade of nabz is running, or started and waiting for systemd: the
/// update of the system waits for it (`system_update::start`).
pub(crate) async fn running(app: &App) -> bool {
    matches!(
        state(app).await,
        UpgradeState::Running | UpgradeState::Queued
    )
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
    pub(crate) fn set(&self, show: &str) {
        let last_start = show_value(show, LAST_START);
        let mark = (!last_start.is_empty()).then(|| (last_start.to_owned(), Instant::now()));
        *self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = mark;
    }

    /// As if the page had just started the unit and systemd had not run it
    /// yet (tests: without systemd, the start read is empty).
    #[cfg(test)]
    pub(crate) fn queued_for_tests(&self) {
        *self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) =
            Some((String::new(), Instant::now()));
    }

    pub(crate) fn queued(&self) -> Option<String> {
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
pub(crate) async fn read_log(path: &Path) -> String {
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

/// GET `/upgrade/now`: the step of the upgrade in progress (the last step
/// line of its log, translated), done, or failed (said plainly). It reads
/// the log and asks systemd; of the database, only the language, French if
/// it does not answer: during an upgrade, the new nabweb-rs may answer it
/// before `nabweb-rs migrate` has run (installer-paquet.sh starts
/// nabweb.socket again as it exits), and serving never changes the schema
/// (only `nabweb-rs migrate` does).
pub async fn progress(State(app): State<Arc<App>>) -> Response {
    let body = match state(&app).await {
        // Neither a step nor a result yet: the page asks again.
        UpgradeState::Queued => json!({"status": "starting"}),
        UpgradeState::Running => {
            let lang = page_lang(&app).await;
            match step_message(lang, &upgrade_log(&app).await, &STEPS) {
                Some(message) => json!({"status": "ok", "message": message}),
                None => json!({"status": "starting"}),
            }
        }
        UpgradeState::Done => json!({"status": "done"}),
        UpgradeState::Locked => {
            json!({"status": "error", "message": page_lang(&app).await.t(LOCKED)})
        }
        // Said plainly when nabz-upgrade wrote what happened.
        UpgradeState::Failed => match failure(&app).await {
            Some(failure) => json!({
                "status": "error",
                "message": failure_message(page_lang(&app).await, &failure).0,
            }),
            None => {
                let msgid = if failed_before_checks(&last_log_line(&app).await) {
                    NO_INTERNET
                } else {
                    FAILED_UNEXPLAINED
                };
                json!({"status": "error", "message": page_lang(&app).await.t(msgid)})
            }
        },
    };
    axum::Json(body).into_response()
}

/// Said while the system of the rabbit is being updated (`system_update`).
const SYSTEM_UPDATE_RUNNING: &str =
    "The rabbit's system is being updated: the upgrade waits until it is over. Try again then.";

/// POST `/upgrade/now`: starts the upgrade; the next check asks again.
/// Refused while a backup is being downloaded (nabz-upgrade would find the
/// lock held by nabzctl), and while the system is being updated (the same
/// lock, held by nabz-systeme).
pub async fn start(State(app): State<Arc<App>>) -> Response {
    if app.backups.available_permits() == 0 {
        let lang = page_lang(&app).await;
        return json_error(StatusCode::CONFLICT, lang.t(BACKUP_RUNNING));
    }
    if app.installing() {
        let lang = page_lang(&app).await;
        return json_error(StatusCode::CONFLICT, lang.t(INSTALLING));
    }
    if running(&app).await {
        return axum::Json(json!({"status": "ok"})).into_response();
    }
    if crate::pages::system_update::running(&app).await {
        let lang = page_lang(&app).await;
        return json_error(StatusCode::CONFLICT, lang.t(SYSTEM_UPDATE_RUNNING));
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
    fn lignes_d_etape() {
        let step = |number, steps, code, text| {
            Some(Step {
                number,
                steps,
                code,
                text,
            })
        };
        assert_eq!(
            parse_step("[2/7 telechargement] Téléchargement de la version 1.10.0"),
            step(
                2,
                7,
                "telechargement",
                "Téléchargement de la version 1.10.0"
            )
        );
        assert_eq!(
            parse_step("[5/7 retour]"),
            step(5, 7, "retour", ""),
            "no text"
        );
        // Up to 1.9.3: the code from the number.
        assert_eq!(
            parse_step("Mise à jour presque finie : préparation du son - 7/7"),
            step(
                7,
                7,
                "pilotes",
                "Mise à jour presque finie : préparation du son"
            )
        );
        assert_eq!(
            parse_step("Redémarrage des services - 6/7\r"),
            step(6, 7, "redemarrage", "Redémarrage des services")
        );
        for line in [
            "",
            "installée : 1.9.3, publiée : 1.10.0",
            "Échec à l'étape 5 : Installation de la version 1.10.0",
            "[0/7 recherche] zéro",
            "[8/7 recherche] trop loin",
            "[1/0 recherche] aucune étape",
            "[x/7 recherche] illisible",
            "[1/7] sans code",
            "[1/7 ] code vide",
            "[1/7 recherche sans crochet fermant",
            "gcc -c x.c - 3/4",
            "Une étape de trop - 8/7",
            "Ailleurs - 2/9",
            "Zéro - 0/7",
            "[-1/7 recherche] négatif",
        ] {
            assert_eq!(parse_step(line), None, "{line:?}");
        }
    }

    #[test]
    fn etape_traduite() {
        let log = "Mise à jour de nabz\n[1/7 recherche] Recherche de la dernière version\n\
            installée : 1.10.0, publiée : 1.10.1\n[2/7 telechargement] Téléchargement de la version 1.10.1\n\
            curl: (28) lent\n";
        // The last step, not the last line.
        assert_eq!(
            step_message(Lang::English, log, &STEPS).as_deref(),
            Some("Downloading the new version - 2/7")
        );
        assert_eq!(
            step_message(Lang::French, log, &STEPS).as_deref(),
            Some("Téléchargement de la nouvelle version - 2/7")
        );
        assert_eq!(
            step_message(Lang::English, "Mise à jour de nabz\n", &STEPS),
            None
        );
        assert_eq!(step_message(Lang::English, "", &STEPS), None);
        // A code unknown here: the line's own text.
        assert_eq!(
            step_message(Lang::English, "[3/8 nouveau] Étape nouvelle\n", &STEPS).as_deref(),
            Some("Étape nouvelle - 3/8")
        );
        // The script of 1.9.3, read by the new interface after the restart.
        let old = "Redémarrage des services - 6/7\n\
            Mise à jour presque finie : préparation du son (jusqu'à 30 minutes), ne débranchez pas - 7/7\n";
        let message = step_message(Lang::English, old, &STEPS).unwrap_or_default();
        assert!(message.starts_with("Almost done: the rabbit is rebuilding its drivers"));
        assert!(message.ends_with(" - 7/7"), "{message}");
        // Every step is translated, and its French says what the step does.
        for (code, msgid) in STEPS {
            let french = Lang::French.t(msgid);
            assert_ne!(french, msgid, "{code}");
            let line = format!("[1/7 {code}] texte");
            assert_eq!(
                step_message(Lang::French, &line, &STEPS),
                Some(format!("{french} - 1/7"))
            );
        }
        for code in NUMBERED_STEPS {
            assert!(STEPS.iter().any(|(known, _)| *known == code), "{code}");
        }
        let drivers = STEPS.iter().find(|(code, _)| *code == "pilotes");
        assert!(drivers.is_some_and(|(_, msgid)| {
            Lang::French
                .t(msgid)
                .contains("pilotes (son, oreilles, lecteur de tags)")
        }));
        assert_ne!(Lang::French.t(FAILED_UNEXPLAINED), FAILED_UNEXPLAINED);
    }

    /// The codes of nabz-upgrade are those of [`STEPS`]: a step added there
    /// and forgotten here would show its French text.
    #[test]
    fn codes_de_nabz_upgrade() -> anyhow::Result<()> {
        let script = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../paquet/nabz-upgrade"
        ))?;
        let mut codes: Vec<&str> = script
            .lines()
            .filter_map(|line| {
                let mut words = line.split_whitespace();
                matches!(words.next(), Some("etape" | "annoncer"))
                    .then(|| words.nth(1))
                    .flatten()
            })
            .filter(|code| !code.starts_with('"'))
            .collect();
        codes.sort_unstable();
        codes.dedup();
        let mut known: Vec<&str> = STEPS.iter().map(|(code, _)| *code).collect();
        known.sort_unstable();
        assert_eq!(codes, known);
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

    /// nabz-upgrade missing (a broken install, the Docker environment):
    /// not its raw error on the page, but a plain sentence.
    #[tokio::test]
    async fn outil_absent() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let test = TestApp::new(adjust(directory.path()))?;
        assert_eq!(release(&test.app, true).await.0, Release::ToolMissing);
        assert_ne!(Lang::of_locale("fr_FR").t(TOOL_MISSING), TOOL_MISSING);
        Ok(())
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
            json!({"status": "ok", "installed": "0.1.0", "latest": "0.2.0", "newer": true, "failed": false})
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
        // Nothing noted by nabz-upgrade: said plainly all the same, never
        // the French line of the log.
        std::fs::write(&log, "Mise à jour\nÉchec à l'étape 3 : contrôle\n")?;
        let failed = body_json(test.get("/upgrade/now").await?).await?;
        assert_eq!(
            failed,
            json!({"status": "error", "message": Lang::French.t(FAILED_UNEXPLAINED)})
        );
        std::fs::write(&log, "Mise à jour\nÉchec à l'étape 2 : téléchargement\n")?;
        let failed = body_json(test.get("/upgrade/now").await?).await?;
        assert_eq!(failed["message"], Lang::French.t(NO_INTERNET));
        // nabz-upgrade noted what happened: said plainly (the page's language).
        std::fs::write(
            &test.app.settings.upgrade_failure,
            "version=0.2.0\nrevenu=0.1.0\n",
        )?;
        let failed = body_json(test.get("/upgrade/now").await?).await?;
        let message = failed["message"].as_str().unwrap_or_default();
        assert!(
            message.contains("0.2.0") && message.contains("0.1.0"),
            "{failed}"
        );
        assert!(message.contains("rien n'est perdu"), "{failed}");
        std::fs::remove_file(&test.app.settings.upgrade_failure)?;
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

    #[test]
    fn echec_d_une_mise_a_jour() {
        assert_eq!(
            parse_failure("version=1.5.0\nrevenu=1.4.0\ndate=2026-12-11T21:40:00Z\n"),
            Some(Failure {
                version: "1.5.0".to_owned(),
                back: "1.4.0".to_owned(),
                state: FailureState::WentBack,
            })
        );
        let state = |etat: &str| {
            parse_failure(&format!("version=1.5.0\nrevenu=1.4.0\netat={etat}\n"))
                .map(|failure| failure.state)
        };
        assert_eq!(state("rien-installe"), Some(FailureState::NothingInstalled));
        assert_eq!(state("base-refusee"), Some(FailureState::DatabaseRefused));
        assert_eq!(state("revenu"), Some(FailureState::WentBack));
        assert_eq!(state("retour-en-attente"), Some(FailureState::BackPending));
        assert_eq!(parse_failure("version=1.5.0\n"), None);
        assert_eq!(parse_failure("version=\nrevenu=1.4.0"), None);
        let failure = || parse_failure("version=1.5.0\nrevenu=1.4.0");
        // Said for the version that failed, or when the versions are unknown;
        // not once a newer one is published.
        assert!(failed_for(failure(), Some(&known("1.5.0", true))).is_some());
        assert!(failed_for(failure(), None).is_some());
        assert!(failed_for(failure(), Some(&known("1.5.1", true))).is_none());
        assert!(failed_for(None, Some(&known("1.5.0", true))).is_none());
    }

    /// A failure is forgotten once its version, or a later one, is
    /// installed (by hand, for instance); kept when the version installed
    /// is unknown.
    #[test]
    fn echec_perime_apres_installation() {
        let text = "version=1.5.0\nrevenu=1.4.0\n";
        assert!(current_failure(text, "1.4.0").is_some());
        assert!(current_failure(text, "").is_some());
        assert!(current_failure(text, "1.5.0").is_none());
        assert!(current_failure(text, "1.5.1").is_none());
    }

    #[test]
    fn echec_avant_les_controles() {
        assert!(failed_before_checks(
            "Échec à l'étape 1 : Recherche de la dernière version"
        ));
        assert!(failed_before_checks("Échec à l'étape 2 : Téléchargement"));
        assert!(!failed_before_checks("Échec à l'étape 3 : signature"));
        assert!(!failed_before_checks("Échec à l'étape 10 : x"));
        let lang = Lang::of_locale("fr_FR");
        assert_ne!(lang.t(NO_INTERNET), NO_INTERNET);
        for msgid in [
            STAYED,
            DATABASE_REFUSED,
            FAILED,
            BACK_PENDING,
            SYSTEM_UPDATE_RUNNING,
        ] {
            assert!(crate::i18n::has_french(msgid), "{msgid}");
        }
    }

    #[test]
    fn derniere_verification_a_l_instant() {
        let lang = Lang::of_locale("fr_FR");
        assert_eq!(checked_ago(lang, Duration::ZERO).0, "à l'instant");
        assert_eq!(checked_ago(lang, Duration::from_secs(59)).0, "à l'instant");
        assert!(checked_ago(lang, Duration::from_secs(120)).0.contains('2'));
    }

    /// While DietPi installs itself: nothing asked, nothing started, the
    /// badge silent.
    #[tokio::test]
    async fn rien_pendant_l_installation_de_dietpi() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let count = directory.path().join("count");
        tools(
            directory.path(),
            &format!(
                "echo x >> '{}'; echo disponible=0.2.0; echo etat=nouvelle",
                count.display()
            ),
        )?;
        let stage = directory.path().join(".install_stage");
        std::fs::write(&stage, "1\n")?;
        let test = TestApp::new({
            let stage = stage.clone();
            let adjust = adjust(directory.path());
            move |settings: &mut nabweb_settings::Settings| {
                adjust(settings);
                settings.install_stage = stage;
            }
        })?;
        assert_eq!(
            body_json(test.get("/upgrade/status").await?).await?["status"],
            "installing"
        );
        let refused = test
            .send(test.request("POST", "/upgrade/now")?.body(Body::empty())?)
            .await?;
        assert_eq!(refused.status(), StatusCode::CONFLICT);
        assert!(!count.exists());
        // Installation over: the same nabweb-rs asks again.
        std::fs::write(&stage, "2\n")?;
        assert_eq!(
            body_json(test.get("/upgrade/status").await?).await?["latest"],
            "0.2.0"
        );
        Ok(())
    }

    /// After an upgrade that could not be done, the same version is no
    /// longer announced as new.
    #[tokio::test]
    async fn version_en_echec_plus_annoncee() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        tools(
            directory.path(),
            "echo installee=0.1.0; echo disponible=0.2.0; echo etat=nouvelle",
        )?;
        let test = TestApp::new(adjust(directory.path()))?;
        std::fs::write(
            &test.app.settings.upgrade_failure,
            "version=0.2.0\nrevenu=0.1.0\n",
        )?;
        let status = body_json(test.get("/upgrade/status").await?).await?;
        assert_eq!(status["newer"], false, "{status}");
        assert_eq!(status["failed"], true, "{status}");
        Ok(())
    }
}
