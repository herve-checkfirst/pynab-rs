//! The Podcasts card (new in nabweb-rs, pynab #22): the RSS feeds the
//! rabbit follows (nabz downloads the latest episode of each,
//! nabz-rs/src/podcasts), and the tags of the application nabpodcastd, which
//! play one. Saved in nabpodcastd_config and nabpodcastd_feed (migration
//! 0004_podcasts, which creates the configuration row), then nabz is told
//! (SIGUSR1) and checks the feeds at once.

use std::collections::HashMap;
use std::sync::Arc;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;
use tokio_postgres::Client;

use crate::app::{App, AppError, html, json_error, page_locale};
use crate::auth::Session;
use crate::i18n::{Html, Lang, escapejs, interpolate};

/// Most podcasts (each keeps one episode on the SD card).
pub const MAX_FEEDS: usize = 10;
/// Longest address of a feed (column `url`).
const MAX_URL: usize = 500;

/// A feed, as the card shows it.
pub struct Feed {
    id: i32,
    name: String,
    url: String,
    title: String,
    downloaded: bool,
    listened: bool,
    /// The problem of the last check, translated (empty: none).
    problem: String,
}

#[derive(Template)]
#[template(path = "nabpodcastd/settings.html")]
struct Card {
    lang: Lang,
    csrf_token: String,
    error: Option<String>,
    announce: bool,
    feeds: Vec<Feed>,
    full: bool,
    max_name: usize,
    max_url: usize,
    confirm_text: Html,
}

/// The text of a problem code written by nabz (nabz-rs/src/podcasts,
/// Problem::code); an unknown one (from an older nabz) as it is.
fn problem_text(lang: Lang, code: &str) -> String {
    let msgid = match code {
        "feed-unreachable" => "The feed could not be downloaded.",
        "not-rss" => "This address is not an RSS feed.",
        "no-audio" => "The feed has no episode with an audio file.",
        "unsupported" => "The latest episode is in a format the rabbit cannot play.",
        "episode-unreachable" => "The latest episode could not be downloaded.",
        "local-address" => {
            "The latest episode is on a local network, where a podcast may not lead the rabbit."
        }
        "too-large" => "The latest episode is too large, or the SD card too full.",
        "not-audio" => "The latest episode is not an audio file (a web page?).",
        "opus" => "The latest episode is in Opus, which the rabbit cannot play.",
        "storage" => "The episode could not be saved on the SD card.",
        other => return other.to_owned(),
    };
    lang.gettext(msgid).to_owned()
}

async fn feeds(db: &Client, lang: Lang) -> Result<Vec<Feed>, AppError> {
    let rows = db
        .query(
            "SELECT id, name, url, episode_title, episode_file <> '', listened, error \
             FROM nabpodcastd_feed ORDER BY name",
            &[],
        )
        .await?;
    let mut feeds = Vec::new();
    for row in rows {
        let code: String = row.try_get(6)?;
        feeds.push(Feed {
            id: row.try_get(0)?,
            name: row.try_get(1)?,
            url: row.try_get(2)?,
            title: row.try_get(3)?,
            downloaded: row.try_get(4)?,
            listened: row.try_get(5)?,
            problem: problem_text(lang, &code),
        });
    }
    Ok(feeds)
}

async fn render(app: &App, session: &Session, error: Option<String>) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let announce: bool = db
        .query_one("SELECT announce FROM nabpodcastd_config WHERE id = 1", &[])
        .await?
        .try_get(0)?;
    let card = app.card(session).await?;
    let feeds = feeds(&db, card.lang).await?;
    html(
        &Card {
            full: feeds.len() >= MAX_FEEDS,
            confirm_text: escapejs(card.lang.gettext("Confirm?")),
            lang: card.lang,
            csrf_token: card.csrf_token,
            error,
            announce,
            feeds,
            max_name: nabtags::MAX_PODCAST_NAME,
            max_url: MAX_URL,
        },
        &card.locale,
    )
}

pub async fn settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    render(&app, &session, None).await
}

/// A feed's address: http(s), at most MAX_URL characters, no spaces nor
/// control characters.
fn valid_url(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && url.len() > "https://".len()
        && url.chars().count() <= MAX_URL
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Why the card refused an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    Name,
    Url,
    Full,
    Taken,
    InvalidValue,
    UnknownAction,
}

