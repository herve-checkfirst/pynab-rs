//! Card of the Telegram bot (pynab: nabtelegramd/views.py): its token (checked
//! with `getMe`), the paired accounts, and one-time pairing codes. The bot
//! itself runs in nabz.

use std::collections::HashMap;
use std::sync::Arc;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::response::Response;
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};
use tokio_postgres::Client;

use crate::app::{App, AppError, html};
use crate::auth::Session;
use crate::dates;
use crate::db;
use crate::http::json_limited;
use crate::i18n::{Html, Lang, interpolate};

/// Same alphabet as the codes of the message server: no 0/O, 1/I/L.
const PAIRING_ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
const PAIRING_MINUTES: i64 = 15;

/// Token given by @BotFather: `^\d{5,12}:[A-Za-z0-9_-]{30,50}$`.
fn valid_token(token: &str) -> bool {
    let Some((bot, secret)) = token.split_once(':') else {
        return false;
    };
    (5..=12).contains(&bot.len())
        && bot.bytes().all(|b| b.is_ascii_digit())
        && (30..=50).contains(&secret.len())
        && secret
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// One-time code, e.g. K7PM-Q3XD (8 random characters, 39 bits).
fn new_pairing_code() -> Result<String, AppError> {
    let mut code = String::new();
    while code.len() < 9 {
        let mut byte = [0u8; 1];
        getrandom::fill(&mut byte).map_err(|error| anyhow::anyhow!("random: {error}"))?;
        // Unbiased: only the bytes below a multiple of the alphabet.
        let alphabet = PAIRING_ALPHABET.len();
        if usize::from(byte[0]) < 256 / alphabet * alphabet {
            if code.len() == 4 {
                code.push('-');
            }
            if let Some(&letter) = PAIRING_ALPHABET.get(usize::from(byte[0]) % alphabet) {
                code.push(char::from(letter));
            }
        }
    }
    Ok(code)
}

/// The bot of a token (`getMe`), or the reason of the refusal (without the
/// URL, which holds the token).
async fn get_me(app: &App, token: &str) -> Result<Value, String> {
    let url = format!("{}/bot{token}/getMe", app.settings.telegram_url);
    let response = app
        .http
        .post(url)
        .json(&json!({}))
        .send()
        .await
        .map_err(|_| "Telegram unreachable".to_owned())?;
    let status = response.status().as_u16();
    let data: Value = json_limited(response)
        .await
        .map_err(|_| format!("HTTP {status}"))?;
    if data["ok"] != true {
        return Err(match data["description"].as_str() {
            Some(description) if !description.is_empty() => description.to_owned(),
            _ => format!("HTTP {status}"),
        });
    }
    Ok(data["result"].clone())
}

async fn ensure(db: &Client) -> Result<(), AppError> {
    db::singleton(db, "nabtelegramd_config").await?;
    Ok(())
}

struct Config {
    token: String,
}

pub struct Account {
    id: i64,
    name: String,
    paired_at: String,
}

/// The bot of a saved token whose name Telegram has not given yet.
const BOT_WITHOUT_NAME: &str = "Bot set up, name not known yet";

#[derive(Template)]
#[template(path = "nabtelegramd/settings.html")]
struct Settings {
    lang: Lang,
    csrf_token: String,
    error: Option<String>,
    config: Config,
    bot: Html,
    accounts: Vec<Account>,
    pairing_code: Option<String>,
    /// The link that opens the bot with the code (`/start` sent by Start);
    /// None while the bot's name is not known.
    pairing_link: Option<String>,
    pairing_help: Html,
    pairing_validity: Html,
}

async fn render(app: &App, session: &Session, error: Option<String>) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    ensure(&db).await?;
    let row = db
        .query_one(
            "SELECT token, bot_username, pairing_code, pairing_expires FROM nabtelegramd_config WHERE id = 1",
            &[],
        )
        .await?;
    let (token, bot_username, code): (String, String, String) =
        (row.try_get(0)?, row.try_get(1)?, row.try_get(2)?);
    let expires: Option<Timestamp> = row.try_get(3)?;
    let card = app.card(session).await?;
    let lang = card.lang;
    let mut accounts = Vec::new();
    for account in db
        .query(
            "SELECT id::bigint, name, paired_at FROM nabtelegramd_account ORDER BY paired_at",
            &[],
        )
        .await?
    {
        accounts.push(Account {
            id: account.try_get(0)?,
            name: account.try_get(1)?,
            paired_at: dates::format_utc(lang, account.try_get(2)?, "j F Y"),
        });
    }
    let pending = !code.is_empty() && expires.is_some_and(|expires| Timestamp::now() < expires);
    let link = (!bot_username.is_empty()).then(|| {
        format!(
            "https://t.me/{bot_username}?start={}",
            code.replace('-', "")
        )
    });
    let name = [("name", bot_username.as_str())];
    let settings = Settings {
        csrf_token: card.csrf_token,
        error,
        config: Config { token },
        // Its name comes from Telegram once the token is saved: unknown, the
        // bot is said without it (never "Bot: @").
        bot: if bot_username.is_empty() {
            Html(lang.t(BOT_WITHOUT_NAME).to_owned())
        } else {
            lang.blocktrans(
                "Bot: <a href=\"https://t.me/%(name)s\" target=\"_blank\" rel=\"noopener noreferrer\">@%(name)s</a>",
                name,
            )
        },
        accounts,
        pairing_help: if bot_username.is_empty() {
            Html(
                lang.t("On the phone of the person, send to the bot:")
                    .to_owned(),
            )
        } else {
            lang.blocktrans(
                "On the phone of the person, open the bot in Telegram and press Start; or send to @%(name)s:",
                name,
            )
        },
        pairing_code: pending.then_some(code),
        pairing_link: link,
        pairing_validity: lang.blocktrans(
            "Valid %(minutes)s minutes, for one account.",
            [("minutes", PAIRING_MINUTES.to_string().as_str())],
        ),
        lang,
    };
    html(&settings, &card.locale)
}

