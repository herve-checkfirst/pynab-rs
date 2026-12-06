//! Card of nabblockly on the Services page (new, no Django equivalent).
//! nabblockly is the block programming game of the rabbit (an Erlang
//! application, `/opt/nabz/donnees/nabblockly`, its own repository, moved
//! there from `/opt/pynab/nabblockly` by the upgrade to 1.0.0), served on
//! port 8080 by `nabblockly.service`. It is stopped by default, also at
//! boot; nabz-wifi stops it in access point mode and starts it again
//! afterwards only if it is enabled.
//!
//! The state of the unit is read without privilege (`systemctl show`);
//! starting, stopping and restarting go through `sudo -n` with the exact
//! rules of `nabweb.sudoers` (`crate::commands`).

use std::sync::Arc;
use std::time::Duration;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::response::Response;
use serde::Deserialize;

use crate::app::{App, AppError, html};
use crate::auth::Session;
use crate::commands::{NABBLOCKLY_RESTART, NABBLOCKLY_START, NABBLOCKLY_STOP, error_tail};
use crate::i18n::{Html, Lang};
use crate::units::{Unit, unit_state};

const UNIT: &str = "nabblockly.service";
/// Port of the interface of nabblockly, on the same host as the page.
const PORT: u16 = 8080;
/// Starting the Erlang application can be slow on a Pi Zero; nginx gives
/// up after 60 s.
const ACTION_WAIT: Duration = Duration::from_secs(45);

async fn unit(app: &App) -> Unit {
    unit_state(&app.settings.systemctl, UNIT).await
}

/// A button of the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    /// Started now and at boot.
    Start,
    /// Stopped now and at boot: its memory is freed.
    Stop,
    Restart,
}

/// The form of a button (its CSRF token is checked before).
#[derive(Debug, Deserialize)]
pub struct ActionForm {
    action: Action,
}

impl Action {
    /// The command, exactly as the sudo rule names it.
    fn command(self) -> &'static [&'static str] {
        match self {
            Action::Start => NABBLOCKLY_START,
            Action::Stop => NABBLOCKLY_STOP,
            Action::Restart => NABBLOCKLY_RESTART,
        }
    }

    /// Whether the card offers it in this state (`Unit::can_start`…).
    fn offered(self, unit: Unit) -> bool {
        match self {
            Action::Start => unit.can_start(),
            Action::Stop => unit.can_stop(),
            Action::Restart => unit.can_restart(),
        }
    }
}

#[derive(Template)]
#[template(path = "nabblockly/settings.html")]
struct Settings {
    lang: Lang,
    csrf_token: String,
    unit: Unit,
    port: u16,
    error: Option<Html>,
}

async fn render(app: &App, session: &Session, error: Option<&str>) -> Result<Response, AppError> {
    let card = app.card(session).await?;
    let lang = card.lang;
    let settings = Settings {
        csrf_token: card.csrf_token,
        unit: unit(app).await,
        port: PORT,
        error: error
            .map(|error| lang.blocktrans("The command failed: %(error)s", [("error", error)])),
        lang,
    };
    html(&settings, &card.locale)
}

/// GET: the card.
pub async fn settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    render(&app, &session, None).await
}

