//! Card of « What's this song? » (new in nabz, experimental): on or off,
//! a button that has the rabbit listen, and the songs recognised, each
//! with its delete button. nabz does the work (src/song): the card asks it
//! through `nabsongd_config.asked_at` and SIGUSR1, then waits for its
//! answer (`answered_at`, `outcome`) to show it.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::http::StatusCode;
use axum::response::Response;
use jiff::Timestamp;
use tokio_postgres::Client;

use crate::app::{App, AppError, html, json_error, refused_asleep};
use crate::auth::Session;
use crate::dates;
use crate::db;
use crate::i18n::{Lang, interpolate};
use crate::pages::messages::voice_enrolled;

/// How long the card waits for the answer of nabz: the sound (about 11 s),
/// its signature (a few seconds on a Pi Zero W), the recognition (15 s at
/// most); below the 60 s nginx waits for nabweb-rs.
const LISTEN_WAIT: Duration = Duration::from_secs(45);
/// How often the card looks for the answer meanwhile.
const LISTEN_POLL: Duration = Duration::from_millis(500);

#[derive(Template)]
#[template(path = "nabsongd/settings.html")]
struct Settings {
    lang: Lang,
    csrf_token: String,
    enabled: bool,
    voice_enrolled: bool,
    songs: Vec<Song>,
    /// What the action just done gave (`data-card-message`).
    message: Option<Message>,
}

struct Message {
    /// Class of the alert: ok, warn or bad.
    kind: &'static str,
    text: String,
}

struct Song {
    id: i32,
    title: String,
    artist: String,
    /// When it was heard, in the rabbit's time zone.
    heard: String,
    /// The page of the song at Shazam: https only (also checked by the
    /// table), else empty: never a `javascript:` address in a page. No
    /// cover: the browser would load it from Apple, who would get its
    /// IP address.
    link: String,
}

/// An address shown in the page: https, else nothing.
fn https_only(address: String) -> String {
    if address.starts_with("https://") {
        address
    } else {
        String::new()
    }
}

async fn ensure(db: &Client) -> Result<(), AppError> {
    db::singleton(db, "nabsongd_config").await?;
    Ok(())
}

async fn enabled(db: &Client) -> Result<bool, AppError> {
    let row = db
        .query_one("SELECT enabled FROM nabsongd_config WHERE id = 1", &[])
        .await?;
    Ok(row.try_get(0)?)
}

async fn songs(app: &App, db: &Client, lang: Lang) -> Result<Vec<Song>, AppError> {
    let zone = dates::rabbit_zone(&app.settings.timezone_file);
    let rows = db
        .query(
            "SELECT id, heard_at, title, artist, link FROM nabsongd_song \
             ORDER BY heard_at DESC, id DESC",
            &[],
        )
        .await?;
    rows.iter()
        .map(|row| {
            let heard: Timestamp = row.try_get(1)?;
            Ok(Song {
                id: row.try_get(0)?,
                heard: dates::format(lang, heard.to_zoned(zone.clone()).datetime(), "j F Y, H:i"),
                title: row.try_get(2)?,
                artist: row.try_get(3)?,
                link: https_only(row.try_get(4)?),
            })
        })
        .collect()
}

async fn render(
    app: &App,
    session: &Session,
    message: Option<Message>,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    ensure(&db).await?;
    let card = app.card(session).await?;
    let settings = Settings {
        enabled: enabled(&db).await?,
        voice_enrolled: voice_enrolled(&db).await?,
        songs: songs(app, &db, card.lang).await?,
        lang: card.lang,
        csrf_token: card.csrf_token,
        message,
    };
    html(&settings, &card.locale)
}

pub async fn settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    render(&app, &session, None).await
}

/// The switch of the row (no action), « What's this song? » (`listen`),
/// the delete button of a song (`delete`, with its `id`).
pub async fn save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    ensure(&db).await?;
    let lang = Lang::of_locale(&app.locale().await?);
    let message = match form.get("action").map(String::as_str) {
        None => {
            let Some(enabled) = form.get("enabled") else {
                return Ok(json_error(StatusCode::BAD_REQUEST, "enabled: missing"));
            };
            db.execute(
                "UPDATE nabsongd_config SET enabled = $1 WHERE id = 1",
                &[&(enabled == "true")],
            )
            .await?;
            app.privileged.reload("nabsongd").await;
            None
        }
        Some("listen") => {
            if !enabled(&db).await? {
                return Ok(json_error(
                    StatusCode::CONFLICT,
                    lang.t("Switch on “What's this song?” first."),
                ));
            }
            if let Some(refused) = refused_asleep(&app).await {
                return Ok(refused);
            }
            // The pooled connection goes back while nabz works.
            drop(db);
            Some(listen(&app, lang).await?)
        }
        Some("delete") => {
            let Some(id) = form.get("id").and_then(|id| id.trim().parse::<i32>().ok()) else {
                return Ok(json_error(StatusCode::BAD_REQUEST, "id: invalid"));
            };
            db.execute("DELETE FROM nabsongd_song WHERE id = $1", &[&id])
                .await?;
            None
        }
        Some(_) => return Ok(json_error(StatusCode::BAD_REQUEST, "action: unknown")),
    };
    render(&app, &session, message).await
}

