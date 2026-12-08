//! Home and Services pages (pynab: `NabWebView`, `NabWebServicesView`,
//! nabweb/views.py): the settings cards are loaded by the page itself.
//!
//! New in nabweb-rs, the card of the language also changes the password of
//! the interface: nabweb-rs cannot write its file (`/etc/pynab`), so it
//! makes the Argon2id hash of the new password and hands it to the tool
//! `nabweb-password` through sudo (`commands::PASSWORD_TOOL`). The new hash
//! ends every session.

use std::sync::Arc;
use std::time::Duration;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Deserialize;
use serde_json::json;

use crate::app::{App, AppError, Page, html, json_error};
use crate::auth::{
    MAXIMUM_PASSWORD_CHARS, MINIMUM_PASSWORD_CHARS, Session, expired_session_cookie, hash_password,
};
use crate::commands::PASSWORD_TOOL;
use crate::db;
use crate::i18n::{Html, LANGUAGES, Lang};
use crate::services::{CardPage, cards_of};

/// nabd is told that the locale changed; its answer is not needed.
const CONFIG_UPDATE_WAIT: Duration = Duration::from_secs(2);

/// A choice of the language list.
pub struct LocaleChoice {
    code: &'static str,
    name: &'static str,
    selected: bool,
}

#[derive(Template)]
#[template(path = "index.html")]
struct Index {
    page: Page,
    locales: Vec<LocaleChoice>,
    services: Vec<&'static str>,
    /// Why the password was not changed.
    password_error: Option<Html>,
}

#[derive(Template)]
#[template(path = "services.html")]
struct Services {
    page: Page,
    /// Addresses of the cards: the services, the third-party applications
    /// installed (`crate::applis`), the installation from an address
    /// (`pages/externes.rs`).
    cards: Vec<String>,
}

pub async fn index(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    render_index(&app, &session, &locale, None)
}

#[derive(Deserialize)]
pub struct LocaleForm {
    locale: Option<String>,
    #[serde(flatten)]
    password: PasswordFields,
}

/// The password block of the card: the new password and its confirmation
/// empty, the password stays.
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct PasswordFields {
    pub current_password: String,
    pub new_password: String,
    pub confirm_password: String,
}

/// What became of the password.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordChange {
    /// Nothing asked: the password stays.
    Kept,
    /// Changed: every session ends.
    Changed,
}

/// Why the password was not changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordRefusal {
    WrongCurrent,
    Mismatch,
    TooShort,
    TooLong,
    /// The hash or its writing failed (logged).
    NotSaved,
}

impl PasswordRefusal {
    fn message(self, lang: Lang) -> Html {
        let text = |msgid: &str| Html(lang.gettext(msgid).to_owned());
        match self {
            PasswordRefusal::WrongCurrent => text("The current password is wrong."),
            PasswordRefusal::Mismatch => text("The new password and its confirmation differ."),
            PasswordRefusal::TooShort => lang.blocktrans(
                "The new password needs at least %(count)s characters.",
                [("count", MINIMUM_PASSWORD_CHARS.to_string().as_str())],
            ),
            PasswordRefusal::TooLong => lang.blocktrans(
                "The new password may have %(count)s characters at most.",
                [("count", MAXIMUM_PASSWORD_CHARS.to_string().as_str())],
            ),
            PasswordRefusal::NotSaved => {
                text("The password could not be saved (see the journal of nabweb).")
            }
        }
    }
}

