//! The page Find a radio (new in 1.16): the radios of the world, from the
//! IPRD directory that nabz copies (nabz-rs/src/radio_directory, tables of
//! migration 0020_radio_directory), searched here by words of their name
//! or genres, country and theme (pages/search.rs, shared with LibriVox);
//! nothing is asked of IPRD here. A radio is listened to on the rabbit
//! before being added to the list of the Radio card (pages/radios.rs:
//! [`radios::add`], from elsewhere: tried by the Internet only, its name
//! numbered if taken).
//!
//! The first visit asks nabz for the copy (`update_asked`), then it comes
//! once a month; the button Update the directory asks for one at once,
//! never while one is under way.

use std::collections::HashMap;
use std::sync::Arc;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use nabweb_settings::radios::{COUNTRIES, THEMES, home_country, theme};
use serde_json::json;
use tokio_postgres::Client;

use crate::app::{App, AppError, Page, form_id, html, json_error, json_ok, page_lang};
use crate::auth::Session;
use crate::dates::format_utc;
use crate::db;
use crate::i18n::{Lang, interpolate};
use crate::pages::radios::{self, MAX_RADIOS, Origin, Refusal};
use crate::pages::search::{self, Values};

/// The address of the page.
const PATH: &str = "/nabradio/directory/";

/// The text of a problem code written by nabz (`services::copy::Problem`);
/// an unknown one (from another nabz) as it is. `copied`: a directory of
/// before is kept.
fn problem_text(lang: Lang, code: &str, copied: bool) -> String {
    let msgid = match code {
        "unreachable" => {
            "The rabbit could not reach the directory of radios: check that it has Internet. It tries again by itself in 15 minutes. Meanwhile, you can add a radio by its address in the Radio row of the Services page."
        }
        "unusable" if copied => {
            "The directory of radios gave almost nothing: the rabbit kept the previous one and tries again tomorrow."
        }
        "unusable" => {
            "The directory of radios gave almost nothing: the rabbit tries again tomorrow."
        }
        "storage" => {
            "The SD card is too full to keep the directory of radios. Free some space (podcast episodes, audio books); the rabbit tries again in 15 minutes."
        }
        other => return other.to_owned(),
    };
    lang.t(msgid).to_owned()
}

/// A radio of the directory, as the page lists it.
struct Found {
    id: i32,
    name: String,
    /// Its country, a code (`fr`): nabz.js names it in the language of
    /// the page.
    country: String,
    genres: String,
    /// Already in the list of the Radio card.
    listed: bool,
}

#[derive(Template)]
#[template(path = "nabradio/directory.html")]
struct DirectoryPage {
    page: Page,
    search: Search,
    /// The codes of the countries of the directory, that of the interface
    /// first.
    countries: Vec<String>,
    /// (code, name) of the themes.
    themes: Vec<(&'static str, String)>,
    /// None: no search asked.
    results: Option<Vec<Found>>,
    /// The page of the results, in words (`Page 2`).
    results_page: String,
    next: Option<String>,
    previous: Option<String>,
    /// The list of the Radio card is full: said so.
    full: Option<String>,
    /// The first of `countries` is that of the interface.
    home_first: bool,
    /// Where the directory is, in words, and its problem.
    state: String,
    problem: String,
    copying: bool,
    /// No radio yet in the directory.
    empty: bool,
}

/// The fields of the search form (`GET /nabradio/directory/`), as typed.
#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(default)]
pub struct Search {
    /// Words of the name or of the genres.
    q: String,
    /// A code of a country (`fr`), or empty: all of them.
    country: String,
    /// A code of a theme (`jazz`), or empty: all of them.
    theme: String,
    /// The results from this page (`search::page_number`), as typed.
    page: String,
}

impl Search {
    fn asked(&self) -> bool {
        !(self.q.trim().is_empty() && self.country.is_empty() && self.theme.is_empty())
    }

    /// The page of results asked.
    fn page(&self) -> usize {
        search::page_number(&self.page)
    }

