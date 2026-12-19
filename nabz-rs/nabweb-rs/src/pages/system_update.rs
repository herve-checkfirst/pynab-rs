//! The update of the rabbit's system (new in nabz 1.10.0), a part of the
//! upgrade section of the System page: the Raspberry Pi kernel, held by
//! `nabz-systeme` (see its header), moves only to a fix of a series its
//! drivers were checked with (`noyaux.txt`). Never the word « kernel » on
//! the page: « the rabbit's system ».
//!
//! - What the page shows comes from `nabz-systeme verifier` (no root, no
//!   apt, no network: it compares the candidate noted after each `apt-get
//!   update`, the kernel installed and the one running), run at each
//!   display, at most [`CHECK_WAIT`]: a fix of a series checked → a line
//!   and the button; a series this version of nabz does not know → a
//!   discreet line, no button; installed, not yet running → « Reboot
//!   now »; up to date, or no kernel package (Raspbian 11) → nothing.
//! - The button starts `nabweb-systeme.service` through sudo (fixed words,
//!   [`START`]): `nabz-systeme installer`, as root, reads the version from
//!   apt itself (nothing comes from the browser). Its log
//!   ([`Settings::system_log`]) tells the step by a code ([`STEPS`]), and a
//!   failure ([`Settings::system_failure`]) says why, plainly.
//! - The same lock as the upgrade of nabz (exit code 75,
//!   [`EXIT_LOCK_HELD`]); refused here first while an upgrade of nabz runs,
//!   while a backup is being downloaded, and while DietPi installs itself.
//!
//! [`Settings::system_log`]: nabweb_settings::Settings::system_log
//! [`Settings::system_failure`]: nabweb_settings::Settings::system_failure

use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::app::{App, json_error, page_lang};
use crate::commands::{EXIT_LOCK_HELD, error_tail, output_of};
use crate::i18n::Lang;
use crate::pages::upgrade::{LAST_START, read_log, show_value, step_message};

/// The unit started by the page, and its rule in `nabweb.sudoers`.
const UNIT: &str = "nabweb-systeme.service";
pub const START: [&str; 4] = ["/bin/systemctl", "start", "--no-block", UNIT];
const SYSTEMCTL: &str = "/bin/systemctl";
const COMMAND_WAIT: Duration = Duration::from_secs(30);
/// How long the System page waits for `nabz-systeme verifier` (dpkg-query
/// twice: about a second on a Pi Zero W); past it, the page says nothing.
const CHECK_WAIT: Duration = Duration::from_secs(10);
/// Lines of the log shown on the page.
const LOG_LINES: usize = 40;

/// What `nabz-systeme verifier` said (`etat=`, `cible=`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    /// A fix of a series checked: the button. `target`: the kernel
    /// (`6.18.65+rpt-rpi-v6`), to match a failure noted for it.
    Available { target: String },
    /// A series this version of nabz does not know.
    Waiting,
    /// Installed, not yet running: « Reboot now ».
    Reboot,
    /// Up to date, no kernel package, or nothing said: nothing shown.
    Nothing,
}

/// `nabz-systeme verifier` output (pure: tested without the tool).
pub fn parse_check(success: bool, stdout: &str) -> Check {
    let value = |key: &str| {
        stdout
            .lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
            .map(str::trim)
            .unwrap_or_default()
    };
    if !success {
        return Check::Nothing;
    }
    match (value("etat"), value("cible")) {
        ("disponible", target) if !target.is_empty() => Check::Available {
            target: target.to_owned(),
        },
        ("attente", _) => Check::Waiting,
        ("redemarrer", _) => Check::Reboot,
        _ => Check::Nothing,
    }
}

async fn check(app: &App) -> Check {
    let tool = app.settings.system_tool.to_string_lossy().into_owned();
    match crate::commands::spawn(&[&tool, "verifier"], None, CHECK_WAIT).await {
        Ok(output) => parse_check(
            output.status.success(),
            &String::from_utf8_lossy(&output.stdout),
        ),
        Err(error) => {
            tracing::warn!("system update: {tool} verifier: {error:#}");
            Check::Nothing
        }
    }
}