pub async fn settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    render(&app, &session, None).await
}

async fn act(
    app: &App,
    db: &Client,
    lang: Lang,
    form: &HashMap<String, String>,
) -> Result<Result<(), String>, AppError> {
    let refuse = |msgid: &str, values: &[(&str, &str)]| Err(interpolate(lang.t(msgid), values));
    ensure(db).await?;
    match form.get("action").map_or("", String::as_str) {
        "token" => {
            let token = form.get("token").map_or("", |token| token.trim());
            if !valid_token(token) {
                return Ok(refuse(
                    "This does not look like a token given by @BotFather.",
                    &[],
                ));
            }
            let bot = match get_me(app, token).await {
                Ok(bot) => bot,
                Err(error) => {
                    return Ok(refuse(
                        "Telegram refused this token: %(error)s",
                        &[("error", &error)],
                    ));
                }
            };
            let username: String = match &bot["username"] {
                Value::String(name) => name.chars().take(64).collect(),
                Value::Null => String::new(),
                other => other.to_string().chars().take(64).collect(),
            };
            db.execute(
                "UPDATE nabtelegramd_config SET token = $1, bot_username = $2, update_offset = NULL WHERE id = 1",
                &[&token, &username],
            )
            .await?;
        }
        "pair" => {
            let expires = Timestamp::now() + SignedDuration::from_mins(PAIRING_MINUTES);
            db.execute(
                "UPDATE nabtelegramd_config SET pairing_code = $1, pairing_expires = $2 WHERE id = 1",
                &[&new_pairing_code()?, &expires],
            )
            .await?;
        }
        "remove" => {
            let Some(id) = form.get("id").and_then(|id| id.trim().parse::<i64>().ok()) else {
                return Ok(refuse("Invalid value", &[]));
            };
            // Its messages not said yet go with it, in the same statement:
            // the access removed, nothing it asked is said.
            db.execute(
                "WITH gone AS (DELETE FROM nabtelegramd_account WHERE id = $1::bigint \
                 RETURNING chat_id) \
                 DELETE FROM nabmessagesd_scheduled WHERE NOT said \
                 AND asked_by IN (SELECT $2::text || chat_id FROM gone)",
                &[&id, &nabvoices::ASKED_BY_TELEGRAM],
            )
            .await?;
        }
        "forget" => {
            db.execute(
                "WITH gone AS (DELETE FROM nabtelegramd_account RETURNING chat_id) \
                 DELETE FROM nabmessagesd_scheduled WHERE NOT said \
                 AND asked_by IN (SELECT $1::text || chat_id FROM gone)",
                &[&nabvoices::ASKED_BY_TELEGRAM],
            )
            .await?;
            db.execute(
                "UPDATE nabtelegramd_config SET token = '', bot_username = '', pairing_code = '', \
                 update_offset = NULL WHERE id = 1",
                &[],
            )
            .await?;
        }
        _ => return Ok(refuse("Unknown action", &[])),
    }
    Ok(Ok(()))
}