    /// The address of these results at `page`.
    fn at(&self, page: usize) -> String {
        let fields = [
            ("q", self.q.as_str()),
            ("country", &self.country),
            ("theme", &self.theme),
        ];
        search::results_address(PATH, &fields, page)
    }
}

/// The SQL of a search: its condition, its order and its values. Each word
/// begins a word of the name or of the genres (`words`, folded by nabz);
/// the radios with the most words in their name first, then those of the
/// country of the interface (`home`), then by name.
fn search_sql(search: &Search, home: &str) -> (String, Values) {
    let mut values = Values::new();
    let (mut conditions, relevance) =
        search::word_conditions(&search.q, "d.words", "d.name_words", &mut values);
    if let Some(country) = COUNTRIES.iter().find(|code| **code == search.country) {
        values.push(Box::new(*country));
        conditions.push(format!("d.country = ${}", values.len()));
    }
    if let Some(theme) = theme(&search.theme) {
        // A number of THEMES: nothing typed.
        conditions.push(format!("(d.themes & {}) <> 0", theme.bit()));
    }
    values.push(Box::new(home.to_owned()));
    let home = values.len();
    let condition = if conditions.is_empty() {
        "true".to_owned()
    } else {
        conditions.join(" AND ")
    };
    let sql = format!(
        "SELECT d.id, d.name, d.country, d.genres, s.id IS NOT NULL \
         FROM nabradio_directory d LEFT JOIN nabradio_station s ON s.url = d.url \
         WHERE {condition} ORDER BY {relevance}(d.country = ${home}) DESC, d.name, d.id {}",
        search::limit_offset(search.page()),
    );
    (sql, values)
}

async fn search_radios(db: &Client, search: &Search, home: &str) -> Result<Vec<Found>, AppError> {
    let (sql, values) = search_sql(search, home);
    let mut found = Vec::new();
    for row in search::rows(db, &sql, &values).await? {
        found.push(Found {
            id: row.try_get(0)?,
            name: row.try_get(1)?,
            country: row.try_get(2)?,
            genres: row.try_get(3)?,
            listed: row.try_get(4)?,
        });
    }
    Ok(found)
}

/// Where the copy is.
struct CopyState {
    copying: bool,
    copied_at: Option<jiff::Timestamp>,
    problem: String,
    /// The radios of the directory, and those the copy under way wrote.
    count: i64,
    copied: i64,
}

impl CopyState {
    async fn read(db: &Client) -> Result<CopyState, AppError> {
        let row = db
            .query_one(
                "SELECT c.copy_offset IS NOT NULL OR c.update_asked, c.copied_at, c.copy_error, \
                 (SELECT count(*) FROM nabradio_directory), \
                 (SELECT count(*) FROM nabradio_directory d WHERE d.copied_at >= c.copy_started_at) \
                 FROM nabradio_directory_config c WHERE c.id = 1",
                &[],
            )
            .await?;
        Ok(CopyState {
            copying: row.try_get(0)?,
            copied_at: row.try_get(1)?,
            problem: row.try_get(2)?,
            count: row.try_get(3)?,
            copied: row.try_get(4)?,
        })
    }

