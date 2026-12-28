//! The row Automations of the Connections page (new in nabz 1.15, no
//! Django model): n8n, Node-RED, Home Assistant without MQTT, Make… both
//! ways (nabz-rs/src/automations). Saved in nabautomationsd_config
//! (migration 0019), then nabz is told (SIGUSR1).
//!
//! - From the rabbit to the automation: the address of its webhook, and the
//!   secret of the signatures, made here and shown once (nabz keeps it to
//!   sign; the page never shows it again).
//! - From the automation to the rabbit: the HTTP address of the rabbit
//!   (off by default), and its token, made here and shown once; only its
//!   SHA-256 is kept.
//!
//! A new secret or a new token (actions `new_secret`, `new_token`) replaces
//! the old one at once.

use std::collections::HashMap;
use std::sync::Arc;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::http::HeaderMap;
use axum::response::Response;
use nabweb_settings::secret::{hex, token_hash};
use tokio_postgres::Client;

use crate::app::{App, AppError, html};
use crate::auth::Session;
use crate::db;
use crate::i18n::Lang;

/// The bound of the column webhook_url (migration 0019): longer than
/// `nabtags::MAX_URL`, a webhook may carry a long query.
const MAX_WEBHOOK_URL: usize = 2048;
/// The path of the HTTP address on the rabbit (nabz-rs/src/automations/api.rs).
const COMMAND_PATH: &str = "/api/command";

async fn ensure(db: &Client) -> Result<(), AppError> {
    db::singleton(db, "nabautomationsd_config").await?;
    Ok(())
}

/// The row, as the card shows it (never the secret nor the token).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Config {
    enabled: bool,
    webhook_url: String,
    has_secret: bool,
    commands: bool,
    has_token: bool,
    allow_reboot: bool,
}

/// What has just been made, shown once.
#[derive(Debug, Default)]
struct Made {
    secret: Option<String>,
    token: Option<String>,
}

#[derive(Template)]
#[template(path = "nabautomationsd/settings.html")]
struct Card {
    lang: Lang,
    csrf_token: String,
    error: Option<String>,
    saved: bool,
    config: Config,
    made: Made,
    /// The host of the webhook, for the summary of the row.
    webhook_host: String,
    /// The address the automation calls (`http://<the rabbit>/api/command`).
    command_url: String,
    /// The events go in clear text to a server that is not on the local
    /// network.
    clear_text_warning: bool,
}

async fn config(db: &Client) -> Result<Config, AppError> {
    let row = db
        .query_one(
            "SELECT enabled, webhook_url, webhook_secret <> '', commands, token_hash <> '', \
             allow_reboot FROM nabautomationsd_config WHERE id = 1",
            &[],
        )
        .await?;
    Ok(Config {
        enabled: row.try_get(0)?,
        webhook_url: row.try_get(1)?,
        has_secret: row.try_get(2)?,
        commands: row.try_get(3)?,
        has_token: row.try_get(4)?,
        allow_reboot: row.try_get(5)?,
    })
}

/// A new secret or token: 32 bytes of the system's generator, in
/// hexadecimal.
fn new_secret() -> Result<String, AppError> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| anyhow::anyhow!("random: {error}"))?;
    Ok(hex(&bytes))
}

/// The address of a webhook: empty (none), or http(s) with a host that is
/// not the rabbit itself; Err(msgid) otherwise.
fn checked_url(text: &str) -> Result<String, &'static str> {
    const REFUSED: &str = "This address is not valid: paste the full address given by the automation, which starts with http:// or https:// (not the address of the rabbit itself).";
    let text = text.trim();
    if text.is_empty() {
        return Ok(String::new());
    }
    if text.len() > MAX_WEBHOOK_URL || text.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(REFUSED);
    }
    let url = reqwest::Url::parse(text).map_err(|_| REFUSED)?;
    let rabbit = nabweb_settings::address::is_rabbit_host(url.host_str().unwrap_or_default());
    if !matches!(url.scheme(), "http" | "https") || rabbit {
        return Err(REFUSED);
    }
    Ok(text.to_owned())
}

/// The host of the request, as the browser reached the rabbit (only the
/// characters of a host name or an address; else the name by default).
fn rabbit_host(headers: &HeaderMap) -> String {
    headers
        .get(axum::http::header::HOST)
        .and_then(|host| host.to_str().ok())
        .filter(|host| {
            !host.is_empty()
                && host.len() <= 260
                && host
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'))
        })
        .unwrap_or("nabaztag.local")
        .to_owned()
}

