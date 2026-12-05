//! The card MQTT (new in nabweb-rs, no Django model): the broker that nabz
//! connects to, and the discovery by Home Assistant (nabz-rs/src/mqtt).
//! Saved in nabmqttd_config (migration 0002), then nabz is told (SIGUSR1).
//!
//! The password is never sent back to the page: an empty field keeps it,
//! unless the destination changes (broker, port, TLS, CA or user: the password
//! must be typed again, never sent to another broker).

use std::collections::HashMap;
use std::sync::Arc;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::response::Response;
use tokio_postgres::Client;

use crate::app::{App, AppError, html};
use crate::auth::Session;
use crate::db;
use crate::i18n::Lang;

const MAX_CA: usize = 16 * 1024;
/// Bounds of the columns of nabmqttd_config (migration 0002_mqtt), the
/// same as nabz (src/mqtt/topics.rs).
const MAX_BASE_TOPIC: usize = 128;
const MAX_DISCOVERY_PREFIX: usize = 64;

async fn ensure(db: &Client) -> Result<(), AppError> {
    db::singleton(
        db,
        "INSERT INTO nabmqttd_config (id) VALUES (1) ON CONFLICT (id) DO NOTHING",
    )
    .await?;
    Ok(())
}

/// The settings, as the card shows them (never the password itself).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Config {
    enabled: bool,
    host: String,
    port: i32,
    tls: bool,
    ca: String,
    username: String,
    has_password: bool,
    base_topic: String,
    discovery: bool,
    discovery_prefix: String,
    allow_reboot: bool,
}

impl Config {
    /// Where the password goes: a change asks for it again (the CA too: it
    /// says which broker is trusted).
    fn destination(&self) -> (&str, i32, bool, &str, &str) {
        (&self.host, self.port, self.tls, &self.username, &self.ca)
    }
}

#[derive(Template)]
#[template(path = "nabmqttd/settings.html")]
struct Card {
    lang: Lang,
    csrf_token: String,
    error: Option<String>,
    saved: bool,
    config: Config,
    /// Unencrypted to a broker that is not on the local network.
    clear_text_warning: bool,
}

async fn config(db: &Client) -> Result<Config, AppError> {
    let row = db
        .query_one(
            "SELECT enabled, host, port, tls, ca, username, password <> '', base_topic, discovery, \
             discovery_prefix, allow_reboot FROM nabmqttd_config WHERE id = 1",
            &[],
        )
        .await?;
    Ok(Config {
        enabled: row.try_get(0)?,
        host: row.try_get(1)?,
        port: row.try_get(2)?,
        tls: row.try_get(3)?,
        ca: row.try_get(4)?,
        username: row.try_get(5)?,
        has_password: row.try_get(6)?,
        base_topic: row.try_get(7)?,
        discovery: row.try_get(8)?,
        discovery_prefix: row.try_get(9)?,
        allow_reboot: row.try_get(10)?,
    })
}

/// A broker on the local network (or the rabbit itself): its name ends in
/// .local or .lan, has no dot, or is a private or loopback address.
fn local_host(host: &str) -> bool {
    if let Ok(address) = host.trim_matches(['[', ']']).parse::<std::net::IpAddr>() {
        return match address {
            std::net::IpAddr::V4(v4) => v4.is_private() || v4.is_loopback() || v4.is_link_local(),
            std::net::IpAddr::V6(v6) => {
                v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local()
            }
        };
    }
    !host.contains('.') || host.ends_with(".local") || host.ends_with(".lan")
}

/// A host name or an address: letters, digits, `.`, `-`, `:` (IPv6), at
/// most 253 characters.
fn valid_host(host: &str) -> bool {
    (1..=253).contains(&host.len())
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'))
}

/// A topic written in the card: no wildcard, no empty level, no leading or
/// trailing `/`, no control character, at most `max` bytes (the same rule
/// as nabz, src/mqtt/topics.rs).
fn valid_topic(topic: &str, max: usize) -> bool {
    !topic.is_empty()
        && topic.len() <= max
        && topic.split('/').all(|level| !level.is_empty())
        && !topic.contains(['+', '#'])
        && !topic.chars().any(char::is_control)
}

async fn render(
    app: &App,
    session: &Session,
    error: Option<String>,
    saved: bool,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    ensure(&db).await?;
    let config = config(&db).await?;
    let card = app.card(session).await?;
    let clear_text_warning =
        config.enabled && !config.tls && !config.host.is_empty() && !local_host(&config.host);
    html(
        &Card {
            lang: card.lang,
            csrf_token: card.csrf_token,
            error,
            saved,
            config,
            clear_text_warning,
        },
        &card.locale,
    )
}

