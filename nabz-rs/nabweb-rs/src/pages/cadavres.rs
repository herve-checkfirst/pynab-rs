//! Card of the exquisite corpses (new in 1.25): on or off, how many
//! sentences a day, the styles (the kinds of sentences), the names of the
//! family and the pets, « Say one now », and an example drawn afresh at
//! each showing. nabz draws the sentences in advance, has their voices
//! prepared and says them (src/services/cadavres.rs); « Say one now » asks
//! it through `nabcadavred_config.asked_at` and SIGUSR1, then waits for its
//! answer (`answered_at`, `outcome`, `said_text`), as the other cards that
//! ask nabz do ([`ask_nabz`]): the card says at once what became of it.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::http::StatusCode;
use axum::response::Response;
use nabcadavre::{Language, MAX_FREQUENCY, MAX_NAME, MAX_NAMES, Outcome, Style};
use nabvoices::Tone;
use tokio_postgres::Client;

use crate::app::{App, AppError, form_id, html, json_error, refused_asleep};
use crate::auth::Session;
use crate::db;
use crate::i18n::{Lang, interpolate};
use crate::pages::messages::{VoiceMaker, voice_maker};
use crate::pages::{Alert, Message, ask_nabz};

/// How long the card waits for the answer of nabz to « Say one now » (it
/// answers within a second, but one of its rounds may be under way: the
/// other sentences drawn, the voices of the ones gone removed).
const NOW_WAIT: Duration = Duration::from_secs(20);

#[derive(Template)]
#[template(path = "nabcadavred/settings.html")]
struct Settings {
    lang: Lang,
    csrf_token: String,
    enabled: bool,
    frequency: i32,
    styles: Vec<StyleChoice>,
    names: Vec<Name>,
    /// At [`MAX_NAMES`]: no more added.
    names_full: bool,
    /// The longest name ([`MAX_NAME`]), for the field.
    max_name: usize,
    /// A sentence drawn for the card, by its settings.
    example: String,
    /// Who prepares the voices of the sentences; nobody: the row greyed.
    maker: VoiceMaker,
    /// The row on, and no sentence whose voice is ready yet.
    unready: bool,
    /// What the action just done gave (`data-card-message`).
    message: Option<Message>,
}

impl Settings {
    /// What describes « How often »: when, and the voices if not ready.
    fn frequency_described_by(&self) -> &'static str {
        if self.unready || !self.maker.exists() {
            "nabcadavredWhen nabcadavredVoice"
        } else {
            "nabcadavredWhen"
        }
    }
}

/// A checkbox of the styles.
struct StyleChoice {
    /// The field (`style_<id>`).
    field: String,
    label: &'static str,
    /// An example of the style, to see what it is.
    example: &'static str,
    checked: bool,
}

struct Name {
    id: i32,
    name: String,
}

/// The name and the example of a style (msgids).
fn style_words(style: Style) -> (&'static str, &'static str) {
    match style {
        Style::Classic => ("Classics", "The shy cat tickles the moon in the bathtub."),
        Style::Proverb => ("Twisted proverbs", "Never wake a sleeping teapot."),
        Style::Forecast => (
            "Fake weather forecasts",
            "Tomorrow, showers of socks on the roof.",
        ),
        Style::Fact => (
            "Did you know?",
            "Did you know? Penguins snore in the fridge.",
        ),
        Style::Ad => (
            "Small ads",
            "For sale: a polite teapot, very chatty. Reason for selling: a trampoline.",
        ),
    }
}

/// The row, the names, the language: what the sentences are drawn with.
struct Row {
    enabled: bool,
    frequency: i32,
    styles: Vec<Style>,
    names: Vec<Name>,
}

async fn read(db: &Client) -> Result<Row, AppError> {
    db::singleton(db, "nabcadavred_config").await?;
    let row = db
        .query_one(
            "SELECT enabled, frequency, styles FROM nabcadavred_config WHERE id = 1",
            &[],
        )
        .await?;
    let styles: String = row.try_get(2)?;
    let names = db
        .query("SELECT id, name FROM nabcadavred_name ORDER BY id", &[])
        .await?
        .iter()
        .map(|row| {
            Ok(Name {
                id: row.try_get(0)?,
                name: row.try_get(1)?,
            })
        })
        .collect::<Result<_, tokio_postgres::Error>>()?;
    Ok(Row {
        enabled: row.try_get(0)?,
        frequency: row.try_get(1)?,
        styles: Style::parse_list(&styles),
        names,
    })
}