/// POST `action=start|stop|restart`: runs it if the card offers it in the
/// current state (nothing otherwise, nothing at all without the unit),
/// then answers the card again, with the error of the command if it failed.
pub async fn act(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(ActionForm { action }): Form<ActionForm>,
) -> Result<Response, AppError> {
    let error = {
        let _one_at_a_time = app.unit_actions.lock().await;
        if action.offered(unit(&app).await) {
            match app
                .privileged
                .output(action.command(), None, ACTION_WAIT)
                .await
            {
                Ok(output) if output.status.success() => None,
                Ok(output) => Some(error_tail(&output.stderr)),
                Err(error) => Some(format!("{error:#}")),
            }
        } else {
            None
        }
    };
    if let Some(error) = &error {
        tracing::warn!(?action, "nabblockly: {error}");
    }
    render(&app, &session, error.as_deref()).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_text};
    use crate::units::tests::{MISSING, RUNNING, STOPPED, STOPPED_ENABLED};
    use axum::body::Body;
    use axum::http::header::{CONTENT_TYPE, COOKIE, HOST, ORIGIN};
    use axum::http::{Request, StatusCode};
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    #[test]
    fn actions_proposees() {
        let installed = |running, enabled| Unit::Installed { running, enabled };
        let offered = |unit| {
            [Action::Start, Action::Stop, Action::Restart]
                .into_iter()
                .filter(|action| action.offered(unit))
                .collect::<Vec<_>>()
        };
        assert_eq!(offered(installed(false, false)), [Action::Start]);
        assert_eq!(
            offered(installed(true, true)),
            [Action::Stop, Action::Restart]
        );
        assert_eq!(
            offered(installed(false, true)),
            [Action::Start, Action::Stop]
        );
        assert_eq!(
            offered(installed(true, false)),
            [Action::Start, Action::Stop, Action::Restart]
        );
        assert_eq!(offered(Unit::Missing), []);
        assert_eq!(offered(Unit::Unknown), []);
    }

    #[test]
    fn commandes_exactes() {
        let line = |action: Action| action.command().join(" ");
        assert_eq!(
            line(Action::Start),
            "/bin/systemctl enable --now nabblockly.service"
        );
        assert_eq!(
            line(Action::Stop),
            "/bin/systemctl disable --now nabblockly.service"
        );
        assert_eq!(
            line(Action::Restart),
            "/bin/systemctl restart nabblockly.service"
        );
        let action = |text: &str| serde_json::from_str::<Action>(text).ok();
        assert_eq!(action("\"start\""), Some(Action::Start));
        assert_eq!(action("\"stop\""), Some(Action::Stop));
        assert_eq!(action("\"restart\""), Some(Action::Restart));
        assert_eq!(action("\"reload\""), None);
        assert_eq!(action("\"\""), None);
    }

    /// The rules of `nabweb.sudoers` name the commands of the card exactly.
    #[test]
    fn regles_sudo() -> anyhow::Result<()> {
        let rules =
            std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("nabweb.sudoers"))?;
        for action in [Action::Start, Action::Stop, Action::Restart] {
            let rule = format!("nabweb ALL=(root) NOPASSWD: {}", action.command().join(" "));
            assert!(rules.lines().any(|line| line == rule), "{rule}");
        }
        Ok(())
    }

    fn executable(path: &Path, script: &str) -> anyhow::Result<()> {
        std::fs::write(path, script)?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
        Ok(())
    }

    /// A fake systemctl, which answers `show` from the file `state`, and a
    /// fake sudo, which writes each command to the file `sudo.log` and
    /// changes `state` as systemd would.
    fn fake_systemd(directory: &Path, state: &str) -> anyhow::Result<()> {
        std::fs::write(directory.join("state"), state)?;
        let dir = directory.display();
        executable(
            &directory.join("systemctl"),
            &format!(
                "#!/bin/sh\n\
                 [ \"$*\" = 'show --property=LoadState --property=ActiveState \
                 --property=UnitFileState nabblockly.service' ] || exit 1\n\
                 cat '{dir}/state'\n"
            ),
        )?;
        executable(
            &directory.join("sudo"),
            &format!(
                "#!/bin/sh\n\
                 echo \"begin $*\" >> '{dir}/sudo.log'\n\
                 sleep 0.2\n\
                 case \"$*\" in\n\
                 '/bin/systemctl enable --now nabblockly.service') printf '{RUNNING}' > '{dir}/state';;\n\
                 '/bin/systemctl disable --now nabblockly.service') printf '{STOPPED}' > '{dir}/state';;\n\
                 '/bin/systemctl restart nabblockly.service') ;;\n\
                 *) echo \"sudo: not allowed: $*\" >&2; exit 1;;\n\
                 esac\n\
                 [ -e '{dir}/fail' ] && {{ echo 'Job for nabblockly.service failed.' >&2; exit 1; }}\n\
                 echo \"end $*\" >> '{dir}/sudo.log'\n"
            ),
        )?;
        Ok(())
    }

    fn adjust(directory: &Path) -> impl FnOnce(&mut crate::settings::Settings) {
        let directory = directory.to_owned();
        move |settings| {
            settings.systemctl = directory.join("systemctl");
            settings.sudo = vec![directory.join("sudo").to_string_lossy().into_owned()];
        }
    }

    fn sudo_log(directory: &Path) -> String {
        std::fs::read_to_string(directory.join("sudo.log")).unwrap_or_default()
    }

    /// Without session, or without CSRF token: refused, nothing run.
    #[tokio::test]
    async fn actions_refusees_sans_session_ou_csrf() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        fake_systemd(directory.path(), STOPPED)?;
        let test = TestApp::new(adjust(directory.path()))?;
        let post = |cookie: Option<&str>, body: &str| {
            let mut request = Request::post("/nabblockly/settings")
                .header(HOST, "lapin.local")
                .header(ORIGIN, "http://lapin.local")
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded");
            if let Some(cookie) = cookie {
                request = request.header(COOKIE, cookie);
            }
            request.body(Body::from(body.to_owned()))
        };
        let (cookie, token) = test.login()?;
        let without_session = test
            .send(post(
                None,
                &format!("csrfmiddlewaretoken={token}&action=start"),
            )?)
            .await?;
        assert_eq!(without_session.status(), StatusCode::UNAUTHORIZED);
        let without_token = test.send(post(Some(&cookie), "action=start")?).await?;
        assert_eq!(without_token.status(), StatusCode::FORBIDDEN);
        let forged = test
            .send(post(
                Some(&cookie),
                "csrfmiddlewaretoken=forged&action=start",
            )?)
            .await?;
        assert_eq!(forged.status(), StatusCode::FORBIDDEN);
        // POST only.
        let put = test
            .request("PUT", "/nabblockly/settings")?
            .body(Body::from("action=start"))?;
        assert_eq!(
            test.send(put).await?.status(),
            StatusCode::METHOD_NOT_ALLOWED
        );
        // An unknown action, with session and token.
        let unknown = test
            .post_form("/nabblockly/settings", &[("action", "reload")])
            .await?;
        assert!(unknown.status().is_client_error());
        assert_eq!(sudo_log(directory.path()), "");
        Ok(())
    }

    /// The card in English, for the given state.
    async fn card(test: &TestApp) -> anyhow::Result<String> {
        body_text(test.get("/nabblockly/settings").await?).await
    }

    async fn english(directory: &Path) -> anyhow::Result<TestApp> {
        let test = TestApp::with_database(adjust(directory)).await?;
        crate::db::set_locale(&*test.app.db.client().await?, "en_US").await?;
        Ok(test)
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn etats_de_la_carte() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        fake_systemd(directory.path(), STOPPED)?;
        let test = english(directory.path()).await?;
        let state = |text: &str| std::fs::write(directory.path().join("state"), text);

        let stopped = card(&test).await?;
        assert!(stopped.contains("<strong>Stopped</strong>"), "{stopped}");
        assert!(
            stopped.contains("does not start with the rabbit"),
            "{stopped}"
        );
        assert!(stopped.contains("data-action=\"start\""), "{stopped}");
        assert!(!stopped.contains("data-action=\"stop\""), "{stopped}");
        assert!(!stopped.contains("data-action=\"restart\""), "{stopped}");
        assert!(!stopped.contains("class=\"nabblockly-link\""), "{stopped}");
        assert!(stopped.contains("about 30 MB"), "{stopped}");

        state(RUNNING)?;
        let running = card(&test).await?;
        assert!(running.contains("<strong>Running</strong>"), "{running}");
        assert!(running.contains("starts with the rabbit"), "{running}");
        assert!(!running.contains("does not start"), "{running}");
        assert!(!running.contains("data-action=\"start\""), "{running}");
        assert!(running.contains("data-action=\"stop\""), "{running}");
        assert!(running.contains("data-action=\"restart\""), "{running}");
        assert!(running.contains("class=\"nabblockly-link\""), "{running}");
        assert!(running.contains("data-port=\"8080\""), "{running}");

        state(STOPPED_ENABLED)?;
        let enabled = card(&test).await?;
        assert!(enabled.contains("<strong>Stopped</strong>"), "{enabled}");
        assert!(enabled.contains("data-action=\"start\""), "{enabled}");
        assert!(enabled.contains("data-action=\"stop\""), "{enabled}");
        assert!(!enabled.contains("data-action=\"restart\""), "{enabled}");

        state(MISSING)?;
        let missing = card(&test).await?;
        assert!(
            missing.contains("not installed on this rabbit"),
            "{missing}"
        );
        assert!(!missing.contains("data-action"), "{missing}");

        std::fs::remove_file(directory.path().join("systemctl"))?;
        let unknown = card(&test).await?;
        assert!(unknown.contains("cannot be read"), "{unknown}");
        assert!(!unknown.contains("data-action"), "{unknown}");

        // In French.
        crate::db::set_locale(&*test.app.db.client().await?, "fr_FR").await?;
        fake_systemd(directory.path(), STOPPED)?;
        let french = card(&test).await?;
        assert!(french.contains("<strong>Arrêté</strong>"), "{french}");
        assert!(french.contains("Démarrer"), "{french}");
        assert!(french.contains("ne démarre pas avec le lapin"), "{french}");
        assert_eq!(sudo_log(directory.path()), "");
        Ok(())
    }

    async fn post_action(test: &TestApp, action: &str) -> anyhow::Result<Response> {
        test.post_form("/nabblockly/settings", &[("action", action)])
            .await
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn actions_de_la_carte() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        fake_systemd(directory.path(), STOPPED)?;
        let test = english(directory.path()).await?;
        let act = |action| post_action(&test, action);
        let log = || sudo_log(directory.path());

        // Restart and stop are not offered while stopped: nothing runs.
        for action in ["restart", "stop"] {
            let card = body_text(act(action).await?).await?;
            assert!(card.contains("<strong>Stopped</strong>"), "{card}");
        }
        assert_eq!(log(), "");

        let started = body_text(act("start").await?).await?;
        assert_eq!(
            log(),
            "begin /bin/systemctl enable --now nabblockly.service\n\
             end /bin/systemctl enable --now nabblockly.service\n"
        );
        assert!(started.contains("<strong>Running</strong>"), "{started}");
        std::fs::remove_file(directory.path().join("sudo.log"))?;

        body_text(act("restart").await?).await?;
        assert_eq!(
            log(),
            "begin /bin/systemctl restart nabblockly.service\n\
             end /bin/systemctl restart nabblockly.service\n"
        );
        std::fs::remove_file(directory.path().join("sudo.log"))?;

        let stopped = body_text(act("stop").await?).await?;
        assert_eq!(
            log(),
            "begin /bin/systemctl disable --now nabblockly.service\n\
             end /bin/systemctl disable --now nabblockly.service\n"
        );
        assert!(stopped.contains("<strong>Stopped</strong>"), "{stopped}");
        std::fs::remove_file(directory.path().join("sudo.log"))?;

        // A failure is shown in the card, escaped.
        std::fs::write(directory.path().join("fail"), "")?;
        let failed = body_text(act("start").await?).await?;
        assert!(
            failed.contains("The command failed: Job for nabblockly.service failed."),
            "{failed}"
        );
        std::fs::remove_file(directory.path().join("fail"))?;
        std::fs::write(directory.path().join("state"), STOPPED)?;
        std::fs::remove_file(directory.path().join("sudo.log"))?;

        // One action at a time: the second waits for the first.
        let (first, second) = tokio::join!(act("start"), act("start"));
        first?;
        second?;
        assert_eq!(
            log(),
            "begin /bin/systemctl enable --now nabblockly.service\n\
             end /bin/systemctl enable --now nabblockly.service\n",
            "the second found it running and enabled: nothing to do"
        );

        // Without the unit, nothing runs.
        std::fs::write(directory.path().join("state"), MISSING)?;
        std::fs::remove_file(directory.path().join("sudo.log"))?;
        for action in ["start", "stop", "restart"] {
            let card = body_text(act(action).await?).await?;
            assert!(card.contains("not installed on this rabbit"), "{card}");
        }
        assert_eq!(log(), "");
        Ok(())
    }
}