pub async fn settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    render(&app, &session, None, false).await
}

/// The form, checked: Err(msgid) when a field is not valid.
fn checked(form: &HashMap<String, String>) -> Result<Config, &'static str> {
    let text = |name: &str| form.get(name).map_or("", |value| value.trim()).to_owned();
    let checked_box = |name: &str| form.get(name).is_some_and(|value| value == "on");
    let config = Config {
        enabled: checked_box("enabled"),
        host: text("host"),
        port: text("port")
            .parse()
            .map_err(|_| "The port is a number from 1 to 65535.")?,
        tls: checked_box("tls"),
        ca: form
            .get("ca")
            .map_or("", |ca| ca.trim())
            .replace("\r\n", "\n"),
        username: text("username"),
        has_password: false,
        base_topic: text("base_topic").trim_matches('/').to_owned(),
        discovery: checked_box("discovery"),
        discovery_prefix: text("discovery_prefix").trim_matches('/').to_owned(),
        allow_reboot: checked_box("allow_reboot"),
    };
    if (config.enabled || !config.host.is_empty()) && !valid_host(&config.host) {
        return Err("The broker is a host name or an address.");
    }
    if !(1..=65535).contains(&config.port) {
        return Err("The port is a number from 1 to 65535.");
    }
    if config.ca.len() > MAX_CA
        || !config.ca.is_empty() && !config.ca.contains("-----BEGIN CERTIFICATE-----")
    {
        return Err("The CA is one or more certificates in PEM (-----BEGIN CERTIFICATE-----).");
    }
    if config.username.chars().count() > 128 || config.username.chars().any(char::is_control) {
        return Err("The user name is too long or holds control characters.");
    }
    if !config.base_topic.is_empty() && !valid_topic(&config.base_topic, MAX_BASE_TOPIC)
        || !config.discovery_prefix.is_empty()
            && !valid_topic(&config.discovery_prefix, MAX_DISCOVERY_PREFIX)
    {
        return Err(
            "A topic has levels separated by /, without + nor # (the prefix: 64 characters at most).",
        );
    }
    Ok(config)
}