/// A sentence of `language` not said yet has its voice ready.
async fn one_ready(app: &App, db: &Client, language: Language) -> Result<bool, AppError> {
    let folder = app.voices_dir();
    let rows = db
        .query(
            "SELECT text FROM nabcadavred_phrase WHERE done_at IS NULL AND language = $1",
            &[&language.code()],
        )
        .await?;
    for row in &rows {
        let text: String = row.try_get(0)?;
        if nabvoices::prepared(&folder, &text, Tone::Normal) {
            return Ok(true);
        }
    }
    Ok(false)
}

async fn render(
    app: &App,
    session: &Session,
    message: Option<Message>,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let row = read(&db).await?;
    let card = app.card(session).await?;
    let language = Language::of(card.lang == Lang::French);
    let names: Vec<String> = row.names.iter().map(|name| name.name.clone()).collect();
    let example = nabcadavre::draw(language, &row.styles, &names, fastrand::u64(..))
        .map(|drawn| drawn.text)
        .unwrap_or_default();
    let unready = row.enabled && !one_ready(app, &db, language).await?;
    let settings = Settings {
        styles: Style::ALL
            .into_iter()
            .map(|style| {
                let (label, example) = style_words(style);
                StyleChoice {
                    field: format!("style_{}", style.id()),
                    label: card.lang.t(label),
                    example: card.lang.t(example),
                    checked: row.styles.contains(&style),
                }
            })
            .collect(),
        names_full: row.names.len() >= MAX_NAMES,
        max_name: MAX_NAME,
        names: row.names,
        enabled: row.enabled,
        frequency: row.frequency,
        example,
        maker: voice_maker(app, &db).await?,
        unready,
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

/// The switch of the row (no action), the settings (`save`: `frequency`,
/// `style_<id>`), « Say one now » (`now`), another example (`example`), a
/// name added (`add`, its `name`) or removed (`delete`, its `id`).
pub async fn save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let row = read(&db).await?;
    let lang = Lang::of_locale(&app.locale().await?);
    let message = match form.get("action").map(String::as_str) {
        None => {
            let Some(enabled) = form.get("enabled") else {
                return Ok(json_error(StatusCode::BAD_REQUEST, "enabled: missing"));
            };
            db.execute(
                "UPDATE nabcadavred_config SET enabled = $1 WHERE id = 1",
                &[&(enabled == "true")],
            )
            .await?;
            app.privileged.reload("nabcadavred").await;
            None
        }
        Some("save") => {
            let frequency = form
                .get("frequency")
                .and_then(|frequency| frequency.parse::<i32>().ok())
                .filter(|frequency| (0..=MAX_FREQUENCY).contains(frequency));
            let Some(frequency) = frequency else {
                return Ok(json_error(StatusCode::BAD_REQUEST, "frequency: invalid"));
            };
            let styles = checked_styles(&form);
            if styles.is_empty() {
                return Ok(json_error(
                    StatusCode::BAD_REQUEST,
                    lang.t("Choose at least one kind of sentence."),
                ));
            }
            db.execute(
                "UPDATE nabcadavred_config SET frequency = $1, styles = $2 WHERE id = 1",
                &[&frequency, &Style::join(&styles)],
            )
            .await?;
            app.privileged.reload("nabcadavred").await;
            None
        }
        Some("now") => {
            if !row.enabled {
                return Ok(json_error(
                    StatusCode::CONFLICT,
                    lang.t("Switch on the exquisite corpses first."),
                ));
            }
            if let Some(refused) = refused_asleep(&app).await {
                return Ok(refused);
            }
            let maker = voice_maker(&app, &db).await?;
            // The pooled connection goes back while nabz works.
            drop(db);
            Some(now(&app, lang, maker).await?)
        }
        Some("example") => None,
        Some("add") => {
            let name = form.get("name").map_or("", |name| name.trim());
            if !nabcadavre::valid_name(name) {
                let refused = interpolate(
                    lang.t("A name has %(max)s characters at most: Latin letters, accented or not, with spaces, hyphens or apostrophes between them."),
                    &[("max", MAX_NAME.to_string().as_str())],
                );
                return Ok(json_error(StatusCode::BAD_REQUEST, &refused));
            }
            if !add_name(&app, name).await? {
                return Ok(json_error(
                    StatusCode::CONFLICT,
                    lang.t("The list is full: remove a name first."),
                ));
            }
            app.privileged.reload("nabcadavred").await;
            None
        }
        Some("delete") => {
            let Some(id) = form_id(&form) else {
                return Ok(json_error(StatusCode::BAD_REQUEST, "id: invalid"));
            };
            db.execute("DELETE FROM nabcadavred_name WHERE id = $1", &[&id])
                .await?;
            app.privileged.reload("nabcadavred").await;
            None
        }
        Some(_) => return Ok(json_error(StatusCode::BAD_REQUEST, "action: unknown")),
    };
    render(&app, &session, message).await
}

/// Adds `name` to the names, unless there are [`MAX_NAMES`] already (the
/// table locked meanwhile, against a name added in another tab, as the
/// phrases of the welcome are); one already there is kept: whether the
/// list had room.
async fn add_name(app: &App, name: &str) -> Result<bool, AppError> {
    let mut db = app.db.dedicated().await?;
    let transaction = db.transaction().await?;
    transaction
        .batch_execute("LOCK TABLE nabcadavred_name IN SHARE ROW EXCLUSIVE MODE")
        .await?;
    let count: i64 = transaction
        .query_one("SELECT count(*) FROM nabcadavred_name", &[])
        .await?
        .try_get(0)?;
    if usize::try_from(count).is_ok_and(|count| count >= MAX_NAMES) {
        return Ok(false);
    }
    transaction
        .execute(
            "INSERT INTO nabcadavred_name (name) VALUES ($1) ON CONFLICT (name) DO NOTHING",
            &[&name],
        )
        .await?;
    transaction.commit().await?;
    Ok(true)
}

/// The styles checked in `form` (`style_<id>` true).
fn checked_styles(form: &HashMap<String, String>) -> Vec<Style> {
    Style::ALL
        .into_iter()
        .filter(|style| {
            form.get(&format!("style_{}", style.id()))
                .is_some_and(|on| on == "true")
        })
        .collect()
}

/// What nabz answered to « Say one now »: its outcome, and the sentence
/// said; None if it did not answer in time.
type Answer = Option<(Outcome, Option<String>)>;

/// Has nabz say a sentence now, and waits for its answer.
async fn now(app: &App, lang: Lang, maker: VoiceMaker) -> Result<Message, AppError> {
    let answer = ask_nabz(
        app,
        "nabcadavred",
        "UPDATE nabcadavred_config SET asked_at = now() WHERE id = 1 RETURNING asked_at",
        "SELECT answered_at IS NOT DISTINCT FROM $1, outcome::text, said_text::text \
         FROM nabcadavred_config WHERE id = 1",
        NOW_WAIT,
    )
    .await?;
    let answer: Answer = match answer {
        Some(row) => {
            let outcome: Option<String> = row.try_get(1)?;
            // An outcome nabz would not write: as if no sentence were ready.
            let outcome = outcome
                .as_deref()
                .and_then(Outcome::from_id)
                .unwrap_or(Outcome::Unready);
            Some((outcome, row.try_get(2)?))
        }
        None => None,
    };
    Ok(message(lang, answer, maker))
}

/// What the card says of « Say one now »: the sentence said, written for
/// whoever does not hear it; a sentence not ready, when it will be, by who
/// prepares the voices.
fn message(lang: Lang, answer: Answer, maker: VoiceMaker) -> Message {
    let (kind, text) = match answer {
        Some((Outcome::Said, said)) => (
            Alert::Ok,
            interpolate(
                lang.t("The rabbit says: “%(text)s”"),
                &[("text", said.as_deref().unwrap_or_default())],
            ),
        ),
        Some((Outcome::Unready, _)) => (
            Alert::Warn,
            match maker {
                VoiceMaker::Server => lang
                    .t("No sentence is ready yet: the message server is preparing them. Try again in a few minutes.")
                    .to_owned(),
                VoiceMaker::Rabbit => lang
                    .t("No sentence is ready yet: the rabbit prepares them itself, at night. Try again tomorrow.")
                    .to_owned(),
                VoiceMaker::Nobody(_) => maker.waiting_note(&lang),
            },
        ),
        Some((Outcome::Asleep, _)) => (Alert::Warn, lang.t(crate::app::ASLEEP).to_owned()),
        None => (
            Alert::Bad,
            lang.t("The rabbit did not answer in time. Try again in a moment.")
                .to_owned(),
        ),
    };
    Message { kind, text }
}

#[cfg(test)]
mod tests;
