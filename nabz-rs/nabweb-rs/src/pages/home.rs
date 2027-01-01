//! The Rabbit page (`/`: the state of the rabbit, its clock and its voice),
//! the Services page (what it does, by category) and the Connections page
//! (its links with other systems) (pynab: `NabWebView`,
//! `NabWebServicesView`, nabweb/views.py). The cards are loaded by the page
//! itself (`static/nabweb/nabz/nabz.js`), from the places of
//! `crate::services`.
//!
//! At the top, the question of the count of the rabbits while it is not
//! answered (`pages::census`).
//!
//! The forms of `/` take the language, or the colour of the heartbeat (up
//! to nabz 1.3 the language form took the password of the interface too:
//! now on the System page).

use std::sync::Arc;

use anyhow::Context;
use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Deserialize;
use serde_json::json;

use crate::app::{App, AppError, Page, html, json_error, json_ok};
use crate::auth::Session;
use crate::db;
use crate::i18n::{LANGUAGES, Lang};
use crate::pages::climate;
use crate::pages::clock::ClockConfig;
use crate::pages::gestures;
use crate::pages::nabz::{self, RabbitState};
use crate::services::{Category, Place, SERVICES, cards_of};

/// The service whose row is on the Rabbit page.
const CLOCK: &str = "nabclockd";

/// A choice of the language list.
pub struct LocaleChoice {
    code: &'static str,
    name: &'static str,
    selected: bool,
}

/// The colours of the heartbeat offered by name, `#rrggbb` (the first,
/// [`nabclient::colours::DEFAULT_HEARTBEAT`]); any other is "Other colour".
/// No orange nor red: the bottom LED pulses so for a problem of the
/// connection (Help page).
const HEARTBEATS: [(&str, &str); 6] = [
    ("#8000ff", "Violet (as the first Nabaztag)"),
    ("#00ffff", "Cyan"),
    ("#0000ff", "Blue"),
    ("#00ff00", "Green"),
    ("#ff00ff", "Pink"),
    ("#ffffff", "White"),
];
/// The value of "Other colour" in the list: the colour is then that of
/// the colour field.
const OTHER_COLOUR: &str = "other";

/// A choice of the heartbeat list.
pub struct HeartbeatChoice {
    value: &'static str,
    name: &'static str,
    selected: bool,
}

/// A card to load: its address, its id (the anchor that opens it) and its
/// name while it loads.
#[derive(Clone)]
pub struct CardPlace {
    pub url: String,
    pub id: String,
    pub title: String,
}

impl CardPlace {
    fn of_service(lang: Lang, name: &str, title: &str) -> CardPlace {
        CardPlace {
            url: format!("/{name}/settings"),
            id: name.to_owned(),
            title: lang.t(title).to_owned(),
        }
    }

    fn of_appli(name: &crate::applis::AppliName) -> CardPlace {
        CardPlace {
            url: format!("/services/applis/{name}"),
            id: format!("appli-{name}"),
            title: name.to_string(),
        }
    }

    fn of_externes(lang: Lang) -> CardPlace {
        CardPlace {
            url: "/services/externes".to_owned(),
            id: "externes".to_owned(),
            title: lang.t("Install from an address").to_owned(),
        }
    }
}

/// A category of the Services page.
pub struct CategoryCards {
    title: &'static str,
    cards: Vec<CardPlace>,
}

#[derive(Template)]
#[template(path = "index.html")]
struct Index {
    page: Page,
    locales: Vec<LocaleChoice>,
    heartbeats: Vec<HeartbeatChoice>,
    /// The colour of the heartbeat, `#rrggbb`; "Other colour" is chosen
    /// when it is none of [`HEARTBEATS`].
    heartbeat: String,
    other_colour: bool,
    /// The heartbeat was just saved: the page says so.
    heartbeat_saved: bool,
    state: RabbitState,
    /// The state as JSON, for the script of the page.
    state_json: String,
    /// Today's wake up and sleep times.
    wakeup: String,
    bedtime: String,
    /// The first names of the people at home (Welcome home), if it
    /// is on.
    at_home: Option<String>,
    clock: CardPlace,
    /// The rabbit has an accelerometer (or nabd does not say): the Gestures
    /// section has its lists, else it says why not.
    accelerometer: bool,
    /// No gesture does anything yet: the state says that they can.
    no_gesture: bool,
    /// The measure of the room (`20,4 °C · 61 %`), none without a sensor:
    /// then neither the measure nor the button that has it said.
    room: Option<String>,
    /// The family shared something to put on a tag (1.16): a banner leads
    /// to the NFC tags page; it says « on a tag » with an NFC reader only.
    offers_waiting: bool,
    rfid_reader: bool,
    /// The count of the rabbits (1.20) not answered yet: the box that asks,
    /// at the top (`pages::census`).
    census_to_ask: bool,
    /// A town is chosen in the Weather row (`pages::weather`): else, in
    /// place of "Tell the weather", a link to choose it.
    town_chosen: bool,
}

