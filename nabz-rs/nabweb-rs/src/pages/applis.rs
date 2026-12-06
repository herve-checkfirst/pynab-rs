//! The third-party applications (`crate::applis`) in nabweb-rs:
//! - their cards on the Services page, one per installed application
//!   (`/services/applis/<name>`): name and description in the language of
//!   the interface, state of the socket unit, Start and Stop, link to the
//!   page; starting and stopping go through `sudo -n` to the tool
//!   `nabweb-appli`, which checks the name against the installed
//!   applications (`commands::APPLI_TOOL`, rule of `nabweb.sudoers`);
//! - the route `/session`, which nginx asks before serving `/applis/…`
//!   (`auth_request`, always a GET): 204 with the locale of the rabbit if
//!   the request carries a session, 401 otherwise (nginx then sends to the
//!   login page).
//!
//! Started means the socket listens: systemd starts the program at the
//! first request, and the program stops by itself once idle.

use std::sync::Arc;
use std::time::Duration;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, Path, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use crate::app::{App, AppError, html, json_error, page_locale};
use crate::applis::{self, Appli};
use crate::auth::Session;
use crate::commands::{APPLI_TOOL, error_tail};
use crate::i18n::{Html, Lang};
use crate::units::{Unit, unit_state};

/// The locale of the rabbit, given to the applications by nginx.
pub const LOCALE_HEADER: &str = "x-nabz-locale";
/// Starting a socket is quick; stopping waits for the program to end.
const ACTION_WAIT: Duration = Duration::from_secs(30);

/// A button of the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    /// The socket listens now and at boot: the program starts at the first
    /// request.
    Start,
    /// Socket and program stopped, and no longer at boot.
    Stop,
}

/// The form of a button (its CSRF token is checked before).
#[derive(Debug, Deserialize)]
pub struct ActionForm {
    action: Action,
}

impl Action {
    /// The line read by `nabweb-appli` on its standard input.
    fn request(self, name: &applis::AppliName) -> String {
        let action = match self {
            Action::Start => "start",
            Action::Stop => "stop",
        };
        format!("{action} {name}\n")
    }

    /// Whether the card offers it in this state.
    fn offered(self, unit: Unit) -> bool {
        match self {
            Action::Start => unit.can_start(),
            Action::Stop => unit.can_stop(),
        }
    }
}

#[derive(Template)]
#[template(path = "applis/card.html")]
struct Card {
    lang: Lang,
    csrf_token: String,
    name: String,
    title: String,
    description: String,
    version: String,
    unit: Unit,
    /// "This application is not fully installed: …", with its unit.
    missing: Html,
    /// "Open <title>".
    open: Html,
    error: Option<Html>,
}

async fn render(
    app: &App,
    session: &Session,
    appli: Appli,
    error: Option<&str>,
) -> Result<Response, AppError> {
    let card = app.card(session).await?;
    let lang = card.lang;
    let socket_unit = appli.name.socket_unit();
    let unit = unit_state(&app.settings.systemctl, &socket_unit).await;
    let title = appli.manifest.title.of(lang).to_owned();
    let page = Card {
        csrf_token: card.csrf_token,
        missing: lang.blocktrans(
            "This application is not fully installed: its socket unit (%(unit)s) is missing.",
            [("unit", socket_unit.as_str())],
        ),
        open: lang.blocktrans("Open %(title)s", [("title", title.as_str())]),
        title,
        description: appli.manifest.description.of(lang).to_owned(),
        name: appli.name.to_string(),
        version: appli.manifest.version,
        unit,
        error: error
            .map(|error| lang.blocktrans("The command failed: %(error)s", [("error", error)])),
        lang,
    };
    html(&page, &card.locale)
}

/// An installed application (none: logged).
fn installed(app: &App, name: &str) -> Option<Appli> {
    applis::read(&app.settings.applis_dir, name)
        .inspect_err(|error| tracing::warn!("third-party application: {error}"))
        .ok()
}

fn not_installed() -> Response {
    json_error(StatusCode::NOT_FOUND, "No such third-party application.")
}

/// GET: the card.
pub async fn card(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Path(name): Path<String>,
) -> Result<Response, AppError> {
    match installed(&app, &name) {
        Some(appli) => render(&app, &session, appli, None).await,
        None => Ok(not_installed()),
    }
}

