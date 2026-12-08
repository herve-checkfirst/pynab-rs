//! The card SSH of the System information page (`/system-info/ssh`): the
//! state of the SSH server of the rabbit (the units of `crate::ssh` that
//! systemd loads: Dropbear on the rabbit, a SysV script, or OpenSSH),
//! Enable and Disable through the tool `nabweb-appli` (sudo), and what the
//! tool did. Enabling asks for the password again (`Auth::confirm`): it
//! opens the rabbit to the network. Disabling while SSH connections are
//! open asks to confirm: they may stay open, but nobody can connect again
//! until SSH is enabled here.

use std::sync::Arc;
use std::time::Duration;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::response::Response;
use serde::Deserialize;

use crate::app::{App, AppError, html};
use crate::auth::Session;
use crate::i18n::{Html, Lang};
use crate::pages::tool_log;
use crate::ssh::SSH_UNITS;
use crate::units::{Unit, unit_state};

const ACTION_WAIT: Duration = Duration::from_secs(30);
/// Lines of the log of the tool shown.
const LOG_LINES: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Action {
    /// Asks for the password.
    Enable,
    /// Asks first if connections are open.
    Disable,
    ConfirmDisable,
    Cancel,
}

#[derive(Debug, Deserialize)]
pub struct ActionForm {
    action: Action,
    #[serde(default)]
    password: Option<String>,
}

#[derive(Template)]
#[template(path = "ssh/card.html")]
struct Card {
    lang: Lang,
    csrf_token: String,
    /// The SSH units systemd loads (those the tool acts upon).
    servers: Vec<&'static str>,
    running: bool,
    enabled: bool,
    /// Enable asks for the password again.
    password_asked: bool,
    /// Disable asked while connections are open: the question.
    confirm: Option<Html>,
    error: Option<Html>,
    log: Vec<tool_log::Line>,
}

async fn render(
    app: &App,
    session: &Session,
    confirm: Option<usize>,
    error: Option<Html>,
) -> Result<Response, AppError> {
    let card = app.card_without_database(session).await;
    let lang = card.lang;
    let mut servers = Vec::new();
    let (mut running, mut enabled) = (false, false);
    for unit in SSH_UNITS {
        // Unknown (masked, or systemctl silent) or missing: left alone, as
        // the tool does.
        if let Unit::Installed {
            running: active,
            enabled: at_boot,
        } = unit_state(&app.settings.systemctl, unit).await
        {
            servers.push(unit);
            running |= active;
            enabled |= at_boot;
        }
    }
    let page = Card {
        csrf_token: card.csrf_token,
        servers,
        running,
        enabled,
        password_asked: !app.auth.recently_confirmed(session),
        confirm: confirm.map(|count| {
            let text = count.to_string();
            lang.blocktrans(
                lang.ngettext(
                    "%(count)s SSH connection is open: it may stay open, but nobody can connect again until SSH is enabled here. Disable SSH?",
                    "%(count)s SSH connections are open: they may stay open, but nobody can connect again until SSH is enabled here. Disable SSH?",
                    count as u64,
                ),
                [("count", text.as_str())],
            )
        }),
        error,
        log: tool_log::tail(&app.settings.external.log, lang, LOG_LINES, tool_log::about_ssh),
        lang,
    };
    html(&page, &card.locale)
}

/// GET: the card.
pub async fn card(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    render(&app, &session, None, None).await
}