#[derive(Template)]
#[template(path = "services.html")]
struct Services {
    page: Page,
    categories: Vec<CategoryCards>,
}

#[derive(Template)]
#[template(path = "connections.html")]
struct Connections {
    page: Page,
    cards: Vec<CardPlace>,
}

pub async fn index(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    render_index(&app, &session, &locale, false).await
}

#[derive(Deserialize)]
pub struct RabbitForm {
    locale: Option<String>,
    /// One of [`HEARTBEATS`], or [`OTHER_COLOUR`] for `heartbeat_other`.
    heartbeat: Option<String>,
    heartbeat_other: Option<String>,
}

/// The colour of the heartbeat that the form chose, `#rrggbb` in
/// lowercase; None for anything else.
fn chosen_heartbeat(choice: &str, other: Option<&str>) -> Option<String> {
    let colour = if choice == OTHER_COLOUR {
        other?
    } else {
        choice
    }
    .to_ascii_lowercase();
    nabclient::colours::parse_heartbeat(&colour).map(|_| colour)
}

/// The forms of the Rabbit page: the language, or the heartbeat.
pub async fn save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<RabbitForm>,
) -> Result<Response, AppError> {
    let mut heartbeat_saved = false;
    if let Some(choice) = form.heartbeat {
        let Some(colour) = chosen_heartbeat(&choice, form.heartbeat_other.as_deref()) else {
            return Ok(json_error(
                StatusCode::BAD_REQUEST,
                "heartbeat: not a colour",
            ));
        };
        db::set_heartbeat(&*app.db.client().await?, &colour).await?;
        app.nabd.config_update("heartbeat").await;
        heartbeat_saved = true;
    }
    if let Some(locale) = form.locale {
        // Django saved any text; nabd builds paths of sounds with it.
        if !LANGUAGES.iter().any(|(code, _)| *code == locale) {
            return Ok(json_error(StatusCode::BAD_REQUEST, "locale: unknown"));
        }
        db::set_locale(&*app.db.client().await?, &locale).await?;
        app.nabd.config_update("locale").await;
    }
    let locale = app.locale().await?;
    render_index(&app, &session, &locale, heartbeat_saved).await
}

/// Today's wake up and sleep times of the clock (`HH:MM`), at the rabbit's
/// time: until 3 am, the day before is still on, as nabz's clock says.
fn today_times(clock: &ClockConfig, now: &jiff::Zoned) -> (String, String) {
    let times = if clock.settings_per_day {
        let today = if now.hour() < 3 {
            now.weekday().wrapping_sub(1)
        } else {
            now.weekday()
        };
        let day = today.to_monday_zero_offset();
        clock
            .days
            .get(usize::try_from(day).unwrap_or(0))
            .copied()
            .unwrap_or(clock.every_day)
    } else {
        clock.every_day
    };
    (times.wakeup(), times.sleep())
}

/// The first names of the people at home, if Welcome home is on
/// (what nabz wrote in the last 24 hours only, as its card). Its tables
/// come with a migration of nabz: without them (a database not migrated
/// yet), the page shows the rest.
async fn people_at_home(db: &tokio_postgres::Client) -> Option<Vec<String>> {
    let names = async {
        let enabled: bool = db
            .query_one("SELECT enabled FROM nabpresenced_config WHERE id = 1", &[])
            .await?
            .try_get(0)?;
        if !enabled {
            return Ok(None);
        }
        let rows = db
            .query(
                "SELECT name FROM nabpresenced_phone WHERE state = 'present' \
                 AND state_at >= now() - interval '24 hours' ORDER BY name",
                &[],
            )
            .await?;
        rows.iter()
            .map(|row| row.try_get(0))
            .collect::<Result<Vec<String>, _>>()
            .map(Some)
    };
    names.await.unwrap_or_else(|error: tokio_postgres::Error| {
        tracing::warn!(%error, "people at home not read");
        None
    })
}