/// What became of a request of the card, as nabz wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Outcome {
    Found {
        title: String,
        artist: String,
    },
    Unknown,
    Failed,
    Limited,
    Busy,
    /// nabd could not record.
    Microphone,
    /// No answer of nabz in time.
    Silent,
}

/// Has nabz listen once, and waits for its answer.
async fn listen(app: &App, lang: Lang) -> Result<Message, AppError> {
    let asked: Timestamp = {
        let db = app.db.client().await?;
        db.query_one(
            "UPDATE nabsongd_config SET asked_at = now() WHERE id = 1 RETURNING asked_at",
            &[],
        )
        .await?
        .try_get(0)?
    };
    app.privileged.reload("nabsongd").await;
    let outcome = tokio::time::timeout(LISTEN_WAIT, answer_of(app, asked))
        .await
        .unwrap_or(Ok(Outcome::Silent))?;
    Ok(message(lang, &outcome))
}

/// The answer of nabz to the request made at `asked` (polled: nabz writes
/// it in the table).
async fn answer_of(app: &App, asked: Timestamp) -> Result<Outcome, AppError> {
    loop {
        tokio::time::sleep(LISTEN_POLL).await;
        let db = app.db.client().await?;
        let row = db
            .query_one(
                "SELECT answered_at IS NOT DISTINCT FROM $1, outcome::text FROM nabsongd_config \
                 WHERE id = 1",
                &[&asked],
            )
            .await?;
        if !row.try_get::<_, bool>(0)? {
            continue;
        }
        let outcome: String = row.try_get(1)?;
        return Ok(match outcome.as_str() {
            "found" => {
                // The song nabz has just kept: the latest one.
                let song = db
                    .query_opt(
                        "SELECT title, artist FROM nabsongd_song ORDER BY heard_at DESC, id DESC LIMIT 1",
                        &[],
                    )
                    .await?;
                match song {
                    Some(song) => Outcome::Found {
                        title: song.try_get(0)?,
                        artist: song.try_get(1)?,
                    },
                    // Deleted at once from another page: still found.
                    None => Outcome::Found {
                        title: String::new(),
                        artist: String::new(),
                    },
                }
            }
            "unknown" => Outcome::Unknown,
            "limited" => Outcome::Limited,
            "busy" => Outcome::Busy,
            "microphone" => Outcome::Microphone,
            _ => Outcome::Failed,
        });
    }
}