pub async fn save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let lang = Lang::of_locale(&app.locale().await?);
    let error = match act(&app, &db, lang, &form).await? {
        Ok(()) => {
            app.privileged.reload("nabtelegramd").await;
            None
        }
        Err(error) => Some(error),
    };
    render(&app, &session, error).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_text};
    use crate::http::tests::serve;
    use axum::routing::post;

    /// A token of the shape Telegram gives, made here: written whole, even
    /// invented, it would pass for a real one (outils/export-public.sh).
    fn token(bot: &str) -> String {
        format!("{bot}:{}", "FAKEtoken_-".repeat(3))
    }

    #[test]
    fn tokens_and_codes() -> anyhow::Result<()> {
        assert!(valid_token(&token("42424")));
        assert!(!valid_token(&token("4242")));
        assert!(!valid_token("42424:FAKEtoken"));
        assert!(!valid_token(&format!("{}/x", token("42424"))));
        assert!(!valid_token(&token("42a24")));
        let code = new_pairing_code().map_err(|e| anyhow::anyhow!("{e:?}"))?;
        assert_eq!(code.len(), 9);
        assert_eq!(code.as_bytes()[4], b'-');
        assert!(
            code.bytes()
                .filter(|b| *b != b'-')
                .all(|b| PAIRING_ALPHABET.contains(&b))
        );
        Ok(())
    }

    /// The messages scheduled by an account, not said yet: deleted with
    /// it (removed, or the bot forgotten); its said ones, another
    /// account's and the card's stay.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn removed_account_takes_its_scheduled_messages_postgres() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        let db = test.app.db.client().await?;
        db.batch_execute(
            "DELETE FROM nabmessagesd_scheduled; DELETE FROM nabtelegramd_account; \
             INSERT INTO nabtelegramd_account (chat_id, name, paired_at) \
             VALUES (42, 'Léa', now()), (7, 'Tom', now()); \
             INSERT INTO nabmessagesd_scheduled (text, at, asked_by, said) VALUES \
             ('Léa à dire', now() + interval '1 day', 'telegram:42', false), \
             ('Léa dit', now(), 'telegram:42', true), \
             ('Tom à dire', now() + interval '1 day', 'telegram:7', false), \
             ('Carte', now() + interval '1 day', 'web', false);",
        )
        .await?;
        let left = || async {
            let rows = db
                .query(
                    "SELECT text::text FROM nabmessagesd_scheduled ORDER BY id",
                    &[],
                )
                .await?;
            rows.iter()
                .map(|row| row.try_get::<_, String>(0))
                .collect::<Result<Vec<String>, _>>()
        };
        let lea: i64 = db
            .query_one(
                "SELECT id::bigint FROM nabtelegramd_account WHERE chat_id = 42",
                &[],
            )
            .await?
            .try_get(0)?;
        let id = lea.to_string();
        let fields = [("action", "remove"), ("id", id.as_str())];
        body_text(test.post_form("/nabtelegramd/settings", &fields).await?).await?;
        assert_eq!(left().await?, ["Léa dit", "Tom à dire", "Carte"]);
        body_text(
            test.post_form("/nabtelegramd/settings", &[("action", "forget")])
                .await?,
        )
        .await?;
        assert_eq!(left().await?, ["Léa dit", "Carte"]);
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn bot_and_accounts() -> anyhow::Result<()> {
        let good = token("42424");
        let path = format!("/bot{good}/getMe");
        let routes = axum::Router::new()
            .route(
                &path,
                post(|| async {
                    axum::Json(json!({"ok": true, "result": {"username": "LapinBot"}}))
                }),
            )
            .fallback(|| async {
                (
                    axum::http::StatusCode::UNAUTHORIZED,
                    axum::Json(json!({"ok": false, "description": "Unauthorized"})),
                )
            });
        let telegram = format!("http://{}", serve(routes).await?);
        let test = TestApp::with_database(|settings| settings.telegram_url = telegram).await?;
        let db = test.app.db.client().await?;
        crate::db::set_locale(&db, "en_US").await?;
        let bad = token("24242");
        let card = body_text(
            test.post_form(
                "/nabtelegramd/settings",
                &[("action", "token"), ("token", &bad)],
            )
            .await?,
        )
        .await?;
        assert!(
            card.contains("Telegram refused this token: Unauthorized"),
            "{card}"
        );
        let card = body_text(
            test.post_form(
                "/nabtelegramd/settings",
                &[("action", "token"), ("token", &good)],
            )
            .await?,
        )
        .await?;
        assert!(card.contains("@LapinBot</a>"), "{card}");
        // The bot named once; no account yet: said in the summary, and the
        // last step at the top, with its button.
        assert_eq!(card.matches("@LapinBot</a>").count(), 1, "{card}");
        assert!(
            card.contains("<span class=\"summary-text\">No account paired</span>"),
            "{card}"
        );
        assert!(
            card.contains("Last step: pair your Telegram account"),
            "{card}"
        );
        assert_eq!(card.matches("data-action=\"pair\"").count(), 1, "{card}");
        // A token whose bot name is not known: the bot said without it.
        db.execute("UPDATE nabtelegramd_config SET bot_username = ''", &[])
            .await?;
        let unnamed = body_text(test.get("/nabtelegramd/settings").await?).await?;
        assert!(
            unnamed.contains("Bot set up, name not known yet"),
            "{unnamed}"
        );
        assert!(!unnamed.contains("@</a>"), "{unnamed}");
        db.execute(
            "UPDATE nabtelegramd_config SET bot_username = 'LapinBot'",
            &[],
        )
        .await?;
        let card = body_text(
            test.post_form("/nabtelegramd/settings", &[("action", "pair")])
                .await?,
        )
        .await?;
        let code = card
            .split_once("<p class=\"data\">/start ")
            .and_then(|(_, rest)| rest.split_once("</p>"))
            .map(|(code, _)| code.to_owned())
            .ok_or_else(|| anyhow::anyhow!("no code\n{card}"))?;
        assert!(
            card.contains(&format!(
                "<a class=\"btn primary\" href=\"https://t.me/LapinBot?start={}\"",
                code.replace('-', "")
            )),
            "{card}"
        );
        assert!(card.contains("Open the bot in Telegram"), "{card}");
        assert!(card.contains("Valid 15 minutes"), "{card}");
        db.execute(
            "INSERT INTO nabtelegramd_account (chat_id, name, paired_at) VALUES (42, 'Élise', '2026-03-05 10:00+00')",
            &[],
        )
        .await?;
        let card = body_text(test.get("/nabtelegramd/settings").await?).await?;
        assert!(
            card.contains("Élise <span class=\"note\">· 5 March 2026</span>"),
            "{card}"
        );
        // An account: named in the summary, no last step any more.
        assert!(
            card.contains("<span class=\"summary-text\">Élise</span>"),
            "{card}"
        );
        assert!(!card.contains("Last step"), "{card}");
        test.post_form("/nabtelegramd/settings", &[("action", "forget")])
            .await?;
        assert!(
            db.query("SELECT id FROM nabtelegramd_account", &[])
                .await?
                .is_empty()
        );
        Ok(())
    }
}