/// The password block: `Kept` if the new password and its confirmation are
/// empty (the browser may fill in the current one), else `Changed` or why
/// not. A wrong current password holds the next attempts a while
/// (`Auth::check_password`). The password itself never leaves this
/// process: the tool gets its hash, on its standard input.
pub async fn change_password(
    app: &App,
    fields: PasswordFields,
) -> Result<PasswordChange, PasswordRefusal> {
    let PasswordFields {
        current_password,
        new_password,
        confirm_password,
    } = fields;
    if new_password.is_empty() && confirm_password.is_empty() {
        return Ok(PasswordChange::Kept);
    }
    if new_password != confirm_password {
        return Err(PasswordRefusal::Mismatch);
    }
    let count = new_password.chars().count();
    if count < MINIMUM_PASSWORD_CHARS {
        return Err(PasswordRefusal::TooShort);
    }
    if count > MAXIMUM_PASSWORD_CHARS {
        return Err(PasswordRefusal::TooLong);
    }
    // Until the new hash is written: a second change at the same time
    // checks its current password against the new one.
    let _change = app.auth.changes.lock().await;
    if !app.auth.check_password(current_password).await {
        tracing::warn!("password not changed: wrong current password");
        return Err(PasswordRefusal::WrongCurrent);
    }
    let hashed = tokio::task::spawn_blocking(move || hash_password(&new_password)).await;
    let hash = match hashed.map_err(anyhow::Error::from).and_then(|hash| hash) {
        Ok(hash) => hash,
        Err(error) => {
            tracing::error!("password not changed: {error:#}");
            return Err(PasswordRefusal::NotSaved);
        }
    };
    let input = format!("{hash}\n");
    if let Err(error) = app.privileged.run(&[PASSWORD_TOOL], Some(&input)).await {
        tracing::error!("password not changed: {error:#}");
        return Err(PasswordRefusal::NotSaved);
    }
    tracing::info!("password changed: every session ends");
    Ok(PasswordChange::Changed)
}

/// The language form of the home page, and the password block.
pub async fn set_locale(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<LocaleForm>,
) -> Result<Response, AppError> {
    if let Some(locale) = form.locale {
        // Django saved any text; nabd builds paths of sounds with it.
        if !LANGUAGES.iter().any(|(code, _)| *code == locale) {
            return Ok(json_error(StatusCode::BAD_REQUEST, "locale: unknown"));
        }
        db::set_locale(&*app.db.client().await?, &locale).await?;
        let packet = json!({"type": "config-update", "service": "nabd", "slot": "locale"});
        if let Err(error) = app.nabd.request(packet, CONFIG_UPDATE_WAIT, false).await {
            tracing::info!(%error, "locale not sent to nabd");
        }
    }
    let locale = app.locale().await?;
    match change_password(&app, form.password).await {
        Ok(PasswordChange::Kept) => render_index(&app, &session, &locale, None),
        // The session ended with the old password.
        Ok(PasswordChange::Changed) => Ok(crate::pages::login::see_other(
            "/login?changed=true",
            &expired_session_cookie(),
        )),
        Err(refusal) => {
            let error = refusal.message(Lang::of_locale(&locale));
            render_index(&app, &session, &locale, Some(error))
        }
    }
}

fn render_index(
    app: &App,
    session: &Session,
    locale: &str,
    password_error: Option<Html>,
) -> Result<Response, AppError> {
    let page = app.page(locale, session, "/");
    let locales = LANGUAGES
        .iter()
        .map(|(code, name)| LocaleChoice {
            code,
            name: page.lang.gettext(name),
            selected: *code == locale,
        })
        .collect();
    let index = Index {
        page,
        locales,
        services: cards_of(CardPage::Home),
        password_error,
    };
    html(&index, locale)
}

pub async fn services(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let services = cards_of(CardPage::Services)
        .into_iter()
        .map(|service| format!("/{service}/settings"));
    let folders = crate::applis::Folders::of(&app.settings);
    let mut names: Vec<crate::applis::AppliName> = crate::applis::installed(&folders)
        .into_iter()
        .map(|appli| appli.name)
        .chain(crate::applis::incomplete(&folders))
        .collect();
    names.sort();
    let applis = names
        .into_iter()
        .map(|name| format!("/services/applis/{name}"));
    let services = Services {
        page: app.page(&locale, &session, "/services/"),
        cards: services
            .chain(applis)
            .chain(std::iter::once("/services/externes".to_owned()))
            .collect(),
    };
    html(&services, &locale)
}