async fn render_index(
    app: &App,
    session: &Session,
    locale: &str,
    heartbeat_saved: bool,
) -> Result<Response, AppError> {
    let page = app.page(locale, session, "/");
    let lang = page.lang;
    let locales = LANGUAGES
        .iter()
        .map(|(code, name)| LocaleChoice {
            code,
            name: lang.t(name),
            selected: *code == locale,
        })
        .collect();
    let (
        clock,
        at_home,
        heartbeat,
        no_gesture,
        fahrenheit,
        correction,
        offers_waiting,
        census_to_ask,
        town_chosen,
    ) = {
        let db = app.db.client().await?;
        (
            ClockConfig::load(&db).await?,
            people_at_home(&db).await,
            db::heartbeat(&db).await?,
            // Unreadable (a database not migrated yet): nothing said.
            gestures::chosen(&db)
                .await
                .is_ok_and(|chosen| chosen.is_empty()),
            climate::fahrenheit(&db).await,
            // Unreadable: the default, as nabd-rs.
            climate::room_settings(&db)
                .await
                .map(|settings| settings.correction)
                .unwrap_or_default(),
            crate::pages::offers::waiting(&db).await,
            crate::pages::census::to_ask(&db).await,
            // Unreadable: the button, which says why if it cannot.
            crate::pages::weather::town_chosen_in(&db)
                .await
                .unwrap_or(true),
        )
    };
    let heartbeats: Vec<HeartbeatChoice> = HEARTBEATS
        .iter()
        .map(|(value, name)| HeartbeatChoice {
            value,
            name: lang.t(name),
            selected: *value == heartbeat,
        })
        .collect();
    let other_colour = !heartbeats.iter().any(|choice| choice.selected);
    let now =
        jiff::Timestamp::now().to_zoned(crate::dates::rabbit_zone(&app.settings.timezone_file));
    let (wakeup, bedtime) = today_times(&clock, &now);
    let gestalt = nabz::gestalt(app).await;
    let accelerometer = nabz::has_accelerometer(&gestalt);
    // Unknown (nabd unreachable): with a reader, as most rabbits.
    let rfid_reader = gestalt
        .as_ref()
        .map_or(true, |gestalt| gestalt["hardware"]["rfid"] == true);
    let room = climate::short(
        lang,
        &climate::climate_shown(&gestalt),
        correction,
        fahrenheit,
    );
    let state = RabbitState::of(lang, gestalt);
    let index = Index {
        state_json: serde_json::to_string(&state)?,
        state,
        locales,
        heartbeats,
        heartbeat,
        other_colour,
        heartbeat_saved,
        wakeup,
        bedtime,
        at_home: at_home.map(|names| {
            if names.is_empty() {
                lang.t("nobody").to_owned()
            } else {
                names.join(", ")
            }
        }),
        clock: SERVICES
            .iter()
            .find(|service| service.name == CLOCK)
            .map(|service| CardPlace::of_service(lang, service.name, service.title))
            .context("the row of the clock")?,
        accelerometer,
        no_gesture,
        room,
        offers_waiting,
        rfid_reader,
        census_to_ask,
        town_chosen,
        page,
    };
    html(&index, locale)
}

/// The cards of a place.
fn service_cards(lang: Lang, place: Place) -> Vec<CardPlace> {
    cards_of(place)
        .into_iter()
        .map(|service| CardPlace::of_service(lang, service.name, service.title))
        .collect()
}

pub async fn services(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let page = app.page(&locale, &session, "/services/");
    let lang = page.lang;
    let folders = crate::applis::Folders::of(&app.settings);
    // The applications delivered with nabz (the Sudoku) are games.
    let delivered: Vec<CardPlace> = crate::applis::installed(&folders)
        .into_iter()
        .filter(|appli| appli.origin == crate::applis::Origin::Nabz)
        .map(|appli| CardPlace::of_appli(&appli.name))
        .collect();
    let categories = Category::ALL
        .into_iter()
        .map(|category| {
            let mut cards = service_cards(lang, Place::Services(category));
            if category == Category::Fun {
                cards.extend(delivered.iter().cloned());
            }
            CategoryCards {
                title: category.title(),
                cards,
            }
        })
        .collect();
    html(&Services { page, categories }, &locale)
}