fn message(lang: Lang, outcome: &Outcome) -> Message {
    let (kind, text) = match outcome {
        Outcome::Found { title, artist } => (
            "ok",
            interpolate(
                lang.t("It's “%(title)s” by %(artist)s."),
                &[("title", title), ("artist", artist)],
            ),
        ),
        Outcome::Unknown => (
            "warn",
            lang.t("The rabbit does not know this song. Try again closer to the music, or a little later in the song.")
                .to_owned(),
        ),
        Outcome::Failed => (
            "bad",
            lang.t("The recognition service did not answer. Check that the rabbit is connected to the Internet, then try again.")
                .to_owned(),
        ),
        Outcome::Limited => (
            "bad",
            lang.t("The recognition service refuses too many requests for now: try again in a few minutes.")
                .to_owned(),
        ),
        Outcome::Busy => (
            "warn",
            lang.t("The rabbit is busy: try again once it has finished.")
                .to_owned(),
        ),
        Outcome::Microphone => (
            "bad",
            lang.t("The rabbit could not listen: its microphone did not record. Restart the rabbit, then try again.")
                .to_owned(),
        ),
        Outcome::Silent => (
            "bad",
            lang.t("The rabbit did not answer in time. Try again in a moment.")
                .to_owned(),
        ),
    };
    Message { kind, text }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_text};

    #[test]
    fn addresses_https_only() {
        assert_eq!(
            https_only("https://a.example/x".into()),
            "https://a.example/x"
        );
        for refused in ["javascript:alert(1)", "http://a.example", "", " https://a"] {
            assert_eq!(https_only(refused.into()), "", "{refused}");
        }
    }

    #[test]
    fn messages_in_both_languages() {
        let found = Outcome::Found {
            title: "Bohemian Rhapsody".into(),
            artist: "Queen".into(),
        };
        assert_eq!(
            message(Lang::French, &found).text,
            "C'est « Bohemian Rhapsody », de Queen."
        );
        assert_eq!(
            message(Lang::English, &found).text,
            "It's “Bohemian Rhapsody” by Queen."
        );
        for outcome in [
            Outcome::Unknown,
            Outcome::Failed,
            Outcome::Limited,
            Outcome::Busy,
            Outcome::Microphone,
            Outcome::Silent,
        ] {
            let french = message(Lang::French, &outcome).text;
            assert_ne!(french, message(Lang::English, &outcome).text, "{outcome:?}");
        }
    }

    /// A connection of its own, as nabz has.
    async fn nabz_side(test: &TestApp) -> anyhow::Result<Client> {
        let (db, connection) =
            tokio_postgres::connect(&test.app.settings.database, tokio_postgres::NoTls).await?;
        tokio::spawn(connection);
        Ok(db)
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn carte_des_morceaux() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        let card = body_text(test.get("/nabsongd/settings").await?).await?;
        // Off by default, and the listening button only once on.
        assert!(card.contains("data-bool data-autosave>"), "{card}");
        assert!(!card.contains("data-action=\"listen\""), "{card}");
        assert!(card.contains("Shazam"), "{card}");
        let refused = test
            .post_form("/nabsongd/settings", &[("action", "listen")])
            .await?;
        assert_eq!(refused.status(), StatusCode::CONFLICT);
        let card = body_text(
            test.post_form("/nabsongd/settings", &[("enabled", "true")])
                .await?,
        )
        .await?;
        assert!(card.contains("data-bool data-autosave checked>"), "{card}");
        assert!(card.contains("data-action=\"listen\""), "{card}");
        let missing = test.post_form("/nabsongd/settings", &[]).await?;
        assert_eq!(missing.status(), StatusCode::BAD_REQUEST);
        let unknown = test
            .post_form("/nabsongd/settings", &[("action", "dance")])
            .await?;
        assert_eq!(unknown.status(), StatusCode::BAD_REQUEST);

        // A song kept by nabz, then deleted; a link that is not https is
        // refused by the table.
        let nabz = nabz_side(&test).await?;
        nabz.execute(
            "INSERT INTO nabsongd_song (title, artist, link) VALUES \
             ('Le <b>Lac</b>', 'Ana', 'https://www.shazam.com/track/1')",
            &[],
        )
        .await?;
        assert!(
            nabz.execute(
                "INSERT INTO nabsongd_song (title, artist, link) VALUES ('X', 'Y', 'javascript:x')",
                &[],
            )
            .await
            .is_err()
        );
        let card = body_text(test.get("/nabsongd/settings").await?).await?;
        assert!(
            card.contains("Le &#60;b&#62;Lac&#60;/b&#62;")
                || card.contains("Le &lt;b&gt;Lac&lt;/b&gt;"),
            "{card}"
        );
        assert!(
            card.contains("href=\"https://www.shazam.com/track/1\""),
            "{card}"
        );
        // No picture loaded from elsewhere.
        assert!(!card.contains("<img"), "{card}");
        let id: i32 = nabz
            .query_one("SELECT id FROM nabsongd_song", &[])
            .await?
            .try_get(0)?;
        let card = body_text(
            test.post_form(
                "/nabsongd/settings",
                &[("action", "delete"), ("id", &id.to_string())],
            )
            .await?,
        )
        .await?;
        assert!(!card.contains("Lac"), "{card}");
        let bad = test
            .post_form("/nabsongd/settings", &[("action", "delete"), ("id", "x")])
            .await?;
        assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
        Ok(())
    }

    /// « What's this song? »: the card asks, nabz (here, a task) answers,
    /// the card says it.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn carte_demande_une_ecoute() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        test.post_form("/nabsongd/settings", &[("enabled", "true")])
            .await?;
        let nabz = nabz_side(&test).await?;
        let answering = tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(100)).await;
                let asked: Option<Timestamp> = nabz
                    .query_one("SELECT asked_at FROM nabsongd_config", &[])
                    .await?
                    .try_get(0)?;
                if let Some(asked) = asked {
                    nabz.execute(
                        "INSERT INTO nabsongd_song (title, artist) VALUES ('Imagine', 'John Lennon')",
                        &[],
                    )
                    .await?;
                    nabz.execute(
                        "UPDATE nabsongd_config SET answered_at = $1, outcome = 'found'",
                        &[&asked],
                    )
                    .await?;
                    return anyhow::Ok(());
                }
            }
        });
        let card = body_text(
            test.post_form("/nabsongd/settings", &[("action", "listen")])
                .await?,
        )
        .await?;
        answering.await??;
        assert!(card.contains("data-card-message"), "{card}");
        assert!(card.contains("« Imagine », de John Lennon"), "{card}");
        Ok(())
    }
}
