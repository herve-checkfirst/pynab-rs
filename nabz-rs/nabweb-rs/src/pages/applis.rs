//! The third-party applications (`crate::applis`) in nabweb-rs:
//! - their cards on the Services page, one per installed application
//!   (`/services/applis/<name>`): name and description in the language of
//!   the interface, kind, author, state of its main unit (the socket of a
//!   page, the service of a service), Start and Stop, link to its page;
//!   for one installed from an address, the fingerprint of the key of its
//!   author and Uninstall (asked twice). Starting, stopping and
//!   uninstalling go through `sudo -n` to the tool `nabweb-appli`
//!   (`Privileged::appli_tool`, rule of `nabweb.sudoers`), which checks the
//!   name against the installed applications (`crate::appli_tool`); an
//!   application whose installation was cut (`applis::incomplete`) has a
//!   card that says so, and offers Uninstall;
//! - the route `/session`, which nginx asks before serving `/applis/…`
//!   (`auth_request`, always a GET): 204 with the locale of the rabbit if
//!   the request carries a session and the application asked (header
//!   `X-Nabz-Appli`) is delivered with nabz, 401 without session (nginx
//!   then sends to the login page), 403 for any other application: one
//!   installed from an address has no web page (`crate::applis`).
//!
//! A page started means its socket listens: systemd starts the program at
//! the first request, and the program stops by itself once idle. A
//! service started runs all the time, and starts with the rabbit.

use std::sync::Arc;
use std::time::Duration;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, Path, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use crate::app::{App, AppError, html, json_error, page_lang, page_locale};
use crate::applis::{self, Appli, AppliName, Kind, Origin};
use crate::auth::Session;
use crate::i18n::{Html, Lang};
use crate::units::{Unit, unit_state};

/// The locale of the rabbit, given to the applications by nginx.
pub const LOCALE_HEADER: &str = "x-nabz-locale";
/// The application whose page nginx is asked for (`/applis/<name>/`),
/// set by nginx on its subrequest to `/session`.
pub const APPLI_HEADER: &str = "x-nabz-appli";
/// Starting a socket is quick; stopping waits for the program to end, and
/// so does uninstalling.
const ACTION_WAIT: Duration = Duration::from_secs(60);

/// A button of the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Action {
    /// A page: its socket listens now and at boot, the program starts at
    /// the first request. A service: it runs now and at boot.
    Start,
    /// Stopped, and no longer at boot.
    Stop,
    /// Installed from an address: asks to confirm.
    Uninstall,
    /// Installed from an address: uninstalled (units, folder, state, key).
    ConfirmUninstall,
    /// The question of Uninstall answered no: the card again.
    Cancel,
}

/// The form of a button (its CSRF token is checked before).
#[derive(Debug, Deserialize)]
pub struct ActionForm {
    action: Action,
}

impl Action {
    /// The line read by `nabweb-appli` on its standard input, if the
    /// action runs it.
    fn request(self, name: &AppliName) -> Option<String> {
        let action = match self {
            Action::Start => "start",
            Action::Stop => "stop",
            Action::ConfirmUninstall => "uninstall",
            Action::Uninstall | Action::Cancel => return None,
        };
        Some(format!("{action} {name}"))
    }