/// POST `action=start|stop`: runs it if the card offers it in the current
/// state (nothing otherwise), then answers the card again, with the error
/// of the command if it failed.
pub async fn act(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Path(name): Path<String>,
    Form(ActionForm { action }): Form<ActionForm>,
) -> Result<Response, AppError> {
    let Some(appli) = installed(&app, &name) else {
        return Ok(not_installed());
    };
    let error = {
        let _one_at_a_time = app.unit_actions.lock().await;
        let unit = unit_state(&app.settings.systemctl, &appli.name.socket_unit()).await;
        if action.offered(unit) {
            let request = action.request(&appli.name);
            match app
                .privileged
                .output(&[APPLI_TOOL], Some(&request), ACTION_WAIT)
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
        tracing::warn!(?action, name, "third-party application: {error}");
    }
    render(&app, &session, appli, error.as_deref()).await
}

/// `/session`: 204 and the locale of the rabbit if the request carries a
/// session, 401 otherwise. Public (`app::PUBLIC_PATHS`): it only tells
/// whether there is a session.
pub async fn session(State(app): State<Arc<App>>, headers: HeaderMap) -> Response {
    let now = jiff::Timestamp::now().as_second();
    if app.auth.session(&headers, now).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let mut response = StatusCode::NO_CONTENT.into_response();
    // A locale that is not a valid header (the interface never writes one)
    // is left out: the application takes its default.
    if let Ok(locale) = HeaderValue::from_str(&page_locale(&app).await) {
        response
            .headers_mut()
            .insert(HeaderName::from_static(LOCALE_HEADER), locale);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_json, body_text};
    use crate::units::tests::{MISSING, RUNNING, STOPPED, STOPPED_ENABLED};
    use axum::body::Body;
    use axum::http::Request;
    use axum::http::header::{CONTENT_TYPE, COOKIE, HOST, ORIGIN};
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path as FilePath;

    const SUDOKU: &str = r#"{
        "title": {"fr": "Sudoku du lapin", "en": "Rabbit's Sudoku"},
        "description": {"fr": "Des grilles <b>à résoudre</b>.", "en": "Grids <b>to solve</b>."},
        "version": "0.1.4"
    }"#;

    fn executable(path: &FilePath, script: &str) -> anyhow::Result<()> {
        std::fs::write(path, script)?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
        Ok(())
    }

    /// The tool of this folder, its paths moved into `directory`:
    /// applications in `applis/`, units in `units/`, systemctl writing its
    /// arguments to `systemctl.log` (and failing on `disable` if the file
    /// `disable-fails` exists).
    fn tool(directory: &FilePath) -> anyhow::Result<std::path::PathBuf> {
        let source = std::fs::read_to_string(
            FilePath::new(env!("CARGO_MANIFEST_DIR")).join("nabweb-appli"),
        )?;
        let dir = directory.display();
        let moved = source
            .replace("APPLIS=/opt/nabz/applis", &format!("APPLIS='{dir}/applis'"))
            .replace(
                "UNITES=/etc/systemd/system",
                &format!("UNITES='{dir}/units'"),
            )
            .replace(
                "SYSTEMCTL=/bin/systemctl",
                &format!("SYSTEMCTL='{dir}/systemctl'"),
            );
        assert_ne!(moved, source, "paths of the tool");
        let path = directory.join("nabweb-appli");
        executable(&path, &moved)?;
        executable(
            &directory.join("systemctl"),
            &format!(
                "#!/bin/sh\n\
                 echo \"$*\" >> '{dir}/systemctl.log'\n\
                 case \"$1\" in disable) [ ! -e '{dir}/disable-fails' ];; esac\n"
            ),
        )?;
        std::fs::create_dir_all(directory.join("applis/sudoku"))?;
        std::fs::write(directory.join("applis/sudoku/manifeste.json"), SUDOKU)?;
        std::fs::create_dir_all(directory.join("units"))?;
        std::fs::write(directory.join("units/nabz-appli-sudoku.socket"), "")?;
        Ok(path)
    }

    /// Runs the tool with `input`: exit code, systemctl's calls.
    fn run_tool(directory: &FilePath, input: &str) -> anyhow::Result<(i32, String)> {
        use std::io::Write;
        let _ = std::fs::remove_file(directory.join("systemctl.log"));
        let mut child = std::process::Command::new(directory.join("nabweb-appli"))
            .stdin(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()?;
        child
            .stdin
            .take()
            .ok_or_else(|| anyhow::anyhow!("stdin"))?
            .write_all(input.as_bytes())?;
        let status = child.wait()?;
        let log = std::fs::read_to_string(directory.join("systemctl.log")).unwrap_or_default();
        Ok((status.code().unwrap_or(-1), log))
    }

    #[test]
    fn outil_nabweb_appli() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        tool(directory.path())?;
        let run = |input: &str| run_tool(directory.path(), input);
        assert_eq!(
            run("start sudoku\n")?,
            (0, "enable --now nabz-appli-sudoku.socket\n".to_owned())
        );
        assert_eq!(
            run("stop sudoku\n")?,
            (
                0,
                "disable --now nabz-appli-sudoku.socket\nstop nabz-appli-sudoku.service\n"
                    .to_owned()
            )
        );
        // Without a final newline, as well.
        assert_eq!(run("start sudoku")?.0, 0);
        let long = format!("start a{}\n", "b".repeat(31));
        for refused in [
            "",
            "\n",
            "start\n",
            "restart sudoku\n",
            "start sudoku extra\n",
            "start Sudoku\n",
            "start ../sudoku\n",
            "start sudoku/../sudoku\n",
            "start -sudoku\n",
            "start sudoku;reboot\n",
            "start su\tdoku\n",
            "start echecs\n",
            long.as_str(),
        ] {
            assert_eq!(run(refused)?, (2, String::new()), "{refused:?}");
        }
        // disable fails (a unit file in a bad state): the program is
        // stopped all the same, and the failure told.
        std::fs::write(directory.path().join("disable-fails"), "")?;
        assert_eq!(
            run("stop sudoku\n")?,
            (
                1,
                "disable --now nabz-appli-sudoku.socket\nstop nabz-appli-sudoku.service\n"
                    .to_owned()
            )
        );
        std::fs::remove_file(directory.path().join("disable-fails"))?;
        // A folder or a manifest that is a symbolic link: refused, as
        // nabweb-rs refuses it (crate::applis).
        let applis = directory.path().join("applis");
        std::os::unix::fs::symlink(applis.join("sudoku"), applis.join("lien"))?;
        std::fs::write(directory.path().join("units/nabz-appli-lien.socket"), "")?;
        assert_eq!(run("start lien\n")?, (2, String::new()));
        std::fs::create_dir(applis.join("echecs"))?;
        std::os::unix::fs::symlink(
            applis.join("sudoku/manifeste.json"),
            applis.join("echecs/manifeste.json"),
        )?;
        std::fs::write(directory.path().join("units/nabz-appli-echecs.socket"), "")?;
        assert_eq!(run("start echecs\n")?, (2, String::new()));
        // A manifest without its socket unit, or the other way round.
        std::fs::remove_file(directory.path().join("units/nabz-appli-sudoku.socket"))?;
        assert_eq!(run("start sudoku\n")?, (2, String::new()));
        std::fs::write(directory.path().join("units/nabz-appli-sudoku.socket"), "")?;
        std::fs::remove_file(directory.path().join("applis/sudoku/manifeste.json"))?;
        assert_eq!(run("stop sudoku\n")?, (2, String::new()));
        Ok(())
    }

    #[test]
    fn demandes_a_l_outil() -> anyhow::Result<()> {
        let sudoku = applis::AppliName::parse("sudoku").ok_or_else(|| anyhow::anyhow!("name"))?;
        assert_eq!(Action::Start.request(&sudoku), "start sudoku\n");
        assert_eq!(Action::Stop.request(&sudoku), "stop sudoku\n");
        let action = |text: &str| serde_json::from_str::<Action>(text).ok();
        assert_eq!(action("\"start\""), Some(Action::Start));
        assert_eq!(action("\"stop\""), Some(Action::Stop));
        assert_eq!(action("\"restart\""), None);
        assert_eq!(action("\"Start\""), None);
        let stopped = Unit::Installed {
            running: false,
            enabled: false,
        };
        assert!(Action::Start.offered(stopped));
        assert!(!Action::Stop.offered(stopped));
        assert!(!Action::Start.offered(Unit::Missing));
        Ok(())
    }

    /// The rule of `nabweb.sudoers` names the tool without argument.
    #[test]
    fn regle_sudo() -> anyhow::Result<()> {
        let rules = std::fs::read_to_string(
            FilePath::new(env!("CARGO_MANIFEST_DIR")).join("nabweb.sudoers"),
        )?;
        let rule = format!("nabweb ALL=(root) NOPASSWD: {APPLI_TOOL} \"\"");
        assert!(rules.lines().any(|line| line == rule), "{rule}");
        assert!(!rules.contains("nabweb-appli *"));
        Ok(())
    }

    /// The application `sudoku` installed, a fake systemctl that answers
    /// `show` from the file `state`, and a fake sudo that runs the tool
    /// of this folder (its paths moved), as root would.
    fn installed(directory: &FilePath, state: &str) -> anyhow::Result<()> {
        tool(directory)?;
        std::fs::write(directory.join("state"), state)?;
        let dir = directory.display();
        executable(
            &directory.join("systemctl"),
            &format!(
                "#!/bin/sh\n\
                 case \"$*\" in\n\
                 'show --property=LoadState --property=ActiveState --property=UnitFileState nabz-appli-sudoku.socket') cat '{dir}/state';;\n\
                 'enable --now nabz-appli-sudoku.socket')\n\
                 [ -e '{dir}/fail' ] && {{ echo 'Job for nabz-appli-sudoku.socket failed.' >&2; exit 1; }}\n\
                 echo \"$*\" >> '{dir}/systemctl.log'; printf '{RUNNING}' > '{dir}/state';;\n\
                 'disable --now nabz-appli-sudoku.socket') echo \"$*\" >> '{dir}/systemctl.log'; printf '{STOPPED}' > '{dir}/state';;\n\
                 'stop nabz-appli-sudoku.service') echo \"$*\" >> '{dir}/systemctl.log';;\n\
                 *) exit 1;;\n\
                 esac\n\
                 exit 0\n"
            ),
        )?;
        executable(
            &directory.join("sudo"),
            &format!(
                "#!/bin/sh\n\
                 [ \"$*\" = '{APPLI_TOOL}' ] || {{ echo \"sudo: not allowed: $*\" >&2; exit 1; }}\n\
                 exec '{dir}/nabweb-appli'\n"
            ),
        )?;
        Ok(())
    }

    fn adjust(directory: &FilePath) -> impl FnOnce(&mut crate::settings::Settings) {
        let directory = directory.to_owned();
        move |settings| {
            settings.systemctl = directory.join("systemctl");
            settings.sudo = vec![directory.join("sudo").to_string_lossy().into_owned()];
            settings.applis_dir = directory.join("applis");
        }
    }

    fn log(directory: &FilePath) -> String {
        std::fs::read_to_string(directory.join("systemctl.log")).unwrap_or_default()
    }

    /// Without session or CSRF token, or for an application that is not
    /// installed: refused, nothing run.
    #[tokio::test]
    async fn actions_refusees() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        installed(directory.path(), STOPPED)?;
        let test = TestApp::new(adjust(directory.path()))?;
        let (cookie, token) = test.login()?;
        let post = |uri: &str, cookie: Option<&str>, body: String| {
            let mut request = Request::post(uri)
                .header(HOST, "lapin.local")
                .header(ORIGIN, "http://lapin.local")
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded");
            if let Some(cookie) = cookie {
                request = request.header(COOKIE, cookie);
            }
            request.body(Body::from(body))
        };
        let uri = "/services/applis/sudoku";
        let start = format!("csrfmiddlewaretoken={token}&action=start");
        let without_session = test.send(post(uri, None, start.clone())?).await?;
        assert_eq!(without_session.status(), StatusCode::UNAUTHORIZED);
        let without_token = test
            .send(post(uri, Some(&cookie), "action=start".to_owned())?)
            .await?;
        assert_eq!(without_token.status(), StatusCode::FORBIDDEN);
        let unknown = test
            .post_form("/services/applis/echecs", &[("action", "start")])
            .await?;
        assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
        let invalid = test
            .post_form("/services/applis/..%2Fsudoku", &[("action", "start")])
            .await?;
        assert_eq!(invalid.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            body_json(unknown).await?["message"],
            "No such third-party application."
        );
        let restart = test.post_form(uri, &[("action", "restart")]).await?;
        assert!(restart.status().is_client_error());
        let without_action = test.post_form(uri, &[]).await?;
        assert!(without_action.status().is_client_error());
        assert_eq!(log(directory.path()), "");
        Ok(())
    }

    /// `/session`: 204 with a session, 401 without; a GET only (nginx's
    /// subrequest); no database: the default locale.
    #[tokio::test]
    async fn route_de_session() -> anyhow::Result<()> {
        let test = TestApp::new(|_| {})?;
        let (cookie, _) = test.login()?;
        let ask = |method: &str, cookie: Option<&str>, origin: Option<&str>| {
            let mut request = Request::builder()
                .method(method)
                .uri("/session")
                .header(HOST, "lapin.local");
            if let Some(cookie) = cookie {
                request = request.header(COOKIE, cookie);
            }
            if let Some(origin) = origin {
                request = request.header(ORIGIN, origin);
            }
            request.body(Body::empty())
        };
        let open = test.send(ask("GET", Some(&cookie), None)?).await?;
        assert_eq!(open.status(), StatusCode::NO_CONTENT);
        assert_eq!(open.headers()[LOCALE_HEADER], "fr_FR");
        let head = test.send(ask("HEAD", Some(&cookie), None)?).await?;
        assert_eq!(head.status(), StatusCode::NO_CONTENT);
        let post = test
            .send(ask("POST", Some(&cookie), Some("http://lapin.local"))?)
            .await?;
        assert_eq!(post.status(), StatusCode::METHOD_NOT_ALLOWED);
        let closed = test.send(ask("GET", None, None)?).await?;
        assert_eq!(closed.status(), StatusCode::UNAUTHORIZED);
        assert!(closed.headers().get(LOCALE_HEADER).is_none());
        let forged = test
            .send(ask("GET", Some("nabweb_session=1:2:3:4"), None)?)
            .await?;
        assert_eq!(forged.status(), StatusCode::UNAUTHORIZED);
        Ok(())
    }

    async fn english(directory: &FilePath) -> anyhow::Result<TestApp> {
        let test = TestApp::with_database(adjust(directory)).await?;
        crate::db::set_locale(&*test.app.db.client().await?, "en_US").await?;
        Ok(test)
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn carte_et_actions() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        installed(directory.path(), STOPPED)?;
        let test = &english(directory.path()).await?;
        let card =
            move || async move { body_text(test.get("/services/applis/sudoku").await?).await };
        let act = move |action: &'static str| async move {
            body_text(
                test.post_form("/services/applis/sudoku", &[("action", action)])
                    .await?,
            )
            .await
        };

        let stopped = card().await?;
        assert!(stopped.contains("Rabbit&#39;s Sudoku"), "{stopped}");
        // The description is text, escaped.
        assert!(
            stopped.contains("Grids &#60;b&#62;to solve&#60;/b&#62;."),
            "{stopped}"
        );
        assert!(stopped.contains("<strong>Stopped</strong>"), "{stopped}");
        assert!(stopped.contains("data-action=\"start\""), "{stopped}");
        assert!(!stopped.contains("data-action=\"stop\""), "{stopped}");
        assert!(!stopped.contains("href=\"/applis/sudoku/\""), "{stopped}");

        // Stop is not offered while stopped: nothing runs.
        act("stop").await?;
        assert_eq!(log(directory.path()), "");

        let started = act("start").await?;
        assert_eq!(
            log(directory.path()),
            "enable --now nabz-appli-sudoku.socket\n"
        );
        assert!(started.contains("<strong>Started</strong>"), "{started}");
        assert!(started.contains("href=\"/applis/sudoku/\""), "{started}");
        assert!(started.contains("Open Rabbit&#x27;s Sudoku"), "{started}");
        assert!(started.contains("data-action=\"stop\""), "{started}");
        std::fs::remove_file(directory.path().join("systemctl.log"))?;

        let stopped = act("stop").await?;
        assert_eq!(
            log(directory.path()),
            "disable --now nabz-appli-sudoku.socket\nstop nabz-appli-sudoku.service\n"
        );
        assert!(stopped.contains("<strong>Stopped</strong>"), "{stopped}");

        // A failure is shown in the card.
        std::fs::write(directory.path().join("fail"), "")?;
        let failed = act("start").await?;
        assert!(
            failed.contains("The command failed: Job for nabz-appli-sudoku.socket failed."),
            "{failed}"
        );
        std::fs::remove_file(directory.path().join("fail"))?;

        // Enabled but stopped (left so by hand), missing socket unit, no
        // systemctl.
        std::fs::write(directory.path().join("state"), STOPPED_ENABLED)?;
        let enabled = card().await?;
        assert!(enabled.contains("data-action=\"start\""), "{enabled}");
        assert!(enabled.contains("data-action=\"stop\""), "{enabled}");
        std::fs::write(directory.path().join("state"), MISSING)?;
        let missing = card().await?;
        assert!(
            missing.contains("its socket unit (nabz-appli-sudoku.socket) is missing"),
            "{missing}"
        );
        std::fs::remove_file(directory.path().join("systemctl"))?;
        assert!(card().await?.contains("cannot be read"));

        // In French, and on the Services page.
        crate::db::set_locale(&*test.app.db.client().await?, "fr_FR").await?;
        installed(directory.path(), RUNNING)?;
        let french = card().await?;
        assert!(french.contains("Sudoku du lapin"), "{french}");
        assert!(french.contains("<strong>Démarrée</strong>"), "{french}");
        assert!(french.contains("Ouvrir Sudoku du lapin"), "{french}");
        let services = body_text(test.get("/services/").await?).await?;
        assert!(
            services.contains("data-url=\"/services/applis/sudoku\""),
            "{services}"
        );
        Ok(())
    }
}