pub async fn connections(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    let locale = app.locale().await?;
    let page = app.page(&locale, &session, "/connections/");
    let lang = page.lang;
    let folders = crate::applis::Folders::of(&app.settings);
    // The applications installed from an address, and those whose update
    // was cut.
    let mut names: Vec<crate::applis::AppliName> = crate::applis::installed(&folders)
        .into_iter()
        .filter(|appli| appli.origin == crate::applis::Origin::External)
        .map(|appli| appli.name)
        .chain(crate::applis::incomplete(&folders))
        .collect();
    names.sort();
    names.dedup();
    let cards = service_cards(lang, Place::Connections)
        .into_iter()
        .chain(names.iter().map(CardPlace::of_appli))
        .chain(std::iter::once(CardPlace::of_externes(lang)))
        .collect();
    html(&Connections { page, cards }, &locale)
}

/// What makes a service need attention: a query that counts it.
const PROBLEMS: [&str; 2] = [
    // Welcome home on, with a Bluetooth problem.
    "SELECT count(*) FROM nabpresenced_config WHERE enabled AND problem <> 'none'",
    // The messages enrolled, their last check failed.
    "SELECT count(*) FROM nabmessagesd_config \
     WHERE server_url <> '' AND token <> '' AND last_error <> ''",
];

/// GET `/services/status`: how many services need attention, for the
/// badge of the menu. A query that fails (a table not migrated yet)
/// counts none.
pub async fn services_status(State(app): State<Arc<App>>) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let mut problems: i64 = 0;
    for query in PROBLEMS {
        match db
            .query_one(query, &[])
            .await
            .and_then(|row| row.try_get::<_, i64>(0))
        {
            Ok(count) => problems += count,
            Err(error) => tracing::warn!(%error, "services status"),
        }
    }
    Ok(json_ok(json!({ "problems": problems })))
}

#[cfg(test)]
mod tests {
    use crate::app::tests::{TestApp, body_text};
    use crate::db;
    use axum::http::StatusCode;
    use axum::http::header::CONTENT_LANGUAGE;

    /// Settings per day: Monday until 3 am is still Sunday, at the
    /// rabbit's time (nabz's clock does the same).
    #[test]
    fn times_before_3_am() -> anyhow::Result<()> {
        use crate::pages::clock::{ClockConfig, Times};
        let mut clock = ClockConfig {
            settings_per_day: true,
            ..ClockConfig::default()
        };
        // Monday is days[0], Sunday days[6].
        clock.days[0] = Times {
            wakeup_hour: 6,
            wakeup_min: 30,
            sleep_hour: 21,
            sleep_min: 0,
        };
        clock.days[6] = Times {
            wakeup_hour: 9,
            wakeup_min: 0,
            sleep_hour: 23,
            sleep_min: 45,
        };
        // 2026-12-07 is a Monday.
        let at = |time: &str| -> anyhow::Result<jiff::Zoned> {
            Ok(format!("2026-12-07T{time}[Europe/Paris]").parse()?)
        };
        let sunday = ("09:00".to_owned(), "23:45".to_owned());
        let monday = ("06:30".to_owned(), "21:00".to_owned());
        assert_eq!(super::today_times(&clock, &at("02:59")?), sunday);
        assert_eq!(super::today_times(&clock, &at("03:00")?), monday);
        clock.settings_per_day = false;
        assert_eq!(
            super::today_times(&clock, &at("02:59")?),
            ("07:00".to_owned(), "22:00".to_owned())
        );
        Ok(())
    }

