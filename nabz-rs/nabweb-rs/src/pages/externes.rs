//! The card "Install from an address" of the Services page
//! (`/services/externes`, docs/applications-tierces.md): forbidden by
//! default, allowed after a warning and the password of the interface;
//! then the publication at an address (`crate::externes`) is downloaded
//! (`crate::fetch`) and admitted (`externes::admit`, one verification at
//! a time, off the thread of the server), its summary shown for
//! confirmation (name, author, version, type, fingerprint of the key and
//! what is known of it, what will be written), and installed by the tool
//! `nabweb-appli` (sudo), which admits it again. The publication waits in
//! memory between the two steps (one at a time, a quarter of an hour at
//! most).
//!
//! The actions that give rights (allowing the installation, allowing the
//! local network, installing) ask for the password again
//! (`Auth::confirm`): a page of a third-party application, served on the
//! same origin, could act with the session, not know the password.
//! Forbidden, checking and installing are refused (403, shown in the
//! card); the applications already installed keep their cards (start,
//! stop, uninstall).

use std::sync::Arc;
use std::time::{Duration, Instant};

use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use crate::app::{App, AppError, html};
use crate::applis::{self, AppliName, Kind, Origin};
use crate::auth::Session;
use crate::externes::{self, Admitted, KeyHistory, Publication, Refusal, Setting, Settings};
use crate::fetch::{FetchError, Fetcher};
use crate::i18n::{Html, Lang};
use crate::pages::tool_log;
use crate::units::{Unit, unit_state};

/// How long a verified publication waits for its confirmation.
const PENDING_FOR: Duration = Duration::from_secs(15 * 60);
/// The tool admits and writes up to 32 MiB on a Pi Zero (nginx waits
/// longer: nginx-site.conf).
const INSTALL_WAIT: Duration = Duration::from_secs(180);
const SETTING_WAIT: Duration = Duration::from_secs(30);
/// Lines of the log of the tool shown.
const LOG_LINES: usize = 12;

/// A publication verified, waiting for the confirmation of the user.
#[derive(Debug)]
pub struct Pending {
    /// Sent back by the confirmation: the summary shown is this one.
    token: String,
    /// The address of its folder, normalised (`fetch::publication_folder`).
    source: String,
    publication: Publication,
    name: AppliName,
    /// Its title, in the language of the interface.
    title: String,
    at: Instant,
}

impl Pending {
    fn expired(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.at) >= PENDING_FOR
    }
}

/// A button of the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Action {
    /// `install_from_address`: `understood` ticked, and the password.
    AllowInstallFromAddress,
    ForbidInstallFromAddress,
    /// `private_addresses`: the password.
    AllowPrivateAddresses,
    ForbidPrivateAddresses,
    /// Downloads and verifies `address`: the summary.
    Check,
    /// Installs the publication of `token` (the password; `any_version`
    /// ticked for a version not newer than the installed one).
    Install,
    /// Forgets the publication waiting.
    Cancel,
}

impl Action {
    /// The setting it changes, and to what.
    fn setting(self) -> Option<(Setting, bool)> {
        match self {
            Action::AllowInstallFromAddress => Some((Setting::InstallFromAddress, true)),
            Action::ForbidInstallFromAddress => Some((Setting::InstallFromAddress, false)),
            Action::AllowPrivateAddresses => Some((Setting::PrivateAddresses, true)),
            Action::ForbidPrivateAddresses => Some((Setting::PrivateAddresses, false)),
            Action::Check | Action::Install | Action::Cancel => None,
        }
    }

    /// Whether it gives rights: the password is asked again.
    fn gives_rights(self) -> bool {
        matches!(
            self,
            Action::AllowInstallFromAddress | Action::AllowPrivateAddresses | Action::Install
        )
    }
}

#[derive(Debug, Deserialize)]
pub struct ActionForm {
    action: Action,
    #[serde(default)]
    address: String,
    #[serde(default)]
    token: String,
    #[serde(default)]
    understood: Option<String>,
    #[serde(default)]
    any_version: Option<String>,
    #[serde(default)]
    password: Option<String>,
}

/// A file that will be written.
struct FileLine {
    path: String,
    size: String,
}