    /// Whether the card of an application of this origin offers it, in
    /// this state of its main unit.
    fn offered(self, origin: Origin, unit: Unit) -> bool {
        match self {
            Action::Start => unit.can_start(),
            Action::Stop => unit.can_stop(),
            Action::Uninstall | Action::ConfirmUninstall => origin == Origin::External,
            Action::Cancel => true,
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
    service: bool,
    /// Its web page, at `/applis/<name>/`.
    web: bool,
    author: Option<String>,
    homepage: Option<String>,
    /// Installed from an address: the fingerprint of the key of its
    /// author (empty if it cannot be read), and Uninstall offered.
    external: Option<String>,
    /// Page, service, or service with a web page (msgid).
    kind: &'static str,
    unit: Unit,
    /// "This application is not fully installed: …", with its unit.
    missing: Html,
    /// "Open <title>".
    open: Html,
    /// Uninstall asked: the question.
    confirm: Option<Html>,
    error: Option<Html>,
}

/// After an uninstallation: what is left of the card.
#[derive(Template)]
#[template(path = "applis/uninstalled.html")]
struct Uninstalled {
    name: String,
    message: Html,
}

/// An application installed from an address whose installation was cut
/// (`applis::incomplete`): the restart of the rabbit repairs it, or it can
/// be uninstalled.
#[derive(Template)]
#[template(path = "applis/incomplete.html")]
struct Incomplete {
    lang: Lang,
    csrf_token: String,
    name: String,
    /// The question of the confirmation of its uninstallation, asked.
    confirm: Option<Html>,
    error: Option<Html>,
}

async fn render(
    app: &App,
    session: &Session,
    appli: Appli,
    confirm: bool,
    error: Option<&str>,
) -> Result<Response, AppError> {
    let card = app.card(session).await?;
    let lang = card.lang;
    let main_unit = appli.main_unit();
    let unit = unit_state(&app.settings.systemctl, &main_unit).await;
    let title = appli.manifest.title.of(lang).to_owned();
    let service = appli.manifest.kind == Kind::Service;
    let page = Card {
        csrf_token: card.csrf_token,
        missing: if service {
            lang.blocktrans(
                "This application is not fully installed: its service unit (%(unit)s) is missing.",
                [("unit", main_unit.as_str())],
            )
        } else {
            lang.blocktrans(
                "This application is not fully installed: its socket unit (%(unit)s) is missing.",
                [("unit", main_unit.as_str())],
            )
        },
        open: lang.blocktrans("Open %(title)s", [("title", title.as_str())]),
        confirm: confirm.then(|| uninstall_question(lang, &title)),
        external: (appli.origin == Origin::External).then(|| {
            crate::externes::kept_key(&app.settings.external, &appli.name)
                .ok()
                .flatten()
                .map(|key| key.fingerprint())
                .unwrap_or_default()
        }),
        kind: crate::pages::externes::kind_message(appli.manifest.kind, appli.manifest.web),
        title,
        description: appli.manifest.description.of(lang).to_owned(),
        name: appli.name.to_string(),
        service,
        web: appli.manifest.has_page(),
        author: appli.manifest.author,
        homepage: appli.manifest.homepage,
        version: appli.manifest.version,
        unit,
        error: error
            .map(|error| lang.blocktrans("The command failed: %(error)s", [("error", error)])),
        lang,
    };
    html(&page, &card.locale)
}

/// What a card is about.
enum Shown {
    Installed(Appli),
    /// Installed from an address, its installation cut.
    Incomplete(AppliName),
}

/// An installed application, or one installed from an address whose
/// installation was cut; none: logged.
fn shown(app: &App, name: &str) -> Option<Shown> {
    match applis::find(&applis::Folders::of(&app.settings), name) {
        Ok(appli) => Some(Shown::Installed(appli)),
        Err(error) => {
            let incomplete = AppliName::parse(name).filter(|name| {
                applis::incomplete(&applis::Folders::of(&app.settings)).contains(name)
            });
            if incomplete.is_none() {
                tracing::warn!(error, "third-party application");
            }
            incomplete.map(Shown::Incomplete)
        }
    }
}

/// What the card asks before an uninstallation.
fn uninstall_question(lang: Lang, title: &str) -> Html {
    lang.blocktrans(
        "Uninstall %(title)s? Its program, its units and what it kept on the rabbit are deleted, and the key of its author is forgotten.",
        [("title", title)],
    )
}

async fn not_installed(app: &App) -> Response {
    json_error(
        StatusCode::NOT_FOUND,
        page_lang(app).await.t("No such third-party application."),
    )
}

async fn render_incomplete(
    app: &App,
    session: &Session,
    name: AppliName,
    confirm: bool,
    error: Option<&str>,
) -> Result<Response, AppError> {
    let card = app.card(session).await?;
    let lang = card.lang;
    let name = name.to_string();
    let page = Incomplete {
        lang,
        csrf_token: card.csrf_token,
        confirm: confirm.then(|| uninstall_question(lang, &name)),
        name,
        error: error
            .map(|error| lang.blocktrans("The command failed: %(error)s", [("error", error)])),
    };
    html(&page, &card.locale)
}

/// GET: the card.
pub async fn card(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Path(name): Path<String>,
) -> Result<Response, AppError> {
    match shown(&app, &name) {
        Some(Shown::Installed(appli)) => render(&app, &session, appli, false, None).await,
        Some(Shown::Incomplete(name)) => render_incomplete(&app, &session, name, false, None).await,
        None => Ok(not_installed(&app).await),
    }
}

/// POST `action=start|stop|uninstall|confirm-uninstall|cancel`: runs it if
/// the card offers it in the current state (nothing otherwise), then
/// answers the card again, with the error of the command if it failed.
pub async fn act(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Path(name): Path<String>,
    Form(ActionForm { action }): Form<ActionForm>,
) -> Result<Response, AppError> {
    let Some(shown) = shown(&app, &name) else {
        return Ok(not_installed(&app).await);
    };
    let (appli_name, origin, main_unit) = match &shown {
        Shown::Installed(appli) => (appli.name.clone(), appli.origin, Some(appli.main_unit())),
        Shown::Incomplete(name) => (name.clone(), Origin::External, None),
    };
    let error = {
        let _one_at_a_time = app.unit_actions.lock().await;
        let unit = match &main_unit {
            Some(unit) => unit_state(&app.settings.systemctl, unit).await,
            None => Unit::Missing,
        };
        match action.request(&appli_name) {
            Some(request) if action.offered(origin, unit) => app
                .privileged
                .appli_tool(&request, Vec::new(), ACTION_WAIT)
                .await
                .err(),
            _ => None,
        }
    };
    if let Some(error) = &error {
        tracing::warn!(?action, name, error, "third-party application");
    }
    let uninstall_offered = origin == Origin::External;
    match (action, shown) {
        (Action::ConfirmUninstall, shown) if uninstall_offered && error.is_none() => {
            tracing::info!(name, "third-party application uninstalled");
            let lang = crate::app::page_lang(&app).await;
            let title = match &shown {
                Shown::Installed(appli) => appli.manifest.title.of(lang).to_owned(),
                Shown::Incomplete(name) => name.to_string(),
            };
            let page = Uninstalled {
                name: appli_name.to_string(),
                message: lang.blocktrans("%(title)s is uninstalled.", [("title", title.as_str())]),
            };
            html(&page, &page_locale(&app).await)
        }
        (_, Shown::Incomplete(name)) => {
            let confirm = action == Action::Uninstall;
            render_incomplete(&app, &session, name, confirm, error.as_deref()).await
        }
        (Action::Uninstall, Shown::Installed(appli)) => {
            render(&app, &session, appli, uninstall_offered, None).await
        }
        (_, Shown::Installed(appli)) => {
            render(&app, &session, appli, false, error.as_deref()).await
        }
    }
}

/// `/session`: 204 and the locale of the rabbit if the request carries a
/// session and asks for the page of an application delivered with nabz
/// (`APPLI_HEADER`), 401 without session, 403 otherwise. Public
/// (`app::PUBLIC_PATHS`): it only tells whether there is a session.
pub async fn session(State(app): State<Arc<App>>, headers: HeaderMap) -> Response {
    let now = jiff::Timestamp::now().as_second();
    if app.auth.session(&headers, now).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let delivered = headers
        .get(APPLI_HEADER)
        .and_then(|name| name.to_str().ok())
        .and_then(AppliName::parse)
        .is_some_and(|name| {
            applis::read(&app.settings.applis_dir, name.as_str(), Origin::Nabz).is_ok()
        });
    if !delivered {
        return StatusCode::FORBIDDEN.into_response();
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

    /// The tool of this folder, its paths moved into `directory`: a fake
    /// systemd-run writing its options to `systemd-run.log` and running
    /// what follows `--`; a fake nabweb-rs writing its arguments and its
    /// standard input to `nabweb-rs.log` and `nabweb-rs.input`, and doing
    /// what `appli-tool start|stop sudoku` does with the fake systemctl
    /// (the real one is tested in `appli_tool`).
    fn tool(directory: &FilePath) -> anyhow::Result<std::path::PathBuf> {
        let source = std::fs::read_to_string(
            FilePath::new(env!("CARGO_MANIFEST_DIR")).join("nabweb-appli"),
        )?;
        let dir = directory.display();
        let moved = source
            .replace(
                "SYSTEMD_RUN=/usr/bin/systemd-run",
                &format!("SYSTEMD_RUN='{dir}/systemd-run'"),
            )
            .replace(
                "NABWEB_RS=/opt/nabz/bin/nabweb-rs",
                &format!("NABWEB_RS='{dir}/nabweb-rs'"),
            )
            .replace(
                "BUS=/run/dbus/system_bus_socket",
                &format!("BUS='{dir}/bus'"),
            );
        assert_eq!(
            moved.matches(&*dir.to_string()).count(),
            3,
            "paths of the tool"
        );
        let path = directory.join("nabweb-appli");
        executable(&path, &moved)?;
        executable(
            &directory.join("systemd-run"),
            &format!(
                "#!/bin/sh\n\
                 while [ \"$1\" != -- ]; do echo \"$1\" >> '{dir}/systemd-run.log'; shift; done\n\
                 shift\n\
                 exec \"$@\"\n"
            ),
        )?;
        executable(
            &directory.join("nabweb-rs"),
            &format!(
                "#!/bin/sh\n\
                 echo \"$*\" >> '{dir}/nabweb-rs.log'\n\
                 cat > '{dir}/nabweb-rs.input'\n\
                 case \"$2 $3\" in\n\
                 'start sudoku') [ ! -x '{dir}/systemctl' ] || \
                 exec '{dir}/systemctl' enable --now nabz-appli-sudoku.socket;;\n\
                 'stop sudoku') [ ! -x '{dir}/systemctl' ] || {{ '{dir}/systemctl' disable --now \
                 nabz-appli-sudoku.socket && exec '{dir}/systemctl' stop nabz-appli-sudoku.service; }};;\n\
                 esac\n"
            ),
        )?;
        std::fs::create_dir_all(directory.join("applis/sudoku"))?;
        std::fs::write(directory.join("applis/sudoku/manifeste.json"), SUDOKU)?;
        Ok(path)
    }

    /// Runs the tool with `input`: its exit code, and the arguments
    /// nabweb-rs received ("" if it was not run).
    fn run_tool(directory: &FilePath, input: &[u8]) -> anyhow::Result<(i32, String)> {
        use std::io::Write;
        let _ = std::fs::remove_file(directory.join("nabweb-rs.log"));
        let mut child = std::process::Command::new(directory.join("nabweb-appli"))
            .stdin(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()?;
        {
            let mut stdin = child.stdin.take().ok_or_else(|| anyhow::anyhow!("stdin"))?;
            // A refused request is not read whole.
            let _ = stdin.write_all(input);
        }
        let status = child.wait()?;
        let log = std::fs::read_to_string(directory.join("nabweb-rs.log")).unwrap_or_default();
        Ok((status.code().unwrap_or(-1), log))
    }

    /// The script only checks the words, and hands the request to
    /// `nabweb-rs appli-tool` through systemd-run, in a unit of its own (the
    /// system bus there), the rest of the standard input untouched (a
    /// publication: bytes of any value).
    #[test]
    fn outil_nabweb_appli() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        tool(directory.path())?;
        // Without the system bus: run directly.
        assert_eq!(
            run_tool(directory.path(), b"stop potager\n")?,
            (0, "appli-tool stop potager\n".to_owned())
        );
        assert!(!directory.path().join("systemd-run.log").exists());
        let _bus = std::os::unix::net::UnixListener::bind(directory.path().join("bus"))?;
        let run = |input: &str| run_tool(directory.path(), input.as_bytes());
        for (request, expected) in [
            ("start sudoku\n", "appli-tool start sudoku\n"),
            ("stop potager-2\n", "appli-tool stop potager-2\n"),
            ("uninstall clignote\n", "appli-tool uninstall clignote\n"),
            ("reinstall clignote\n", "appli-tool reinstall clignote\n"),
            ("ssh off\n", "appli-tool ssh off\n"),
            (
                "install_from_address yes\n",
                "appli-tool install_from_address yes\n",
            ),
            (
                "private_addresses no\n",
                "appli-tool private_addresses no\n",
            ),
            // Without a final newline, as well.
            ("start sudoku", "appli-tool start sudoku\n"),
        ] {
            assert_eq!(run(request)?, (0, expected.to_owned()), "{request:?}");
        }
        let options = std::fs::read_to_string(directory.path().join("systemd-run.log"))?;
        for option in ["--wait", "--pipe", "--collect", "--quiet"] {
            assert!(options.lines().any(|line| line == option), "{option}");
        }
        assert!(
            options
                .lines()
                .any(|line| line.starts_with("--unit=nabz-appli-outil-"))
        );
        let payload: Vec<u8> = (0..=255u8).cycle().take(70_000).collect();
        let mut input = b"install clignote\n".to_vec();
        input.extend_from_slice(&payload);
        assert_eq!(
            run_tool(directory.path(), &input)?,
            (0, "appli-tool install clignote\n".to_owned())
        );
        assert_eq!(
            std::fs::read(directory.path().join("nabweb-rs.input"))?,
            payload
        );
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
            "install ../etc\n",
            "install\n",
            "uninstall clignote extra\n",
            "uninstall -rf\n",
            "ssh\n",
            "ssh maybe\n",
            "ssh on now\n",
            "ssh yes\n",
            "install_from_address on\n",
            "private_addresses\n",
            "external on\n",
            "recover-all\n",
            "reboot now\n",
            long.as_str(),
        ] {
            assert_eq!(run(refused)?, (2, String::new()), "{refused:?}");
        }
        Ok(())
    }

    #[test]
    fn demandes_a_l_outil() -> anyhow::Result<()> {
        let sudoku = AppliName::parse("sudoku").ok_or_else(|| anyhow::anyhow!("name"))?;
        assert_eq!(
            Action::Start.request(&sudoku).as_deref(),
            Some("start sudoku")
        );
        assert_eq!(
            Action::Stop.request(&sudoku).as_deref(),
            Some("stop sudoku")
        );
        assert_eq!(Action::Uninstall.request(&sudoku), None, "asks first");
        assert_eq!(
            Action::ConfirmUninstall.request(&sudoku).as_deref(),
            Some("uninstall sudoku")
        );
        let action = |text: &str| serde_json::from_str::<Action>(text).ok();
        assert_eq!(action("\"start\""), Some(Action::Start));
        assert_eq!(action("\"stop\""), Some(Action::Stop));
        assert_eq!(
            action("\"confirm-uninstall\""),
            Some(Action::ConfirmUninstall)
        );
        assert_eq!(action("\"restart\""), None);
        assert_eq!(action("\"Start\""), None);
        let stopped = Unit::Installed {
            running: false,
            enabled: false,
        };
        assert!(Action::Start.offered(Origin::Nabz, stopped));
        assert!(!Action::Stop.offered(Origin::Nabz, stopped));
        assert!(!Action::Start.offered(Origin::Nabz, Unit::Missing));
        assert!(!Action::ConfirmUninstall.offered(Origin::Nabz, stopped));
        assert!(Action::ConfirmUninstall.offered(Origin::External, Unit::Missing));
        Ok(())
    }

    /// The rule of `nabweb.sudoers` names the tool without argument.
    #[test]
    fn regle_sudo() -> anyhow::Result<()> {
        let rules = std::fs::read_to_string(
            FilePath::new(env!("CARGO_MANIFEST_DIR")).join("nabweb.sudoers"),
        )?;
        let tool = crate::commands::APPLI_TOOL;
        let rule = format!("nabweb ALL=(root) NOPASSWD: {tool} \"\"");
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
                 [ \"$*\" = '{tool}' ] || {{ echo \"sudo: not allowed: $*\" >&2; exit 1; }}\n\
                 exec '{dir}/nabweb-appli'\n",
                tool = crate::commands::APPLI_TOOL
            ),
        )?;
        Ok(())
    }

    fn adjust(directory: &FilePath) -> impl FnOnce(&mut nabweb_settings::Settings) {
        let directory = directory.to_owned();
        move |settings| {
            settings.systemctl = directory.join("systemctl");
            settings.sudo = vec![directory.join("sudo").to_string_lossy().into_owned()];
            settings.applis_dir = directory.join("applis");
            settings.external = crate::externes::tests::paths_in(&directory);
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
            // No database: the default language of the rabbit, French.
            "Application tierce inconnue."
        );
        let restart = test.post_form(uri, &[("action", "restart")]).await?;
        assert!(restart.status().is_client_error());
        let without_action = test.post_form(uri, &[]).await?;
        assert!(without_action.status().is_client_error());
        assert_eq!(log(directory.path()), "");
        Ok(())
    }

    /// `/session`: 204 with a session, 401 without; a GET only (nginx's
    /// subrequest); no database: the default locale. Only for an
    /// application delivered with nabz: 403 for one installed from an
    /// address (even a page left there), an unknown one, or none named.
    #[tokio::test]
    async fn route_de_session() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let external = directory.path().join("externes/vitrine");
        std::fs::create_dir_all(&external)?;
        std::fs::write(external.join("manifeste.json"), SUDOKU)?;
        std::fs::create_dir_all(directory.path().join("applis/sudoku"))?;
        std::fs::write(
            directory.path().join("applis/sudoku/manifeste.json"),
            SUDOKU,
        )?;
        let test = TestApp::new(adjust(directory.path()))?;
        let (cookie, _) = test.login()?;
        let asked = |appli: Option<&str>| {
            let mut request = Request::get("/session")
                .header(HOST, "lapin.local")
                .header(COOKIE, &cookie);
            if let Some(appli) = appli {
                request = request.header(APPLI_HEADER, appli);
            }
            request.body(Body::empty())
        };
        for refused in [
            None,
            Some("vitrine"),
            Some("absente"),
            Some("../applis/sudoku"),
        ] {
            let response = test.send(asked(refused)?).await?;
            assert_eq!(response.status(), StatusCode::FORBIDDEN, "{refused:?}");
            assert!(response.headers().get(LOCALE_HEADER).is_none());
        }
        let ask = |method: &str, cookie: Option<&str>, origin: Option<&str>| {
            let mut request = Request::builder()
                .method(method)
                .uri("/session")
                .header(HOST, "lapin.local")
                .header(APPLI_HEADER, "sudoku");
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
            services.contains("data-card=\"/services/applis/sudoku\""),
            "{services}"
        );
        Ok(())
    }