pub async fn save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let lang = Lang::of_locale(&app.locale().await?);
    ensure(&db).await?;
    let config = match checked(&form) {
        Ok(config) => config,
        Err(msgid) => {
            return render(&app, &session, Some(lang.gettext(msgid).to_owned()), false).await;
        }
    };
    let password = form.get("password").map_or("", String::as_str);
    if password.chars().count() > 256 || password.chars().any(char::is_control) {
        let error = lang
            .gettext("The password is too long or holds control characters.")
            .to_owned();
        return render(&app, &session, Some(error), false).await;
    }
    // A new password wins; else the saved one is kept, unless forgotten or
    // unless it would go to another destination.
    let before = self::config(&db).await?;
    let forget_password = password.is_empty()
        && (form
            .get("forget_password")
            .is_some_and(|value| value == "on")
            || before.destination() != config.destination());
    db.execute(
        "UPDATE nabmqttd_config SET enabled = $1, host = $2, port = $3, tls = $4, ca = $5, \
         username = $6, base_topic = $7, discovery = $8, discovery_prefix = $9, \
         allow_reboot = $12, \
         password = CASE WHEN $10 THEN '' WHEN $11 = '' THEN password ELSE $11 END WHERE id = 1",
        &[
            &config.enabled,
            &config.host,
            &config.port,
            &config.tls,
            &config.ca,
            &config.username,
            &config.base_topic,
            &config.discovery,
            &config.discovery_prefix,
            &forget_password,
            &password,
            &config.allow_reboot,
        ],
    )
    .await?;
    app.privileged.reload("nabmqttd").await;
    render(&app, &session, None, true).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(fields: &[(&str, &str)]) -> HashMap<String, String> {
        fields
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn local_hosts() {
        for host in [
            "homeassistant",
            "10.41.0.2",
            "169.254.10.20",
            "127.0.0.1",
            "ha.local",
            "[fd00::1]",
        ] {
            assert!(local_host(host), "{host}");
        }
        for host in ["broker.example.org", "8.8.8.8", "2001:db8::1"] {
            assert!(!local_host(host), "{host}");
        }
    }

    #[test]
    fn checked_forms() {
        let valid = checked(&form(&[
            ("enabled", "on"),
            ("host", " homeassistant "),
            ("port", "1883"),
            ("base_topic", "/maison/lapin/"),
            ("discovery", "on"),
            ("discovery_prefix", "homeassistant"),
        ]));
        assert_eq!(valid.as_ref().map(|c| c.host.as_str()), Ok("homeassistant"));
        assert_eq!(
            valid.as_ref().map(|c| c.base_topic.as_str()),
            Ok("maison/lapin")
        );
        assert_eq!(
            valid.as_ref().map(|c| (c.tls, c.discovery)),
            Ok((false, true))
        );
        let long_prefix = "a".repeat(MAX_DISCOVERY_PREFIX + 1);
        for refused in [
            vec![("enabled", "on"), ("host", ""), ("port", "1883")],
            vec![("host", "ha;rm"), ("port", "1883")],
            vec![("host", "ha"), ("port", "0")],
            vec![("host", "ha"), ("port", "x")],
            vec![("host", "ha"), ("port", "1883"), ("base_topic", "a/#")],
            vec![
                ("host", "ha"),
                ("port", "1883"),
                ("discovery_prefix", "a//b"),
            ],
            vec![
                ("host", "ha"),
                ("port", "1883"),
                ("ca", "pas un certificat"),
            ],
            vec![
                ("host", "ha"),
                ("port", "1883"),
                ("discovery_prefix", &long_prefix),
            ],
        ] {
            assert!(checked(&form(&refused)).is_err(), "{refused:?}");
        }
        // Disabled and empty: accepted (the card as it comes).
        assert!(checked(&form(&[("port", "8883")])).is_ok());
        let prefix = "a".repeat(MAX_DISCOVERY_PREFIX);
        assert!(checked(&form(&[("port", "8883"), ("discovery_prefix", &prefix)])).is_ok());
        let reboot = checked(&form(&[("port", "8883"), ("allow_reboot", "on")]));
        assert_eq!(reboot.map(|config| config.allow_reboot), Ok(true));
    }

    /// The saved password stays with its broker: kept when only the topic
    /// changes, dropped when the broker changes, replaced by a new one.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn password_follows_the_broker() -> anyhow::Result<()> {
        use crate::app::tests::TestApp;
        use axum::body::Body;
        // A database of its own, migrated (the shared one is Django's until
        // test-web.sh adopts it, after these tests).
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_carte_mqtt").await?;
        crate::migrate::migrate(&mut db).await?;
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_carte_mqtt");
        })?;
        let save = |body: &str| -> anyhow::Result<axum::extract::Request> {
            Ok(test
                .request("POST", "/nabmqttd/settings")?
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(body.to_owned()))?)
        };
        let password = || async {
            let row = db
                .query_one(
                    "SELECT password, allow_reboot FROM nabmqttd_config WHERE id = 1",
                    &[],
                )
                .await?;
            Ok::<_, anyhow::Error>((row.try_get::<_, String>(0)?, row.try_get::<_, bool>(1)?))
        };
        let card = "enabled=on&host=ha&port=1883&username=lapin";
        test.send(save(&format!("{card}&password=secret"))?).await?;
        assert_eq!(password().await?, ("secret".to_owned(), false));
        test.send(save(&format!(
            "{card}&base_topic=maison%2Flapin&allow_reboot=on"
        ))?)
        .await?;
        assert_eq!(password().await?, ("secret".to_owned(), true));
        let page = crate::app::tests::body_text(test.send(save(card)?).await?).await?;
        assert!(!page.contains("secret"), "the password is never sent back");
        test.send(save("enabled=on&host=autre&port=1883&username=lapin")?)
            .await?;
        assert_eq!(password().await?.0, "");
        let both =
            "enabled=on&host=autre&port=1883&username=lapin&password=neuf&forget_password=on";
        test.send(save(both)?).await?;
        assert_eq!(password().await?.0, "neuf");
        Ok(())
    }

    #[test]
    fn destinations() {
        let config = |host: &str, tls: bool| {
            checked(&form(&[
                ("host", host),
                ("port", "8883"),
                ("tls", if tls { "on" } else { "" }),
            ]))
        };
        let first = config("ha", true);
        assert_eq!(
            first.as_ref().map(Config::destination),
            config("ha", true).as_ref().map(Config::destination)
        );
        assert_ne!(
            first.as_ref().map(Config::destination),
            config("broker.example.org", true)
                .as_ref()
                .map(Config::destination)
        );
        assert_ne!(
            first.as_ref().map(Config::destination),
            config("ha", false).as_ref().map(Config::destination)
        );
    }
}