/// What the confirmation shows.
struct Summary {
    token: String,
    name: String,
    title: String,
    description: String,
    author: Option<String>,
    homepage: Option<String>,
    version: String,
    /// Page, service, or service with a web page (msgid).
    kind: &'static str,
    /// An update: the version installed.
    update: Option<String>,
    /// Not newer than the installed version: installed only if asked.
    not_newer: bool,
    fingerprint: String,
    /// What is known of the key (the msgid of the message shown, and
    /// whether it is a warning).
    key_message: Html,
    key_warning: bool,
    folder: String,
    files: Vec<FileLine>,
    units: Vec<String>,
    total: String,
    source: String,
}

/// What the card shows below its settings, once installing is allowed.
enum Stage {
    /// The address to check.
    Address,
    Confirm(Box<Summary>),
    /// Installed: what to say.
    Installed(Html),
}

#[derive(Template)]
#[template(path = "externes/card.html")]
struct Card {
    lang: Lang,
    csrf_token: String,
    settings: Settings,
    stage: Stage,
    address: String,
    /// The password must be given again for the actions that give rights
    /// (none once installed).
    password_asked: bool,
    error: Option<Html>,
    log: Vec<tool_log::Line>,
}

/// The publication waiting, emptied once expired.
fn pending(app: &App) -> std::sync::MutexGuard<'_, Option<Pending>> {
    let mut pending = app
        .pending_install
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let now = Instant::now();
    if pending.as_ref().is_some_and(|pending| pending.expired(now)) {
        *pending = None;
    }
    pending
}

async fn render(
    app: &App,
    session: &Session,
    stage: Stage,
    address: String,
    error: Option<Html>,
) -> Result<Response, AppError> {
    let card = app.card_without_database(session).await;
    let settings = Settings::read(&app.settings.external.settings);
    let page = Card {
        lang: card.lang,
        csrf_token: card.csrf_token,
        settings,
        password_asked: !app.auth.recently_confirmed(session)
            && !matches!(stage, Stage::Installed(_)),
        stage,
        address,
        error,
        log: tool_log::tail(
            &app.settings.external.log,
            card.lang,
            LOG_LINES,
            |event, detail| !tool_log::about_ssh(event, detail),
        ),
    };
    html(&page, &card.locale)
}

/// GET: the card.
pub async fn card(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    drop(pending(&app));
    render(&app, &session, Stage::Address, String::new(), None).await
}

/// A size, in the units of the language of the interface.
fn size(lang: Lang, bytes: usize) -> String {
    let (amount, msgid) = if bytes >= 1 << 20 {
        (
            format!("{:.1}", bytes as f64 / f64::from(1 << 20)),
            "%(size)s MiB",
        )
    } else if bytes >= 1 << 10 {
        (format!("{:.0}", bytes as f64 / 1024.0), "%(size)s KiB")
    } else {
        (bytes.to_string(), "%(size)s bytes")
    };
    lang.blocktrans(msgid, [("size", amount.as_str())]).0
}

/// What is known of the key of a publication, as the confirmation says it;
/// whether it is a warning.
fn key_message(lang: Lang, history: &KeyHistory) -> (Html, bool) {
    match history {
        KeyHistory::Kept => (
            Html(lang.gettext("The key kept at the first installation.").to_owned()),
            false,
        ),
        KeyHistory::New => (
            Html(lang.gettext("A new key: it will be kept, and only it will be accepted for the updates. Compare its fingerprint with the one the author publishes.").to_owned()),
            true,
        ),
        KeyHistory::Forgotten => (
            Html(lang.gettext("The key of the application of this name uninstalled before: the same author.").to_owned()),
            true,
        ),
        KeyHistory::OtherThanForgotten(print) => (
            lang.blocktrans(
                "Beware: an application of this name was installed before with another key (fingerprint %(fingerprint)s). This one may not come from the same author. Install it only if the author told you that their key changed.",
                [("fingerprint", print.as_str())],
            ),
            true,
        ),
    }
}

/// The type of an application, as the cards say it (msgid).
pub fn kind_message(kind: Kind, web: bool) -> &'static str {
    match (kind, web) {
        (Kind::Page, _) => "Web page",
        (Kind::Service, false) => "Service",
        (Kind::Service, true) => "Service with a web page",
    }
}