#[cfg(test)]
mod tests {
    use super::{PasswordChange, PasswordFields, PasswordRefusal, change_password};
    use crate::app::tests::{TestApp, body_text};
    use crate::auth::MAXIMUM_PASSWORD_CHARS;
    use crate::auth::tests::PASSWORD;
    use crate::db;
    use axum::http::StatusCode;
    use axum::http::header::{CONTENT_LANGUAGE, LOCATION};

    const NEW: &str = "radis-roses-789";

    fn fields(current: &str, new: &str, confirm: &str) -> PasswordFields {
        PasswordFields {
            current_password: current.to_owned(),
            new_password: new.to_owned(),
            confirm_password: confirm.to_owned(),
        }
    }

    /// The application with a fake tool that writes the hash it reads
    /// where nabweb-rs reads the password.
    fn with_fake_tool() -> anyhow::Result<TestApp> {
        TestApp::new(|settings| {
            let file = settings.password_file.clone();
            settings.sudo = vec![
                "sh".to_owned(),
                "-c".to_owned(),
                format!("cat > '{}'", file.display()),
                "sh".to_owned(),
            ];
        })
    }

    #[tokio::test]
    async fn password_refusals() -> anyhow::Result<()> {
        let test = with_fake_tool()?;
        let app = &test.app;
        assert_eq!(
            change_password(app, fields("", "", "")).await,
            Ok(PasswordChange::Kept)
        );
        assert_eq!(
            change_password(app, fields(PASSWORD, NEW, "radis-roses-780")).await,
            Err(PasswordRefusal::Mismatch)
        );
        assert_eq!(
            change_password(app, fields(PASSWORD, "radis", "radis")).await,
            Err(PasswordRefusal::TooShort)
        );
        assert_eq!(
            change_password(app, fields("navets-456", NEW, NEW)).await,
            Err(PasswordRefusal::WrongCurrent)
        );
        let long = "r".repeat(MAXIMUM_PASSWORD_CHARS + 1);
        assert_eq!(
            change_password(app, fields(PASSWORD, &long, &long)).await,
            Err(PasswordRefusal::TooLong)
        );
        // Only the current one (filled in by the browser): the password
        // stays, without a refusal.
        assert_eq!(
            change_password(app, fields(PASSWORD, "", "")).await,
            Ok(PasswordChange::Kept)
        );
        assert_eq!(
            change_password(app, fields("navets-456", "", "")).await,
            Ok(PasswordChange::Kept)
        );
        assert_eq!(
            change_password(app, fields(PASSWORD, "", NEW)).await,
            Err(PasswordRefusal::Mismatch)
        );
        // Nothing changed: the session still holds.
        assert!(test.login().is_ok());
        // A failing tool: not saved, the password stays.
        let broken = TestApp::new(|_| {})?;
        assert_eq!(
            change_password(&broken.app, fields(PASSWORD, NEW, NEW)).await,
            Err(PasswordRefusal::NotSaved)
        );
        assert!(broken.app.auth.check_password(PASSWORD.into()).await);
        Ok(())
    }

    #[tokio::test]
    async fn password_changed_through_the_tool() -> anyhow::Result<()> {
        let test = with_fake_tool()?;
        assert_eq!(
            change_password(&test.app, fields(PASSWORD, NEW, NEW)).await,
            Ok(PasswordChange::Changed)
        );
        let hash = std::fs::read_to_string(&test.app.settings.password_file)?;
        assert!(
            hash.starts_with("$argon2id$") && hash.ends_with('\n'),
            "{hash}"
        );
        assert!(!hash.contains(NEW));
        assert!(test.app.auth.check_password(NEW.into()).await);
        assert!(!test.app.auth.check_password(PASSWORD.into()).await);
        // The session of the old password is over.
        assert!(test.login().is_err());
        Ok(())
    }

    #[tokio::test]
    async fn two_changes_at_once() -> anyhow::Result<()> {
        let test = with_fake_tool()?;
        let other = "navets-verts-456";
        let (first, second) = tokio::join!(
            change_password(&test.app, fields(PASSWORD, NEW, NEW)),
            change_password(&test.app, fields(PASSWORD, other, other)),
        );
        // The second one checks its current password against the new one.
        assert_eq!(first, Ok(PasswordChange::Changed));
        assert_eq!(second, Err(PasswordRefusal::WrongCurrent));
        assert!(test.app.auth.check_password(NEW.into()).await);
        Ok(())
    }