/// POST `action=enable|disable|confirm-disable|cancel`.
pub async fn act(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(ActionForm { action, password }): Form<ActionForm>,
) -> Result<Response, AppError> {
    let lang = crate::app::page_lang(&app).await;
    let request = match action {
        Action::Cancel => None,
        Action::Disable => {
            let open = crate::ssh::open_connections();
            if open > 0 {
                return render(&app, &session, Some(open), None).await;
            }
            Some("ssh off")
        }
        Action::ConfirmDisable => Some("ssh off"),
        Action::Enable => {
            if !app.auth.confirm(&session, password.as_deref()).await {
                let message = lang.gettext("Give the password of the interface to confirm.");
                return render(&app, &session, None, Some(Html(message.to_owned()))).await;
            }
            Some("ssh on")
        }
    };
    let mut error = None;
    if let Some(request) = request {
        let result = {
            let _one_at_a_time = app.unit_actions.lock().await;
            app.privileged
                .appli_tool(request, Vec::new(), ACTION_WAIT)
                .await
        };
        match result {
            Ok(()) => tracing::info!(?action, "ssh"),
            Err(failure) => {
                tracing::warn!(?action, error = failure, "ssh");
                error = Some(lang.blocktrans(
                    "The command failed: %(error)s",
                    [("error", failure.as_str())],
                ));
            }
        }
    }
    render(&app, &session, None, error).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_text};
    use crate::auth::tests::PASSWORD;
    use std::os::unix::fs::PermissionsExt;

    /// Without database (French), a fake systemctl: Dropbear known as on
    /// the rabbit (a SysV script: generated, enabled by is-enabled), the
    /// socket of OpenSSH masked; a fake sudo writing its requests.
    #[tokio::test]
    async fn carte_et_actions() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let dir = directory.path().display();
        let executable = |name: &str, script: String| -> anyhow::Result<()> {
            let path = directory.path().join(name);
            std::fs::write(&path, script)?;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
            Ok(())
        };
        executable(
            "systemctl",
            format!(
                "#!/bin/sh\n\
                 case \"$*\" in\n\
                 'is-enabled dropbear.service') cat '{dir}/enabled';;\n\
                 *dropbear.service) cat '{dir}/state';;\n\
                 *ssh.socket) printf 'LoadState=masked\\nActiveState=inactive\\nUnitFileState=masked\\n';;\n\
                 *) printf 'LoadState=not-found\\nActiveState=inactive\\nUnitFileState=\\n';;\n\
                 esac\n"
            ),
        )?;
        let generated = "LoadState=loaded\nActiveState=active\nUnitFileState=generated\n";
        std::fs::write(directory.path().join("state"), generated)?;
        std::fs::write(directory.path().join("enabled"), "enabled\n")?;
        executable(
            "sudo",
            format!(
                "#!/bin/sh\n[ \"$*\" = '{}' ] || exit 1\ncat >> '{dir}/requests'\n",
                crate::commands::APPLI_TOOL
            ),
        )?;
        let place = directory.path().to_owned();
        let test = TestApp::new(move |settings| {
            settings.systemctl = place.join("systemctl");
            settings.sudo = vec![place.join("sudo").to_string_lossy().into_owned()];
            settings.external = crate::externes::tests::paths_in(&place);
        })?;
        let card = body_text(test.get("/system-info/ssh").await?).await?;
        assert!(card.contains("dropbear.service"), "{card}");
        assert!(
            !card.contains("ssh.socket") && !card.contains("ssh.service"),
            "{card}"
        );
        assert!(card.contains("Démarré"), "{card}");
        assert!(card.contains("démarre avec le lapin"), "{card}");
        assert!(card.contains("data-action=\"disable\""), "{card}");
        assert!(!card.contains("data-action=\"enable\""), "{card}");
        test.post_form("/system-info/ssh", &[("action", "confirm-disable")])
            .await?;
        // Enable: only with the password.
        let refused = body_text(
            test.post_form("/system-info/ssh", &[("action", "enable")])
                .await?,
        )
        .await?;
        assert!(refused.contains("mot de passe"), "{refused}");
        test.post_form(
            "/system-info/ssh",
            &[("action", "enable"), ("password", PASSWORD)],
        )
        .await?;
        test.post_form("/system-info/ssh", &[("action", "cancel")])
            .await?;
        let requests = std::fs::read_to_string(directory.path().join("requests"))?;
        assert_eq!(requests, "ssh off\nssh on\n");
        let refused = test
            .post_form("/system-info/ssh", &[("action", "restart")])
            .await?;
        assert!(refused.status().is_client_error());
        // Disabled at boot (is-enabled), stopped: Enable offered.
        std::fs::write(directory.path().join("enabled"), "disabled\n")?;
        std::fs::write(
            directory.path().join("state"),
            "LoadState=loaded\nActiveState=inactive\nUnitFileState=generated\n",
        )?;
        let stopped = body_text(test.get("/system-info/ssh").await?).await?;
        assert!(stopped.contains("data-action=\"enable\""), "{stopped}");
        assert!(stopped.contains("Arrêté"), "{stopped}");
        assert!(
            stopped.contains("ne démarre pas avec le lapin"),
            "{stopped}"
        );
        Ok(())
    }

    #[test]
    fn connexions_au_pluriel() {
        let one = Lang::French.ngettext(
            "%(count)s SSH connection is open: it may stay open, but nobody can connect again until SSH is enabled here. Disable SSH?",
            "%(count)s SSH connections are open: they may stay open, but nobody can connect again until SSH is enabled here. Disable SSH?",
            1,
        );
        assert!(one.contains("connexion SSH est ouverte"), "{one}");
    }
}