fn summary(app: &App, lang: Lang, admitted: &Admitted, source: &str, token: String) -> Summary {
    let checked = &admitted.checked;
    let manifest = &checked.manifest;
    let applis = &app.settings.external.applis;
    let installed = applis::read(applis, checked.name.as_str(), Origin::External)
        .ok()
        .map(|appli| appli.manifest.version);
    let not_newer = installed
        .as_deref()
        .is_some_and(|installed| externes::is_newer(&manifest.version, installed) != Some(true));
    let (key_message, key_warning) = key_message(lang, &admitted.history);
    Summary {
        token,
        name: checked.name.to_string(),
        title: manifest.title.of(lang).to_owned(),
        description: manifest.description.of(lang).to_owned(),
        author: manifest.author.clone(),
        homepage: manifest.homepage.clone(),
        version: manifest.version.clone(),
        kind: kind_message(manifest.kind, manifest.web),
        update: installed,
        not_newer,
        fingerprint: checked.key.fingerprint(),
        key_message,
        key_warning,
        folder: applis.join(checked.name.as_str()).display().to_string(),
        files: checked
            .files
            .iter()
            .map(|file| FileLine {
                path: file.path.clone(),
                size: size(lang, file.data.len()),
            })
            .collect(),
        units: vec![checked.name.service_unit()],
        total: size(lang, checked.size()),
        source: source.to_owned(),
    }
}

/// Why a publication is refused, in the language of the interface: one
/// message per refusal, then its detail.
fn refusal_message(lang: Lang, refusal: &Refusal) -> Html {
    let msgid = match refusal {
        Refusal::Sums => {
            "SHA256SUMS is not as expected (one line: the sum and the name of the archive)."
        }
        Refusal::Key(_) => "auteur.pub is not an Ed25519 public key.",
        Refusal::Signature(_) => {
            "The signature (SHA256SUMS.sig) is not valid: the publication is not signed by the key given with it."
        }
        Refusal::KeyChanged { .. } => {
            "This application is installed with another key of its author: an update signed by another key is refused. Uninstall it first if you trust the new key."
        }
        Refusal::KeptKey(_) => "The key kept for this application cannot be read.",
        Refusal::ArchiveSum => "The archive does not match its sum in SHA256SUMS.",
        Refusal::TooLarge(_) => "The publication is too large.",
        Refusal::Archive(_) => {
            "The archive cannot be read (a gzip tar is expected), or holds too many files."
        }
        Refusal::Entry { .. } => {
            "The archive is refused: only plain files and folders, at safe paths."
        }
        Refusal::Layout(_) => "The archive must hold one folder, named after the application.",
        Refusal::ArchiveName { .. } => {
            "The archive is not named after the application and its version."
        }
        Refusal::Manifest(_) => "The manifest of the application is missing or invalid.",
        Refusal::WebPage(_) => {
            "An application installed from an address can only be a service, without web page: its page would be served with the interface, where it could read your settings and act in your name."
        }
        Refusal::Program(_) => "The program of the application is missing from the archive.",
        Refusal::NotArm(_) => {
            "The program is not built for the rabbit (static ARMv6 program, hard float)."
        }
        Refusal::Delivered(_) => {
            "An application of this name is delivered with nabz: this one cannot replace it."
        }
    };
    let detail = refusal.to_string();
    lang.blocktrans(
        "%(lead)s (%(detail)s)",
        [("lead", lang.gettext(msgid)), ("detail", detail.as_str())],
    )
}

/// Why a publication could not be downloaded, in the language of the
/// interface. A failure to connect says nothing more (no probing of the
/// local network); its reason goes to the log of nabweb-rs.
fn fetch_message(lang: Lang, error: &FetchError) -> Html {
    let text = |msgid: &str| Html(lang.gettext(msgid).to_owned());
    match error {
        FetchError::Refused(refusal) => refusal_message(lang, refusal),
        FetchError::Address => text(
            "This is not a valid address: https://…, 500 characters at most, without user, query or fragment.",
        ),
        FetchError::NotHttps => {
            text("Only https:// addresses are accepted, redirections included.")
        }
        FetchError::Private(host) => lang.blocktrans(
            "%(host)s is an address of the local network or of the rabbit: refused (the local network can be allowed below, never the rabbit itself).",
            [("host", host.as_str())],
        ),
        FetchError::Redirections => text("Too many redirections."),
        FetchError::Status(file, status) => {
            let status = status.to_string();
            lang.blocktrans(
                "%(file)s: the server answered %(status)s.",
                [("file", file.as_str()), ("status", status.as_str())],
            )
        }
        FetchError::TooLarge(file) => {
            lang.blocktrans("%(file)s is too large.", [("file", file.as_str())])
        }
        FetchError::Unreachable(_) => text("The download failed: the server cannot be reached, or did not answer in time."),
    }
}