    #[tokio::test]
    async fn password_form_needs_the_csrf_token() -> anyhow::Result<()> {
        let test = with_fake_tool()?;
        let (cookie, _) = test.login()?;
        let forged = axum::extract::Request::post("/")
            .header("host", "lapin.local")
            .header("cookie", cookie)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(axum::body::Body::from(format!(
                "current_password={PASSWORD}&new_password={NEW}&confirm_password={NEW}"
            )))?;
        assert_eq!(test.send(forged).await?.status(), StatusCode::FORBIDDEN);
        assert!(test.app.auth.check_password(PASSWORD.into()).await);
        Ok(())
    }

    /// The tool refuses anything but an Argon2id hash in PHC form, with the
    /// parameters of `hash_password` (those of `argon2::Params::default()`).
    #[test]
    fn the_tool_checks_the_hash() -> anyhow::Result<()> {
        use std::io::Write;
        let tool = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("nabweb-password");
        let check = |input: &str| -> anyhow::Result<bool> {
            let mut child = std::process::Command::new("sh")
                .arg(&tool)
                .arg("--verifier")
                .stdin(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .spawn()?;
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(input.as_bytes())?;
            }
            Ok(child.wait()?.success())
        };
        let real = crate::auth::hash_password(NEW)?;
        assert!(check(&format!("{real}\n"))?, "{real}");
        // The parameters of the script are those of nabweb-rs.
        let params = argon2::Params::default();
        let prefix = format!(
            "$argon2id$v=19$m={},t={},p={}$",
            params.m_cost(),
            params.t_cost(),
            params.p_cost()
        );
        assert!(real.starts_with(&prefix), "{real}");
        let script = std::fs::read_to_string(&tool)?;
        assert!(
            script.contains(&format!("\nPARAMETRES='{prefix}'\n")),
            "{prefix}"
        );
        let long = format!("$argon2id$v=19$m=19456,t=2,p=1$c2Fs${}", "A".repeat(240));
        for bad in [
            "",
            "\n",
            "radis-roses-789\n",
            "$argon2i$v=19$m=19456,t=2,p=1$c2Fs$aGFzaA\n",
            "$argon2id$v=19$m=19456,t=2,p=1$c2Fs$aGFz aA\n",
            "$argon2id$v=19$m=19456,t=2,p=1$c2Fs$aGFzaA\nsecond line\n",
            "$argon2id$v=19$m=19456,t=2,p=1$$\n",
            "$argon2id$v=19$m=1;reboot,t=2,p=1$c2Fs$aGFzaA\n",
            // Other parameters: 4 GiB of memory for each login.
            "$argon2id$v=19$m=4194303,t=2,p=1$c2Fs$aGFzaA\n",
            "$argon2id$v=19$m=19456,t=2,p=1$c2Fs$aGFzaA$aGFzaA\n",
            "$argon2id$v=19$m=19456,t=2,p=1$c2Fs$\n",
            long.as_str(),
        ] {
            assert!(!check(bad)?, "{bad:?}");
        }
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn home_and_language() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        let response = test.get("/").await?;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[CONTENT_LANGUAGE], "fr-fr");
        let page = body_text(response).await?;
        // The default locale of the rabbit, saved on first read.
        assert!(
            page.contains("<option value=\"fr_FR\" selected>Français</option>"),
            "{page}"
        );
        assert!(page.contains("Anglais des États-Unis"));
        assert!(page.contains("data-url=\"/nabclockd/settings\""));
        assert!(!page.contains("data-url=\"/nabmastodond/settings\""));
        assert!(page.contains("<a class=\"nav-link active\" href=\"#\">Accueil"));
        let (_, token) = test.login()?;
        assert!(page.contains(&format!("<meta name=\"csrf-token\" content=\"{token}\">")));