    /// An application installed from an address: its author, the
    /// fingerprint of its key, Uninstall asked twice, through the tool.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn carte_d_une_appli_externe() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        installed(directory.path(), STOPPED)?;
        let potager = directory.path().join("externes/potager");
        std::fs::create_dir_all(&potager)?;
        std::fs::write(
            potager.join("manifeste.json"),
            crate::applis::tests::SERVICE,
        )?;
        let author = crate::externes::tests::Author::new(3)?;
        std::fs::create_dir_all(directory.path().join("cles"))?;
        std::fs::write(directory.path().join("cles/potager.pub"), author.pem())?;
        let dir = directory.path().display();
        executable(
            &directory.path().join("systemctl"),
            &format!(
                "#!/bin/sh\n\
                 case \"$*\" in\n\
                 'show --property=LoadState --property=ActiveState --property=UnitFileState nabz-appli-potager.service') printf '{STOPPED}';;\n\
                 *) echo \"$*\" >> '{dir}/systemctl.log';;\n\
                 esac\n"
            ),
        )?;
        let test = &english(directory.path()).await?;
        let card = body_text(test.get("/services/applis/potager").await?).await?;
        assert!(card.contains("Garden"), "{card}");
        assert!(card.contains("Mireille Lapin"), "{card}");
        assert!(
            card.contains("href=\"https://potager.example/lapin\""),
            "{card}"
        );
        let print = author.public().fingerprint();
        assert!(card.contains(&print), "{card}");
        assert!(card.contains("data-action=\"uninstall\""), "{card}");
        assert!(card.contains("data-action=\"start\""), "{card}");
        // Uninstall: asked first, nothing run.
        let asked = body_text(
            test.post_form("/services/applis/potager", &[("action", "uninstall")])
                .await?,
        )
        .await?;
        assert!(asked.contains("Uninstall Garden?"), "{asked}");
        assert!(
            asked.contains("data-action=\"confirm-uninstall\""),
            "{asked}"
        );
        assert!(!directory.path().join("nabweb-rs.log").exists());
        let done = body_text(
            test.post_form(
                "/services/applis/potager",
                &[("action", "confirm-uninstall")],
            )
            .await?,
        )
        .await?;
        assert!(done.contains("Garden is uninstalled."), "{done}");
        assert_eq!(
            std::fs::read_to_string(directory.path().join("nabweb-rs.log"))?,
            "appli-tool uninstall potager\n"
        );
        // The Sudoku, of nabz, cannot be uninstalled.
        let sudoku = body_text(
            test.post_form(
                "/services/applis/sudoku",
                &[("action", "confirm-uninstall")],
            )
            .await?,
        )
        .await?;
        assert!(!sudoku.contains("uninstalled"), "{sudoku}");
        assert!(!sudoku.contains("data-action=\"uninstall\""), "{sudoku}");
        // An update cut (the previous version aside): its card says so, and
        // offers Uninstall; the Connections page lists it.
        std::fs::create_dir_all(directory.path().join("externes/.coupee.ancien"))?;
        let connections = body_text(test.get("/connections/").await?).await?;
        assert!(
            connections.contains("data-card=\"/services/applis/coupee\""),
            "{connections}"
        );
        let cut = body_text(test.get("/services/applis/coupee").await?).await?;
        assert!(cut.contains("not fully installed"), "{cut}");
        assert!(cut.contains("data-action=\"uninstall\""), "{cut}");
        let asked = body_text(
            test.post_form("/services/applis/coupee", &[("action", "uninstall")])
                .await?,
        )
        .await?;
        assert!(
            asked.contains("data-action=\"confirm-uninstall\""),
            "{asked}"
        );
        // As the other cards: the question, then Cancel, then Uninstall.
        let question = asked.find("<div class=\"alert warn\" role=\"alert\">");
        let cancel = asked.find("data-action=\"cancel\"");
        let uninstall = asked.find("data-action=\"confirm-uninstall\"");
        assert!(
            question.is_some() && question < cancel && cancel < uninstall,
            "{asked}"
        );
        assert!(asked.contains("Uninstall coupee?"), "{asked}");
        std::fs::remove_file(directory.path().join("nabweb-rs.log"))?;
        let done = body_text(
            test.post_form(
                "/services/applis/coupee",
                &[("action", "confirm-uninstall")],
            )
            .await?,
        )
        .await?;
        assert!(done.contains("coupee is uninstalled."), "{done}");
        assert_eq!(
            std::fs::read_to_string(directory.path().join("nabweb-rs.log"))?,
            "appli-tool uninstall coupee\n"
        );
        Ok(())
    }
}