    /// Where the directory is, in words: the copy under way (nothing while
    /// it fails: its problem says it), or the last one.
    fn text(&self, lang: Lang) -> String {
        match self.copied_at {
            _ if self.copying && !self.problem.is_empty() => String::new(),
            _ if self.copying => counted(
                lang,
                "The rabbit is preparing the directory: %(count)s radio so far. It takes about a quarter of an hour; you can leave this page.",
                "The rabbit is preparing the directory: %(count)s radios so far. It takes about a quarter of an hour; you can leave this page.",
                self.copied,
                &[],
            ),
            Some(copied) => counted(
                lang,
                "Directory updated on %(date)s: %(count)s radio. It updates itself once a month.",
                "Directory updated on %(date)s: %(count)s radios. It updates itself once a month.",
                self.count,
                &[("date", &format_utc(lang, copied, "j F Y"))],
            ),
            None => String::new(),
        }
    }
}

/// A text of `count` radios (ngettext), the count grouped, with the
/// other `values`.
fn counted(
    lang: Lang,
    singular: &str,
    plural: &str,
    count: i64,
    values: &[(&str, &str)],
) -> String {
    let count = u64::try_from(count).unwrap_or_default();
    let number = lang.number(count);
    let mut values = values.to_vec();
    values.push(("count", &number));
    interpolate(lang.ngettext(singular, plural, count), &values)
}

/// GET `/nabradio/directory/`: the search (`q`, `country`, `theme`,
/// `page`), and where the directory is. The first visit asks nabz for it.
pub async fn page(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Query(search): Query<Search>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let page = app.page(&locale, &session, PATH);
    let lang = page.lang;
    let db = app.db.client().await?;
    db::singleton(&db, "nabradio_directory_config").await?;
    let first_visit = db
        .execute(
            "UPDATE nabradio_directory_config SET update_asked = true WHERE id = 1 \
             AND NOT update_asked AND copy_offset IS NULL AND copied_at IS NULL \
             AND next_update_at IS NULL",
            &[],
        )
        .await?;
    if first_visit > 0 {
        app.privileged.reload("nabradio").await;
    }
    let copy = CopyState::read(&db).await?;
    let home = home_country(&locale).unwrap_or_default();
    let mut countries: Vec<String> = db
        .query(
            "SELECT DISTINCT country FROM nabradio_directory ORDER BY country",
            &[],
        )
        .await?
        .iter()
        .map(|row| row.try_get(0))
        .collect::<Result<_, _>>()?;
    if let Some(at) = countries.iter().position(|country| *country == home) {
        let country = countries.remove(at);
        countries.insert(0, country);
    }
    let mut results = None;
    let (mut next, mut previous) = (None, None);
    if search.asked() {
        let mut found = search_radios(&db, &search, home).await?;
        (next, previous) = search::pages(&mut found, search.page(), |page| search.at(page));
        results = Some(found);
    }
    let home_first = countries.first().is_some_and(|country| *country == home);
    let listed: i64 = db
        .query_one("SELECT count(*) FROM nabradio_station", &[])
        .await?
        .try_get(0)?;
    let results_page = interpolate(
        lang.t("Page %(page)s"),
        &[("page", &(search.page() + 1).to_string())],
    );
    html(
        &DirectoryPage {
            page,
            search,
            countries,
            themes: THEMES
                .iter()
                .map(|theme| (theme.code, lang.t(theme.name).to_owned()))
                .collect(),
            results,
            results_page,
            next,
            previous,
            full: usize::try_from(listed)
                .is_ok_and(|listed| listed >= MAX_RADIOS)
                .then(|| Refusal::Full.message_from_elsewhere(lang)),
            home_first,
            state: copy.text(lang),
            problem: if copy.problem.is_empty() {
                String::new()
            } else {
                problem_text(lang, &copy.problem, copy.copied_at.is_some())
            },
            copying: copy.copying,
            empty: copy.count == 0,
        },
        &locale,
    )
}

/// The radio of the directory of a request of the page (`id`): its name
/// and its address.
async fn radio_of(
    db: &Client,
    form: &HashMap<String, String>,
) -> Result<Option<(String, String)>, AppError> {
    let Some(id) = form_id(form) else {
        return Ok(None);
    };
    Ok(
        match db
            .query_opt(
                "SELECT name, url FROM nabradio_directory WHERE id = $1",
                &[&id],
            )
            .await?
        {
            Some(row) => Some((row.try_get(0)?, row.try_get(1)?)),
            None => None,
        },
    )
}

/// The answer to a radio no longer in the directory (a copy removed it
/// since the page was shown), or to a request without one.
async fn gone(app: &App) -> Response {
    let message = page_lang(app)
        .await
        .t("This radio is no longer in the directory: search again.");
    json_error(StatusCode::NOT_FOUND, message)
}

/// POST `/nabradio/directory/listen` (`id`): the rabbit plays this radio
/// of the directory, tried first; refused asleep.
pub async fn listen(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let Some((_, url)) = radio_of(&db, &form).await? else {
        return Ok(gone(&app).await);
    };
    Ok(radios::play_url(&app, &url, Some(Origin::Elsewhere)).await)
}

/// POST `/nabradio/directory/add` (`id`): this radio of the directory into
/// the list of the Radio card ([`radios::add`]); the name it was given, and
/// the message that says it.
pub async fn add(
    State(app): State<Arc<App>>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let Some((name, url)) = radio_of(&db, &form).await? else {
        return Ok(gone(&app).await);
    };
    let lang = page_lang(&app).await;
    Ok(
        match radios::add(&db, &name, &url, Origin::Elsewhere).await? {
            Ok(radio) => {
                let message = interpolate(
                    lang.t("Added to your radios as “%(name)s”: find it in the Radio row of the Services page."),
                    &[("name", &radio.name)],
                );
                json_ok(json!({"name": radio.name, "message": message}))
            }
            Err(refusal) => {
                let message = refusal.message_from_elsewhere(lang);
                json_error(StatusCode::CONFLICT, &message)
            }
        },
    )
}

/// POST `/nabradio/directory/update`: nabz copies the directory again now;
/// refused while a copy is under way (never two at once).
pub async fn update(State(app): State<Arc<App>>) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    db::singleton(&db, "nabradio_directory_config").await?;
    let asked = db
        .execute(
            "UPDATE nabradio_directory_config SET update_asked = true \
             WHERE id = 1 AND copy_offset IS NULL AND NOT update_asked",
            &[],
        )
        .await?;
    if asked == 0 {
        let message = page_lang(&app)
            .await
            .t("The rabbit is already updating the directory.");
        return Ok(json_error(StatusCode::CONFLICT, message));
    }
    app.privileged.reload("nabradio").await;
    Ok(json_ok(json!({})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches() {
        let search = Search {
            q: "Jazz été".to_owned(),
            country: "fr".to_owned(),
            theme: "jazz".to_owned(),
            page: "2".to_owned(),
        };
        assert_eq!(
            search.at(3),
            "/nabradio/directory/?q=Jazz+%C3%A9t%C3%A9&country=fr&theme=jazz&page=3"
        );
        assert_eq!(Search::default().at(0), "/nabradio/directory/?");
        assert!(!Search::default().asked());
        assert!(
            Search {
                theme: "jazz".to_owned(),
                ..Search::default()
            }
            .asked()
        );
        let (sql, values) = search_sql(&search, "fr");
        assert_eq!(values.len(), 4);
        assert!(sql.contains("(' ' || d.words) LIKE $1"), "{sql}");
        assert!(sql.contains("d.country = $3"), "{sql}");
        assert!(sql.contains("(d.themes & 4) <> 0"), "{sql}");
        assert!(sql.contains("(d.country = $4) DESC"), "{sql}");
        assert!(sql.ends_with("LIMIT 21 OFFSET 40"), "{sql}");
        // A country or a theme that is not one: ignored, never in the SQL.
        let odd = Search {
            q: "%_'".to_owned(),
            country: "fr' OR 1=1".to_owned(),
            theme: "1) OR (1".to_owned(),
            page: "999999999".to_owned(),
        };
        let (sql, values) = search_sql(&odd, "");
        assert_eq!(values.len(), 1);
        assert!(sql.contains("WHERE true"), "{sql}");
        assert!(!sql.contains("OR 1"), "{sql}");
        assert!(
            sql.ends_with(&format!("OFFSET {}", search::MAX_PAGE * search::PER_PAGE)),
            "{sql}"
        );
        // MAX_WORDS words at most, from MAX_QUERY characters.
        let many = Search {
            q: "mot ".repeat(100),
            ..Search::default()
        };
        assert_eq!(search_sql(&many, "").1.len(), search::MAX_WORDS + 1);
        // Not a country of the directory: ignored.
        for wrong in ["FR", "fra", "f1", "zz"] {
            let other = Search {
                country: wrong.to_owned(),
                ..Search::default()
            };
            assert_eq!(search_sql(&other, "").1.len(), 1, "{wrong}");
        }
    }

    /// The page: the first visit asks for the directory; the search by
    /// words, theme and country, by pages; a radio listened to, added
    /// (tried by the Internet only: here 127.0.0.1, the servers of the
    /// tests), numbered if its name is taken, refused if already there, if
    /// it does not answer with a sound, if gone, or the list full; the
    /// button refused while a copy is under way.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn page_of_the_directory() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_json, body_text};
        use axum::body::Body;
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_annuaire_page").await?;
        crate::migrate::migrate(&mut db).await?;
        let (nabd, mut packets) =
            crate::nabd::tests::fake_nabd("idle", Some(json!({"status": "ok"}))).await?;
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_annuaire_page");
            settings.nabd = nabd;
        })?;
        let post = |uri: &str, body: String| -> anyhow::Result<axum::extract::Request> {
            Ok(test
                .request("POST", uri)?
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(body))?)
        };
        let routes = axum::Router::new()
            .route(
                "/page",
                axum::routing::get(|| async { axum::response::Html("<p>Rock</p>") }),
            )
            .route(
                "/absent",
                axum::routing::get(|| async { StatusCode::NOT_FOUND }),
            )
            .fallback(|| async { ([("content-type", "audio/mpeg")], vec![0xFFu8, 0xFB]) });
        let server = crate::http::tests::serve(routes).await?;
        let at = |path: &str| format!("http://{server}{path}");
        let jazz = nabweb_settings::radios::theme("jazz").map_or(0, |theme| theme.bit());
        let insert = "INSERT INTO nabradio_directory (url, name, country, genres, themes, words, \
                      name_words, copied_at) VALUES ($1, $2, $3, $4, $5, $6, $7, now()) RETURNING id";
        let mut ids = HashMap::new();
        for (url, name, country, genres, themes, words) in [
            (
                at("/fipjazz.mp3"),
                "FIP Jazz",
                "fr",
                "jazz, blues",
                jazz,
                "fip jazz jazz blues",
            ),
            (at("/page"), "Rock Été", "fr", "rock", 0, "rock ete rock"),
            (
                at("/absent"),
                "Bruxelles",
                "be",
                "news",
                0,
                "bruxelles news",
            ),
            (at("/fip.mp3"), "FIP", "fr", "", 0, "fip"),
            (
                at("/jazz-de.mp3"),
                "Jazz Berlin",
                "de",
                "jazz",
                jazz,
                "jazz berlin jazz",
            ),
        ] {
            let name_words = nabweb_settings::text::search_words(name).join(" ");
            let row = db
                .query_one(
                    insert,
                    &[&url, &name, &country, &genres, &themes, &words, &name_words],
                )
                .await?;
            ids.insert(name, row.try_get::<_, i32>(0)?);
        }
        for number in 0..25 {
            let (url, name) = (at(&format!("/de/{number}")), format!("Radio {number:02}"));
            let words = format!("radio {number:02}");
            db.query_one(insert, &[&url, &name, &"de", &"", &0, &words, &words])
                .await?;
        }
        let id = |name: &str| ids.get(name).copied().unwrap_or_default();
        // The first visit asks nabz for the directory, once; the copy has
        // found nothing yet.
        let page = body_text(test.get("/nabradio/directory/").await?).await?;
        assert!(
            page.contains("Le lapin prépare l&#39;annuaire : 0 radio pour l&#39;instant")
                && !page.contains("data-post=\"/nabradio/directory/update\""),
            "{page}"
        );
        assert!(asked(&db).await?);
        // A copy under way that wrote 2 radios over a directory of 30: 2.
        db.batch_execute(
            "UPDATE nabradio_directory SET copied_at = '2026-11-01T03:00:00Z'; \
             UPDATE nabradio_directory SET copied_at = '2026-12-28T10:00:00Z' \
             WHERE name IN ('FIP', 'FIP Jazz'); \
             UPDATE nabradio_directory_config SET copy_offset = 3, \
             copy_started_at = '2026-12-28T10:00:00Z'",
        )
        .await?;
        let page = body_text(test.get("/nabradio/directory/").await?).await?;
        assert!(
            page.contains("Le lapin prépare l&#39;annuaire : 2 radios pour l&#39;instant"),
            "{page}"
        );
        // Words of the name or of the genres; France (the interface) first.
        let page = body_text(test.get("/nabradio/directory/?q=jazz").await?).await?;
        let (fr, de) = (
            page.find("<strong>FIP Jazz</strong>").unwrap_or(usize::MAX),
            page.find("<strong>Jazz Berlin</strong>")
                .unwrap_or(usize::MAX),
        );
        assert!(fr < de && de < usize::MAX, "France first: {page}");
        assert!(
            page.contains(&format!("data-body=\"id={}\"", id("FIP Jazz")))
                && page.contains("<span data-country=\"fr\">FR</span> – jazz, blues")
                && page.contains("data-countries=\"2\""),
            "{page}"
        );
        let option = |code: &str| {
            page.find(&format!("<option value=\"{code}\""))
                .unwrap_or(usize::MAX)
        };
        assert!(
            option("fr") < option("be") && option("be") < option("de"),
            "{page}"
        );
        let page = body_text(test.get("/nabradio/directory/?q=FIP&country=fr").await?).await?;
        let (fip, fip_jazz) = (
            page.find("<strong>FIP</strong>").unwrap_or(usize::MAX),
            page.find("<strong>FIP Jazz</strong>").unwrap_or(usize::MAX),
        );
        assert!(fip < fip_jazz && fip_jazz < usize::MAX, "{page}");
        let page = body_text(
            test.get("/nabradio/directory/?theme=jazz&country=fr")
                .await?,
        )
        .await?;
        assert!(
            page.contains("FIP Jazz</strong>") && !page.contains("Jazz Berlin</strong>"),
            "{page}"
        );
        for nothing in ["?q=zzzz", "?q=jazz&country=be", "?theme=sport"] {
            let page =
                body_text(test.get(&format!("/nabradio/directory/{nothing}")).await?).await?;
            assert!(page.contains("Aucune radio trouvée"), "{nothing}: {page}");
        }
        // By pages of 20.
        let page = body_text(test.get("/nabradio/directory/?country=de").await?).await?;
        assert!(
            page.contains("href=\"/nabradio/directory/?country=de&#38;page=1#results\"")
                && !page.contains("Résultats précédents"),
            "{page}"
        );
        let page = body_text(test.get("/nabradio/directory/?country=de&page=1").await?).await?;
        assert!(
            page.contains("Résultats précédents") && !page.contains("Résultats suivants"),
            "{page}"
        );
        assert!(page.contains("Page 2"), "{page}");
        // Wrong values: ignored, never an error; a wrong page is the first.
        for odd in ["?country=FR'", "?theme=x", "?page=999999999", "?q=%25%27"] {
            let answer = test.get(&format!("/nabradio/directory/{odd}")).await?;
            assert_eq!(answer.status(), StatusCode::OK, "{odd}");
        }
        for odd in ["-1", "", "abc", "18446744073709551616"] {
            let answer = test
                .get(&format!("/nabradio/directory/?country=de&page={odd}"))
                .await?;
            assert_eq!(answer.status(), StatusCode::OK, "{odd}");
            let page = body_text(answer).await?;
            assert!(
                page.contains("Page 1") && !page.contains("Résultats précédents"),
                "{odd}: {page}"
            );
        }
        // Listened to: the packet of a radio.
        let played = test
            .send(post(
                "/nabradio/directory/listen",
                format!("id={}", id("FIP Jazz")),
            )?)
            .await?;
        assert_eq!(played.status(), StatusCode::OK);
        let packet = packets
            .recv()
            .await
            .ok_or_else(|| anyhow::anyhow!("the radio packet"))?;
        assert_eq!(packet["body"], json!([{"audio": [at("/fipjazz.mp3")]}]));
        let silent = test
            .send(post(
                "/nabradio/directory/listen",
                format!("id={}", id("Bruxelles")),
            )?)
            .await?;
        assert_eq!(silent.status(), StatusCode::CONFLICT);
        assert!(
            body_text(silent)
                .await?
                .contains("ne répond pas en ce moment")
        );
        // Added: the list of the card, its name kept; then said there.
        let added = test
            .send(post(
                "/nabradio/directory/add",
                format!("id={}", id("FIP Jazz")),
            )?)
            .await?;
        assert_eq!(
            body_json(added).await?,
            json!({
                "status": "ok",
                "name": "FIP Jazz",
                "message": "Ajoutée à vos radios sous le nom « FIP Jazz » : retrouvez-la dans la ligne Radio de la page Services."
            })
        );
        let page = body_text(test.get("/nabradio/directory/?q=jazz&country=fr").await?).await?;
        assert!(page.contains("Dans vos radios"), "{page}");
        let again = test
            .send(post(
                "/nabradio/directory/add",
                format!("id={}", id("FIP Jazz")),
            )?)
            .await?;
        assert_eq!(again.status(), StatusCode::CONFLICT);
        assert!(body_text(again).await?.contains("déjà dans vos radios"));
        // A name taken: numbered.
        db.execute(
            "INSERT INTO nabradio_station (name, url) VALUES ('FIP', 'https://fip.example.org/x')",
            &[],
        )
        .await?;
        let numbered = test
            .send(post(
                "/nabradio/directory/add",
                format!("id={}", id("FIP")),
            )?)
            .await?;
        let numbered = body_json(numbered).await?;
        assert_eq!(numbered["name"], "FIP 2");
        assert!(
            numbered["message"]
                .as_str()
                .is_some_and(|message| message.contains("« FIP 2 »")),
            "{numbered}"
        );
        for (name, why) in [
            ("Rock Été", "ne donne pas un son"),
            ("Bruxelles", "ne répond pas en ce moment"),
        ] {
            let refused = test
                .send(post("/nabradio/directory/add", format!("id={}", id(name)))?)
                .await?;
            assert_eq!(refused.status(), StatusCode::CONFLICT, "{name}");
            assert!(body_text(refused).await?.contains(why), "{name}");
        }
        for body in ["id=999999", "id=x", ""] {
            let gone = test
                .send(post("/nabradio/directory/add", body.to_owned())?)
                .await?;
            assert_eq!(gone.status(), StatusCode::NOT_FOUND, "{body}");
            let gone = test
                .send(post("/nabradio/directory/listen", body.to_owned())?)
                .await?;
            assert_eq!(gone.status(), StatusCode::NOT_FOUND, "{body}");
        }
        // The list full: no Add, said so; an addition refused.
        for number in 0..MAX_RADIOS {
            db.execute(
                "INSERT INTO nabradio_station (name, url) VALUES ($1, $2) ON CONFLICT DO NOTHING",
                &[
                    &format!("Pleine {number}"),
                    &format!("https://full.example.org/{number}"),
                ],
            )
            .await?;
        }
        let page = body_text(test.get("/nabradio/directory/?country=de").await?).await?;
        assert!(
            page.contains("Vos radios sont au complet")
                && !page.contains("data-post=\"/nabradio/directory/add\""),
            "{page}"
        );
        let full = test
            .send(post(
                "/nabradio/directory/add",
                format!("id={}", id("Jazz Berlin")),
            )?)
            .await?;
        assert!(body_text(full).await?.contains("au complet"));
        // The button: refused during a copy; then asked once.
        let refused = test
            .send(post("/nabradio/directory/update", String::new())?)
            .await?;
        assert_eq!(refused.status(), StatusCode::CONFLICT);
        assert!(body_text(refused).await?.contains("déjà en train"));
        db.batch_execute(
            "UPDATE nabradio_directory_config SET update_asked = false, copy_offset = NULL, \
             copied_at = '2026-12-01T03:00:00Z', next_update_at = '2026-12-31T03:00:00Z'",
        )
        .await?;
        let page = body_text(test.get("/nabradio/directory/").await?).await?;
        assert!(
            page.contains("Annuaire mis à jour le 1 décembre 2026")
                && page.contains("data-post=\"/nabradio/directory/update\""),
            "{page}"
        );
        assert!(!asked(&db).await?, "a visit after a copy asks nothing");
        let update = test
            .send(post("/nabradio/directory/update", String::new())?)
            .await?;
        assert_eq!(update.status(), StatusCode::OK);
        assert!(asked(&db).await?);
        db.execute(
            "UPDATE nabradio_directory_config SET copy_error = 'unreachable'",
            &[],
        )
        .await?;
        let page = body_text(test.get("/nabradio/directory/").await?).await?;
        assert!(
            page.contains("n&#39;a pas pu joindre l&#39;annuaire"),
            "{page}"
        );
        // The first visit without Internet: one message, which says what
        // to do; neither « reload » nor « preparing ».
        db.batch_execute(
            "DELETE FROM nabradio_directory; \
             UPDATE nabradio_directory_config SET copy_offset = 0, copied_at = NULL, \
             copy_started_at = now(), next_update_at = NULL, copy_error = 'unreachable'",
        )
        .await?;
        let page = body_text(test.get("/nabradio/directory/").await?).await?;
        assert!(
            page.contains("vérifiez qu&#39;il a bien Internet")
                && page.contains("ligne Radio de la page Services")
                && !page.contains("rechargez la page")
                && !page.contains("prépare l&#39;annuaire"),
            "{page}"
        );
        Ok(())
    }

    /// Whether the page asked nabz for a copy.
    async fn asked(db: &Client) -> anyhow::Result<bool> {
        Ok(db
            .query_one(
                "SELECT update_asked FROM nabradio_directory_config WHERE id = 1",
                &[],
            )
            .await?
            .try_get(0)?)
    }

    #[test]
    fn problems_translated() {
        let english = Lang::of_locale("en_US");
        let french = Lang::of_locale("fr_FR");
        for code in ["unreachable", "unusable", "storage"] {
            for copied in [false, true] {
                assert_ne!(
                    problem_text(french, code, copied),
                    problem_text(english, code, copied)
                );
            }
        }
        // Without a directory of before, none is said kept.
        assert!(!problem_text(french, "unusable", false).contains("précédent"));
        assert!(problem_text(french, "unusable", true).contains("précédent"));
        assert_eq!(problem_text(french, "other-code", true), "other-code");
    }
}