    /// The addresses of the cards of a page, in order.
    fn cards_of_page(page: &str) -> Vec<&str> {
        page.split("data-card=\"")
            .skip(1)
            .filter_map(|rest| rest.split_once('"').map(|(url, _)| url))
            .collect()
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn rabbit_page_and_language() -> anyhow::Result<()> {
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
        assert_eq!(
            cards_of_page(&page),
            // The question of the count of the rabbits, not answered yet.
            [
                "/system-info/census",
                "/nabclockd/settings",
                "/nabd/climate",
                "/nabd/gestures"
            ]
        );
        assert!(
            page.contains("<a href=\"/\" aria-current=\"page\">Lapin</a>"),
            "{page}"
        );
        assert!(page.contains("<html lang=\"fr\">"), "{page}");
        let (_, token) = test.login()?;
        assert!(page.contains(&format!("<meta name=\"csrf-token\" content=\"{token}\">")));
        // No nabd here: the state is unknown, the sleep button hidden, and
        // the Stop button (nothing plays).
        assert!(page.contains("Le lapin ne répond pas."), "{page}");
        assert!(page.contains("data-stop hidden>Arrêter</button>"), "{page}");

        let response = test.post_form("/", &[("locale", "en_GB")]).await?;
        assert_eq!(response.headers()[CONTENT_LANGUAGE], "en-gb");
        let page = body_text(response).await?;
        assert!(page.contains("<option value=\"en_GB\" selected>British English</option>"));
        assert!(page.contains("<html lang=\"en\">"), "{page}");
        let db = test.app.db.client().await?;
        assert_eq!(db::locale(&db).await?, "en_GB");

        let response = test.post_form("/", &[("locale", "../../etc")]).await?;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(db::locale(&db).await?, "en_GB");
        Ok(())
    }

    /// The colour that the heartbeat form chose: a name, or the field for
    /// "Other colour", in lowercase; anything else is refused.
    #[test]
    fn heartbeat_choices() {
        use super::{HEARTBEATS, chosen_heartbeat};
        assert_eq!(HEARTBEATS[0].0, nabclient::colours::DEFAULT_HEARTBEAT);
        for (value, _) in HEARTBEATS {
            assert_eq!(chosen_heartbeat(value, None).as_deref(), Some(value));
            assert!(nabclient::colours::parse_heartbeat(value).is_some());
        }
        // The field counts only for "Other colour".
        assert_eq!(
            chosen_heartbeat("#00ffff", Some("#123456")).as_deref(),
            Some("#00ffff")
        );
        assert_eq!(
            chosen_heartbeat("other", Some("#AbCdEf")).as_deref(),
            Some("#abcdef")
        );
        for (choice, other) in [
            ("other", None),
            ("other", Some("red")),
            ("violet", None),
            ("", None),
        ] {
            assert_eq!(
                chosen_heartbeat(choice, other),
                None,
                "{choice:?} {other:?}"
            );
        }
    }

    /// Violet by default; a name, or another colour, is saved and the page
    /// says so; a wrong one changes nothing.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn heartbeat_form() -> anyhow::Result<()> {
        let test = TestApp::with_database(|_| {}).await?;
        let page = body_text(test.get("/").await?).await?;
        assert!(
            page.contains(
                "<option value=\"#8000ff\" selected>Violet (comme le premier Nabaztag)</option>"
            ),
            "{page}"
        );
        assert!(
            page.contains("<option value=\"other\">Autre couleur</option>"),
            "{page}"
        );
        assert!(!page.contains("Enregistré : regardez"), "{page}");
        let db = test.app.db.client().await?;

        let page = body_text(test.post_form("/", &[("heartbeat", "#00ffff")]).await?).await?;
        assert_eq!(db::heartbeat(&db).await?, "#00ffff");
        assert!(
            page.contains("<option value=\"#00ffff\" selected>"),
            "{page}"
        );
        assert!(
            page.contains("Enregistré : regardez la LED du bas du lapin."),
            "{page}"
        );
        // The language stays.
        assert_eq!(db::locale(&db).await?, "fr_FR");

        let page = body_text(
            test.post_form(
                "/",
                &[("heartbeat", "other"), ("heartbeat_other", "#3366CC")],
            )
            .await?,
        )
        .await?;
        assert_eq!(db::heartbeat(&db).await?, "#3366cc");
        assert!(page.contains("<option value=\"other\" selected>"), "{page}");
        assert!(page.contains("value=\"#3366cc\""), "{page}");
        assert!(page.contains("--heartbeat: #3366cc"), "{page}");

        let refused = test
            .post_form(
                "/",
                &[("heartbeat", "other"), ("heartbeat_other", "orange")],
            )
            .await?;
        assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
        assert_eq!(db::heartbeat(&db).await?, "#3366cc");
        Ok(())
    }