/// The card: the row as saved, or, after a refusal, as typed (`typed`:
/// nothing is lost).
async fn render(
    app: &App,
    session: &Session,
    headers: &HeaderMap,
    error: Option<String>,
    saved: bool,
    made: Made,
    typed: Option<Config>,
) -> Result<Response, AppError> {
    let config = match typed {
        Some(config) => config,
        None => {
            let db = app.db.client().await?;
            ensure(&db).await?;
            config(&db).await?
        }
    };
    let card = app.card(session).await?;
    let url = reqwest::Url::parse(&config.webhook_url).ok();
    let webhook_host = url
        .as_ref()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_default();
    let clear_text_warning = url.as_ref().is_some_and(|url| {
        url.scheme() == "http" && !super::mqtt::local_host(url.host_str().unwrap_or_default())
    });
    html(
        &Card {
            lang: card.lang,
            csrf_token: card.csrf_token,
            error,
            saved,
            made,
            webhook_host,
            command_url: format!("http://{}{COMMAND_PATH}", rabbit_host(headers)),
            clear_text_warning,
            config,
        },
        &card.locale,
    )
}

pub async fn settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    render(&app, &session, &headers, None, false, Made::default(), None).await
}

pub async fn save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let lang = Lang::of_locale(&app.locale().await?);
    ensure(&db).await?;
    let checked_box = |name: &str| form.get(name).is_some_and(|value| value == "on");
    let typed_url = form.get("webhook_url").map_or("", String::as_str);
    let commands = checked_box("commands");
    let allow_reboot = checked_box("allow_reboot");
    let action = form.get("action").map_or("", String::as_str);
    let before = config(&db).await?;
    let webhook_url = match checked_url(typed_url) {
        Ok(url) => url,
        Err(msgid) => {
            let error = Some(lang.t(msgid).to_owned());
            // The card again, as typed: the address to correct, the switches.
            let typed = Config {
                enabled: checked_box("enabled"),
                webhook_url: typed_url.to_owned(),
                commands,
                allow_reboot,
                ..before
            };
            let made = Made::default();
            return render(&app, &session, &headers, error, false, made, Some(typed)).await;
        }
    };
    // A new address, or the commands just allowed, switch the row on: they
    // would do nothing with the row off.
    let enabled = checked_box("enabled")
        || (!webhook_url.is_empty() && webhook_url != before.webhook_url)
        || (commands && !before.commands);
    // A secret as soon as there is an address; a token as soon as the
    // commands are on; a new one when asked.
    let mut made = Made::default();
    if action == "new_secret" || (!webhook_url.is_empty() && !before.has_secret) {
        made.secret = Some(new_secret()?);
    }
    if action == "new_token" || (commands && !before.has_token) {
        made.token = Some(new_secret()?);
    }
    let secret = made.secret.clone().unwrap_or_default();
    let hash = made.token.as_deref().map(token_hash).unwrap_or_default();
    db.execute(
        "UPDATE nabautomationsd_config SET enabled = $1, webhook_url = $2, commands = $3, \
         allow_reboot = $4, \
         webhook_secret = CASE WHEN $5 = '' THEN webhook_secret ELSE $5 END, \
         token_hash = CASE WHEN $6 = '' THEN token_hash ELSE $6 END WHERE id = 1",
        &[
            &enabled,
            &webhook_url,
            &commands,
            &allow_reboot,
            &secret,
            &hash,
        ],
    )
    .await?;
    app.privileged.reload("nabautomationsd").await;
    render(&app, &session, &headers, None, true, made, None).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_of_webhooks() {
        for (text, kept) in [
            ("", ""),
            ("  ", ""),
            (
                " https://n8n.example.org/webhook/abc ",
                "https://n8n.example.org/webhook/abc",
            ),
            (
                "http://192.0.2.10:5678/webhook/lapin",
                "http://192.0.2.10:5678/webhook/lapin",
            ),
            (
                "http://homeassistant.local:8123/api/webhook/lapin",
                "http://homeassistant.local:8123/api/webhook/lapin",
            ),
        ] {
            assert_eq!(checked_url(text).as_deref(), Ok(kept), "{text}");
        }
        let long = format!("https://example.org/{}", "a".repeat(MAX_WEBHOOK_URL));
        for refused in [
            "n8n.example.org/webhook",
            "ftp://example.org/x",
            "file:///etc/passwd",
            "http://localhost/api/command",
            "http://LOCALHOST:80/",
            "http://127.0.0.1/api/command",
            "http://[::1]/",
            "http://0.0.0.0/",
            // The same rule as nabz: its link, the IPv4 within IPv6.
            "http://169.254.1.1/",
            "http://[fe80::1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://127.1/",
            "https://example.org/a b",
            "https://example.org/a\nb",
            long.as_str(),
        ] {
            assert!(checked_url(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn secrets() -> Result<(), AppError> {
        let one = new_secret()?;
        assert_eq!(one.len(), 64);
        assert!(one.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(one, new_secret()?);
        Ok(())
    }

    #[test]
    fn hosts_of_the_rabbit() {
        let headers = |host: &str| {
            let mut headers = HeaderMap::new();
            if let Ok(value) = host.parse() {
                headers.insert(axum::http::header::HOST, value);
            }
            headers
        };
        assert_eq!(rabbit_host(&headers("nabaztag.local")), "nabaztag.local");
        assert_eq!(rabbit_host(&headers("192.0.2.7:8080")), "192.0.2.7:8080");
        assert_eq!(rabbit_host(&headers("a\"><script>")), "nabaztag.local");
        assert_eq!(rabbit_host(&HeaderMap::new()), "nabaztag.local");
    }

    /// The secret and the token: made when needed, shown once, kept as
    /// nabz needs them (the secret as it is, the token by its hash), made
    /// again when asked; never sent back to the page.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn secrets_shown_once() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_text};
        use axum::body::Body;
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_carte_automatisations").await?;
        crate::migrate::migrate(&mut db).await?;
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_carte_automatisations");
        })?;
        let save = |body: &str| -> anyhow::Result<axum::extract::Request> {
            Ok(test
                .request("POST", "/nabautomationsd/settings")?
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(body.to_owned()))?)
        };
        let row = || async {
            let row = db
                .query_one(
                    "SELECT webhook_secret, token_hash, commands FROM nabautomationsd_config",
                    &[],
                )
                .await?;
            Ok::<_, anyhow::Error>((
                row.try_get::<_, String>(0)?,
                row.try_get::<_, String>(1)?,
                row.try_get::<_, bool>(2)?,
            ))
        };
        let enabled = || async {
            let row = db
                .query_one("SELECT enabled FROM nabautomationsd_config", &[])
                .await?;
            Ok::<_, anyhow::Error>(row.try_get::<_, bool>(0)?)
        };
        // Nothing asked: nothing made.
        test.send(save("")?).await?;
        assert_eq!(row().await?, (String::new(), String::new(), false));
        assert!(!enabled().await?);
        // An address, the row off: its secret, shown in the answer, and the
        // row switched on (else nothing would be sent).
        let url = "webhook_url=https%3A%2F%2Fn8n.example.org%2Fwebhook%2Fx";
        let page = body_text(test.send(save(url)?).await?).await?;
        let (secret, hash, _) = row().await?;
        assert_eq!(secret.len(), 64);
        assert!(page.contains(&secret));
        assert!(hash.is_empty());
        assert!(enabled().await?);
        // The row switched off, the same address: it stays off.
        test.send(save(url)?).await?;
        assert!(!enabled().await?);
        // Saved again: kept, and not shown.
        let page = body_text(test.send(save(&format!("enabled=on&{url}"))?).await?).await?;
        assert_eq!(row().await?.0, secret);
        assert!(!page.contains(&secret));
        let page = body_text(test.get("/nabautomationsd/settings").await?).await?;
        assert!(!page.contains(&secret));
        // The commands on: a token, shown once, kept by its hash only.
        let page = body_text(
            test.send(save(&format!("enabled=on&{url}&commands=on"))?)
                .await?,
        )
        .await?;
        let (_, hash, commands) = row().await?;
        assert!(commands);
        let token = page
            .split("data-copy=\"")
            .filter_map(|part| part.split('"').next())
            .find(|value| value.len() == 64 && token_hash(value) == hash)
            .map(str::to_owned);
        assert!(token.is_some(), "{page}");
        assert!(!page.contains(&hash));
        // A new token: the old one is replaced.
        test.send(save(&format!(
            "enabled=on&{url}&commands=on&action=new_token"
        ))?)
        .await?;
        assert_ne!(row().await?.1, hash);
        // A new secret.
        test.send(save(&format!("enabled=on&{url}&action=new_secret"))?)
            .await?;
        assert_ne!(row().await?.0, secret);
        // A refused address: nothing saved, the card shows what was typed,
        // the field marked invalid.
        let page = body_text(
            test.send(save(
                "enabled=on&webhook_url=http%3A%2F%2F127.0.0.1%2Fapi%2Fcommand&allow_reboot=on",
            )?)
            .await?,
        )
        .await?;
        assert!(page.contains("role=\"alert\""), "{page}");
        assert!(
            page.contains("value=\"http://127.0.0.1/api/command\""),
            "{page}"
        );
        assert!(page.contains("aria-invalid=\"true\""), "{page}");
        assert!(page.contains("name=\"allow_reboot\" checked"), "{page}");
        let kept = db
            .query_one(
                "SELECT webhook_url, allow_reboot FROM nabautomationsd_config",
                &[],
            )
            .await?;
        assert_eq!(
            kept.try_get::<_, String>(0)?,
            "https://n8n.example.org/webhook/x"
        );
        assert!(!kept.try_get::<_, bool>(1)?);
        Ok(())
    }
}