/// Why the last update of the system could not be done (`etat=` of the
/// failure file).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureState {
    /// The drivers do not build for that kernel (`pilotes`): not offered
    /// again for it.
    Drivers,
    /// The download failed (`reseau`).
    Network,
    /// apt was held by another installation (`occupe`).
    Busy,
    /// Cut by a power cut or a restart, undone at the start (`interrompue`).
    Interrupted,
    /// Not undone yet: done at the next start (`en-attente`).
    Pending,
    /// Anything else (`autre`).
    Other,
}

/// An update of the system that could not be done, as nabz-systeme wrote
/// it (`version=` the kernel asked).
#[derive(Debug, PartialEq, Eq)]
pub struct Failure {
    pub version: String,
    pub state: FailureState,
}

/// The failure file (pure: tested without the file); None without the
/// kernel asked.
pub fn parse_failure(text: &str) -> Option<Failure> {
    let value = |key: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    let state = match value("etat") {
        Some("pilotes") => FailureState::Drivers,
        Some("reseau") => FailureState::Network,
        Some("occupe") => FailureState::Busy,
        Some("interrompue") => FailureState::Interrupted,
        Some("en-attente") => FailureState::Pending,
        _ => FailureState::Other,
    };
    Some(Failure {
        version: value("version")?.to_owned(),
        state,
    })
}

async fn failure(app: &App) -> Option<Failure> {
    let text = tokio::fs::read_to_string(&app.settings.system_failure)
        .await
        .ok()?;
    parse_failure(&text)
}

/// Said after an update of the system that could not be done, for each
/// [`FailureState`].
const DRIVERS: &str = "Not possible for now: the rabbit's drivers (sound, ears, tag reader) are not ready for this update of its system. The rabbit stays as it is, nothing has changed. A next version of nabz will allow it.";
const NETWORK: &str = "The rabbit could not download the update of its system: check that the router is on and connected, then try again. Nothing has changed.";
const BUSY: &str = "The rabbit was already installing other programs: try again in a few minutes. Nothing has changed.";
const INTERRUPTED: &str = "The last update of the rabbit's system was cut (the rabbit was unplugged or restarted): the rabbit went back to how it was. You can try again.";
const PENDING: &str = "The update of the rabbit's system is not finished: reboot the rabbit, it will finish by itself.";
const OTHER: &str = "The update of the rabbit's system could not be done: the rabbit stays as it is. Try again later; the log, on this page, tells why.";

fn failure_message(state: FailureState) -> &'static str {
    match state {
        FailureState::Drivers => DRIVERS,
        FailureState::Network => NETWORK,
        FailureState::Busy => BUSY,
        FailureState::Interrupted => INTERRUPTED,
        FailureState::Pending => PENDING,
        FailureState::Other => OTHER,
    }
}

/// Said when the lock was held, while an upgrade of nabz runs, while a
/// backup is being downloaded (the msgid of the restore), while DietPi
/// installs itself (the msgid of the upgrade).
const LOCKED: &str = "An upgrade, a restore or a backup was running: the update of the rabbit's system did not start. Try again once it is over.";
const UPGRADE_RUNNING: &str = "An upgrade of nabz is in progress: try again once it is over.";
const BACKUP_RUNNING: &str = "A backup is being downloaded: try again once it is over.";
const INSTALLING: &str = "Upgrades are possible once the rabbit has finished its installation.";

/// The steps of nabz-systeme, by the code of their line in the log
/// (`[4/6 pilotes] Compilation des pilotes…`), and what the progress window
/// says of each: the codes of nabz-systeme (`etape` and `annoncer`).
pub(crate) const STEPS: [(&str, &str); 7] = [
    ("recherche", "Looking for the update"),
    ("telechargement", "Downloading the update"),
    ("entetes", "Preparing the drivers"),
    (
        "pilotes",
        "Checking the drivers (sound, ears, tag reader) with the new system. This takes 10 to 15 minutes: do not unplug the rabbit.",
    ),
    ("installation", "Installing the update"),
    (
        "fini",
        "Update installed: it takes effect at the next reboot of the rabbit",
    ),
    (
        "retour",
        "Not possible for now: putting the rabbit back as it was",
    ),
];