/// A random token, the identity of a summary.
fn new_token() -> Result<String, AppError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| anyhow::anyhow!("random: {error}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// POST: an action of the card (see [`Action`]).
pub async fn act(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<ActionForm>,
) -> Result<Response, AppError> {
    let lang = crate::app::page_lang(&app).await;
    let settings = Settings::read(&app.settings.external.settings);
    let failed = |error: String| {
        tracing::warn!(action = ?form.action, error, "installation from an address");
        Some(lang.blocktrans("The command failed: %(error)s", [("error", error.as_str())]))
    };
    if matches!(form.action, Action::Check | Action::Install) && !settings.install_from_address {
        let message = Html(
            lang.gettext("Installation from an address is forbidden: allow it first.")
                .to_owned(),
        );
        let card = render(&app, &session, Stage::Address, String::new(), Some(message)).await?;
        return Ok((StatusCode::FORBIDDEN, card).into_response());
    }
    if form.action == Action::AllowInstallFromAddress && form.understood.is_none() {
        let message = Html(
            lang.gettext("Tick the box to say that you understood the risk.")
                .to_owned(),
        );
        return render(&app, &session, Stage::Address, String::new(), Some(message)).await;
    }
    if form.action.gives_rights() && !app.auth.confirm(&session, form.password.as_deref()).await {
        let message = Html(
            lang.gettext("Give the password of the interface to confirm.")
                .to_owned(),
        );
        return render(&app, &session, Stage::Address, form.address, Some(message)).await;
    }
    let (stage, address, error) = match form.action {
        Action::Check => check(&app, lang, settings, &form.address).await?,
        Action::Install => install(&app, lang, &form.token, form.any_version.is_some()).await,
        Action::Cancel => {
            *pending(&app) = None;
            (Stage::Address, String::new(), None)
        }
        action => {
            let Some((setting, on)) = action.setting() else {
                return Ok(StatusCode::BAD_REQUEST.into_response());
            };
            if setting == Setting::InstallFromAddress && !on {
                *pending(&app) = None;
            }
            let request = format!("{} {}", setting.key(), externes::yes_no(on));
            let result = {
                let _one_at_a_time = app.unit_actions.lock().await;
                app.privileged
                    .appli_tool(&request, Vec::new(), SETTING_WAIT)
                    .await
            };
            (
                Stage::Address,
                form.address.clone(),
                result.err().and_then(failed),
            )
        }
    };
    render(&app, &session, stage, address, error).await
}

/// Downloads and admits the publication at `address`: its summary, or why
/// it is refused.
async fn check(
    app: &App,
    lang: Lang,
    settings: Settings,
    address: &str,
) -> Result<(Stage, String, Option<Html>), AppError> {
    let refused = |message: Html| Ok((Stage::Address, address.to_owned(), Some(message)));
    let Ok(_one_verification) = app.verifying.try_acquire() else {
        return refused(Html(
            lang.gettext("Another publication is being checked: try again in a moment.")
                .to_owned(),
        ));
    };
    // The publication waiting is forgotten before the next one is
    // downloaded: never two in memory (MemoryMax of nabweb.service).
    *pending(app) = None;
    let folder = match crate::fetch::publication_folder(address) {
        Ok(folder) => folder,
        Err(error) => return refused(fetch_message(lang, &error)),
    };
    let source = folder.to_string();
    let publication = match Fetcher::new(settings.private_addresses)
        .fetch(&folder)
        .await
    {
        Ok(publication) => publication,
        Err(error) => {
            tracing::warn!(source, %error, "installation from an address");
            return refused(fetch_message(lang, &error));
        }
    };
    // Unpacking and checking take a while on a Pi Zero: off the one thread
    // of the server.
    let nabz = app.settings.applis_dir.clone();
    let external = app.settings.external.clone();
    let (publication, admitted) = tokio::task::spawn_blocking(move || {
        let admitted = externes::admit(&publication, &nabz, &external);
        (publication, admitted)
    })
    .await
    .map_err(|error| anyhow::anyhow!("verification: {error}"))?;
    let admitted = match admitted {
        Ok(admitted) => admitted,
        Err(refusal) => {
            tracing::warn!(source, %refusal, "installation from an address");
            return refused(refusal_message(lang, &refusal));
        }
    };
    let token = new_token()?;
    let summary = summary(app, lang, &admitted, &source, token.clone());
    *pending(app) = Some(Pending {
        token,
        source,
        publication,
        name: admitted.checked.name.clone(),
        title: admitted.checked.manifest.title.of(lang).to_owned(),
        at: Instant::now(),
    });
    Ok((Stage::Confirm(Box::new(summary)), address.to_owned(), None))
}

/// Installs the publication waiting under `token`, through the tool.
async fn install(
    app: &App,
    lang: Lang,
    token: &str,
    any_version: bool,
) -> (Stage, String, Option<Html>) {
    let taken = {
        let mut waiting = pending(app);
        match waiting.as_ref() {
            Some(pending) if pending.token == token => waiting.take(),
            _ => None,
        }
    };
    let Some(pending) = taken else {
        let message =
            lang.gettext("This verification is no longer valid: check the address again.");
        return (
            Stage::Address,
            String::new(),
            Some(Html(message.to_owned())),
        );
    };
    let Pending {
        source,
        publication,
        name,
        title,
        ..
    } = pending;
    let installed = applis::read(
        &app.settings.external.applis,
        name.as_str(),
        Origin::External,
    )
    .ok();
    let result = {
        let _one_at_a_time = app.unit_actions.lock().await;
        let running = match &installed {
            Some(appli) => matches!(
                unit_state(&app.settings.systemctl, &appli.main_unit()).await,
                Unit::Installed { running: true, .. }
            ),
            None => false,
        };
        let request = format!(
            "{} {name}",
            if any_version { "reinstall" } else { "install" }
        );
        // The publication moves into the input of the tool, freed once
        // written.
        let pieces = externes::encode(&source, publication);
        app.privileged
            .appli_tool(&request, pieces, INSTALL_WAIT)
            .await
            .map(|()| running)
    };
    match result {
        Ok(running) => {
            tracing::info!(%name, source, "third-party application installed");
            let msgid = match (&installed, running) {
                (None, _) => {
                    "%(title)s is installed, stopped: start it from its card (reload the page)."
                }
                (Some(_), true) => "%(title)s is updated and started again.",
                (Some(_), false) => "%(title)s is updated, still stopped.",
            };
            let message = lang.blocktrans(msgid, [("title", title.as_str())]);
            (Stage::Installed(message), String::new(), None)
        }
        Err(error) => {
            tracing::warn!(%name, error, "installation from an address");
            let message = lang.blocktrans(
                "The installation failed: %(error)s",
                [("error", error.as_str())],
            );
            (Stage::Address, source, Some(message))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_text};
    use crate::auth::tests::PASSWORD;
    use crate::externes::tests::{Author, example, paths_in};
    use axum::body::Body;
    use axum::http::Request;
    use axum::http::header::{CONTENT_TYPE, COOKIE, HOST, ORIGIN};
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    fn executable(path: &Path, script: &str) -> anyhow::Result<()> {
        std::fs::write(path, script)?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
        Ok(())
    }

    /// The interface with its settings in `directory`, and a fake sudo
    /// that writes the request of the tool (its first line) to
    /// `requests`, the rest of its input to `input`, and applies the
    /// settings as the tool would.
    fn test_app(directory: &Path, settings: &str) -> anyhow::Result<TestApp> {
        let paths = paths_in(directory);
        std::fs::write(&paths.settings, settings)?;
        let conf = paths.settings.display();
        let dir = directory.display();
        executable(
            &directory.join("sudo"),
            &format!(
                "#!/bin/sh\n\
                 [ \"$*\" = '{tool}' ] || exit 1\n\
                 IFS=' ' read -r action argument\n\
                 echo \"$action $argument\" >> '{dir}/requests'\n\
                 cat > '{dir}/input'\n\
                 case \"$action $argument\" in\n\
                 'install_from_address yes') echo install_from_address=yes > '{conf}';;\n\
                 'install_from_address no') echo install_from_address=no > '{conf}';;\n\
                 'install potager') echo 'refusé' >&2; exit 2;;\n\
                 esac\n",
                tool = crate::commands::APPLI_TOOL,
            ),
        )?;
        let directory = directory.to_owned();
        TestApp::new(move |settings| {
            settings.sudo = vec![directory.join("sudo").to_string_lossy().into_owned()];
            settings.external = paths_in(&directory);
            settings.applis_dir = directory.join("applis");
            settings.systemctl = directory.join("systemctl");
        })
    }

    fn requests(directory: &Path) -> String {
        std::fs::read_to_string(directory.join("requests")).unwrap_or_default()
    }

    async fn post(test: &TestApp, fields: &[(&str, &str)]) -> anyhow::Result<String> {
        body_text(test.post_form("/services/externes", fields).await?).await
    }

    fn waiting(test: &TestApp, publication: &Publication, name: &AppliName) {
        *pending(&test.app) = Some(Pending {
            token: "jeton".to_owned(),
            source: "https://potager.example/v1/".to_owned(),
            publication: publication.clone(),
            name: name.clone(),
            title: "Clignote".to_owned(),
            at: Instant::now(),
        });
    }

    #[tokio::test]
    async fn interdite_par_defaut() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let test = test_app(directory.path(), "")?;
        let card = body_text(test.get("/services/externes").await?).await?;
        // No database: French, the default locale.
        assert!(
            card.contains("data-action=\"allow-install-from-address\""),
            "{card}"
        );
        assert!(!card.contains("name=\"address\""), "{card}");
        // Checking and installing refused (403, said in the card), nothing
        // downloaded or run.
        for action in ["check", "install"] {
            let response = test
                .post_form(
                    "/services/externes",
                    &[
                        ("action", action),
                        ("address", "https://potager.example/v1/"),
                    ],
                )
                .await?;
            assert_eq!(response.status(), StatusCode::FORBIDDEN, "{action}");
            let card = body_text(response).await?;
            assert!(card.contains("est interdite"), "{card}");
        }
        // Allowed only with the box ticked and the password.
        let unticked = post(
            &test,
            &[
                ("action", "allow-install-from-address"),
                ("password", PASSWORD),
            ],
        )
        .await?;
        assert!(unticked.contains("Cochez la case"), "{unticked}");
        let without_password = post(
            &test,
            &[
                ("action", "allow-install-from-address"),
                ("understood", "on"),
            ],
        )
        .await?;
        assert!(
            without_password.contains("mot de passe"),
            "{without_password}"
        );
        let wrong = post(
            &test,
            &[
                ("action", "allow-install-from-address"),
                ("understood", "on"),
                ("password", "faux"),
            ],
        )
        .await?;
        assert!(wrong.contains("mot de passe"), "{wrong}");
        assert_eq!(requests(directory.path()), "");
        let allowed = post(
            &test,
            &[
                ("action", "allow-install-from-address"),
                ("understood", "on"),
                ("password", PASSWORD),
            ],
        )
        .await?;
        assert_eq!(requests(directory.path()), "install_from_address yes\n");
        assert!(allowed.contains("name=\"address\""), "{allowed}");
        // Within the five minutes, the password is not asked again.
        assert!(!allowed.contains("name=\"password\""), "{allowed}");
        let forbidden = post(&test, &[("action", "forbid-install-from-address")]).await?;
        assert!(
            forbidden.contains("data-action=\"allow-install-from-address\""),
            "{forbidden}"
        );
        Ok(())
    }

    /// As the other cards: a session and the CSRF token of the page.
    #[tokio::test]
    async fn session_et_csrf() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let test = test_app(directory.path(), "install_from_address=yes\n")?;
        let (cookie, _) = test.login()?;
        let request = |cookie: Option<&str>, body: &str| {
            let mut request = Request::post("/services/externes")
                .header(HOST, "lapin.local")
                .header(ORIGIN, "http://lapin.local")
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded");
            if let Some(cookie) = cookie {
                request = request.header(COOKIE, cookie);
            }
            request.body(Body::from(body.to_owned()))
        };
        let forbid = "action=forbid-install-from-address";
        let without_session = test.send(request(None, forbid)?).await?;
        assert_eq!(without_session.status(), StatusCode::UNAUTHORIZED);
        let without_token = test.send(request(Some(&cookie), forbid)?).await?;
        assert_eq!(without_token.status(), StatusCode::FORBIDDEN);
        let (_, token) = test.login()?;
        let other_site = Request::post("/services/externes")
            .header(HOST, "lapin.local")
            .header(ORIGIN, "http://evil.example")
            .header(COOKIE, &cookie)
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(format!("csrfmiddlewaretoken={token}&{forbid}")))?;
        assert_eq!(test.send(other_site).await?.status(), StatusCode::FORBIDDEN);
        assert_eq!(requests(directory.path()), "");
        Ok(())
    }

    #[tokio::test]
    async fn adresses_refusees() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let test = test_app(directory.path(), "install_from_address=yes\n")?;
        let http = post(
            &test,
            &[
                ("action", "check"),
                ("address", "http://potager.example/v1/"),
            ],
        )
        .await?;
        assert!(http.contains("https://"), "{http}");
        let private = format!("https://{}/v1/", std::net::Ipv4Addr::new(192, 168, 1, 20));
        let private = post(&test, &[("action", "check"), ("address", &private)]).await?;
        assert!(private.contains("réseau local"), "{private}");
        let long = format!("https://potager.example/{}", "a".repeat(600));
        let long = post(&test, &[("action", "check"), ("address", &long)]).await?;
        assert!(long.contains("500 caractères"), "{long}");
        // Nothing waits, nothing installed.
        let install = post(
            &test,
            &[
                ("action", "install"),
                ("token", "x"),
                ("password", PASSWORD),
            ],
        )
        .await?;
        assert!(install.contains("plus valable"), "{install}");
        assert_eq!(requests(directory.path()), "");
        Ok(())
    }

    /// A new verification forgets the publication waiting first, even if it
    /// fails: never two publications in memory.
    #[tokio::test]
    async fn nouvelle_verification_oublie_l_attente() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let test = test_app(directory.path(), "install_from_address=yes\n")?;
        let publication = example(&Author::new(5)?, &[])?;
        let name = AppliName::parse("clignote").ok_or_else(|| anyhow::anyhow!("name"))?;
        waiting(&test, &publication, &name);
        let refused = post(
            &test,
            &[
                ("action", "check"),
                ("address", "http://potager.example/v2/"),
            ],
        )
        .await?;
        assert!(refused.contains("https://"), "{refused}");
        assert!(pending(&test.app).is_none());
        Ok(())
    }

    /// One verification at a time: the second is refused politely.
    #[tokio::test]
    async fn une_verification_a_la_fois() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let test = test_app(directory.path(), "install_from_address=yes\n")?;
        let _busy = test.app.verifying.try_acquire()?;
        let refused = post(
            &test,
            &[
                ("action", "check"),
                ("address", "https://potager.example/v1/"),
            ],
        )
        .await?;
        assert!(refused.contains("Une autre publication"), "{refused}");
        Ok(())
    }

    /// A publication verified, then installed through the tool with the
    /// publication on its standard input and the password; a token of
    /// another summary leaves it waiting.
    #[tokio::test]
    async fn confirmation_puis_installation() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let test = test_app(directory.path(), "install_from_address=yes\n")?;
        let author = Author::new(5)?;
        let publication = example(&author, &[])?;
        let admitted = externes::admit(
            &publication,
            &directory.path().join("applis"),
            &paths_in(directory.path()),
        )?;
        let lang = Lang::French;
        let summary = summary(
            &test.app,
            lang,
            &admitted,
            "https://potager.example/v1/",
            "jeton".to_owned(),
        );
        assert_eq!(summary.units, ["nabz-appli-clignote.service"]);
        assert_eq!(summary.kind, "Service");
        assert!(summary.update.is_none() && !summary.not_newer && summary.key_warning);
        let name = admitted.checked.name.clone();
        waiting(&test, &publication, &name);
        // Without the password: refused, still waiting.
        let without = post(&test, &[("action", "install"), ("token", "jeton")]).await?;
        assert!(without.contains("mot de passe"), "{without}");
        assert!(pending(&test.app).is_some());
        let refused = post(
            &test,
            &[
                ("action", "install"),
                ("token", "autre"),
                ("password", PASSWORD),
            ],
        )
        .await?;
        assert!(refused.contains("plus valable"), "{refused}");
        assert_eq!(requests(directory.path()), "");
        assert!(
            pending(&test.app).is_some(),
            "a wrong token leaves it waiting"
        );
        let installed = post(
            &test,
            &[
                ("action", "install"),
                ("token", "jeton"),
                ("password", PASSWORD),
            ],
        )
        .await?;
        assert!(installed.contains("Clignote est installée"), "{installed}");
        assert_eq!(requests(directory.path()), "install clignote\n");
        let input = std::fs::read(directory.path().join("input"))?;
        let (source, read) = externes::decode(&mut input.as_slice())?;
        assert_eq!(
            (source.as_str(), read),
            ("https://potager.example/v1/", publication.clone())
        );
        // Used once.
        let again = post(&test, &[("action", "install"), ("token", "jeton")]).await?;
        assert!(again.contains("plus valable"), "{again}");
        // Expired after a quarter of an hour.
        waiting(&test, &publication, &name);
        let at = pending(&test.app)
            .as_ref()
            .map(|pending| pending.at)
            .ok_or_else(|| anyhow::anyhow!("pending"))?;
        let expired = |now| {
            pending(&test.app)
                .as_ref()
                .is_some_and(|pending| pending.expired(now))
        };
        assert!(!expired(at + PENDING_FOR - Duration::from_secs(1)));
        assert!(expired(at + PENDING_FOR));
        // A version not newer: installed again only if asked.
        std::fs::remove_file(directory.path().join("requests"))?;
        waiting(&test, &publication, &name);
        post(
            &test,
            &[
                ("action", "install"),
                ("token", "jeton"),
                ("any_version", "on"),
            ],
        )
        .await?;
        assert_eq!(requests(directory.path()), "reinstall clignote\n");
        Ok(())
    }

    #[tokio::test]
    async fn echec_de_l_outil() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let test = test_app(directory.path(), "install_from_address=yes\n")?;
        let publication = example(&Author::new(5)?, &[])?;
        let name = AppliName::parse("potager").ok_or_else(|| anyhow::anyhow!("name"))?;
        waiting(&test, &publication, &name);
        let failed = post(
            &test,
            &[
                ("action", "install"),
                ("token", "jeton"),
                ("password", PASSWORD),
            ],
        )
        .await?;
        assert!(failed.contains("a échoué : refusé"), "{failed}");
        Ok(())
    }

    #[test]
    fn tailles() {
        assert_eq!(size(Lang::English, 12), "12 bytes");
        assert_eq!(size(Lang::English, 2048), "2 KiB");
        assert_eq!(size(Lang::English, 3 << 20), "3.0 MiB");
        assert_eq!(size(Lang::French, 12), "12 o");
        assert_eq!(size(Lang::French, 2048), "2 Kio");
        assert_eq!(size(Lang::French, 3 << 20), "3.0 Mio");
    }

    /// One message per refusal, none of them the generic one of another.
    #[test]
    fn un_message_par_refus() -> anyhow::Result<()> {
        let name = AppliName::parse("clignote").ok_or_else(|| anyhow::anyhow!("name"))?;
        let refusals = [
            Refusal::Sums,
            Refusal::Key(crate::signature::SignatureError::Pem),
            Refusal::Signature(crate::signature::SignatureError::Invalid),
            Refusal::KeyChanged {
                known: "a".to_owned(),
                new: "b".to_owned(),
            },
            Refusal::KeptKey("x".to_owned()),
            Refusal::ArchiveSum,
            Refusal::TooLarge(1),
            Refusal::Archive("x".to_owned()),
            Refusal::Entry {
                path: "x".to_owned(),
                reason: "y",
            },
            Refusal::Layout("x".to_owned()),
            Refusal::ArchiveName {
                expected: "x".to_owned(),
            },
            Refusal::Manifest("x".to_owned()),
            Refusal::WebPage("x"),
            Refusal::Program("x".to_owned()),
            Refusal::NotArm("x"),
            Refusal::Delivered(name),
        ];
        let messages: std::collections::BTreeSet<String> = refusals
            .iter()
            .map(|refusal| {
                let message = refusal_message(Lang::English, refusal).0;
                message.split(" (").next().unwrap_or_default().to_owned()
            })
            .collect();
        assert_eq!(messages.len(), refusals.len());
        let failed = fetch_message(
            Lang::English,
            &FetchError::Unreachable("connection refused".to_owned()),
        )
        .0;
        assert!(
            !failed.contains("refused") && failed.matches("failed").count() == 1,
            "{failed}"
        );
        Ok(())
    }
}