        let response = test.post_form("/", &[("locale", "en_GB")]).await?;
        assert_eq!(response.headers()[CONTENT_LANGUAGE], "en-gb");
        let page = body_text(response).await?;
        assert!(page.contains("<option value=\"en_GB\" selected>British English</option>"));
        let db = test.app.db.client().await?;
        assert_eq!(db::locale(&db).await?, "en_GB");

        let response = test.post_form("/", &[("locale", "../../etc")]).await?;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(db::locale(&db).await?, "en_GB");
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn password_in_the_language_card() -> anyhow::Result<()> {
        let test = TestApp::with_database(|settings| {
            let file = settings.password_file.clone();
            settings.sudo = vec![
                "sh".to_owned(),
                "-c".to_owned(),
                format!("cat > '{}'", file.display()),
                "sh".to_owned(),
            ];
        })
        .await?;
        let page = body_text(test.get("/").await?).await?;
        assert!(page.contains("Langue et mot de passe"), "{page}");
        assert!(page.contains("name=\"new_password\""), "{page}");
        let form = |current: &'static str, new: &'static str, confirm: &'static str| {
            [
                ("locale", "fr_FR"),
                ("current_password", current),
                ("new_password", new),
                ("confirm_password", confirm),
            ]
        };
        let refused = test
            .post_form("/", &form(PASSWORD, NEW, "autre-chose-1"))
            .await?;
        assert_eq!(refused.status(), StatusCode::OK);
        let page = body_text(refused).await?;
        assert!(
            page.contains("<div class=\"alert alert-danger\" role=\"alert\">Le nouveau mot de passe et sa confirmation diffèrent.</div>"),
            "{page}"
        );
        let refused = body_text(test.post_form("/", &form("navets-456", NEW, NEW)).await?).await?;
        assert!(
            refused.contains("Le mot de passe actuel est faux."),
            "{refused}"
        );
        // A change of language with the current password filled in by the
        // browser: the language changes, the password stays.
        let english = test
            .post_form(
                "/",
                &[
                    ("locale", "en_US"),
                    ("current_password", PASSWORD),
                    ("new_password", ""),
                    ("confirm_password", ""),
                ],
            )
            .await?;
        assert_eq!(english.status(), StatusCode::OK);
        let page = body_text(english).await?;
        assert!(!page.contains("alert-danger"), "{page}");
        assert_eq!(db::locale(&*test.app.db.client().await?).await?, "en_US");
        assert!(test.app.auth.check_password(PASSWORD.into()).await);
        let changed = test.post_form("/", &form(PASSWORD, NEW, NEW)).await?;
        assert_eq!(changed.status(), StatusCode::SEE_OTHER);
        assert_eq!(changed.headers()[LOCATION], "/login?changed=true");
        assert!(test.app.auth.check_password(NEW.into()).await);
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn services_page() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        db::set_locale(&*test.app.db.client().await?, "en_US").await?;
        let page = body_text(test.get("/services/").await?).await?;
        let cards: Vec<&str> = page
            .split("data-url=\"/")
            .skip(1)
            .filter_map(|rest| rest.split_once('/').map(|(service, _)| service))
            .collect();
        let mut expected = crate::services::cards_of(crate::services::CardPage::Services);
        // Then the card of the installation from an address.
        expected.push("services");
        assert_eq!(cards, expected);
        assert!(page.contains("data-url=\"/services/externes\""));
        assert!(page.contains("<title>Nabaztag configuration :: Services</title>"));
        // The general settings are on the Home page.
        let home = body_text(test.get("/").await?).await?;
        let cards: Vec<&str> = home
            .split("data-url=\"/")
            .skip(1)
            .filter_map(|rest| rest.split_once('/').map(|(service, _)| service))
            .collect();
        assert_eq!(
            cards,
            ["nabclockd", "nabmessagesd", "nabtelegramd", "nabmqttd"]
        );
        assert!(home.contains("id=\"language-settings\""));
        Ok(())
    }
}