/// What the System page shows of the update of the system.
#[derive(Debug, PartialEq, Eq)]
pub struct SystemSection {
    pub check: Check,
    /// Why the last update could not be done (a msgid), if it is about the
    /// update offered, or not finished.
    pub failure: Option<&'static str>,
    /// The button: offered, and not refused for good (the drivers).
    pub button: bool,
    /// The last run failed for a reason that may pass: « Try again ».
    pub retry: bool,
    /// « Reboot now »: installed, or a failure that the next start finishes.
    pub reboot: bool,
    /// The end of the log of the last update, empty if none.
    pub log: String,
}

/// What to show, from the check and the failure (pure: tested without the
/// tool). A failure counts if it is about the kernel offered, or not
/// finished (whatever is offered).
fn section_of(check: Check, failure: Option<Failure>, log: String) -> SystemSection {
    let failure = failure.filter(|failure| {
        failure.state == FailureState::Pending
            || matches!(&check, Check::Available { target } if *target == failure.version)
    });
    let state = failure.as_ref().map(|failure| failure.state);
    let available = matches!(check, Check::Available { .. });
    SystemSection {
        button: available && state != Some(FailureState::Drivers),
        retry: available && state.is_some_and(|state| state != FailureState::Drivers),
        reboot: check == Check::Reboot || state == Some(FailureState::Pending),
        failure: state.map(failure_message),
        check,
        log,
    }
}

/// The section of the System page; nothing while DietPi installs itself.
pub async fn section(app: &App) -> SystemSection {
    if app.installing() {
        return section_of(Check::Nothing, None, String::new());
    }
    let log = read_log(&app.settings.system_log).await;
    let all: Vec<&str> = log.lines().collect();
    let log = all[all.len().saturating_sub(LOG_LINES)..].join("\n");
    section_of(check(app).await, failure(app).await, log)
}

/// Where `nabweb-systeme.service` is (pure: tested without systemd).
#[derive(Debug, PartialEq, Eq)]
enum RunState {
    /// Started by the page, not yet run by systemd: what it says is still
    /// about the previous run.
    Queued,
    Running,
    Done,
    /// The lock was held: nabz-systeme exited with [`EXIT_LOCK_HELD`]
    /// before writing its log.
    Locked,
    Failed,
}

/// How nabz-systeme starts the last line of its log when it fails.
const FAILURE_LINE: &str = "Échec";