    /// The form of the System page, and the one of `/` (before nabz 1.4).
    /// The language form of `/` no longer changes the password: its old
    /// fields are ignored, the language changes.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn only_the_language() -> anyhow::Result<()> {
        use crate::auth::tests::PASSWORD;
        let test = TestApp::with_database(|settings| {
            settings.sudo = vec!["/nonexistent/sudo".to_owned()];
        })
        .await?;
        let english = test
            .post_form(
                "/",
                &[
                    ("locale", "en_US"),
                    ("current_password", PASSWORD),
                    ("new_password", "radis-roses-789"),
                    ("confirm_password", "x"),
                ],
            )
            .await?;
        assert_eq!(english.status(), StatusCode::OK);
        let page = body_text(english).await?;
        // No refusal: the page keeps its notes, never an error (the empty,
        // hidden alerts of the cards wait for one).
        assert!(!page.contains("role=\"alert\">"), "{page}");
        assert_eq!(db::locale(&*test.app.db.client().await?).await?, "en_US");
        assert!(test.app.auth.check_password(PASSWORD.into()).await);
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn services_and_connections_pages() -> anyhow::Result<()> {
        use crate::services::{Category, Place, cards_of};
        let test = TestApp::with_database(|_| {}).await?;
        db::set_locale(&*test.app.db.client().await?, "en_US").await?;
        let page = body_text(test.get("/services/").await?).await?;
        let expected: Vec<String> = Category::ALL
            .into_iter()
            .flat_map(|category| cards_of(Place::Services(category)))
            .map(|service| format!("/{}/settings", service.name))
            .collect();
        assert_eq!(cards_of_page(&page), expected);
        assert!(page.contains("<title>Services · nabz</title>"), "{page}");
        assert!(page.contains("<h2>Games and surprises</h2>"), "{page}");
        let connections = body_text(test.get("/connections/").await?).await?;
        assert_eq!(
            cards_of_page(&connections),
            [
                "/nabmqttd/settings",
                "/nabautomationsd/settings",
                "/nabiftttd/settings",
                "/nabblockly/settings",
                "/services/externes",
            ]
        );
        // The old address of the page still leads to it.
        let moved = test.get("/connections").await?;
        assert_eq!(moved.status(), StatusCode::MOVED_PERMANENTLY);
        Ok(())
    }

    /// Every row of the Services page, on a new database: a state tag in
    /// its summary, and the on/off switch there for the services that have
    /// one (Magic 8 Ball, Welcome home, Warren). The Magic 8 Ball is on.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn consistent_rows_on_a_new_database() -> anyhow::Result<()> {
        use crate::services::{Category, Place, cards_of};
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_lignes").await?;
        crate::migrate::migrate(&mut db).await?;
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_lignes");
        })?;
        db::set_locale(&*test.app.db.client().await?, "en_US").await?;
        for service in Category::ALL
            .into_iter()
            .flat_map(|category| cards_of(Place::Services(category)))
        {
            let card = body_text(test.get(&format!("/{}/settings", service.name)).await?).await?;
            let summary = card
                .split_once("<summary>")
                .and_then(|(_, rest)| rest.split_once("</summary>"))
                .map(|(summary, _)| summary)
                .ok_or_else(|| anyhow::anyhow!("{}: no summary\n{card}", service.name))?;
            assert!(
                summary.contains("class=\"tag"),
                "{}: {summary}",
                service.name
            );
            // The on/off switch of the row, visible without opening it, for
            // the services that have one: beside the <details>, never in its
            // <summary> (no control in a control).
            assert!(
                !summary.contains("class=\"switch"),
                "{}: {summary}",
                service.name
            );
            let switch = [
                "nab8balld",
                "nabpresenced",
                "nabwarrend",
                "nabsongd",
                "nablibrivox",
                "nabcadavred",
            ]
            .contains(&service.name);
            assert_eq!(
                card.trim_start().starts_with("<div class=\"service-row\"")
                    && card.contains("<label class=\"switch row-switch\">"),
                switch,
                "{}: {card}",
                service.name
            );
        }
        let guru = body_text(test.get("/nab8balld/settings").await?).await?;
        assert!(guru.contains("<span class=\"tag ok\">on</span>"), "{guru}");
        assert!(guru.contains("data-bool data-autosave checked>"), "{guru}");
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn badge_of_the_services() -> anyhow::Result<()> {
        use crate::app::tests::body_json;
        // Not migrated: nothing counted, no error.
        let unmigrated = TestApp::with_database(|_| {}).await?;
        let status = body_json(unmigrated.get("/services/status").await?).await?;
        assert_eq!(status["problems"], 0, "{status}");
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let db = {
            let mut db = crate::migrate::tests::scratch_database("nabz_pastille").await?;
            crate::migrate::migrate(&mut db).await?;
            db
        };
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_pastille");
        })?;
        db.execute(
            "UPDATE nabpresenced_config SET enabled = false, problem = 'not-set-up'",
            &[],
        )
        .await?;
        let status = body_json(test.get("/services/status").await?).await?;
        assert_eq!(status["problems"], 0, "{status}");
        db.execute("UPDATE nabpresenced_config SET enabled = true", &[])
            .await?;
        let status = body_json(test.get("/services/status").await?).await?;
        assert_eq!(status["problems"], 1, "{status}");
        Ok(())
    }
}