impl Refusal {
    fn message(self, lang: Lang) -> String {
        let counted = |msgid: &str, count: usize| {
            interpolate(
                lang.gettext(msgid),
                &[("count", count.to_string().as_str())],
            )
        };
        match self {
            Refusal::Name => counted(
                "A podcast name has 1 to %(count)s characters, on one line.",
                nabtags::MAX_PODCAST_NAME,
            ),
            Refusal::Url => counted(
                "A podcast address starts with https:// (or http://), has no spaces and %(count)s characters at most.",
                MAX_URL,
            ),
            Refusal::Full => counted("%(count)s podcasts at most.", MAX_FEEDS),
            Refusal::Taken => lang
                .gettext("This name or address is already in the list.")
                .to_owned(),
            Refusal::InvalidValue => lang.gettext("Invalid value").to_owned(),
            Refusal::UnknownAction => lang.gettext("Unknown action").to_owned(),
        }
    }
}

/// Applies the action of the form.
async fn apply_action(
    db: &Client,
    form: &HashMap<String, String>,
) -> Result<Result<(), Refusal>, AppError> {
    let field = |name: &str| form.get(name).map_or("", |value| value.trim());
    match field("action") {
        "add" => {
            let (name, url) = (field("name"), field("url"));
            if !nabtags::valid_podcast_name(name) {
                return Ok(Err(Refusal::Name));
            }
            if !valid_url(url) {
                return Ok(Err(Refusal::Url));
            }
            // The count and the insertion in one statement: two forms sent
            // together cannot pass MAX_FEEDS.
            let added = db
                .execute(
                    &format!(
                        "INSERT INTO nabpodcastd_feed (name, url) SELECT $1, $2 \
                         WHERE (SELECT count(*) FROM nabpodcastd_feed) < {MAX_FEEDS} \
                         ON CONFLICT DO NOTHING"
                    ),
                    &[&name, &url],
                )
                .await?;
            if added == 0 {
                let count: i64 = db
                    .query_one("SELECT count(*) FROM nabpodcastd_feed", &[])
                    .await?
                    .try_get(0)?;
                let full = usize::try_from(count).is_ok_and(|count| count >= MAX_FEEDS);
                return Ok(Err(if full { Refusal::Full } else { Refusal::Taken }));
            }
        }
        "remove" => {
            let Ok(id) = field("id").parse::<i32>() else {
                return Ok(Err(Refusal::InvalidValue));
            };
            db.execute("DELETE FROM nabpodcastd_feed WHERE id = $1", &[&id])
                .await?;
        }
        "announce" => {
            let announce = field("announce") == "on";
            db.execute(
                "UPDATE nabpodcastd_config SET announce = $1 WHERE id = 1",
                &[&announce],
            )
            .await?;
        }
        _ => return Ok(Err(Refusal::UnknownAction)),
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
    let error = match apply_action(&db, &form).await? {
        Ok(()) => {
            app.privileged.reload("nabpodcastd").await;
            None
        }
        Err(refusal) => Some(refusal.message(lang)),
    };
    render(&app, &session, error).await
}

// ---- NFC tags of the application nabpodcastd.

#[derive(Template)]
#[template(path = "nabpodcastd/rfid-data.html")]
struct TagForm {
    lang: Lang,
    /// (id, name, chosen for this tag).
    feeds: Vec<(i32, String, bool)>,
}

/// GET `/nabpodcastd/rfid-data?data=`: the podcast of a tag (its text is
/// the podcast's number on the card).
pub async fn rfid_data(
    State(app): State<Arc<App>>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let locale = page_locale(&app).await;
    let lang = Lang::of_locale(&locale);
    let chosen: Option<i32> = query.get("data").and_then(|data| data.trim().parse().ok());
    let db = app.db.client().await?;
    let feeds = feeds(&db, lang)
        .await?
        .into_iter()
        .map(|feed| (feed.id, feed.name, Some(feed.id) == chosen))
        .collect();
    html(&TagForm { lang, feeds }, &locale)
}

/// POST `/nabpodcastd/rfid-data` (field `nabpodcastd_feed`): the text
/// written on the tag, the number of a podcast of the card.
pub async fn rfid_serialize(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let id = form
        .get("nabpodcastd_feed")
        .and_then(|id| id.trim().parse::<i32>().ok());
    let known = match id {
        Some(id) => app
            .db
            .client()
            .await?
            .query_opt("SELECT 1 FROM nabpodcastd_feed WHERE id = $1", &[&id])
            .await?
            .is_some(),
        None => false,
    };
    match id {
        Some(id) if known => Ok(axum::Json(json!({ "data": id.to_string() })).into_response()),
        _ => Ok(json_error(
            StatusCode::BAD_REQUEST,
            "nabpodcastd_feed: the number of a podcast of the card",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_and_names() {
        assert!(valid_url(
            "https://radiofrance-podcast.net/podcast09/rss_10351.xml"
        ));
        assert!(valid_url("http://example.org/feed"));
        for url in [
            "",
            "https://",
            "ftp://example.org/f",
            "file:///etc/passwd",
            "https://a b",
            "javascript:alert(1)",
        ] {
            assert!(!valid_url(url), "{url}");
        }
        assert!(!valid_url(&format!("https://{}", "a".repeat(MAX_URL))));
    }

    /// The card adds, refuses and removes feeds; the tag form lists them.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn feeds_of_the_card() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_json, body_text};
        use axum::body::Body;
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_carte_podcasts").await?;
        crate::migrate::migrate(&mut db).await?;
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_carte_podcasts");
        })?;
        let post = |uri: &str, body: &str| -> anyhow::Result<axum::extract::Request> {
            Ok(test
                .request("POST", uri)?
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(body.to_owned()))?)
        };
        let add = |name: &str, url: &str| {
            format!(
                "action=add&name={}&url={}",
                name.replace(' ', "+"),
                url.replace(':', "%3A").replace('/', "%2F")
            )
        };
        let card = body_text(
            test.send(post(
                "/nabpodcastd/settings",
                &add("Pompon", "https://example.org/rss"),
            )?)
            .await?,
        )
        .await?;
        assert!(
            card.contains("Pompon") && card.contains("https://example.org/rss"),
            "{card}"
        );
        let refused = [
            add("Pompon", "https://example.org/autre"),
            add("Autre", "https://example.org/rss"),
            add("Autre", "file:///etc/passwd"),
            add("", "https://example.org/x"),
            "action=remove&id=x".to_owned(),
            "action=inconnue".to_owned(),
        ];
        for body in &refused {
            let card = body_text(test.send(post("/nabpodcastd/settings", body)?).await?).await?;
            assert!(
                card.contains("alert-danger py-2\" role=\"alert\">"),
                "{body}: {card}"
            );
        }
        // The LEDs: on by default (the row of the migration), then off.
        let announce = || async {
            db.query_one("SELECT announce FROM nabpodcastd_config WHERE id = 1", &[])
                .await?
                .try_get::<_, bool>(0)
                .map_err(anyhow::Error::from)
        };
        assert!(announce().await?);
        test.send(post("/nabpodcastd/settings", "action=announce&announce=")?)
            .await?;
        assert!(!announce().await?);
        // A problem written by nabz is translated (the test base is in French).
        db.execute(
            "UPDATE nabpodcastd_feed SET error = 'too-large' WHERE name = 'Pompon'",
            &[],
        )
        .await?;
        let card = body_text(
            test.send(
                test.request("GET", "/nabpodcastd/settings")?
                    .body(Body::empty())?,
            )
            .await?,
        )
        .await?;
        assert!(
            card.contains("trop gros, ou la carte SD trop pleine"),
            "{card}"
        );
        let id: i32 = db
            .query_one("SELECT id FROM nabpodcastd_feed WHERE name = 'Pompon'", &[])
            .await?
            .try_get(0)?;
        // The tag form lists it, chosen; the tag gets its number.
        let form = body_text(
            test.send(
                test.request("GET", &format!("/nabpodcastd/rfid-data?data={id}"))?
                    .body(Body::empty())?,
            )
            .await?,
        )
        .await?;
        assert!(
            form.contains(&format!("<option value=\"{id}\" selected>")),
            "{form}"
        );
        let written = test
            .send(post(
                "/nabpodcastd/rfid-data",
                &format!("nabpodcastd_feed={id}"),
            )?)
            .await?;
        assert_eq!(body_json(written).await?, json!({"data": id.to_string()}));
        let unknown = test
            .send(post("/nabpodcastd/rfid-data", "nabpodcastd_feed=999")?)
            .await?;
        assert_eq!(unknown.status(), StatusCode::BAD_REQUEST);
        test.send(post(
            "/nabpodcastd/settings",
            &format!("action=remove&id={id}"),
        )?)
        .await?;
        let left: i64 = db
            .query_one("SELECT count(*) FROM nabpodcastd_feed", &[])
            .await?
            .try_get(0)?;
        assert_eq!(left, 0);
        // MAX_FEEDS at most: the eleventh is refused.
        for number in 0..=MAX_FEEDS {
            test.send(post(
                "/nabpodcastd/settings",
                &add(
                    &format!("Pompon {number}"),
                    &format!("https://example.org/{number}"),
                ),
            )?)
            .await?;
        }
        let count: i64 = db
            .query_one("SELECT count(*) FROM nabpodcastd_feed", &[])
            .await?
            .try_get(0)?;
        assert_eq!(usize::try_from(count)?, MAX_FEEDS);
        Ok(())
    }

    #[test]
    fn problems_translated() {
        let english = Lang::of_locale("en_US");
        assert_eq!(
            problem_text(english, "not-rss"),
            "This address is not an RSS feed."
        );
        assert_eq!(
            problem_text(english, "un message ancien"),
            "un message ancien"
        );
        assert_eq!(
            Refusal::Full.message(english),
            format!("{MAX_FEEDS} podcasts at most.")
        );
    }
}