/// `queued`: the [`LAST_START`] read when the page started the unit,
/// while recent (`upgrade::StartMark`).
fn run_state(show: &str, last_log_line: &str, queued: Option<&str>) -> RunState {
    let value = |key: &str| show_value(show, key);
    match (value("ActiveState"), value("Result")) {
        ("activating" | "active" | "deactivating" | "reloading", _) => RunState::Running,
        _ if queued.is_some_and(|before| before == value(LAST_START)) => RunState::Queued,
        _ if value("ExecMainStatus").parse() == Ok(EXIT_LOCK_HELD) => RunState::Locked,
        _ if last_log_line.starts_with(FAILURE_LINE) => RunState::Failed,
        // Nothing said (no systemd: tests) is not a failure.
        (_, "" | "success") => RunState::Done,
        _ => RunState::Failed,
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

async fn state(app: &App) -> RunState {
    let log = read_log(&app.settings.system_log).await;
    let last = log.lines().last().unwrap_or_default().trim();
    let queued = app.system_start.queued();
    run_state(&show().await, last, queued.as_deref())
}

/// The system is being updated, or started and waiting for systemd: the
/// upgrade of nabz waits for it (`upgrade::start`).
pub(crate) async fn running(app: &App) -> bool {
    matches!(state(app).await, RunState::Running | RunState::Queued)
}

/// GET `/upgrade/system`: the step in progress (translated, `Texte -
/// 4/6` as for the upgrade of nabz), done, or failed (said plainly).
pub async fn progress(State(app): State<Arc<App>>) -> Response {
    let lang = page_lang(&app).await;
    let body = match state(&app).await {
        RunState::Queued => json!({"status": "starting"}),
        RunState::Running => {
            let log = read_log(&app.settings.system_log).await;
            match step_message(lang, &log, &STEPS) {
                Some(message) => json!({"status": "ok", "message": message}),
                None => json!({"status": "starting"}),
            }
        }
        RunState::Done => json!({"status": "done"}),
        RunState::Locked => json!({"status": "error", "message": lang.t(LOCKED)}),
        RunState::Failed => {
            let msgid = failure(&app)
                .await
                .map_or(OTHER, |failure| failure_message(failure.state));
            json!({"status": "error", "message": lang.t(msgid)})
        }
    };
    axum::Json(body).into_response()
}

/// POST `/upgrade/system`: starts the update of the system. No argument:
/// nabz-systeme reads what to install from apt itself.
pub async fn start(State(app): State<Arc<App>>) -> Response {
    let refuse = |lang: Lang, msgid: &str| json_error(StatusCode::CONFLICT, lang.t(msgid));
    if app.backups.available_permits() == 0 {
        return refuse(page_lang(&app).await, BACKUP_RUNNING);
    }
    if app.installing() {
        return refuse(page_lang(&app).await, INSTALLING);
    }
    if crate::pages::upgrade::running(&app).await {
        return refuse(page_lang(&app).await, UPGRADE_RUNNING);
    }
    // A second click (another tab): the run in progress is followed.
    if running(&app).await {
        return axum::Json(json!({"status": "ok"})).into_response();
    }
    let before = show().await;
    let message = match app.privileged.output(&START, None, COMMAND_WAIT).await {
        Ok(output) if output.status.success() => {
            app.system_start.set(&before);
            return axum::Json(json!({"status": "ok"})).into_response();
        }
        Ok(output) => error_tail(&output.stderr),
        Err(error) => format!("{error:#}"),
    };
    tracing::error!("system update: {UNIT} not started: {message}");
    json_error(StatusCode::INTERNAL_SERVER_ERROR, &message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_json};
    use axum::body::Body;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    const TARGET: &str = "6.18.65+rpt-rpi-v6";

    fn available() -> Check {
        Check::Available {
            target: TARGET.to_owned(),
        }
    }

    #[test]
    fn reponse_de_verifier() {
        let out = |state: &str, target: &str| {
            format!("etat={state}\nen_service=6.18.60+rpt-rpi-v6\ncible={target}\nserie=6.18\n")
        };
        assert_eq!(parse_check(true, &out("disponible", TARGET)), available());
        assert_eq!(
            parse_check(true, &out("attente", "6.24.1+rpt-rpi-v6")),
            Check::Waiting
        );
        assert_eq!(parse_check(true, &out("redemarrer", TARGET)), Check::Reboot);
        for state in ["a-jour", "absent", "", "nouveau"] {
            assert_eq!(
                parse_check(true, &out(state, "")),
                Check::Nothing,
                "{state}"
            );
        }
        // Available without a kernel named, a failed tool, nothing said.
        assert_eq!(parse_check(true, &out("disponible", "")), Check::Nothing);
        assert_eq!(
            parse_check(false, &out("disponible", TARGET)),
            Check::Nothing
        );
        assert_eq!(parse_check(true, ""), Check::Nothing);
    }

    #[test]
    fn fichier_d_echec() {
        let failure =
            |state: &str| parse_failure(&format!("version={TARGET}\netat={state}\ndate=x\n"));
        for (word, state) in [
            ("pilotes", FailureState::Drivers),
            ("reseau", FailureState::Network),
            ("occupe", FailureState::Busy),
            ("interrompue", FailureState::Interrupted),
            ("en-attente", FailureState::Pending),
            ("autre", FailureState::Other),
            ("inconnu", FailureState::Other),
        ] {
            assert_eq!(
                failure(word),
                Some(Failure {
                    version: TARGET.to_owned(),
                    state
                }),
                "{word}"
            );
        }
        assert_eq!(parse_failure("etat=pilotes\n"), None);
        assert_eq!(parse_failure("version=\netat=pilotes\n"), None);
        assert_eq!(parse_failure(""), None);
    }

    fn failed(version: &str, state: FailureState) -> Option<Failure> {
        Some(Failure {
            version: version.to_owned(),
            state,
        })
    }

    #[test]
    fn ce_que_la_page_montre() {
        let log = String::new;
        // Nothing to do: nothing shown, a failure of another time ignored.
        let nothing = section_of(Check::Nothing, failed(TARGET, FailureState::Network), log());
        assert!(!nothing.button && !nothing.reboot && nothing.failure.is_none());
        // Offered.
        let offered = section_of(available(), None, log());
        assert!(offered.button && !offered.retry && !offered.reboot);
        // Offered again after a failure that may pass: « Try again ».
        for state in [
            FailureState::Network,
            FailureState::Busy,
            FailureState::Interrupted,
            FailureState::Other,
        ] {
            let again = section_of(available(), failed(TARGET, state), log());
            assert!(again.button && again.retry, "{state:?}");
            assert_eq!(again.failure, Some(failure_message(state)));
        }
        // The drivers do not build: said, not offered again for that kernel…
        let drivers = section_of(available(), failed(TARGET, FailureState::Drivers), log());
        assert!(!drivers.button && !drivers.retry);
        assert_eq!(drivers.failure, Some(DRIVERS));
        // … but offered for the next fix, the failure forgotten.
        let next = section_of(
            available(),
            failed("6.18.60+rpt-rpi-v6", FailureState::Drivers),
            log(),
        );
        assert!(next.button && !next.retry && next.failure.is_none());
        // Not finished: reboot, whatever is offered.
        let pending = section_of(Check::Nothing, failed(TARGET, FailureState::Pending), log());
        assert!(pending.reboot && !pending.button);
        assert_eq!(pending.failure, Some(PENDING));
        // Installed, not running yet.
        let reboot = section_of(Check::Reboot, None, log());
        assert!(reboot.reboot && !reboot.button && reboot.failure.is_none());
        let waiting = section_of(Check::Waiting, None, log());
        assert!(!waiting.button && !waiting.reboot);
    }

    #[test]
    fn etats_du_service() {
        let show = |active: &str, result: &str, status: &str| {
            format!(
                "ActiveState={active}\nResult={result}\nExecMainStatus={status}\n{LAST_START}=42\n"
            )
        };
        assert_eq!(
            run_state(&show("active", "success", "0"), "", None),
            RunState::Running
        );
        assert_eq!(
            run_state(&show("inactive", "success", "0"), "", None),
            RunState::Done
        );
        assert_eq!(run_state("", "", None), RunState::Done);
        assert_eq!(
            run_state(&show("inactive", "success", "0"), "", Some("42")),
            RunState::Queued
        );
        assert_eq!(
            run_state(&show("inactive", "success", "0"), "", Some("41")),
            RunState::Done
        );
        assert_eq!(
            run_state(&show("failed", "exit-code", "75"), "[6/6 fini] x", None),
            RunState::Locked
        );
        assert_eq!(
            run_state(&show("failed", "exit-code", "1"), "", None),
            RunState::Failed
        );
        assert_eq!(
            run_state(
                &show("inactive", "success", "0"),
                "Échec à l'étape 4 : pilotes",
                None
            ),
            RunState::Failed
        );
    }

    /// The codes of nabz-systeme are those of [`STEPS`]: a step added there
    /// and forgotten here would show its French text.
    #[test]
    fn codes_de_nabz_systeme() -> anyhow::Result<()> {
        let script = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../paquet/nabz-systeme"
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
    fn tout_est_traduit() {
        let messages = [
            DRIVERS,
            NETWORK,
            BUSY,
            INTERRUPTED,
            PENDING,
            OTHER,
            LOCKED,
            UPGRADE_RUNNING,
            BACKUP_RUNNING,
            INSTALLING,
        ];
        for msgid in messages
            .into_iter()
            .chain(STEPS.iter().map(|(_, msgid)| *msgid))
        {
            assert!(crate::i18n::has_french(msgid), "{msgid}");
        }
        assert_eq!(
            step_message(Lang::French, "[4/6 pilotes] Compilation\n", &STEPS).as_deref(),
            Some(
                "Vérification des pilotes (son, oreilles, lecteur de tags) avec le nouveau système. Cela prend 10 à 15 minutes : ne débranchez pas le lapin. - 4/6"
            )
        );
    }

    /// A fake `nabz-systeme`, whose every command runs `answer`.
    fn tools(directory: &Path, answer: &str) -> anyhow::Result<()> {
        let tool = directory.join("nabz-systeme");
        std::fs::write(&tool, format!("#!/bin/sh\n{answer}\n"))?;
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755))?;
        Ok(())
    }

    /// The files of the test in `directory`; with `started`, a sudo that
    /// writes there the words it is given.
    fn app(directory: &Path, started: Option<&Path>) -> anyhow::Result<TestApp> {
        let directory = directory.to_owned();
        let started = started.map(Path::to_owned);
        TestApp::new(move |settings| {
            settings.system_tool = directory.join("nabz-systeme");
            settings.system_log = directory.join("nabz-systeme.log");
            settings.system_failure = directory.join("nabz-systeme-echec");
            settings.upgrade_log = directory.join("upgrade.log");
            if let Some(started) = started {
                settings.sudo = vec![
                    "sh".into(),
                    "-c".into(),
                    format!("echo \"$@\" > '{}'", started.display()),
                    "sudo".into(),
                ];
            }
        })
    }

    #[tokio::test]
    async fn section_de_la_page() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        tools(
            directory.path(),
            &format!("echo etat=disponible; echo cible={TARGET}"),
        )?;
        let test = app(directory.path(), None)?;
        let section = section(&test.app).await;
        assert_eq!(section.check, available());
        assert!(section.button && section.log.is_empty());
        std::fs::write(
            &test.app.settings.system_failure,
            format!("version={TARGET}\netat=pilotes\n"),
        )?;
        std::fs::write(
            &test.app.settings.system_log,
            "[4/6 retour] Retour\nÉchec à l'étape 4 : x\n",
        )?;
        let section = super::section(&test.app).await;
        assert!(!section.button);
        assert_eq!(section.failure, Some(DRIVERS));
        assert!(section.log.ends_with("Échec à l'étape 4 : x"));
        // A tool that fails or hangs: nothing shown.
        tools(directory.path(), "exit 1")?;
        assert_eq!(super::section(&test.app).await.check, Check::Nothing);
        // While DietPi installs itself: nothing asked.
        std::fs::write(&test.app.settings.install_stage, "0")?;
        tools(
            directory.path(),
            &format!("echo etat=disponible; echo cible={TARGET}"),
        )?;
        assert_eq!(super::section(&test.app).await.check, Check::Nothing);
        Ok(())
    }

    /// The button starts the unit with the words of the sudo rule, nothing
    /// from the browser; the progress says the failure plainly.
    #[tokio::test]
    async fn lancement_et_progression() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let started = directory.path().join("started");
        let test = app(directory.path(), Some(&started))?;
        let start = test
            .send(
                test.request("POST", "/upgrade/system")?
                    .body(Body::from("noyau=../../x"))?,
            )
            .await?;
        assert_eq!(start.status(), StatusCode::OK);
        assert_eq!(
            std::fs::read_to_string(&started)?.trim(),
            "/bin/systemctl start --no-block nabweb-systeme.service"
        );
        assert_eq!(
            body_json(test.get("/upgrade/system").await?).await?,
            json!({"status": "done"})
        );
        std::fs::write(
            &test.app.settings.system_log,
            "x\nÉchec à l'étape 2 : téléchargement\n",
        )?;
        let failed = body_json(test.get("/upgrade/system").await?).await?;
        assert_eq!(
            failed,
            json!({"status": "error", "message": Lang::French.t(OTHER)})
        );
        std::fs::write(
            &test.app.settings.system_failure,
            format!("version={TARGET}\netat=reseau\n"),
        )?;
        let failed = body_json(test.get("/upgrade/system").await?).await?;
        assert_eq!(failed["message"], Lang::French.t(NETWORK));
        Ok(())
    }

    /// Refused while a backup is being downloaded and while DietPi installs
    /// itself: nothing started.
    #[tokio::test]
    async fn refusee_pendant_une_sauvegarde_ou_l_installation() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let started = directory.path().join("started");
        let test = app(directory.path(), Some(&started))?;
        let backup = Arc::clone(&test.app.backups).try_acquire_owned()?;
        let refused = test
            .send(
                test.request("POST", "/upgrade/system")?
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(refused.status(), StatusCode::CONFLICT);
        assert_eq!(
            body_json(refused).await?["message"],
            Lang::French.t(BACKUP_RUNNING)
        );
        drop(backup);
        std::fs::write(&test.app.settings.install_stage, "1")?;
        let refused = test
            .send(
                test.request("POST", "/upgrade/system")?
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(refused.status(), StatusCode::CONFLICT);
        assert!(!started.exists());
        Ok(())
    }
}
